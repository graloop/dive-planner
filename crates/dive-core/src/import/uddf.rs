//! UDDF 3.x reader, tuned for Shearwater Cloud exports.
//!
//! UDDF stores everything in SI: metres, seconds, Pascal, cubic metres,
//! Kelvin and fractions. Elements are matched on their local name only, so the
//! namespace (and any prefix) does not matter. Exporters are not always
//! faithful to the spec, so a few values are read tolerantly:
//!
//! * pressures below 1000 are taken as bar, anything else as Pascal;
//! * tank volumes of 1 or more are taken as litres, smaller ones as m³;
//! * gas fractions above 1 are taken as percent.
//!
//! Anything missing turns into a note on the report rather than an error.

use std::collections::HashMap;

use roxmltree::{Document, Node, ParsingOptions};

use super::{ImportError, ImportReport, ImportedCylinder, ImportedDive};
use crate::environment::Environment;
use crate::gas::GasMix;

/// Dives shorter than this are kept but not used for SAC (test dips, surface swims).
const MIN_SAC_DURATION_MIN: f64 = 5.0;
/// Tank pressures outside this range (bar) are treated as missing.
const PLAUSIBLE_PRESSURE_BAR: (f64, f64) = (1.0, 450.0);
/// Tank water volumes outside this range (litres) are treated as missing.
const PLAUSIBLE_VOLUME_L: (f64, f64) = (0.1, 60.0);

pub(super) fn parse(xml: &str) -> Result<ImportReport, ImportError> {
    let xml = xml.trim_start_matches('\u{feff}');
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let doc =
        Document::parse_with_options(xml, options).map_err(|e| ImportError::Xml(e.to_string()))?;
    let root = doc.root_element();
    if root.tag_name().name() != "uddf" {
        return Err(ImportError::NotUddf(format!(
            "the root element is <{}>, expected <uddf>",
            root.tag_name().name()
        )));
    }

    let mut notes = Vec::new();
    let mixes = read_mixes(root, &mut notes);
    let env = Environment::default();

    let dive_nodes: Vec<Node> = root
        .descendants()
        .filter(|n| is(n, "profiledata"))
        .flat_map(|p| p.descendants().filter(|n| is(n, "dive")))
        .collect();
    if dive_nodes.is_empty() {
        return Err(ImportError::NoDives);
    }

    let mut dives = Vec::with_capacity(dive_nodes.len());
    let mut gas_tally = Tally::new(|g: &GasMix| (round_to(g.o2, 200.0), round_to(g.he, 200.0)));
    let mut cyl_tally = Tally::new(|c: &ImportedCylinder| round_to(c.water_volume_l, 10.0));
    let (mut total_l, mut total_surface_min) = (0.0, 0.0);

    for (index, node) in dive_nodes.iter().enumerate() {
        let read = read_dive(*node, index, &mixes, &env);
        notes.extend(read.notes);
        if let Some((litres, surface_min)) = read.consumption {
            total_l += litres;
            total_surface_min += surface_min;
        }
        for gas in read.gases_used {
            gas_tally.add(GasMix {
                o2: round_to(gas.o2, 200.0),
                he: round_to(gas.he, 200.0),
            });
        }
        for volume in read.volumes_used {
            cyl_tally.add(ImportedCylinder {
                water_volume_l: round_to(volume, 10.0),
                working_pressure_bar: None,
            });
        }
        dives.push(read.dive);
    }

    Ok(ImportReport {
        computer: read_computer(root),
        dives,
        average_sac_l_min: (total_surface_min > 0.0).then(|| total_l / total_surface_min),
        gases: gas_tally.into_sorted(),
        cylinders: cyl_tally.into_sorted(),
        notes,
    })
}

// ---------------------------------------------------------------------------
// Gas definitions

struct Mixes {
    by_id: HashMap<String, GasMix>,
    /// The only mix in the file, if there is exactly one: a fallback for dives
    /// that never link to a mix.
    only: Option<GasMix>,
}

impl Mixes {
    fn get(&self, id: &str) -> Option<GasMix> {
        self.by_id.get(id).copied()
    }
}

fn read_mixes(root: Node, notes: &mut Vec<String>) -> Mixes {
    let mut by_id = HashMap::new();
    let mut valid = Vec::new();
    for mix in root
        .descendants()
        .filter(|n| is(n, "gasdefinitions"))
        .flat_map(|g| g.children().filter(|n| is(n, "mix")))
    {
        let id = mix.attribute("id").unwrap_or("").to_string();
        let label = child_text(mix, "name").unwrap_or_else(|| id.clone());
        let fraction =
            |name: &str| child_f64(mix, name).map(|v| if v > 1.0 { v / 100.0 } else { v });
        let he = fraction("he").unwrap_or(0.0);
        let o2 = fraction("o2").or_else(|| fraction("n2").map(|n2| 1.0 - n2 - he));
        let Some(o2) = o2 else {
            notes.push(format!("Gas \"{label}\" has no oxygen fraction; ignored."));
            continue;
        };
        match GasMix::new(o2, he) {
            Ok(gas) => {
                valid.push(gas);
                if !id.is_empty() {
                    by_id.insert(id, gas);
                }
            }
            Err(e) => notes.push(format!("Gas \"{label}\" ignored: {e}.")),
        }
    }
    Mixes {
        by_id,
        only: (valid.len() == 1).then(|| valid[0]),
    }
}

