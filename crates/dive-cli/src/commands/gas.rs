//! `dive mod` and `dive best-mix`

use dive_core::gas::best_nitrox_percent;
use dive_core::units::metres_to_feet;
use dive_core::GasMix;
use serde::Serialize;

use crate::commands::{describe_environment, environment, nitrox_name};
use crate::display::{pairs, Fmt};
use crate::{BestMixArgs, CliError, Context, ModArgs};

const CONTINGENCY_PPO2: f64 = 1.6;
const MIN_BREATHABLE_PPO2: f64 = 0.16;

#[derive(Debug, Serialize)]
struct ModReport {
    gas: GasMix,
    gas_name: String,
    max_ppo2: f64,
    mod_m: f64,
    mod_ft: f64,
    mod_contingency_m: f64,
    mod_contingency_ft: f64,
    /// Equivalent narcotic depth at the working MOD (O2 counted as narcotic).
    end_at_mod_m: f64,
    /// Shallowest breathable depth (ppO2 0.16); 0 for normoxic gases.
    min_depth_m: f64,
}

pub fn run_mod(args: &ModArgs, ctx: &Context) -> Result<String, CliError> {
    let env = environment(&args.env, ctx.units);
    let gas = args.gas;
    let mod_m = gas.mod_m(args.ppo2, &env);
    let mod_contingency_m = gas.mod_m(CONTINGENCY_PPO2, &env);
    let report = ModReport {
        gas,
        gas_name: gas.name(),
        max_ppo2: args.ppo2,
        mod_m,
        mod_ft: metres_to_feet(mod_m),
        mod_contingency_m,
        mod_contingency_ft: metres_to_feet(mod_contingency_m),
        end_at_mod_m: gas.end_m(mod_m, &env),
        min_depth_m: env.pressure_to_depth(MIN_BREATHABLE_PPO2 / gas.o2).max(0.0),
    };
    if ctx.json {
        return Ok(serde_json::to_string_pretty(&report)? + "\n");
    }

    let f = Fmt { units: ctx.units };
    let s = &ctx.style;
    let mut out = String::new();
    out.push_str(&s.bold(&format!(
        "{} ({:.0}% O2, {:.0}% He)",
        report.gas_name,
        gas.o2 * 100.0,
        gas.he * 100.0
    )));
    out.push_str(&s.dim(&format!(
        " · {}",
        describe_environment(&args.env, ctx.units)
    )));
    out.push('\n');
    let min_depth = if report.min_depth_m > 0.0 {
        s.red(&format!(
            "{}, hypoxic shallower",
            f.depth_both(report.min_depth_m)
        ))
    } else {
        "surface (not hypoxic)".to_string()
    };
    out.push_str(&pairs(
        &[
            (
                format!("MOD at ppO2 {:.2}", report.max_ppo2),
                f.depth_both(report.mod_m),
            ),
            (
                format!("MOD at ppO2 {:.2}", CONTINGENCY_PPO2),
                format!("{}  contingency only", f.depth_both(mod_contingency_m)),
            ),
            (
                format!("END at MOD {:.2}", report.max_ppo2),
                f.depth_both(report.end_at_mod_m),
            ),
            ("Minimum depth".to_string(), min_depth),
        ],
        2,
    ));
    Ok(out)
}

#[derive(Debug, Serialize)]
struct BestMixReport {
    depth_m: f64,
    depth_ft: f64,
    max_ppo2: f64,
    /// Richest nitrox, whole percent rounded down. Below 21 means even air is too rich.
    best_nitrox_percent: f64,
    /// Same at ppO2 1.6 (contingency).
    best_nitrox_percent_contingency: f64,
    /// MOD of the recommended mix at the working ppO2, when there is one.
    mod_m: Option<f64>,
}

pub fn run_best_mix(args: &BestMixArgs, ctx: &Context) -> Result<String, CliError> {
    let env = environment(&args.env, ctx.units);
    let depth_m = args.depth.metres(ctx.units);
    if depth_m > 200.0 {
        return Err(CliError::Usage(
            "depth must be between 0 and 200 m".to_string(),
        ));
    }
    let best = best_nitrox_percent(depth_m, args.ppo2, &env);
    let best_contingency = best_nitrox_percent(depth_m, CONTINGENCY_PPO2, &env);
    let mod_m = GasMix::nitrox(best)
        .ok()
        .filter(|_| best >= 21.0)
        .map(|g| g.mod_m(args.ppo2, &env));
    let report = BestMixReport {
        depth_m,
        depth_ft: metres_to_feet(depth_m),
        max_ppo2: args.ppo2,
        best_nitrox_percent: best,
        best_nitrox_percent_contingency: best_contingency,
        mod_m,
    };
    if ctx.json {
        return Ok(serde_json::to_string_pretty(&report)? + "\n");
    }

    let f = Fmt { units: ctx.units };
    let s = &ctx.style;
    let mut out = String::new();
    out.push_str(&s.bold(&format!(
        "Best nitrox for {} at ppO2 {:.2}",
        f.depth_both(depth_m),
        args.ppo2
    )));
    out.push_str(&s.dim(&format!(
        " · {}",
        describe_environment(&args.env, ctx.units)
    )));
    out.push('\n');
    let mix = match mod_m {
        Some(m) => format!("{}, MOD {}", nitrox_name(best), f.depth_both(m)),
        None => s.red(&format!(
            "none: even air is too rich here (max {best:.0}% O2). Use trimix or go shallower."
        )),
    };
    let contingency = if best_contingency >= 21.0 {
        nitrox_name(best_contingency)
    } else {
        format!("none (max {best_contingency:.0}% O2)")
    };
    out.push_str(&pairs(
        &[
            ("Best mix".to_string(), mix),
            (
                format!("At ppO2 {:.2}", CONTINGENCY_PPO2),
                format!("{contingency}  contingency only"),
            ),
        ],
        2,
    ));
    Ok(out)
}
