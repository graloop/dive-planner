//! Property-style invariant tests over many generated plans.
//!
//! No external crates: plans come from a small deterministic xorshift64*
//! generator, so every run checks exactly the same cases and a failure can be
//! reproduced from the printed case number and seed.

use dive_core::cylinder::{pony_presets, presets, Cylinder};
use dive_core::deco::{ndl_minutes, saturated_tissues, WATER_VAPOUR_PRESSURE_BAR};
use dive_core::environment::{Environment, WaterType};
use dive_core::gas::{best_nitrox_percent, GasMix, AIR};
use dive_core::plan::{plan_dive, Block, PlanInput, PlanResult, ReserveRule, SegmentKind, Stop};
use dive_core::units::*;

const SEED: u64 = 0x5EED_D1FE_2026_0001;
const CASES: usize = 400;

/// xorshift64* (Vigna). Deterministic, good enough for test-case generation.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    /// Uniform integer in [lo, hi].
    fn int(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next_u64() % (hi - lo + 1)
    }
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }
    fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.int(0, items.len() as u64 - 1) as usize].clone()
    }
}

fn gen_env(rng: &mut Rng) -> Environment {
    let water = rng.pick(&[WaterType::Salt, WaterType::En13319, WaterType::Fresh]);
    let altitude = if rng.chance(0.5) {
        0.0
    } else {
        rng.range(0.0, 3000.0)
    };
    Environment::new(altitude, water)
}

fn gen_reserve(rng: &mut Rng) -> ReserveRule {
    match rng.int(0, 2) {
        0 => ReserveRule::Thirds,
        1 => ReserveRule::Halves,
        _ => ReserveRule::Fixed {
            reserve_bar: rng.range(0.0, 60.0),
        },
    }
}

fn gen_minutes(rng: &mut Rng) -> f64 {
    if rng.chance(0.1) {
        0.0
    } else {
        rng.range(0.0, 60.0)
    }
}

fn gen_blocks(rng: &mut Rng, n: usize) -> Vec<Block> {
    (0..n)
        .map(|_| Block {
            depth_m: rng.range(1.0, 60.0),
            minutes: gen_minutes(rng),
        })
        .collect()
}

fn gen_plan(rng: &mut Rng) -> PlanInput {
    let n = rng.int(1, 6) as usize;
    let blocks = gen_blocks(rng, n);
    let gas = GasMix::nitrox(rng.int(21, 40) as f64).unwrap();
    let cylinder = rng.pick(&presets()).1;
    let mut p = PlanInput::new(
        blocks,
        gas,
        cylinder,
        rng.range(50.0, 300.0),
        rng.range(8.0, 30.0),
    );
    p.reserve = gen_reserve(rng);
    p.environment = gen_env(rng);
    p.descent_rate_m_min = rng.range(9.0, 30.0);
    p.ascent_rate_m_min = rng.range(3.0, 18.0);
    p.safety_stop = if rng.chance(0.25) {
        None
    } else {
        Some(Stop {
            depth_m: rng.range(3.0, 6.0),
            minutes: if rng.chance(0.1) {
                0.0
            } else {
                rng.range(1.0, 5.0)
            },
        })
    };
    p.max_ppo2 = rng.range(1.2, 1.6);
    p.gf_high = rng.range(0.3, 1.0);
    p.stressed_sac_factor = rng.range(1.0, 3.0);
    p.problem_solving_min = rng.range(0.0, 3.0);
    p
}

/// Every generated plan with its case number, for failure messages.
fn plans() -> impl Iterator<Item = (usize, PlanInput)> {
    let mut rng = Rng::new(SEED);
    (0..CASES).map(move |i| (i, gen_plan(&mut rng)))
}

fn run(p: &PlanInput) -> PlanResult {
    plan_dive(p).unwrap_or_else(|e| panic!("generated plan rejected: {e}\n{p:#?}"))
}

fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * (1.0 + a.abs().max(b.abs()))
}