// ---------------------------------------------------------------------------
// Dives

struct Tank {
    id: Option<String>,
    gas: Option<GasMix>,
    volume_l: Option<f64>,
    begin_bar: Option<f64>,
    end_bar: Option<f64>,
}

impl Tank {
    fn has_pressures(&self) -> bool {
        self.begin_bar.is_some() && self.end_bar.is_some()
    }
}

struct PressureSample {
    time_s: f64,
    tank_ref: Option<String>,
    bar: f64,
}

#[derive(Default)]
struct Samples {
    /// (divetime s, depth m), sorted by time.
    profile: Vec<(f64, f64)>,
    pressures: Vec<PressureSample>,
    /// (divetime s, mix id), sorted by time.
    switches: Vec<(f64, String)>,
    rebreather: bool,
}

struct DiveRead {
    dive: ImportedDive,
    notes: Vec<String>,
    /// Litres used and surface-equivalent minutes, when SAC was computed.
    consumption: Option<(f64, f64)>,
    gases_used: Vec<GasMix>,
    volumes_used: Vec<f64>,
}

fn read_dive(node: Node, index: usize, mixes: &Mixes, env: &Environment) -> DiveRead {
    let before = child(node, "informationbeforedive");
    let after = child(node, "informationafterdive");
    let datetime = before.and_then(|b| child_text(b, "datetime"));
    let label = match &datetime {
        Some(dt) => format!("Dive {} ({dt})", index + 1),
        None => format!("Dive {}", index + 1),
    };
    let mut notes = Vec::new();

    let samples = read_samples(node);
    let mut tanks: Vec<Tank> = node
        .children()
        .filter(|n| is(n, "tankdata"))
        .map(|t| read_tank(t, mixes))
        .collect();
    fill_pressures_from_samples(&mut tanks, &samples, mixes);

    // Depth and time: the summary if present, otherwise derived from the profile.
    let profile = profile_from_zero(&samples.profile);
    let max_depth_m = after
        .and_then(|a| child_f64(a, "greatestdepth"))
        .or_else(|| profile.iter().map(|&(_, d)| d).reduce(f64::max))
        .unwrap_or(0.0);
    let duration_s = after
        .and_then(|a| child_f64(a, "diveduration"))
        .or_else(|| profile.last().map(|&(t, _)| t))
        .unwrap_or(0.0);
    let average_depth_m = after
        .and_then(|a| child_f64(a, "averagedepth"))
        .or_else(|| time_average(&profile, |d| d))
        .unwrap_or(0.0);
    let duration_min = duration_s / 60.0;
    if duration_s <= 0.0 && profile.is_empty() {
        notes.push(format!("{label}: no duration or depth profile in the log."));
    }

    // SAC needs exactly one tank with both pressures; it is also the dive's main tank.
    let with_pressures: Vec<usize> = (0..tanks.len())
        .filter(|&i| tanks[i].has_pressures())
        .collect();
    let primary = with_pressures
        .first()
        .copied()
        .or_else(|| (!tanks.is_empty()).then_some(0));

    let gas = primary
        .and_then(|i| tanks[i].gas)
        .or_else(|| samples.switches.first().and_then(|(_, id)| mixes.get(id)))
        .or_else(|| tanks.iter().find_map(|t| t.gas))
        .or(mixes.only);

    let cylinder_volume = primary
        .and_then(|i| tanks[i].volume_l)
        .or_else(|| tanks.iter().find_map(|t| t.volume_l));

    // SAC.
    let mut consumption = None;
    let reason = if samples.rebreather {
        Some("rebreather dive".to_string())
    } else if with_pressures.is_empty() {
        Some("no tank pressures in the log".to_string())
    } else if with_pressures.len() > 1 {
        Some("several tanks have pressure data (sidemount or stage)".to_string())
    } else {
        let tank = &tanks[with_pressures[0]];
        let used_bar = tank.begin_bar.unwrap_or(0.0) - tank.end_bar.unwrap_or(0.0);
        let surface_min = surface_equivalent_min(&profile, average_depth_m, duration_min, env);
        if duration_min < MIN_SAC_DURATION_MIN {
            Some(format!(
                "shorter than {MIN_SAC_DURATION_MIN:.0} minutes, not used for SAC"
            ))
        } else if used_bar <= 0.0 {
            Some("end pressure is not below start pressure, not used for SAC".to_string())
        } else if let Some(volume) = tank.volume_l {
            match surface_min {
                Some(minutes) if minutes > 0.0 => {
                    consumption = Some((volume * used_bar, minutes));
                    None
                }
                _ => Some("no depth profile or average depth to time-weight".to_string()),
            }
        } else {
            Some(
                "no tank size in the log (set it in Shearwater Cloud and export again)".to_string(),
            )
        }
    };
    if let Some(reason) = reason {
        let suffix = if reason.contains("not used for SAC") {
            ""
        } else {
            "; SAC not computed"
        };
        notes.push(format!("{label}: {reason}{suffix}."));
    }

    let mut gases_used: Vec<GasMix> = Vec::new();
    let mut push_gas = |g: GasMix| {
        if !gases_used.iter().any(|u| same_gas(u, &g)) {
            gases_used.push(g);
        }
    };
    gas.into_iter().for_each(&mut push_gas);
    tanks.iter().filter_map(|t| t.gas).for_each(&mut push_gas);
    samples
        .switches
        .iter()
        .filter_map(|(_, id)| mixes.get(id))
        .for_each(&mut push_gas);

    let mut volumes_used: Vec<f64> = Vec::new();
    for v in tanks.iter().filter_map(|t| t.volume_l) {
        if !volumes_used
            .iter()
            .any(|u| round_to(*u, 10.0) == round_to(v, 10.0))
        {
            volumes_used.push(v);
        }
    }

    let primary_tank = primary.map(|i| &tanks[i]);
    DiveRead {
        dive: ImportedDive {
            id: node.attribute("id").map(str::to_string),
            datetime,
            max_depth_m,
            average_depth_m,
            duration_min,
            gas,
            cylinder: cylinder_volume.map(|v| ImportedCylinder {
                water_volume_l: v,
                working_pressure_bar: None,
            }),
            start_pressure_bar: primary_tank.and_then(|t| t.begin_bar),
            end_pressure_bar: primary_tank.and_then(|t| t.end_bar),
            sac_l_min: consumption.map(|(litres, minutes)| litres / minutes),
        },
        notes,
        consumption,
        gases_used,
        volumes_used,
    }
}

