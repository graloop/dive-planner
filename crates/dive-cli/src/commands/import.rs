//! `dive import`

use dive_core::import::{parse_uddf, ImportedCylinder};
use dive_core::units::litres_to_cuft;

use crate::display::{mmss, pairs, table, Align, Fmt};
use crate::quantity::Units;
use crate::{CliError, Context, ImportArgs};

fn cylinder_text(c: &ImportedCylinder, units: Units) -> String {
    match (units, c.working_pressure_bar) {
        (Units::Imperial, Some(wp)) => {
            format!("{:.0} cu ft", litres_to_cuft(c.water_volume_l * wp))
        }
        (_, Some(wp)) => format!("{:.1} L, {:.0} bar", c.water_volume_l, wp),
        (_, None) => format!("{:.1} L", c.water_volume_l),
    }
}

/// "2026-08-14T09:30:00" -> "2026-08-14 09:30".
fn short_datetime(text: &str) -> String {
    text.replace('T', " ").chars().take(16).collect()
}

pub fn run(args: &ImportArgs, ctx: &Context) -> Result<String, CliError> {
    let path = args.file.display().to_string();
    let xml = std::fs::read_to_string(&args.file).map_err(|source| CliError::Io {
        path: path.clone(),
        source,
    })?;
    let report = parse_uddf(&xml).map_err(|source| CliError::Import {
        path: path.clone(),
        source,
    })?;
    if ctx.json {
        return Ok(serde_json::to_string_pretty(&report)? + "\n");
    }

    let f = Fmt { units: ctx.units };
    let s = &ctx.style;
    let dash = || "-".to_string();
    let mut out = String::new();
    let mut title = format!("{} dive(s) from {}", report.dives.len(), path);
    if let Some(c) = &report.computer {
        title.push_str(&format!(" · {c}"));
    }
    out.push_str(&s.bold(&title));
    out.push_str("\n\n");

    let rows: Vec<Vec<String>> = report
        .dives
        .iter()
        .enumerate()
        .map(|(i, d)| {
            vec![
                format!("{}", i + 1),
                d.datetime
                    .as_deref()
                    .map(short_datetime)
                    .unwrap_or_else(dash),
                f.depth(d.max_depth_m),
                f.depth(d.average_depth_m),
                mmss(d.duration_min),
                d.gas.map(|g| g.name()).unwrap_or_else(dash),
                d.cylinder
                    .as_ref()
                    .map(|c| cylinder_text(c, ctx.units))
                    .unwrap_or_else(dash),
                d.start_pressure_bar
                    .map(|p| f.pressure(p))
                    .unwrap_or_else(dash),
                d.end_pressure_bar
                    .map(|p| f.pressure(p))
                    .unwrap_or_else(dash),
                d.sac_l_min
                    .map(|v| format!("{:.2}", litres_to_cuft(v)))
                    .unwrap_or_else(dash),
                d.sac_l_min.map(|v| format!("{v:.1}")).unwrap_or_else(dash),
            ]
        })
        .collect();
    out.push_str(&table(
        &[
            "#",
            "Date",
            "Max",
            "Avg",
            "Time",
            "Gas",
            "Cylinder",
            "Start",
            "End",
            "SAC cu ft/min",
            "SAC L/min",
        ],
        &[
            Align::Right,
            Align::Left,
            Align::Right,
            Align::Right,
            Align::Right,
            Align::Left,
            Align::Left,
            Align::Right,
            Align::Right,
            Align::Right,
            Align::Right,
        ],
        &rows,
        s,
    ));
    out.push('\n');

    let average = match report.average_sac_l_min {
        Some(v) => s.green(&format!(
            "{:.2} cu ft/min · {:.1} L/min",
            litres_to_cuft(v),
            v
        )),
        None => "not enough data (needs start/end pressure and cylinder size)".to_string(),
    };
    let mut items = vec![("Average SAC".to_string(), average)];
    if !report.gases.is_empty() {
        items.push((
            "Gases".to_string(),
            report
                .gases
                .iter()
                .map(|g| g.name())
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    if !report.cylinders.is_empty() {
        items.push((
            "Cylinders".to_string(),
            report
                .cylinders
                .iter()
                .map(|c| cylinder_text(c, ctx.units))
                .collect::<Vec<_>>()
                .join(", "),
        ));
    }
    out.push_str(&pairs(&items, 0));
    if let Some(v) = report.average_sac_l_min {
        out.push_str(&s.dim(&format!(
            "Plan with it: dive plan --sac {:.2}cuft ...  (or export DIVE_SAC={:.1}l)",
            litres_to_cuft(v),
            v
        )));
        out.push('\n');
    }
    if !report.notes.is_empty() {
        out.push('\n');
        out.push_str(&s.bold("Notes"));
        out.push('\n');
        for n in &report.notes {
            out.push_str(&format!("  {} {n}\n", s.yellow("-")));
        }
    }
    Ok(out)
}