fn has_deco_warning(r: &PlanResult) -> bool {
    r.warnings
        .iter()
        .any(|w| w.code == "over_ndl" || w.code == "deco_required")
}

fn has_warning(r: &PlanResult, code: &str) -> bool {
    r.warnings.iter().any(|w| w.code == code)
}

/// True when, at `depth_m`, the plan's gas loads more nitrogen than a diver
/// saturated with air at the surface carries. On a profile that never ascends,
/// every tissue is then still on-gassing at that depth, so spending longer
/// there can only raise tissue loads. (Rich nitrox in the first metres
/// off-gasses surface nitrogen instead, and then longer is *less* loading.)
fn ongassing_at(p: &PlanInput, depth_m: f64) -> bool {
    let env = &p.environment;
    let inspired = (env.depth_to_pressure(depth_m) - WATER_VAPOUR_PRESSURE_BAR) * p.gas.n2();
    let surface = (env.surface_pressure_bar - WATER_VAPOUR_PRESSURE_BAR) * AIR.n2();
    inspired >= surface
}

/// `None` (unlimited) compares as +infinity.
fn ndl_value(n: Option<f64>) -> f64 {
    n.unwrap_or(f64::INFINITY)
}

// ---------------------------------------------------------------------------
// Bookkeeping: gas, pressure, runtime, profile shape.
// ---------------------------------------------------------------------------

#[test]
fn gas_and_pressure_bookkeeping_adds_up() {
    for (i, p) in plans() {
        let r = run(&p);
        let g = &r.gas;
        let sum_l: f64 = r.segments.iter().map(|s| s.gas_l).sum();
        assert!(
            close(sum_l, g.used_l, 1e-12),
            "case {i}: {sum_l} vs {}",
            g.used_l
        );
        let sum_bar: f64 = r.segments.iter().map(|s| s.gas_bar).sum();
        assert!(close(sum_bar, g.used_bar, 1e-12), "case {i}");
        assert!(
            close(g.end_bar, g.start_bar - g.used_bar, 1e-12),
            "case {i}: end {} start {} used {}",
            g.end_bar,
            g.start_bar,
            g.used_bar
        );
        assert_eq!(g.start_bar, p.start_pressure_bar, "case {i}");
        assert!(close(
            g.used_bar,
            p.cylinder.pressure_for_l(g.used_l),
            1e-12
        ));

        // Pressure after each segment is the running total.
        let mut pressure = p.start_pressure_bar;
        for (k, s) in r.segments.iter().enumerate() {
            assert!(s.gas_l >= 0.0, "case {i} seg {k}");
            assert!(close(s.gas_bar, p.cylinder.pressure_for_l(s.gas_l), 1e-12));
            pressure -= s.gas_bar;
            assert!(
                close(s.pressure_after_bar, pressure, 1e-9),
                "case {i} seg {k}"
            );
        }
        let last = r.segments.last().unwrap();
        assert!(close(last.pressure_after_bar, g.end_bar, 1e-12), "case {i}");

        // Warnings agree with the numbers.
        assert_eq!(has_warning(&r, "out_of_gas"), g.end_bar < 0.0, "case {i}");
        assert_eq!(
            has_warning(&r, "reserve"),
            g.end_bar >= 0.0 && !g.sufficient,
            "case {i}"
        );
    }
}

#[test]
fn runtime_is_the_sum_of_segment_times_and_monotonic() {
    for (i, p) in plans() {
        let r = run(&p);
        let total: f64 = r.segments.iter().map(|s| s.minutes).sum();
        assert!(close(r.runtime_min, total, 1e-12), "case {i}");
        let mut prev = 0.0;
        let mut acc = 0.0;
        for (k, s) in r.segments.iter().enumerate() {
            assert!(s.minutes >= 0.0, "case {i} seg {k}");
            assert!(
                s.runtime_min >= prev,
                "case {i} seg {k}: runtime went backwards"
            );
            acc += s.minutes;
            assert!(close(s.runtime_min, acc, 1e-12), "case {i} seg {k}");
            prev = s.runtime_min;
        }
        assert!(close(
            r.segments.last().unwrap().runtime_min,
            r.runtime_min,
            1e-12
        ));
    }
}

