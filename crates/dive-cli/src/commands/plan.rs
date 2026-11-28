//! `dive plan`

use dive_core::cylinder::preset;
use dive_core::plan::{PlanResult, SegmentKind, Severity, Stop};
use dive_core::{plan_dive, Block, Cylinder, PlanInput, ReserveRule};

use crate::commands::{describe_environment, environment, nitrox_name};
use crate::display::{mmss, pairs, table, Align, Fmt};
use crate::{CliError, Context, PlanArgs};

const CONTINGENCY_PPO2: f64 = 1.6;

pub fn run(args: &PlanArgs, ctx: &Context) -> Result<String, CliError> {
    let input = build_input(args, ctx)?;
    let result = plan_dive(&input)?;
    if ctx.json {
        return Ok(serde_json::to_string_pretty(&result)? + "\n");
    }
    Ok(render(args, &input, &result, ctx))
}

fn positive(v: f64, what: &str) -> Result<f64, CliError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(CliError::Usage(format!("{what} must be greater than zero")))
    }
}

/// Custom sizes win over `--tank`, so a DIVE_TANK default never gets in the way.
fn cylinder(args: &PlanArgs) -> Result<Cylinder, CliError> {
    if let (Some(volume), Some(wp)) = (args.tank_volume, args.tank_wp) {
        let volume = positive(volume, "--tank-volume")?;
        let wp = positive(wp, "--tank-wp")?;
        return Ok(Cylinder::metric(
            &format!("Custom {volume} L, {wp} bar"),
            volume,
            wp,
        ));
    }
    if let (Some(cuft), Some(psi)) = (args.tank_cuft, args.tank_psi) {
        let cuft = positive(cuft, "--tank-cuft")?;
        let psi = positive(psi, "--tank-psi")?;
        return Ok(Cylinder::imperial(
            &format!("Custom {cuft} cu ft, {psi} psi"),
            cuft,
            psi,
        ));
    }
    match &args.tank {
        Some(id) => preset(id).ok_or_else(|| {
            CliError::Usage(format!(
                "unknown tank \"{id}\": run `dive tanks` for the presets, or give \
                 --tank-volume/--tank-wp or --tank-cuft/--tank-psi"
            ))
        }),
        None => Err(CliError::Usage(
            "choose a cylinder: --tank al80 (see `dive tanks`), --tank-volume 12 --tank-wp 232, \
             or --tank-cuft 80 --tank-psi 3000 (or set DIVE_TANK)"
                .into(),
        )),
    }
}

pub fn build_input(args: &PlanArgs, ctx: &Context) -> Result<PlanInput, CliError> {
    let units = ctx.units;
    let blocks = args
        .blocks
        .iter()
        .map(|b| Block {
            depth_m: b.depth.metres(units),
            minutes: b.minutes,
        })
        .collect();
    let cylinder = cylinder(args)?;
    let start = match args.fill {
        Some(p) => positive(p.bar(units), "--fill")?,
        None => cylinder.working_pressure_bar,
    };
    let mut input = PlanInput::new(
        blocks,
        args.gas,
        cylinder,
        start,
        args.sac.litres_per_min(units),
    );
    input.max_ppo2 = args.ppo2;
    input.display = match units {
        crate::Units::Imperial => dive_core::units::DisplayUnits::IMPERIAL,
        crate::Units::Metric => dive_core::units::DisplayUnits::METRIC,
    };
    input.gf_high = args.gf;
    input.reserve = args.reserve.rule(units);
    if args.no_stop {
        input.safety_stop = None;
    } else if let Some(s) = args.stop {
        input.safety_stop = Some(Stop {
            depth_m: s.depth.metres(units),
            minutes: s.minutes,
        });
    }
    if let Some(r) = args.descent {
        input.descent_rate_m_min = r.metres_per_min(units);
    }
    if let Some(r) = args.ascent {
        input.ascent_rate_m_min = r.metres_per_min(units);
    }
    input.environment = environment(&args.env, units);
    Ok(input)
}

