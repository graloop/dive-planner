//! The dive planner: a list of depth blocks in, gas use, reserve and warnings out.
//!
//! Block times are *time at that depth*. Travel between blocks (descent,
//! ascent) and the safety stop are added automatically and consume gas too.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::cylinder::{pony_presets, presets, Cylinder};
use crate::deco::{ceiling_bar, load, ndl_minutes, saturated_tissues, surfacing_gf};
use crate::environment::Environment;
use crate::gas::{best_nitrox_percent, GasError, GasMix};
use crate::units::DisplayUnits;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub depth_m: f64,
    pub minutes: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub depth_m: f64,
    pub minutes: f64,
}

/// How much of the starting gas must stay in the cylinder at the end.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReserveRule {
    /// Rule of thirds: one third out, one third back, one third reserve.
    /// The planned profile (out and back) may use at most 2/3 of the start pressure.
    #[default]
    Thirds,
    /// Rule of halves: at most half the gas may be used.
    Halves,
    /// A fixed reserve pressure in bar (e.g. 500 psi ≈ 34.5 bar).
    Fixed { reserve_bar: f64 },
}

fn d_descent() -> f64 {
    18.0
}
fn d_ascent() -> f64 {
    9.0
}
fn d_stop() -> Option<Stop> {
    Some(Stop {
        depth_m: 5.0,
        minutes: 3.0,
    })
}
fn d_ppo2() -> f64 {
    1.4
}
fn d_gf_high() -> f64 {
    0.85
}
fn d_stress() -> f64 {
    2.0
}
fn d_problem() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanInput {
    pub blocks: Vec<Block>,
    pub gas: GasMix,
    pub cylinder: Cylinder,
    /// Gauge pressure at the start of the dive, bar.
    pub start_pressure_bar: f64,
    /// Surface air consumption, litres per minute at surface pressure.
    pub sac_l_min: f64,
    #[serde(default = "d_descent")]
    pub descent_rate_m_min: f64,
    #[serde(default = "d_ascent")]
    pub ascent_rate_m_min: f64,
    #[serde(default = "d_stop")]
    pub safety_stop: Option<Stop>,
    /// Working ppO2 limit for the bottom (1.4 typical, 1.6 contingency).
    #[serde(default = "d_ppo2")]
    pub max_ppo2: f64,
    #[serde(default)]
    pub environment: Environment,
    /// Gradient factor high used for the no-decompression check (0.85 = GF 85).
    #[serde(default = "d_gf_high")]
    pub gf_high: f64,
    #[serde(default)]
    pub reserve: ReserveRule,
    /// Multiplier on SAC when something goes wrong (bailout sizing).
    #[serde(default = "d_stress")]
    pub stressed_sac_factor: f64,
    /// Minutes at the deepest point to sort a problem out before ascending.
    #[serde(default = "d_problem")]
    pub problem_solving_min: f64,
    /// Units for depths and pressures inside warning messages.
    #[serde(default)]
    pub display: DisplayUnits,
}

impl PlanInput {
    /// A plan with every optional setting at its default.
    pub fn new(
        blocks: Vec<Block>,
        gas: GasMix,
        cylinder: Cylinder,
        start_pressure_bar: f64,
        sac_l_min: f64,
    ) -> Self {
        Self {
            blocks,
            gas,
            cylinder,
            start_pressure_bar,
            sac_l_min,
            descent_rate_m_min: d_descent(),
            ascent_rate_m_min: d_ascent(),
            safety_stop: d_stop(),
            max_ppo2: d_ppo2(),
            environment: Environment::default(),
            gf_high: d_gf_high(),
            reserve: ReserveRule::default(),
            stressed_sac_factor: d_stress(),
            problem_solving_min: d_problem(),
            display: DisplayUnits::METRIC,
        }
    }
}