#[test]
fn profile_starts_and_ends_at_the_surface_and_is_continuous() {
    for (i, p) in plans() {
        let r = run(&p);
        let segs = &r.segments;
        assert_eq!(segs.first().unwrap().from_m, 0.0, "case {i}");
        assert_eq!(segs.first().unwrap().kind, SegmentKind::Descent, "case {i}");
        assert_eq!(segs.last().unwrap().to_m, 0.0, "case {i}");
        assert_eq!(segs.last().unwrap().kind, SegmentKind::Ascent, "case {i}");
        for w in segs.windows(2) {
            assert_eq!(w[1].from_m, w[0].to_m, "case {i}: profile has a jump");
        }

        // Each block shows up once, in order, as a level segment at its depth.
        let levels: Vec<_> = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::Level)
            .collect();
        assert_eq!(levels.len(), p.blocks.len(), "case {i}");
        for (k, (s, b)) in levels.iter().zip(&p.blocks).enumerate() {
            assert_eq!(s.block_index, Some(k), "case {i}");
            assert_eq!(
                (s.from_m, s.to_m, s.minutes),
                (b.depth_m, b.depth_m, b.minutes)
            );
        }

        // Travel legs move in the right direction at the configured rate.
        for s in segs {
            match s.kind {
                SegmentKind::Descent => {
                    assert!(s.to_m > s.from_m, "case {i}");
                    assert!(close(
                        s.minutes,
                        (s.to_m - s.from_m) / p.descent_rate_m_min,
                        1e-12
                    ));
                }
                SegmentKind::Ascent => {
                    assert!(s.to_m < s.from_m || s.from_m == 0.0, "case {i}");
                    assert!(close(
                        s.minutes,
                        (s.from_m - s.to_m) / p.ascent_rate_m_min,
                        1e-12
                    ));
                }
                SegmentKind::Level | SegmentKind::SafetyStop => {
                    assert_eq!(s.from_m, s.to_m, "case {i}")
                }
            }
        }

        // Safety stop appears exactly when configured and the last block is deeper.
        let last_depth = p.blocks.last().unwrap().depth_m;
        let expect_stop = p
            .safety_stop
            .is_some_and(|s| s.minutes > 0.0 && s.depth_m > 0.0 && last_depth > s.depth_m);
        let stops = segs
            .iter()
            .filter(|s| s.kind == SegmentKind::SafetyStop)
            .count();
        assert_eq!(stops, usize::from(expect_stop), "case {i}");

        let max = p.blocks.iter().map(|b| b.depth_m).fold(0.0, f64::max);
        assert_eq!(r.max_depth_m, max, "case {i}");
        assert!(
            r.average_depth_m > 0.0 && r.average_depth_m <= max + 1e-9,
            "case {i}"
        );
    }
}

// ---------------------------------------------------------------------------
// Monotonicity.
// ---------------------------------------------------------------------------

#[test]
fn more_sac_means_more_gas() {
    let mut rng = Rng::new(SEED ^ 1);
    for (i, p) in plans() {
        let base = run(&p);
        let mut q = p.clone();
        q.sac_l_min *= rng.range(1.01, 2.0);
        let more = run(&q);
        assert!(more.gas.used_l > base.gas.used_l, "case {i}");
        assert!(more.gas.used_bar > base.gas.used_bar, "case {i}");
        assert!(
            more.gas.required_start_bar > base.gas.required_start_bar,
            "case {i}"
        );
        // Gas use is linear in SAC.
        let ratio = q.sac_l_min / p.sac_l_min;
        assert!(
            close(more.gas.used_l, base.gas.used_l * ratio, 1e-12),
            "case {i}"
        );
        // SAC never changes the profile or the decompression picture.
        assert_eq!(has_deco_warning(&more), has_deco_warning(&base), "case {i}");
    }
}