fn render(args: &PlanArgs, input: &PlanInput, r: &PlanResult, ctx: &Context) -> String {
    let f = Fmt { units: ctx.units };
    let s = &ctx.style;
    let g = &r.gas;
    let mut out = String::new();

    // Header: what was planned.
    out.push_str(&s.bold(&format!(
        "{} in {}, filled to {}, SAC {}",
        input.gas.name(),
        input.cylinder.name,
        f.pressure(input.start_pressure_bar),
        f.sac(input.sac_l_min)
    )));
    out.push('\n');
    let stop = match input.safety_stop {
        Some(st) if st.minutes > 0.0 && st.depth_m > 0.0 => {
            format!(
                "safety stop {} at {}",
                mmss(st.minutes),
                f.depth(st.depth_m)
            )
        }
        _ => "no safety stop".into(),
    };
    out.push_str(&s.dim(&format!(
        "ppO2 {:.2} · GF {:.0} · {} · descent {}, ascent {} · {}",
        input.max_ppo2,
        input.gf_high * 100.0,
        describe_environment(&args.env, ctx.units),
        f.rate(input.descent_rate_m_min),
        f.rate(input.ascent_rate_m_min),
        stop
    )));
    out.push_str("\n\n");

    // Segment table.
    let vols: Vec<String> = r.segments.iter().map(|x| f.volume(x.gas_l)).collect();
    let drops: Vec<String> = r.segments.iter().map(|x| f.pressure(x.gas_bar)).collect();
    let vol_w = vols.iter().map(|v| v.chars().count()).max().unwrap_or(0);
    let drop_w = drops.iter().map(|v| v.chars().count()).max().unwrap_or(0);
    let rows: Vec<Vec<String>> = r
        .segments
        .iter()
        .enumerate()
        .map(|(i, seg)| {
            let phase = match (seg.kind, seg.block_index) {
                (SegmentKind::Descent, _) => "Descent".to_string(),
                (SegmentKind::Ascent, _) => "Ascent".to_string(),
                (SegmentKind::SafetyStop, _) => "Safety stop".to_string(),
                (SegmentKind::Level, Some(b)) => format!("Block {}", b + 1),
                (SegmentKind::Level, None) => "Level".to_string(),
            };
            let depth = if (seg.from_m - seg.to_m).abs() < 1e-9 {
                f.depth(seg.from_m)
            } else {
                f.depth_range(seg.from_m, seg.to_m)
            };
            let used = format!("{:>vol_w$}  {:>drop_w$}", vols[i], drops[i]);
            let after_text = f.pressure(seg.pressure_after_bar);
            let after = if seg.pressure_after_bar < 0.0 {
                s.red(&after_text)
            } else if seg.pressure_after_bar < g.reserve_bar - 1e-9 {
                s.yellow(&after_text)
            } else {
                after_text
            };
            let ppo2_text = format!("{:.2}", seg.ppo2_max);
            let ppo2 = if seg.ppo2_max > CONTINGENCY_PPO2 + 1e-9 {
                s.red(&ppo2_text)
            } else if seg.ppo2_max > input.max_ppo2 + 1e-9 {
                s.yellow(&ppo2_text)
            } else {
                ppo2_text
            };
            let ndl = match (seg.kind, seg.ndl_min) {
                (SegmentKind::Level, None) => "no limit".to_string(),
                (SegmentKind::Level, Some(n)) => {
                    let text = if n > 999.0 {
                        ">999 min".to_string()
                    } else {
                        format!("{:.0} min", n.floor())
                    };
                    if seg.minutes > n + 1e-9 {
                        s.red(&text)
                    } else {
                        text
                    }
                }
                _ => String::new(),
            };
            vec![
                phase,
                depth,
                mmss(seg.minutes),
                mmss(seg.runtime_min),
                used,
                after,
                ppo2,
                ndl,
            ]
        })
        .collect();
    out.push_str(&table(
        &[
            "Phase", "Depth", "Time", "Runtime", "Gas used", "After", "ppO2", "NDL",
        ],
        &[
            Align::Left,
            Align::Right,
            Align::Right,
            Align::Right,
            Align::Right,
            Align::Right,
            Align::Right,
            Align::Right,
        ],
        &rows,
        s,
    ));
    out.push('\n');

    out.push_str(&format!(
        "Runtime {} · max depth {} · average depth {} · surfacing GF {:.0}%\n\n",
        mmss(r.runtime_min),
        f.depth(r.max_depth_m),
        f.depth(r.average_depth_m),
        r.surfacing_gf * 100.0
    ));

    // Gas.
    out.push_str(&s.bold("Gas"));
    out.push('\n');
    let end_text = f.pressure(g.end_bar);
    out.push_str(&pairs(
        &[
            (
                "Gas used".into(),
                format!("{} ({})", f.volume(g.used_l), f.pressure(g.used_bar)),
            ),
            (
                "End pressure".into(),
                if g.end_bar < 0.0 {
                    s.red(&end_text)
                } else {
                    end_text
                },
            ),
        ],
        2,
    ));
    out.push('\n');

    // Reserve rule.
    let (title, reserve_label) = match g.rule {
        ReserveRule::Thirds => ("Rule of thirds", "Reserve (1/3)"),
        ReserveRule::Halves => ("Rule of halves", "Reserve (1/2)"),
        ReserveRule::Fixed { .. } => ("Fixed reserve", "Reserve"),
    };
    let verdict = if g.sufficient {
        s.green("OK")
    } else {
        s.red("NOT OK")
    };
    out.push_str(&format!("{}  {}\n", s.bold(title), verdict));
    let mut items = vec![
        (
            "Minimum gas to carry".to_string(),
            f.volume(g.required_gas_l),
        ),
        (
            "Required start pressure".to_string(),
            f.pressure(g.required_start_bar),
        ),
        (reserve_label.to_string(), f.pressure(g.reserve_bar)),
    ];
    if let Some(turn) = g.turn_pressure_bar {
        items.push(("Turn pressure".to_string(), f.pressure(turn)));
    }
    out.push_str(&pairs(&items, 2));
    out.push('\n');

    // Gas limits.
    let l = &r.limits;
    out.push_str(&s.bold(&format!("Gas limits ({})", l.gas_name)));
    out.push('\n');
    let best = if l.best_nitrox_percent >= 21.0 {
        nitrox_name(l.best_nitrox_percent)
    } else {
        format!(
            "none: even air is too rich ({:.0}% O2 max)",
            l.best_nitrox_percent
        )
    };
    let mut items = vec![
        (
            format!("MOD at ppO2 {:.2}", l.max_ppo2),
            f.depth_both(l.mod_m),
        ),
        (
            format!("MOD at ppO2 {:.2}", CONTINGENCY_PPO2),
            f.depth_both(l.mod_contingency_m),
        ),
        (
            format!(
                "Best nitrox for {} at {:.2}",
                f.depth(r.max_depth_m),
                l.max_ppo2
            ),
            best,
        ),
    ];
    if l.min_depth_m > 0.0 {
        items.push((
            "Minimum depth (hypoxic)".into(),
            s.red(&f.depth_both(l.min_depth_m)),
        ));
    }
    out.push_str(&pairs(&items, 2));
    out.push('\n');

    // Solo bailout.
    let b = &r.bailout;
    out.push_str(&s.bold("Solo bailout"));
    out.push('\n');
    out.push_str(&pairs(
        &[
            (
                "Gas to surface".into(),
                format!(
                    "{} from {} at {} (stressed SAC, {} min to sort it out)",
                    f.volume(b.required_l),
                    f.depth(b.from_depth_m),
                    f.sac(b.stressed_sac_l_min),
                    input.problem_solving_min
                ),
            ),
            (
                "Recommended pony".into(),
                b.recommended_pony
                    .clone()
                    .unwrap_or_else(|| s.red("none of the common ponies is big enough")),
            ),
        ],
        2,
    ));
    out.push('\n');

    // Suitable cylinders.
    out.push_str(&s.bold(&format!(
        "Cylinders that work for this plan (filled to working pressure, {})",
        title.to_lowercase()
    )));
    out.push('\n');
    if g.suitable_cylinders.is_empty() {
        out.push_str(&format!("  {}\n", s.red("none of the presets")));
    } else {
        for c in &g.suitable_cylinders {
            out.push_str(&format!("  {c}\n"));
        }
    }

    // Warnings.
    if !r.warnings.is_empty() {
        out.push('\n');
        out.push_str(&s.bold("Warnings"));
        out.push('\n');
        let mut warnings: Vec<_> = r.warnings.iter().collect();
        warnings.sort_by_key(|w| match w.severity {
            Severity::Danger => 0,
            Severity::Warning => 1,
            Severity::Info => 2,
        });
        for w in warnings {
            let tag = match w.severity {
                Severity::Danger => s.red("DANGER "),
                Severity::Warning => s.yellow("WARNING"),
                Severity::Info => s.cyan("INFO   "),
            };
            out.push_str(&format!("  {tag}  {}\n", w.message));
        }
    }
    out
}