fn read_tank(node: Node, mixes: &Mixes) -> Tank {
    let gas = node
        .children()
        .filter(|n| is(n, "link"))
        .filter_map(|l| l.attribute("ref"))
        .find_map(|r| mixes.get(r));
    Tank {
        id: node.attribute("id").map(str::to_string),
        gas,
        volume_l: child_f64(node, "tankvolume").and_then(volume_to_l),
        begin_bar: child_f64(node, "tankpressurebegin").and_then(pressure_to_bar),
        end_bar: child_f64(node, "tankpressureend").and_then(pressure_to_bar),
    }
}

fn read_samples(dive: Node) -> Samples {
    let mut samples = Samples::default();
    let waypoints = dive
        .children()
        .filter(|n| is(n, "samples"))
        .flat_map(|s| s.children().filter(|n| is(n, "waypoint")));
    for wp in waypoints {
        let Some(time_s) = child_f64(wp, "divetime") else {
            continue;
        };
        if let Some(depth) = child_f64(wp, "depth") {
            samples.profile.push((time_s, depth.max(0.0)));
        }
        for tp in wp.children().filter(|n| is(n, "tankpressure")) {
            if let Some(bar) = node_f64(tp).and_then(pressure_to_bar) {
                samples.pressures.push(PressureSample {
                    time_s,
                    tank_ref: tp.attribute("ref").map(str::to_string),
                    bar,
                });
            }
        }
        for sw in wp.children().filter(|n| is(n, "switchmix")) {
            if let Some(r) = sw.attribute("ref") {
                samples.switches.push((time_s, r.to_string()));
            }
        }
        for mode in wp.children().filter(|n| is(n, "divemode")) {
            let kind = mode.attribute("type").unwrap_or("").to_ascii_lowercase();
            if kind.contains("closedcircuit") {
                samples.rebreather = true;
            }
        }
    }
    samples.profile.sort_by(|a, b| a.0.total_cmp(&b.0));
    samples
        .pressures
        .sort_by(|a, b| a.time_s.total_cmp(&b.time_s));
    samples.switches.sort_by(|a, b| a.0.total_cmp(&b.0));
    samples
}

/// Fills missing begin/end pressures from the first/last transmitter samples
/// (air integration). Unreferenced samples, or ones pointing at an unknown
/// tank, belong to the tank when there is only one; with no tankdata at all
/// they make up a tank of unknown size.
fn fill_pressures_from_samples(tanks: &mut Vec<Tank>, samples: &Samples, mixes: &Mixes) {
    if samples.pressures.is_empty() {
        return;
    }
    if tanks.is_empty() {
        tanks.push(Tank {
            id: None,
            gas: samples
                .switches
                .first()
                .and_then(|(_, id)| mixes.get(id))
                .or(mixes.only),
            volume_l: None,
            begin_bar: None,
            end_bar: None,
        });
    }
    let known_ids: Vec<Option<String>> = tanks.iter().map(|t| t.id.clone()).collect();
    let single = tanks.len() == 1;
    for tank in tanks.iter_mut() {
        if tank.has_pressures() {
            continue;
        }
        let mine = samples.pressures.iter().filter(|s| match &s.tank_ref {
            Some(r) if tank.id.as_deref() == Some(r.as_str()) => true,
            Some(r) => single && !known_ids.iter().any(|id| id.as_deref() == Some(r.as_str())),
            None => single,
        });
        let mut first = None;
        let mut last = None;
        for s in mine {
            first.get_or_insert(s.bar);
            last = Some(s.bar);
        }
        if tank.begin_bar.is_none() {
            tank.begin_bar = first;
        }
        if tank.end_bar.is_none() {
            tank.end_bar = last;
        }
    }
}