#[test]
fn longer_block_means_more_gas() {
    let mut rng = Rng::new(SEED ^ 2);
    for (i, p) in plans() {
        let base = run(&p);
        let mut q = p.clone();
        let k = rng.int(0, q.blocks.len() as u64 - 1) as usize;
        q.blocks[k].minutes += rng.range(0.5, 20.0);
        let longer = run(&q);
        assert!(longer.gas.used_l > base.gas.used_l, "case {i}, block {k}");
        assert!(longer.runtime_min > base.runtime_min, "case {i}");
    }
}

/// Longer time can only add inert gas when every tissue is still on-gassing,
/// which is guaranteed when the profile never ascends between blocks (and for
/// single-block dives). On a multi-level dive that goes shallower, a longer
/// shallow block lets fast tissues off-gas, so a later deep block can
/// legitimately lose its warning; that case is deliberately not asserted.
#[test]
fn longer_block_never_clears_an_ndl_warning_on_a_descending_profile() {
    let mut rng = Rng::new(SEED ^ 3);
    let mut flagged = 0;
    for (i, mut p) in plans() {
        p.blocks
            .sort_by(|a, b| a.depth_m.partial_cmp(&b.depth_m).unwrap());
        let base = run(&p);
        let mut q = p.clone();
        let k = rng.int(0, q.blocks.len() as u64 - 1) as usize;
        q.blocks[k].minutes += rng.range(0.5, 30.0);
        let longer = run(&q);
        assert!(longer.gas.used_l > base.gas.used_l, "case {i}");
        if !ongassing_at(&p, p.blocks[k].depth_m) {
            continue;
        }
        if has_deco_warning(&base) {
            flagged += 1;
            assert!(
                has_deco_warning(&longer),
                "case {i}: lengthening block {k} cleared the NDL warning\n{q:#?}"
            );
        }
        assert!(longer.surfacing_gf >= base.surfacing_gf - 1e-12, "case {i}");
    }
    assert!(
        flagged > 20,
        "generator should produce over-NDL plans ({flagged})"
    );
}

#[test]
fn single_block_longer_never_clears_an_ndl_warning() {
    let mut rng = Rng::new(SEED ^ 4);
    for (i, mut p) in plans() {
        p.blocks.truncate(1);
        let base = run(&p);
        let mut q = p.clone();
        q.blocks[0].minutes += rng.range(0.5, 30.0);
        let longer = run(&q);
        if has_deco_warning(&base) && ongassing_at(&p, p.blocks[0].depth_m) {
            assert!(has_deco_warning(&longer), "case {i}");
        }
        // NDL on arrival does not depend on how long you then stay.
        assert_eq!(
            base.segments[1].ndl_min, longer.segments[1].ndl_min,
            "case {i}"
        );
    }
}

/// Deepening a single block: more gas. (Deepening one middle block of a
/// multi-level dive can legitimately use *less* gas because it shortens the
/// travel to and from its neighbours, so that is not asserted.)
#[test]
fn deeper_single_block_means_more_gas_and_more_bailout() {
    let mut rng = Rng::new(SEED ^ 5);
    for (i, mut p) in plans() {
        p.blocks.truncate(1);
        let base = run(&p);
        let mut q = p.clone();
        q.blocks[0].depth_m = (q.blocks[0].depth_m + rng.range(0.5, 20.0)).min(60.0);
        if q.blocks[0].depth_m <= p.blocks[0].depth_m {
            continue;
        }
        let deeper = run(&q);
        assert!(deeper.gas.used_l > base.gas.used_l, "case {i}");
        assert!(
            deeper.bailout.required_l > base.bailout.required_l,
            "case {i}"
        );
        assert!(deeper.limits.best_nitrox_percent <= base.limits.best_nitrox_percent);
        if has_deco_warning(&base) && ongassing_at(&p, p.blocks[0].depth_m) {
            assert!(
                has_deco_warning(&deeper),
                "case {i}: deeper cleared NDL warning"
            );
        }
    }
}