#[derive(Debug, Error, PartialEq)]
pub enum PlanError {
    #[error("add at least one depth block")]
    NoBlocks,
    #[error("block {index}: {reason}")]
    InvalidBlock { index: usize, reason: String },
    #[error(transparent)]
    Gas(#[from] GasError),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    Descent,
    Level,
    Ascent,
    SafetyStop,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub kind: SegmentKind,
    pub from_m: f64,
    pub to_m: f64,
    pub minutes: f64,
    /// Run time at the end of this segment, minutes.
    pub runtime_min: f64,
    /// Free gas breathed during the segment, litres.
    pub gas_l: f64,
    /// Cylinder pressure drop during the segment, bar.
    pub gas_bar: f64,
    /// Cylinder pressure at the end of the segment, bar.
    pub pressure_after_bar: f64,
    pub ppo2_max: f64,
    /// Equivalent narcotic depth at the deepest point of the segment, m.
    pub end_m: f64,
    /// For level blocks: no-deco minutes left on arrival. `None` = unlimited.
    pub ndl_min: Option<f64>,
    /// For level blocks: index into the input `blocks`.
    pub block_index: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GasPlan {
    pub rule: ReserveRule,
    pub start_bar: f64,
    pub used_l: f64,
    pub used_bar: f64,
    pub end_bar: f64,
    /// Pressure that must remain at the end under the reserve rule.
    pub reserve_bar: f64,
    /// Pressure the plan may use under the rule (start - reserve).
    pub usable_bar: f64,
    /// Minimum start pressure in *this* cylinder for the plan to satisfy the rule.
    pub required_start_bar: f64,
    /// Minimum free gas to carry for the plan to satisfy the rule, litres.
    pub required_gas_l: f64,
    /// Rule of thirds only: turn the dive when the gauge reads this (out-and-back dives).
    pub turn_pressure_bar: Option<f64>,
    /// True when the plan respects the reserve rule with this cylinder and fill.
    pub sufficient: bool,
    /// Preset cylinders that, filled to working pressure, would satisfy the rule.
    pub suitable_cylinders: Vec<String>,
}

/// Redundant gas a solo diver needs to reach the surface from the deepest
/// point if the main supply fails.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bailout {
    pub from_depth_m: f64,
    pub stressed_sac_l_min: f64,
    pub required_l: f64,
    /// Smallest common pony that holds `required_l` at working pressure.
    pub recommended_pony: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GasLimits {
    pub gas_name: String,
    pub max_ppo2: f64,
    /// Maximum operating depth at the working ppO2.
    pub mod_m: f64,
    /// Maximum operating depth at ppO2 1.6 (contingency, never planned).
    pub mod_contingency_m: f64,
    /// Shallowest depth where the gas is breathable (ppO2 0.16); 0 for normoxic gases.
    pub min_depth_m: f64,
    /// Richest nitrox for the deepest block at the working ppO2.
    pub best_nitrox_percent: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    pub severity: Severity,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanResult {
    pub segments: Vec<Segment>,
    pub runtime_min: f64,
    pub max_depth_m: f64,
    pub average_depth_m: f64,
    pub gas: GasPlan,
    pub bailout: Bailout,
    pub limits: GasLimits,
    /// Surfacing gradient factor at the end of the dive (0..1).
    pub surfacing_gf: f64,
    pub warnings: Vec<Warning>,
}

const MIN_BREATHABLE_PPO2: f64 = 0.16;
const CONTINGENCY_PPO2: f64 = 1.6;

fn validate(input: &PlanInput) -> Result<(), PlanError> {
    input.gas.validate()?;
    if input.blocks.is_empty() {
        return Err(PlanError::NoBlocks);
    }
    for (index, b) in input.blocks.iter().enumerate() {
        let bad = |reason: &str| PlanError::InvalidBlock {
            index: index + 1,
            reason: reason.into(),
        };
        if !(b.depth_m.is_finite() && b.depth_m > 0.0 && b.depth_m <= 200.0) {
            return Err(bad("depth must be between 0 and 200 m"));
        }
        if !(b.minutes.is_finite() && b.minutes >= 0.0 && b.minutes <= 600.0) {
            return Err(bad("time must be between 0 and 600 minutes"));
        }
    }
    let positive = |v: f64, what: &str| {
        if v.is_finite() && v > 0.0 {
            Ok(())
        } else {
            Err(PlanError::Invalid(format!(
                "{what} must be greater than zero"
            )))
        }
    };
    positive(input.sac_l_min, "SAC")?;
    positive(input.start_pressure_bar, "start pressure")?;
    positive(input.cylinder.water_volume_l, "cylinder volume")?;
    positive(input.descent_rate_m_min, "descent rate")?;
    positive(input.ascent_rate_m_min, "ascent rate")?;
    positive(input.max_ppo2, "max ppO2")?;
    positive(input.stressed_sac_factor, "stressed SAC factor")?;
    if !(0.3..=1.0).contains(&input.gf_high) {
        return Err(PlanError::Invalid(
            "GF high must be between 30 and 100 %".into(),
        ));
    }
    if let Some(s) = input.safety_stop {
        if !(s.depth_m.is_finite() && s.minutes.is_finite() && s.depth_m >= 0.0 && s.minutes >= 0.0)
        {
            return Err(PlanError::Invalid(
                "safety stop depth and time must not be negative".into(),
            ));
        }
    }
    if !input.problem_solving_min.is_finite() || input.problem_solving_min < 0.0 {
        return Err(PlanError::Invalid(
            "problem-solving time must not be negative".into(),
        ));
    }
    if let ReserveRule::Fixed { reserve_bar } = input.reserve {
        if !reserve_bar.is_finite() || reserve_bar < 0.0 {
            return Err(PlanError::Invalid("reserve must not be negative".into()));
        }
    }
    Ok(())
}

/// Litres of free gas breathed moving linearly between two depths.
fn gas_for(env: &Environment, sac: f64, from_m: f64, to_m: f64, minutes: f64) -> f64 {
    let avg_bar = (env.depth_to_pressure(from_m) + env.depth_to_pressure(to_m)) / 2.0;
    sac * minutes * avg_bar / env.surface_pressure_bar
}

fn warn(warnings: &mut Vec<Warning>, severity: Severity, code: &str, message: String) {
    warnings.push(Warning {
        severity,
        code: code.into(),
        message,
    });
}

pub fn plan_dive(input: &PlanInput) -> Result<PlanResult, PlanError> {
    validate(input)?;
    let env = &input.environment;
    let gas = &input.gas;
    let surface = env.surface_pressure_bar;
    let mut warnings = Vec::new();
    let u = input.display;

    // 1. Build the profile as (kind, from, to, minutes, block index).
    let mut legs: Vec<(SegmentKind, f64, f64, f64, Option<usize>)> = Vec::new();
    let mut depth = 0.0;
    for (i, b) in input.blocks.iter().enumerate() {
        if (b.depth_m - depth).abs() > 1e-9 {
            let (kind, rate) = if b.depth_m > depth {
                (SegmentKind::Descent, input.descent_rate_m_min)
            } else {
                (SegmentKind::Ascent, input.ascent_rate_m_min)
            };
            legs.push((
                kind,
                depth,
                b.depth_m,
                (b.depth_m - depth).abs() / rate,
                None,
            ));
        }
        legs.push((SegmentKind::Level, b.depth_m, b.depth_m, b.minutes, Some(i)));
        depth = b.depth_m;
    }
    if let Some(stop) = input
        .safety_stop
        .filter(|s| s.minutes > 0.0 && s.depth_m > 0.0 && depth > s.depth_m)
    {
        legs.push((
            SegmentKind::Ascent,
            depth,
            stop.depth_m,
            (depth - stop.depth_m) / input.ascent_rate_m_min,
            None,
        ));
        legs.push((
            SegmentKind::SafetyStop,
            stop.depth_m,
            stop.depth_m,
            stop.minutes,
            None,
        ));
        depth = stop.depth_m;
    }
    legs.push((
        SegmentKind::Ascent,
        depth,
        0.0,
        depth / input.ascent_rate_m_min,
        None,
    ));

    // 2. Walk the profile: gas, ppO2, tissues.
    let mut tissues = saturated_tissues(surface);
    let mut runtime = 0.0;
    let mut pressure = input.start_pressure_bar;
    let mut used_l = 0.0;
    let mut depth_time = 0.0;
    let mut deco_flagged = false;
    let mut segments = Vec::with_capacity(legs.len());

    for (kind, from, to, minutes, block_index) in legs {
        let deepest = from.max(to);
        let ndl_min = if kind == SegmentKind::Level {
            ndl_minutes(
                &tissues,
                env.depth_to_pressure(from),
                gas,
                input.gf_high,
                surface,
            )
        } else {
            None
        };
        if let (Some(ndl), Some(i)) = (ndl_min, block_index) {
            if minutes > ndl + 1e-9 {
                warn(
                    &mut warnings,
                    Severity::Danger,
                    "over_ndl",
                    format!(
                        "Block {} ({} for {:.0} min) goes past the no-decompression limit: only {:.0} min left on arrival at GF {:.0}. This planner does not plan decompression stops.",
                        i + 1, u.depth(from), minutes, ndl.floor(), input.gf_high * 100.0
                    ),
                );
                deco_flagged = true;
            }
        }
        tissues = load(
            &tissues,
            env.depth_to_pressure(from),
            env.depth_to_pressure(to),
            minutes,
            gas,
        );
        if !deco_flagged && ceiling_bar(&tissues, input.gf_high) > surface + 1e-9 {
            warn(
                &mut warnings,
                Severity::Danger,
                "deco_required",
                format!(
                    "The plan needs decompression stops by minute {:.0}. Shorten the deep blocks.",
                    runtime + minutes
                ),
            );
            deco_flagged = true;
        }

        let gas_l = gas_for(env, input.sac_l_min, from, to, minutes);
        let gas_bar = input.cylinder.pressure_for_l(gas_l);
        used_l += gas_l;
        pressure -= gas_bar;
        runtime += minutes;
        depth_time += (from + to) / 2.0 * minutes;

        segments.push(Segment {
            kind,
            from_m: from,
            to_m: to,
            minutes,
            runtime_min: runtime,
            gas_l,
            gas_bar,
            pressure_after_bar: pressure,
            ppo2_max: gas.ppo2(env.depth_to_pressure(deepest)),
            end_m: gas.end_m(deepest, env),
            ndl_min,
            block_index,
        });
    }

    let max_depth_m = input.blocks.iter().map(|b| b.depth_m).fold(0.0, f64::max);
    let used_bar = input.cylinder.pressure_for_l(used_l);

    // 3. Reserve rule.
    let start = input.start_pressure_bar;
    let (reserve_bar, required_start_bar, turn) = match input.reserve {
        ReserveRule::Thirds => (start / 3.0, used_bar * 1.5, Some(start - start / 3.0)),
        ReserveRule::Halves => (start / 2.0, used_bar * 2.0, None),
        ReserveRule::Fixed { reserve_bar } => (reserve_bar, used_bar + reserve_bar, None),
    };
    let required_gas_l = input.cylinder.gas_l(required_start_bar);
    let usable_bar = (start - reserve_bar).max(0.0);
    let sufficient = used_bar <= usable_bar + 1e-9;
    let suitable_cylinders = presets()
        .into_iter()
        .filter(|(_, c)| {
            let used = c.pressure_for_l(used_l);
            let need = match input.reserve {
                ReserveRule::Thirds => used * 1.5,
                ReserveRule::Halves => used * 2.0,
                ReserveRule::Fixed { reserve_bar } => used + reserve_bar,
            };
            need <= c.working_pressure_bar
        })
        .map(|(_, c)| c.name)
        .collect();

    if pressure < 0.0 {
        warn(
            &mut warnings,
            Severity::Danger,
            "out_of_gas",
            format!(
                "You run out of gas: the plan needs {} but the cylinder starts at {}.",
                u.pressure(used_bar),
                u.pressure(start)
            ),
        );
    } else if !sufficient {
        let rule = match input.reserve {
            ReserveRule::Thirds => "rule of thirds",
            ReserveRule::Halves => "rule of halves",
            ReserveRule::Fixed { .. } => "reserve",
        };
        warn(&mut warnings, Severity::Danger, "reserve",
            format!("The plan breaks the {rule}: you would surface with {}, below the {} reserve. Start with at least {}, take a bigger cylinder, or shorten the dive.",
                u.pressure(pressure), u.pressure(reserve_bar), u.pressure(required_start_bar)));
    }
    if start > input.cylinder.working_pressure_bar * 1.1 {
        warn(
            &mut warnings,
            Severity::Warning,
            "overfill",
            format!(
                "Start pressure {} is more than 10 % over the cylinder's working pressure ({}).",
                u.pressure(start),
                u.pressure(input.cylinder.working_pressure_bar)
            ),
        );
    }
    if required_start_bar > input.cylinder.working_pressure_bar + 1e-9 {
        warn(&mut warnings, Severity::Warning, "cylinder_too_small",
            format!("Even full, this cylinder is too small for the plan under the reserve rule (needs {}, rated {}).",
                u.pressure(required_start_bar), u.pressure(input.cylinder.working_pressure_bar)));
    }

    // 4. Gas limits.
    let mod_m = gas.mod_m(input.max_ppo2, env);
    let mod_contingency_m = gas.mod_m(CONTINGENCY_PPO2, env);
    let min_depth_m = env.pressure_to_depth(MIN_BREATHABLE_PPO2 / gas.o2).max(0.0);
    for (i, b) in input.blocks.iter().enumerate() {
        let ppo2 = gas.ppo2(env.depth_to_pressure(b.depth_m));
        if ppo2 > CONTINGENCY_PPO2 + 1e-9 {
            warn(&mut warnings, Severity::Danger, "ppo2_contingency",
                format!("Block {} at {}: ppO2 {:.2} is above 1.6. Risk of oxygen toxicity seizure. {} MOD at 1.6 is {}.",
                    i + 1, u.depth(b.depth_m), ppo2, gas.name(), u.depth_precise(mod_contingency_m)));
        } else if ppo2 > input.max_ppo2 + 1e-9 {
            warn(
                &mut warnings,
                Severity::Warning,
                "ppo2",
                format!(
                    "Block {} at {}: ppO2 {:.2} is above your {:.2} limit. {} MOD is {}.",
                    i + 1,
                    u.depth(b.depth_m),
                    ppo2,
                    input.max_ppo2,
                    gas.name(),
                    u.depth_precise(mod_m)
                ),
            );
        }
    }
    if min_depth_m > 0.0 {
        warn(
            &mut warnings,
            Severity::Danger,
            "hypoxic",
            format!(
                "{} is hypoxic: not breathable shallower than {} (ppO2 0.16).",
                gas.name(),
                u.depth(min_depth_m)
            ),
        );
    }
    let max_end = gas.end_m(max_depth_m, env);
    if max_end > 40.0 {
        warn(
            &mut warnings,
            Severity::Danger,
            "narcosis",
            format!(
                "Equivalent narcotic depth {} is beyond {}. Severe narcosis risk.",
                u.depth(max_end),
                u.depth(40.0)
            ),
        );
    } else if max_end > 30.0 {
        warn(
            &mut warnings,
            Severity::Warning,
            "narcosis",
            format!(
                "Equivalent narcotic depth {}: expect narcosis, especially solo.",
                u.depth(max_end)
            ),
        );
    }
    if input.sac_l_min < 8.0 || input.sac_l_min > 35.0 {
        warn(
            &mut warnings,
            Severity::Info,
            "sac_unusual",
            format!(
                "A SAC of {:.1} L/min ({:.2} cu ft/min) is unusual. Check it against your logs.",
                input.sac_l_min,
                crate::units::litres_to_cuft(input.sac_l_min)
            ),
        );
    }

    // 5. Solo bailout from the deepest point.
    let stressed = input.sac_l_min * input.stressed_sac_factor;
    let mut bail_l = gas_for(
        env,
        stressed,
        max_depth_m,
        max_depth_m,
        input.problem_solving_min,
    );
    let stop = input
        .safety_stop
        .filter(|s| s.minutes > 0.0 && s.depth_m > 0.0 && max_depth_m > s.depth_m);
    let mut d = max_depth_m;
    if let Some(s) = stop {
        bail_l += gas_for(
            env,
            stressed,
            d,
            s.depth_m,
            (d - s.depth_m) / input.ascent_rate_m_min,
        );
        bail_l += gas_for(env, stressed, s.depth_m, s.depth_m, s.minutes);
        d = s.depth_m;
    }
    bail_l += gas_for(env, stressed, d, 0.0, d / input.ascent_rate_m_min);
    let recommended_pony = pony_presets()
        .into_iter()
        .find(|(_, c)| c.rated_gas_l() >= bail_l)
        .map(|(_, c)| c.name);

    let runtime_min = runtime;
    Ok(PlanResult {
        average_depth_m: if runtime > 0.0 {
            depth_time / runtime
        } else {
            0.0
        },
        segments,
        runtime_min,
        max_depth_m,
        gas: GasPlan {
            rule: input.reserve,
            start_bar: start,
            used_l,
            used_bar,
            end_bar: pressure,
            reserve_bar,
            usable_bar,
            required_start_bar,
            required_gas_l,
            turn_pressure_bar: turn,
            sufficient,
            suitable_cylinders,
        },
        bailout: Bailout {
            from_depth_m: max_depth_m,
            stressed_sac_l_min: stressed,
            required_l: bail_l,
            recommended_pony,
        },
        limits: GasLimits {
            gas_name: gas.name(),
            max_ppo2: input.max_ppo2,
            mod_m,
            mod_contingency_m,
            min_depth_m,
            best_nitrox_percent: best_nitrox_percent(max_depth_m, input.max_ppo2, env),
        },
        surfacing_gf: surfacing_gf(&tissues, surface),
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cylinder::preset;
    use crate::gas::AIR;
    use crate::units::*;

    fn al80_plan(blocks: Vec<Block>, gas: GasMix) -> PlanInput {
        let mut p = PlanInput::new(
            blocks,
            gas,
            preset("al80").unwrap(),
            psi_to_bar(3000.0),
            cuft_to_litres(0.6),
        );
        p.safety_stop = None;
        p
    }

    #[test]
    fn single_block_gas_matches_hand_calculation() {
        // 10 min at 30 m, instant travel ignored by checking only the level segment.
        let p = al80_plan(
            vec![Block {
                depth_m: 30.0,
                minutes: 10.0,
            }],
            AIR,
        );
        let r = plan_dive(&p).unwrap();
        let level = r
            .segments
            .iter()
            .find(|s| s.kind == SegmentKind::Level)
            .unwrap();
        let env = Environment::default();
        let ata = env.depth_to_pressure(30.0) / env.surface_pressure_bar;
        let expected_cuft = 0.6 * 10.0 * ata;
        assert!((litres_to_cuft(level.gas_l) - expected_cuft).abs() < 1e-9);
        // AL80: 3000 psi / 77.4 cu ft
        let expected_psi = expected_cuft * 3000.0 / 77.4;
        assert!((bar_to_psi(level.gas_bar) - expected_psi).abs() < 1e-6);
        // ~4 ATA * 6 cuft ≈ 24 cuft ≈ 930 psi
        assert!(
            (900.0..960.0).contains(&bar_to_psi(level.gas_bar)),
            "{}",
            bar_to_psi(level.gas_bar)
        );
    }

    #[test]
    fn profile_has_travel_and_safety_stop() {
        let mut p = al80_plan(
            vec![
                Block {
                    depth_m: 30.0,
                    minutes: 10.0,
                },
                Block {
                    depth_m: 18.0,
                    minutes: 15.0,
                },
            ],
            GasMix::nitrox(32.0).unwrap(),
        );
        p.safety_stop = Some(Stop {
            depth_m: 5.0,
            minutes: 3.0,
        });
        let r = plan_dive(&p).unwrap();
        let kinds: Vec<_> = r.segments.iter().map(|s| s.kind).collect();
        use SegmentKind::*;
        assert_eq!(
            kinds,
            vec![Descent, Level, Ascent, Level, Ascent, SafetyStop, Ascent]
        );
        let total: f64 = r.segments.iter().map(|s| s.minutes).sum();
        assert!((r.runtime_min - total).abs() < 1e-9);
        // 30/18 + 10 + 12/9 + 15 + 13/9 + 3 + 5/9
        let expected = 30.0 / 18.0 + 10.0 + 12.0 / 9.0 + 15.0 + 13.0 / 9.0 + 3.0 + 5.0 / 9.0;
        assert!((r.runtime_min - expected).abs() < 1e-9);
        let sum_l: f64 = r.segments.iter().map(|s| s.gas_l).sum();
        assert!((sum_l - r.gas.used_l).abs() < 1e-9);
        assert!((r.gas.end_bar - (r.gas.start_bar - r.gas.used_bar)).abs() < 1e-9);
    }

    #[test]
    fn rule_of_thirds() {
        let p = al80_plan(
            vec![Block {
                depth_m: 18.0,
                minutes: 20.0,
            }],
            AIR,
        );
        let r = plan_dive(&p).unwrap();
        let g = &r.gas;
        assert!((g.required_start_bar - g.used_bar * 1.5).abs() < 1e-9);
        assert!((g.reserve_bar - g.start_bar / 3.0).abs() < 1e-9);
        assert!((bar_to_psi(g.turn_pressure_bar.unwrap()) - 2000.0).abs() < 1e-6);
        assert_eq!(g.sufficient, g.used_bar <= g.start_bar * 2.0 / 3.0);
        assert!(g.sufficient);
    }

    #[test]
    fn long_deep_plan_breaks_thirds_and_ndl() {
        let p = al80_plan(
            vec![Block {
                depth_m: 30.0,
                minutes: 30.0,
            }],
            AIR,
        );
        let r = plan_dive(&p).unwrap();
        assert!(!r.gas.sufficient);
        let codes: Vec<_> = r.warnings.iter().map(|w| w.code.as_str()).collect();
        assert!(codes.contains(&"over_ndl"), "{codes:?}");
        assert!(
            codes.contains(&"reserve") || codes.contains(&"out_of_gas"),
            "{codes:?}"
        );
        assert!(r
            .gas
            .suitable_cylinders
            .iter()
            .all(|c| !c.starts_with("AL80")));
    }

    #[test]
    fn ppo2_warning_when_below_mod() {
        let p = al80_plan(
            vec![Block {
                depth_m: 36.0,
                minutes: 5.0,
            }],
            GasMix::nitrox(32.0).unwrap(),
        );
        let r = plan_dive(&p).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "ppo2"));
        assert!((r.limits.mod_m - 33.2).abs() < 0.2);
    }

    #[test]
    fn bailout_is_sized() {
        let p = al80_plan(
            vec![Block {
                depth_m: 30.0,
                minutes: 10.0,
            }],
            AIR,
        );
        let r = plan_dive(&p).unwrap();
        // ~ 1.2 cuft/min stressed: 1 min @4 ATA + ascent ~3.3 min @ avg 2.5 ATA ≈ 15 cu ft
        let cuft = litres_to_cuft(r.bailout.required_l);
        assert!((10.0..20.0).contains(&cuft), "{cuft}");
        assert!(r
            .bailout
            .recommended_pony
            .as_deref()
            .unwrap()
            .starts_with("AL19"));
    }

    #[test]
    fn errors() {
        let p = al80_plan(vec![], AIR);
        assert_eq!(plan_dive(&p), Err(PlanError::NoBlocks));
        let p = al80_plan(
            vec![Block {
                depth_m: -1.0,
                minutes: 1.0,
            }],
            AIR,
        );
        assert!(matches!(
            plan_dive(&p),
            Err(PlanError::InvalidBlock { index: 1, .. })
        ));
    }

    #[test]
    fn deserializes_with_defaults() {
        let json = r#"{
            "blocks": [{"depth_m": 30, "minutes": 10}],
            "gas": {"o2": 0.32},
            "cylinder": {"name": "AL80", "water_volume_l": 10.6, "working_pressure_bar": 207},
            "start_pressure_bar": 200,
            "sac_l_min": 17
        }"#;
        let p: PlanInput = serde_json::from_str(json).unwrap();
        assert_eq!(p.max_ppo2, 1.4);
        assert_eq!(p.reserve, ReserveRule::Thirds);
        assert!(plan_dive(&p).is_ok());
    }

    #[test]
    fn warnings_use_display_units() {
        let mut p = al80_plan(
            vec![Block {
                depth_m: 30.0,
                minutes: 30.0,
            }],
            AIR,
        );
        p.display = DisplayUnits::IMPERIAL;
        let r = plan_dive(&p).unwrap();
        let text: String = r.warnings.iter().map(|w| w.message.clone()).collect();
        assert!(text.contains("98 ft") && text.contains("psi"), "{text}");
        assert!(!text.contains(" bar") && !text.contains(" m "), "{text}");
    }
}