// ---------------------------------------------------------------------------
// Profile maths

/// The profile with an implicit surface point at t = 0 when the log starts later.
fn profile_from_zero(profile: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out = Vec::with_capacity(profile.len() + 1);
    if let Some(&(t0, _)) = profile.first() {
        if t0 > 0.0 {
            out.push((0.0, 0.0));
        }
    }
    out.extend_from_slice(profile);
    out
}

/// Trapezoid integral of `f(depth)` over time (seconds); `None` with fewer than two points.
fn integrate(profile: &[(f64, f64)], f: impl Fn(f64) -> f64) -> Option<f64> {
    if profile.len() < 2 {
        return None;
    }
    Some(
        profile
            .windows(2)
            .map(|w| (w[1].0 - w[0].0) * (f(w[0].1) + f(w[1].1)) / 2.0)
            .sum(),
    )
}

fn time_average(profile: &[(f64, f64)], f: impl Fn(f64) -> f64) -> Option<f64> {
    let span = profile.last()?.0 - profile.first()?.0;
    if span <= 0.0 {
        return None;
    }
    integrate(profile, f).map(|area| area / span)
}

/// ∫ P_ambient / P_surface dt in minutes: the time the gas would have lasted at the surface.
fn surface_equivalent_min(
    profile: &[(f64, f64)],
    average_depth_m: f64,
    duration_min: f64,
    env: &Environment,
) -> Option<f64> {
    let ratio = |depth: f64| env.depth_to_pressure(depth) / env.surface_pressure_bar;
    match integrate(profile, ratio) {
        Some(seconds) if seconds > 0.0 => Some(seconds / 60.0),
        _ if duration_min > 0.0 && average_depth_m > 0.0 => {
            Some(ratio(average_depth_m) * duration_min)
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Dive computer

fn read_computer(root: Node) -> Option<String> {
    let names: Vec<String> = root
        .descendants()
        .filter(|n| is(n, "owner"))
        .flat_map(|o| o.descendants().filter(|n| is(n, "divecomputer")))
        .filter_map(|dc| {
            let model = child_text(dc, "model");
            let name = child_text(dc, "name");
            let mut label = match (name, model) {
                (Some(n), Some(m)) if n.contains(&m) => n,
                (Some(n), Some(m)) if m.contains(&n) => m,
                (Some(n), Some(m)) => format!("{n} ({m})"),
                (n, m) => n.or(m)?,
            };
            if let Some(serial) = child_text(dc, "serialnumber") {
                label.push_str(&format!(", serial {serial}"));
            }
            Some(label)
        })
        .collect();
    (!names.is_empty()).then(|| names.join("; "))
}

// ---------------------------------------------------------------------------
// Tally of distinct items, most frequent first (ties keep first-seen order).

struct Tally<T, K> {
    key: fn(&T) -> K,
    items: Vec<(T, usize)>,
}

impl<T, K: PartialEq> Tally<T, K> {
    fn new(key: fn(&T) -> K) -> Self {
        Self {
            key,
            items: Vec::new(),
        }
    }

    fn add(&mut self, item: T) {
        let k = (self.key)(&item);
        match self.items.iter_mut().find(|(t, _)| (self.key)(t) == k) {
            Some((_, n)) => *n += 1,
            None => self.items.push((item, 1)),
        }
    }

    fn into_sorted(mut self) -> Vec<T> {
        self.items.sort_by_key(|a| std::cmp::Reverse(a.1));
        self.items.into_iter().map(|(t, _)| t).collect()
    }
}

// ---------------------------------------------------------------------------
// Small helpers

fn is(node: &Node, local_name: &str) -> bool {
    node.is_element() && node.tag_name().name() == local_name
}

fn child<'a, 'i>(node: Node<'a, 'i>, local_name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| is(n, local_name))
}

fn child_text(node: Node, local_name: &str) -> Option<String> {
    let text = child(node, local_name)?.text()?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn node_f64(node: Node) -> Option<f64> {
    let text = node.text()?.trim().replace(',', ".");
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn child_f64(node: Node, local_name: &str) -> Option<f64> {
    node_f64(child(node, local_name)?)
}

/// UDDF says Pascal; values under 1000 can only be bar.
fn pressure_to_bar(value: f64) -> Option<f64> {
    let bar = if value < 1000.0 { value } else { value / 1e5 };
    (PLAUSIBLE_PRESSURE_BAR.0..=PLAUSIBLE_PRESSURE_BAR.1)
        .contains(&bar)
        .then_some(bar)
}

/// UDDF says m³; values of 1 or more can only be litres.
fn volume_to_l(value: f64) -> Option<f64> {
    let litres = if value < 1.0 {
        round_to(value * 1000.0, 1000.0)
    } else {
        value
    };
    (litres > PLAUSIBLE_VOLUME_L.0 && litres <= PLAUSIBLE_VOLUME_L.1).then_some(litres)
}

/// Rounds to the nearest `1 / per_unit` (e.g. `per_unit = 200` → 0.5 %).
fn round_to(value: f64, per_unit: f64) -> f64 {
    (value * per_unit).round() / per_unit
}

fn same_gas(a: &GasMix, b: &GasMix) -> bool {
    round_to(a.o2, 200.0) == round_to(b.o2, 200.0) && round_to(a.he, 200.0) == round_to(b.he, 200.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = "http://www.streit.cc/uddf/3.2/";

    /// A UDDF document with the given gas definitions and dives (inner XML).
    fn doc(mixes: &str, dives: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<uddf xmlns="{NS}" version="3.2.1">
  <generator><name>test</name></generator>
  <gasdefinitions>{mixes}</gasdefinitions>
  <profiledata><repetitiongroup id="rg1">{dives}</repetitiongroup></profiledata>
</uddf>"#
        )
    }

    const AIR_MIX: &str = r#"<mix id="air"><name>Air</name><o2>0.21</o2><he>0</he></mix>"#;
    const EAN32_MIX: &str = r#"<mix id="ean32"><name>EAN32</name><o2>0.32</o2><he>0</he></mix>"#;

    /// Square profile: `depth` m from 0 s to `minutes`, sampled every minute.
    fn square_samples(depth: f64, minutes: u32) -> String {
        let mut s = String::from("<samples>");
        for m in 0..=minutes {
            s.push_str(&format!(
                "<waypoint><divetime>{}</divetime><depth>{depth}</depth></waypoint>",
                m * 60
            ));
        }
        s.push_str("</samples>");
        s
    }

    fn dive(id: &str, tankdata: &str, samples: &str, after: &str) -> String {
        format!(
            r#"<dive id="{id}">
  <informationbeforedive><datetime>2025-06-01T09:00:00</datetime></informationbeforedive>
  {tankdata}
  {samples}
  <informationafterdive>{after}</informationafterdive>
</dive>"#
        )
    }

    fn tank(mix: &str, volume: &str, begin: &str, end: &str) -> String {
        let mut s = format!(r#"<tankdata id="t-{mix}"><link ref="{mix}"/>"#);
        if !volume.is_empty() {
            s.push_str(&format!("<tankvolume>{volume}</tankvolume>"));
        }
        if !begin.is_empty() {
            s.push_str(&format!("<tankpressurebegin>{begin}</tankpressurebegin>"));
        }
        if !end.is_empty() {
            s.push_str(&format!("<tankpressureend>{end}</tankpressureend>"));
        }
        s.push_str("</tankdata>");
        s
    }

    /// 11.1 L, 200 → 100 bar, 20 min at a constant 20 m in salt water.
    fn square_sac() -> f64 {
        let p_surface = 1.01325;
        let p_20m = p_surface + 20.0 * 1030.0 * 9.80665 / 1e5;
        1110.0 / (20.0 * p_20m / p_surface)
    }

    #[test]
    fn square_profile_sac_matches_hand_calculation() {
        let xml = doc(
            EAN32_MIX,
            &dive(
                "d1",
                &tank("ean32", "0.0111", "2e7", "1e7"),
                &square_samples(20.0, 20),
                "<greatestdepth>20</greatestdepth><diveduration>1200</diveduration>",
            ),
        );
        let report = parse(&xml).unwrap();
        assert_eq!(report.dives.len(), 1);
        let d = &report.dives[0];
        let expected = square_sac();
        assert!((expected - 18.5386).abs() < 1e-4, "hand value {expected}");
        assert!((d.sac_l_min.unwrap() - expected).abs() < 1e-9);
        assert!((report.average_sac_l_min.unwrap() - expected).abs() < 1e-9);
        assert_eq!(d.cylinder.as_ref().unwrap().water_volume_l, 11.1);
        assert_eq!(d.start_pressure_bar, Some(200.0));
        assert_eq!(d.end_pressure_bar, Some(100.0));
        assert_eq!(d.gas, Some(GasMix { o2: 0.32, he: 0.0 }));
        assert_eq!(d.duration_min, 20.0);
        assert_eq!(d.max_depth_m, 20.0);
        // No averagedepth in the summary: derived from the profile.
        assert!((d.average_depth_m - 20.0).abs() < 1e-12);
        assert_eq!(d.datetime.as_deref(), Some("2025-06-01T09:00:00"));
        assert_eq!(d.id.as_deref(), Some("d1"));
        assert!(report.notes.is_empty(), "{:?}", report.notes);
    }

    #[test]
    fn no_samples_uses_average_depth_times_duration() {
        let xml = doc(
            AIR_MIX,
            &dive(
                "d1",
                &tank("air", "0.0111", "2e7", "1e7"),
                "",
                "<greatestdepth>25</greatestdepth><averagedepth>20</averagedepth>\
                 <diveduration>1200</diveduration>",
            ),
        );
        let report = parse(&xml).unwrap();
        assert!((report.dives[0].sac_l_min.unwrap() - square_sac()).abs() < 1e-9);
    }

    #[test]
    fn trapezoid_integration_over_a_sloped_profile() {
        // 0 → 20 m in 2 min, 20 m for 16 min, 20 → 0 m in 2 min.
        let samples = "<samples>\
            <waypoint><divetime>0</divetime><depth>0</depth></waypoint>\
            <waypoint><divetime>120</divetime><depth>20</depth></waypoint>\
            <waypoint><divetime>1080</divetime><depth>20</depth></waypoint>\
            <waypoint><divetime>1200</divetime><depth>0</depth></waypoint>\
            </samples>";
        let xml = doc(
            AIR_MIX,
            &dive("d1", &tank("air", "0.012", "2e7", "1.2e7"), samples, ""),
        );
        let report = parse(&xml).unwrap();
        let env = Environment::default();
        let r = |d: f64| env.depth_to_pressure(d) / env.surface_pressure_bar;
        let surface_min = 2.0 * (r(0.0) + r(20.0)) / 2.0 * 2.0 + 16.0 * r(20.0);
        let expected = 12.0 * 80.0 / surface_min;
        let d = &report.dives[0];
        assert!((d.sac_l_min.unwrap() - expected).abs() < 1e-9);
        assert!((d.average_depth_m - 18.0).abs() < 1e-12);
        assert_eq!(d.max_depth_m, 20.0);
        assert_eq!(d.duration_min, 20.0);
    }

    #[test]
    fn average_sac_is_litres_over_minutes_not_mean_of_sacs() {
        let dives = [
            dive(
                "a",
                &tank("air", "0.0111", "2e7", "1e7"),
                &square_samples(20.0, 20),
                "",
            ),
            dive(
                "b",
                &tank("air", "0.0111", "2e7", "1.5e7"),
                &square_samples(10.0, 40),
                "",
            ),
        ]
        .concat();
        let report = parse(&doc(AIR_MIX, &dives)).unwrap();
        let env = Environment::default();
        let r = |d: f64| env.depth_to_pressure(d) / env.surface_pressure_bar;
        let (l1, m1) = (1110.0, 20.0 * r(20.0));
        let (l2, m2) = (555.0, 40.0 * r(10.0));
        let avg = report.average_sac_l_min.unwrap();
        assert!((avg - (l1 + l2) / (m1 + m2)).abs() < 1e-9);
        let mean = (l1 / m1 + l2 / m2) / 2.0;
        assert!((avg - mean).abs() > 0.1, "weighted {avg} vs mean {mean}");
    }

    #[test]
    fn namespace_prefixes_are_ignored() {
        let xml = format!(
            r#"<?xml version="1.0"?>
<u:uddf xmlns:u="{NS}" version="3.2.0">
  <u:gasdefinitions><u:mix id="m1"><u:o2>0.32</u:o2><u:he>0</u:he></u:mix></u:gasdefinitions>
  <u:profiledata><u:repetitiongroup><u:dive id="p1">
    <u:tankdata><u:link ref="m1"/><u:tankvolume>0.0111</u:tankvolume>
      <u:tankpressurebegin>20000000</u:tankpressurebegin>
      <u:tankpressureend>10000000</u:tankpressureend></u:tankdata>
    <u:samples>
      <u:waypoint><u:divetime>0</u:divetime><u:depth>20</u:depth></u:waypoint>
      <u:waypoint><u:divetime>1200</u:divetime><u:depth>20</u:depth></u:waypoint>
    </u:samples>
  </u:dive></u:repetitiongroup></u:profiledata>
</u:uddf>"#
        );
        let report = parse(&xml).unwrap();
        assert!((report.dives[0].sac_l_min.unwrap() - square_sac()).abs() < 1e-9);
        assert_eq!(report.dives[0].gas, Some(GasMix { o2: 0.32, he: 0.0 }));
    }

    #[test]
    fn no_namespace_at_all_is_fine() {
        let xml = doc(
            AIR_MIX,
            &dive(
                "d1",
                &tank("air", "0.0111", "2e7", "1e7"),
                &square_samples(20.0, 20),
                "",
            ),
        )
        .replace(&format!(r#" xmlns="{NS}""#), "");
        assert!(parse(&xml).unwrap().dives[0].sac_l_min.is_some());
    }

    #[test]
    fn missing_tank_volume_keeps_the_dive_and_notes_it() {
        let xml = doc(
            AIR_MIX,
            &dive(
                "d1",
                &tank("air", "", "2e7", "1e7"),
                &square_samples(20.0, 20),
                "",
            ),
        );
        let report = parse(&xml).unwrap();
        let d = &report.dives[0];
        assert_eq!(d.sac_l_min, None);
        assert_eq!(d.cylinder, None);
        assert_eq!(d.start_pressure_bar, Some(200.0));
        assert_eq!(d.end_pressure_bar, Some(100.0));
        assert_eq!(report.average_sac_l_min, None);
        assert!(report.cylinders.is_empty());
        assert_eq!(report.notes.len(), 1);
        assert!(
            report.notes[0].contains("no tank size"),
            "{:?}",
            report.notes
        );
    }

    #[test]
    fn air_integration_samples_fill_missing_pressures() {
        let samples = r#"<samples>
            <waypoint><divetime>0</divetime><depth>20</depth><tankpressure ref="t-air">0</tankpressure></waypoint>
            <waypoint><divetime>10</divetime><depth>20</depth><tankpressure ref="t-air">20500000</tankpressure></waypoint>
            <waypoint><divetime>600</divetime><depth>20</depth><tankpressure ref="t-air">15000000</tankpressure></waypoint>
            <waypoint><divetime>1200</divetime><depth>20</depth><tankpressure ref="t-air">10500000</tankpressure></waypoint>
        </samples>"#;
        let xml = doc(
            AIR_MIX,
            &dive("d1", &tank("air", "0.0111", "", ""), samples, ""),
        );
        let report = parse(&xml).unwrap();
        let d = &report.dives[0];
        // The 0 Pa reading (transmitter not yet paired) is ignored.
        assert_eq!(d.start_pressure_bar, Some(205.0));
        assert_eq!(d.end_pressure_bar, Some(105.0));
        assert!((d.sac_l_min.unwrap() - square_sac()).abs() < 1e-9);
    }

    #[test]
    fn unreferenced_samples_without_tankdata_make_a_tank_of_unknown_size() {
        let samples = r#"<samples>
            <waypoint><divetime>0</divetime><depth>20</depth><switchmix ref="air"/><tankpressure>200</tankpressure></waypoint>
            <waypoint><divetime>1200</divetime><depth>20</depth><tankpressure>100</tankpressure></waypoint>
        </samples>"#;
        let xml = doc(&[AIR_MIX, EAN32_MIX].concat(), &dive("d1", "", samples, ""));
        let report = parse(&xml).unwrap();
        let d = &report.dives[0];
        assert_eq!(d.start_pressure_bar, Some(200.0));
        assert_eq!(d.end_pressure_bar, Some(100.0));
        assert_eq!(d.gas, Some(GasMix { o2: 0.21, he: 0.0 }));
        assert_eq!(d.sac_l_min, None);
        assert!(report.notes[0].contains("no tank size"));
    }

    #[test]
    fn bar_and_pascal_are_both_accepted() {
        for (begin, end) in [("200", "100"), ("2e7", "1e7"), ("200.0", "10000000")] {
            let xml = doc(
                AIR_MIX,
                &dive(
                    "d1",
                    &tank("air", "0.0111", begin, end),
                    &square_samples(20.0, 20),
                    "",
                ),
            );
            let d = &parse(&xml).unwrap().dives[0];
            assert_eq!(d.start_pressure_bar, Some(200.0), "{begin}");
            assert_eq!(d.end_pressure_bar, Some(100.0), "{end}");
            assert!((d.sac_l_min.unwrap() - square_sac()).abs() < 1e-9);
        }
    }

    #[test]
    fn tank_volume_in_litres_is_tolerated() {
        let xml = doc(
            AIR_MIX,
            &dive(
                "d1",
                &tank("air", "11.1", "2e7", "1e7"),
                &square_samples(20.0, 20),
                "",
            ),
        );
        let d = &parse(&xml).unwrap().dives[0];
        assert_eq!(d.cylinder.as_ref().unwrap().water_volume_l, 11.1);
        assert!((d.sac_l_min.unwrap() - square_sac()).abs() < 1e-9);
    }

    #[test]
    fn short_dives_and_gas_gain_are_noted_not_used() {
        let dives = [
            dive(
                "short",
                &tank("air", "0.0111", "2e7", "1.9e7"),
                &square_samples(3.0, 4),
                "",
            ),
            dive(
                "gain",
                &tank("air", "0.0111", "1e7", "1e7"),
                &square_samples(20.0, 20),
                "",
            ),
        ]
        .concat();
        let report = parse(&doc(AIR_MIX, &dives)).unwrap();
        assert_eq!(report.dives.len(), 2);
        assert!(report.dives.iter().all(|d| d.sac_l_min.is_none()));
        assert_eq!(report.average_sac_l_min, None);
        assert!(report.notes[0].starts_with("Dive 1") && report.notes[0].contains("shorter"));
        assert!(report.notes[1].starts_with("Dive 2") && report.notes[1].contains("not below"));
    }

    #[test]
    fn several_tanks_with_pressures_skip_sac() {
        let tanks = [
            tank("air", "0.0111", "2e7", "1.2e7"),
            tank("ean32", "0.0111", "2e7", "1.3e7"),
        ]
        .concat();
        let xml = doc(
            &[AIR_MIX, EAN32_MIX].concat(),
            &dive("d1", &tanks, &square_samples(20.0, 30), ""),
        );
        let report = parse(&xml).unwrap();
        assert_eq!(report.dives[0].sac_l_min, None);
        assert!(report.notes[0].contains("several tanks"));
        assert_eq!(report.gases.len(), 2);
        assert_eq!(report.cylinders.len(), 1);
    }

    #[test]
    fn stage_without_pressures_still_allows_sac_from_the_other_tank() {
        let tanks = [
            tank("air", "0.0111", "2e7", "1e7"),
            tank("ean32", "0.0055", "", ""),
        ]
        .concat();
        let xml = doc(
            &[AIR_MIX, EAN32_MIX].concat(),
            &dive("d1", &tanks, &square_samples(20.0, 20), ""),
        );
        let report = parse(&xml).unwrap();
        let d = &report.dives[0];
        assert!((d.sac_l_min.unwrap() - square_sac()).abs() < 1e-9);
        assert_eq!(d.gas, Some(GasMix { o2: 0.21, he: 0.0 }));
        assert_eq!(d.cylinder.as_ref().unwrap().water_volume_l, 11.1);
        assert_eq!(report.cylinders.len(), 2);
    }

    #[test]
    fn rebreather_dives_have_no_sac() {
        let samples = r#"<samples>
            <waypoint><divetime>0</divetime><depth>20</depth><divemode type="closedcircuit"/></waypoint>
            <waypoint><divetime>1200</divetime><depth>20</depth></waypoint>
        </samples>"#;
        let xml = doc(
            AIR_MIX,
            &dive("d1", &tank("air", "0.003", "2e7", "1e7"), samples, ""),
        );
        let report = parse(&xml).unwrap();
        assert_eq!(report.dives[0].sac_l_min, None);
        assert!(report.notes[0].contains("rebreather"));
    }

    #[test]
    fn gases_and_cylinders_are_distinct_most_used_first() {
        let ean32b = r#"<mix id="ean32b"><o2>0.321</o2><he>0</he></mix>"#;
        let tx = r#"<mix id="tx"><o2>21</o2><he>35</he></mix>"#;
        let dives = [
            dive("1", &tank("air", "0.012", "2e7", "1e7"), "", ""),
            dive("2", &tank("ean32", "0.0111", "2e7", "1e7"), "", ""),
            dive("3", &tank("ean32b", "0.01112", "2e7", "1e7"), "", ""),
            dive("4", &tank("tx", "0.0111", "2e7", "1e7"), "", ""),
        ]
        .concat();
        let report = parse(&doc(&[AIR_MIX, EAN32_MIX, ean32b, tx].concat(), &dives)).unwrap();
        assert_eq!(
            report.gases,
            vec![
                GasMix { o2: 0.32, he: 0.0 },
                GasMix { o2: 0.21, he: 0.0 },
                GasMix { o2: 0.21, he: 0.35 },
            ]
        );
        let volumes: Vec<f64> = report.cylinders.iter().map(|c| c.water_volume_l).collect();
        assert_eq!(volumes, vec![11.1, 12.0]);
    }

    #[test]
    fn computer_name_and_serial_are_read() {
        let xml = doc(AIR_MIX, &dive("d1", "", "", "")).replace(
            "<generator>",
            r#"<diver><owner id="me"><equipment><divecomputer id="dc">
                <name>Perdix 2</name><model>Perdix 2</model><serialnumber>ABC123</serialnumber>
               </divecomputer></equipment></owner></diver><generator>"#,
        );
        let report = parse(&xml).unwrap();
        assert_eq!(report.computer.as_deref(), Some("Perdix 2, serial ABC123"));
    }

    #[test]
    fn invalid_gas_is_noted() {
        let bad = r#"<mix id="bad"><name>Bad</name><o2>0.8</o2><he>0.5</he></mix>"#;
        let report = parse(&doc(&[AIR_MIX, bad].concat(), &dive("d1", "", "", ""))).unwrap();
        assert!(report.notes.iter().any(|n| n.contains("\"Bad\" ignored")));
        // The one valid mix is the fallback gas.
        assert_eq!(report.dives[0].gas, Some(GasMix { o2: 0.21, he: 0.0 }));
    }

    #[test]
    fn errors() {
        assert!(matches!(parse("not xml at all"), Err(ImportError::Xml(_))));
        assert!(matches!(parse(""), Err(ImportError::Xml(_))));
        assert!(matches!(
            parse("<gpx><trk/></gpx>"),
            Err(ImportError::NotUddf(_))
        ));
        assert_eq!(parse(&doc(AIR_MIX, "")), Err(ImportError::NoDives));
        assert_eq!(
            parse(r#"<uddf version="3.2.1"><generator/></uddf>"#),
            Err(ImportError::NoDives)
        );
    }

    #[test]
    fn byte_order_mark_and_doctype_are_accepted() {
        let xml = format!(
            "\u{feff}<?xml version=\"1.0\"?><!DOCTYPE uddf>{}",
            doc(AIR_MIX, &dive("d1", "", "", ""))
                .trim_start_matches(r#"<?xml version="1.0" encoding="utf-8"?>"#)
        );
        assert_eq!(parse(&xml).unwrap().dives.len(), 1);
    }
}