/// Scaling every depth of a multi-level plan by k > 1 makes every leg either
/// longer (travel) or at higher pressure (all of them), so gas strictly rises.
#[test]
fn deeper_profile_means_more_gas() {
    let mut rng = Rng::new(SEED ^ 6);
    for (i, p) in plans() {
        let base = run(&p);
        let mut q = p.clone();
        let max = p.blocks.iter().map(|b| b.depth_m).fold(0.0, f64::max);
        let k = rng.range(1.01, 60.0 / max).max(1.01);
        for b in &mut q.blocks {
            b.depth_m *= k;
        }
        let deeper = run(&q);
        assert!(deeper.gas.used_l > base.gas.used_l, "case {i}");
        assert!(
            deeper.bailout.required_l > base.bailout.required_l,
            "case {i}"
        );
    }
}

#[test]
fn richer_nitrox_has_shallower_mod_and_no_shorter_ndl() {
    let mut rng = Rng::new(SEED ^ 7);
    for i in 0..CASES {
        let env = gen_env(&mut rng);
        let lean = rng.int(21, 39) as f64;
        let rich = rng.int(lean as u64 + 1, 40) as f64;
        let (a, b) = (GasMix::nitrox(lean).unwrap(), GasMix::nitrox(rich).unwrap());
        let ppo2 = rng.range(1.2, 1.6);
        assert!(b.mod_m(ppo2, &env) < a.mod_m(ppo2, &env), "case {i}");

        let depth = rng.range(1.0, 60.0);
        let gf = rng.range(0.3, 1.0);
        let s = env.surface_pressure_bar;
        let t = saturated_tissues(s);
        let p = env.depth_to_pressure(depth);
        let na = ndl_value(ndl_minutes(&t, p, &a, gf, s));
        let nb = ndl_value(ndl_minutes(&t, p, &b, gf, s));
        assert!(
            nb >= na,
            "case {i}: EAN{rich} NDL {nb} < EAN{lean} NDL {na} at {depth} m"
        );
    }
    // The same through the planner: the first block's NDL on arrival.
    for (i, p) in plans() {
        if p.gas.o2 >= 0.40 - 1e-9 {
            continue;
        }
        let mut q = p.clone();
        q.gas = GasMix::nitrox((p.gas.o2 * 100.0).round() + 1.0).unwrap();
        let (a, b) = (run(&p), run(&q));
        assert!(b.limits.mod_m < a.limits.mod_m, "case {i}");
        let na = ndl_value(a.segments[1].ndl_min);
        let nb = ndl_value(b.segments[1].ndl_min);
        assert!(nb >= na, "case {i}: {nb} < {na}");
        if has_deco_warning(&b) {
            assert!(
                has_deco_warning(&a),
                "case {i}: richer gas added a deco warning"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Reserve rules.
// ---------------------------------------------------------------------------

#[test]
fn reserve_rules_hold() {
    for (i, p) in plans() {
        let r = run(&p);
        let g = &r.gas;
        let start = g.start_bar;
        assert_eq!(g.rule, p.reserve);
        // Away from the exact boundary, `sufficient` must match the textbook rule.
        let decide = |limit: f64| {
            if g.used_bar < limit - 1e-6 {
                Some(true)
            } else if g.used_bar > limit + 1e-6 {
                Some(false)
            } else {
                None
            }
        };
        match p.reserve {
            ReserveRule::Thirds => {
                if let Some(ok) = decide(start * 2.0 / 3.0) {
                    assert_eq!(g.sufficient, ok, "case {i}");
                }
                assert!(
                    close(g.required_start_bar, 1.5 * g.used_bar, 1e-12),
                    "case {i}"
                );
                assert!(close(g.reserve_bar, start / 3.0, 1e-12));
                assert!(close(
                    g.turn_pressure_bar.unwrap(),
                    start * 2.0 / 3.0,
                    1e-12
                ));
            }
            ReserveRule::Halves => {
                if let Some(ok) = decide(start / 2.0) {
                    assert_eq!(g.sufficient, ok, "case {i}");
                }
                assert!(
                    close(g.required_start_bar, 2.0 * g.used_bar, 1e-12),
                    "case {i}"
                );
                assert!(close(g.reserve_bar, start / 2.0, 1e-12));
                assert_eq!(g.turn_pressure_bar, None);
            }
            ReserveRule::Fixed { reserve_bar } => {
                if let Some(ok) = decide(start - reserve_bar) {
                    assert_eq!(g.sufficient, ok, "case {i}");
                }
                assert!(close(g.required_start_bar, g.used_bar + reserve_bar, 1e-12));
                assert_eq!(g.reserve_bar, reserve_bar);
                assert_eq!(g.turn_pressure_bar, None);
            }
        }
        assert!(close(g.usable_bar, (start - g.reserve_bar).max(0.0), 1e-12));
        assert!(close(
            g.required_gas_l,
            p.cylinder.gas_l(g.required_start_bar),
            1e-12
        ));
        // Starting with exactly the required pressure is just enough.
        if let Some(ok) = decide(match p.reserve {
            ReserveRule::Thirds => g.required_start_bar * 2.0 / 3.0,
            ReserveRule::Halves => g.required_start_bar / 2.0,
            ReserveRule::Fixed { reserve_bar } => g.required_start_bar - reserve_bar,
        }) {
            panic!("case {i}: required_start_bar is not the break-even point ({ok})");
        }
        assert_eq!(
            has_warning(&r, "cylinder_too_small"),
            g.required_start_bar > p.cylinder.working_pressure_bar + 1e-9,
            "case {i}"
        );
        // The planned cylinder is a preset, so it is listed as suitable exactly
        // when it would satisfy the rule filled to working pressure.
        let fits = g.required_start_bar <= p.cylinder.working_pressure_bar + 1e-9;
        let listed = g.suitable_cylinders.contains(&p.cylinder.name);
        let near = (g.required_start_bar - p.cylinder.working_pressure_bar).abs() < 1e-6;
        if !near {
            assert_eq!(listed, fits, "case {i}: {} {:?}", p.cylinder.name, g);
        }
        // Every listed preset really does fit.
        for name in &g.suitable_cylinders {
            let c: Cylinder = presets()
                .into_iter()
                .map(|(_, c)| c)
                .find(|c| &c.name == name)
                .unwrap();
            let used = c.pressure_for_l(g.used_l);
            let need = match p.reserve {
                ReserveRule::Thirds => used * 1.5,
                ReserveRule::Halves => used * 2.0,
                ReserveRule::Fixed { reserve_bar } => used + reserve_bar,
            };
            assert!(need <= c.working_pressure_bar + 1e-9, "case {i}: {name}");
        }
    }
}

// ---------------------------------------------------------------------------
// Gas limits.
// ---------------------------------------------------------------------------

#[test]
fn ppo2_at_mod_equals_the_limit() {
    let mut rng = Rng::new(SEED ^ 8);
    for i in 0..CASES * 5 {
        let env = gen_env(&mut rng);
        let gas = GasMix::nitrox(rng.int(21, 40) as f64).unwrap();
        let limit = rng.range(1.2, 1.6);
        let m = gas.mod_m(limit, &env);
        assert!(m > 0.0, "case {i}");
        let ppo2 = gas.ppo2(env.depth_to_pressure(m));
        assert!((ppo2 - limit).abs() <= 1e-9, "case {i}: {ppo2} vs {limit}");
        // Just past the MOD is over the limit, just shallower is under.
        assert!(gas.ppo2(env.depth_to_pressure(m + 0.01)) > limit);
        assert!(gas.ppo2(env.depth_to_pressure(m - 0.01)) < limit);
    }
}

#[test]
fn best_nitrox_is_the_richest_whole_percent_within_the_limit() {
    let mut rng = Rng::new(SEED ^ 9);
    for i in 0..CASES * 5 {
        let env = gen_env(&mut rng);
        let depth = if rng.chance(0.05) {
            rng.range(0.0, 3.0)
        } else {
            rng.range(1.0, 60.0)
        };
        let limit = rng.range(1.2, 1.6);
        let pct = best_nitrox_percent(depth, limit, &env);
        let p = env.depth_to_pressure(depth);
        assert_eq!(pct, pct.floor(), "case {i}: not a whole percent");
        assert!(pct <= 100.0);
        assert!(
            pct / 100.0 * p <= limit + 1e-9,
            "case {i}: {pct}% at {depth} m"
        );
        if pct < 100.0 {
            assert!(
                (pct + 1.0) / 100.0 * p > limit,
                "case {i}: {}% would also fit at {depth} m",
                pct + 1.0
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Solo bailout.
// ---------------------------------------------------------------------------

#[test]
fn bailout_grows_with_depth_and_stress_and_the_pony_fits() {
    let ponies = pony_presets();
    let mut rng = Rng::new(SEED ^ 10);
    for (i, p) in plans() {
        let r = run(&p);
        let b = &r.bailout;
        assert_eq!(b.from_depth_m, r.max_depth_m, "case {i}");
        assert!(close(
            b.stressed_sac_l_min,
            p.sac_l_min * p.stressed_sac_factor,
            1e-12
        ));
        assert!(b.required_l > 0.0, "case {i}");
        match &b.recommended_pony {
            Some(name) => {
                let idx = ponies.iter().position(|(_, c)| &c.name == name).unwrap();
                assert!(
                    ponies[idx].1.rated_gas_l() >= b.required_l,
                    "case {i}: {name}"
                );
                // ...and it is the smallest one that does.
                for (_, smaller) in &ponies[..idx] {
                    assert!(smaller.rated_gas_l() < b.required_l, "case {i}");
                }
            }
            None => {
                for (_, c) in &ponies {
                    assert!(c.rated_gas_l() < b.required_l, "case {i}: {} fits", c.name);
                }
            }
        }

        let mut stressed = p.clone();
        stressed.stressed_sac_factor *= rng.range(1.05, 2.0);
        let rs = run(&stressed);
        assert!(rs.bailout.required_l > b.required_l, "case {i}");
        let ratio = stressed.stressed_sac_factor / p.stressed_sac_factor;
        assert!(
            close(rs.bailout.required_l, b.required_l * ratio, 1e-12),
            "case {i}"
        );

        // Bailout depends only on the deepest point: add a deeper block.
        let mut deeper = p.clone();
        let d = (r.max_depth_m + rng.range(1.0, 20.0)).min(60.0);
        if d > r.max_depth_m {
            deeper.blocks.push(Block {
                depth_m: d,
                minutes: 1.0,
            });
            let rd = run(&deeper);
            assert!(rd.bailout.required_l > b.required_l, "case {i}");
        }
    }
}

// ---------------------------------------------------------------------------
// Units and serialisation.
// ---------------------------------------------------------------------------

#[test]
fn unit_conversions_round_trip() {
    let mut rng = Rng::new(SEED ^ 11);
    for _ in 0..10_000 {
        let x = rng.range(0.0, 10_000.0);
        assert!(close(bar_to_psi(psi_to_bar(x)), x, 1e-14));
        assert!(close(psi_to_bar(bar_to_psi(x)), x, 1e-14));
        assert!(close(litres_to_cuft(cuft_to_litres(x)), x, 1e-14));
        assert!(close(cuft_to_litres(litres_to_cuft(x)), x, 1e-14));
        assert!(close(metres_to_feet(feet_to_metres(x)), x, 1e-14));
        assert!(close(feet_to_metres(metres_to_feet(x)), x, 1e-14));
        // Conversions are linear and preserve order.
        let y = x + rng.range(0.001, 10.0);
        assert!(psi_to_bar(y) > psi_to_bar(x));
        assert!(cuft_to_litres(y) > cuft_to_litres(x));
        assert!(metres_to_feet(y) > metres_to_feet(x));
    }
    let mut rng = Rng::new(SEED ^ 12);
    for _ in 0..1000 {
        let env = gen_env(&mut rng);
        let d = rng.range(0.0, 200.0);
        assert!(close(
            env.pressure_to_depth(env.depth_to_pressure(d)),
            d,
            1e-12
        ));
    }
}

/// Structural equality of two JSON values, with numbers equal to within a few
/// ULPs. serde_json's default float parser (without its `float_roundtrip`
/// feature) can come back 1 ULP off for some shortest-repr decimals, e.g.
/// 24.046253320567278 parses as 24.04625332056728, so exact `==` on the
/// deserialised structs is not a property serde_json guarantees here.
fn json_close(a: &serde_json::Value, b: &serde_json::Value, path: &str) -> Result<(), String> {
    use serde_json::Value::*;
    match (a, b) {
        (Number(x), Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if x == y || (x - y).abs() <= 4.0 * f64::EPSILON * x.abs().max(y.abs()) {
                Ok(())
            } else {
                Err(format!("{path}: {x} != {y}"))
            }
        }
        (Array(x), Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .try_for_each(|(k, (x, y))| json_close(x, y, &format!("{path}[{k}]"))),
        (Object(x), Object(y)) if x.len() == y.len() => x.iter().try_for_each(|(k, v)| {
            let w = y.get(k).ok_or_else(|| format!("{path}.{k} missing"))?;
            json_close(v, w, &format!("{path}.{k}"))
        }),
        _ if a == b => Ok(()),
        _ => Err(format!("{path}: {a} != {b}")),
    }
}

#[test]
fn plan_input_and_result_round_trip_through_json() {
    let mut exact_input = 0;
    for (i, p) in plans() {
        let json = serde_json::to_string(&p).unwrap();
        let back: PlanInput = serde_json::from_str(&json).unwrap();
        if back == p {
            exact_input += 1;
        }
        let again = serde_json::to_value(&back).unwrap();
        json_close(&serde_json::to_value(&p).unwrap(), &again, "input")
            .unwrap_or_else(|e| panic!("case {i}: PlanInput changed through JSON: {e}\n{json}"));
        // Discrete fields survive exactly.
        assert_eq!(back.blocks.len(), p.blocks.len());
        assert_eq!(
            std::mem::discriminant(&back.reserve),
            std::mem::discriminant(&p.reserve),
            "case {i}"
        );
        assert_eq!(back.environment.water, p.environment.water);
        assert_eq!(back.safety_stop.is_some(), p.safety_stop.is_some());
        assert_eq!(back.cylinder.name, p.cylinder.name);

        let r = run(&p);
        let json = serde_json::to_string(&r).unwrap();
        let back: PlanResult = serde_json::from_str(&json).unwrap();
        json_close(
            &serde_json::to_value(&r).unwrap(),
            &serde_json::to_value(&back).unwrap(),
            "result",
        )
        .unwrap_or_else(|e| panic!("case {i}: PlanResult changed through JSON: {e}"));
        assert_eq!(back.warnings, r.warnings, "case {i}");
        assert_eq!(back.gas.suitable_cylinders, r.gas.suitable_cylinders);
        assert_eq!(back.bailout.recommended_pony, r.bailout.recommended_pony);
        let kinds = |r: &PlanResult| r.segments.iter().map(|s| s.kind).collect::<Vec<_>>();
        assert_eq!(kinds(&back), kinds(&r), "case {i}");
    }
    // Most values do round-trip bit for bit; only the odd 1-ULP parse differs.
    assert!(exact_input > 0, "no PlanInput round-tripped exactly");
}
