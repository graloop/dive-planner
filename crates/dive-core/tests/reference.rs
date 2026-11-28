//! Hand-worked reference cases: numbers a diver can check on paper or against
//! published tables. Each test spells out the arithmetic in comments.
//!
//! Environment used unless stated: sea level (1.01325 bar), salt water
//! (1030 kg/m³), so one metre adds 1030 × 9.80665 / 100 000 = 0.101008495 bar.
//! "ATA" below means absolute pressure divided by surface pressure, which is
//! what SAC (a surface rate) is multiplied by.

use dive_core::cylinder::{preset, Cylinder};
use dive_core::deco::{ceiling_bar, load, ndl_minutes, saturated_tissues};
use dive_core::environment::{Environment, WaterType};
use dive_core::gas::{best_nitrox_percent, GasMix, AIR};
use dive_core::plan::{plan_dive, Block, PlanInput, ReserveRule, SegmentKind, Stop};
use dive_core::units::*;

fn sea() -> Environment {
    Environment::default()
}

fn assert_near(actual: f64, expected: f64, tol: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{what}: got {actual}, expected {expected} ± {tol}"
    );
}

/// Round down to one decimal, the way MOD tables print (never round deeper).
fn floor1(x: f64) -> f64 {
    (x * 10.0).floor() / 10.0
}

// ---------------------------------------------------------------------------
// Pressure.
// ---------------------------------------------------------------------------

/// 10 m of salt water: 1.01325 + 10 × 0.101008495 = 2.02333 bar ("2 bar").
/// 30 m: 1.01325 + 3.03025 = 4.04350 bar = 3.99063 ATA ("4 ATA").
/// 33 fsw = 10.0584 m: 2.0027 ATA, the "33 feet per atmosphere" rule of thumb.
#[test]
fn salt_water_pressure() {
    let env = sea();
    assert_near(env.bar_per_metre(), 0.101_008_495, 1e-12, "bar per metre");
    assert_near(env.depth_to_pressure(10.0), 2.023_335, 1e-6, "10 m");
    assert_near(env.depth_to_pressure(30.0), 4.043_505, 1e-6, "30 m");
    assert_near(
        env.depth_to_pressure(30.0) / env.surface_pressure_bar,
        3.990_629,
        1e-6,
        "30 m ATA",
    );
    assert_near(
        env.depth_to_pressure(feet_to_metres(33.0)) / env.surface_pressure_bar,
        2.0027,
        1e-4,
        "33 fsw ATA",
    );
    // Fresh water is lighter: 10 m adds 0.98067 bar, not 1.0101.
    let fresh = Environment::new(0.0, WaterType::Fresh);
    assert_near(fresh.depth_to_pressure(10.0), 1.993_915, 1e-6, "fresh 10 m");
}

// ---------------------------------------------------------------------------
// Cylinders and gas use.
// ---------------------------------------------------------------------------

/// AL80: 77.4 cu ft at 3000 psi. 77.4 × 28.3168 = 2191.7 L at
/// 3000 psi = 206.84 bar, so its water volume is 2191.7 / 206.84 = 10.596 L,
/// and each cubic foot costs 3000 / 77.4 = 38.76 psi.
#[test]
fn al80_capacity() {
    let al80 = preset("al80").unwrap();
    assert_near(al80.water_volume_l, 10.596_089, 1e-6, "AL80 water volume");
    assert_near(al80.working_pressure_bar, 206.843, 1e-3, "3000 psi in bar");
    assert_near(
        litres_to_cuft(al80.rated_gas_l()),
        77.4,
        1e-9,
        "rated cu ft",
    );
    let psi_per_cuft = bar_to_psi(al80.pressure_for_l(cuft_to_litres(1.0)));
    assert_near(psi_per_cuft, 38.7597, 1e-4, "psi per cu ft");
    // 12 L steel at 232 bar holds 12 × 232 = 2784 L.
    assert_near(
        preset("12l232").unwrap().rated_gas_l(),
        2784.0,
        1e-9,
        "12 L 232 bar",
    );
}

fn al80_plan(blocks: Vec<Block>, gas: GasMix) -> PlanInput {
    PlanInput::new(
        blocks,
        gas,
        preset("al80").unwrap(),
        psi_to_bar(3000.0),
        cuft_to_litres(0.6),
    )
}

/// Imperial square dive: AL80 filled to 3000 psi, SAC 0.6 cu ft/min,
/// 10 min at 30 m (98 ft) on air.
///
/// Level segment only: 0.6 × 10 × 3.99063 ATA = 23.944 cu ft;
/// 23.944 × 38.76 psi/cu ft = 928.05 psi.
///
/// Whole dive with the defaults (descent 18 m/min, ascent 9 m/min,
/// safety stop 3 min at 5 m):
///
/// | leg              | time (min)      | mean depth | ATA     | cu ft  |
/// |------------------|-----------------|------------|---------|--------|
/// | descent 0→30 m   | 30/18 = 1.667   | 15 m       | 2.49531 | 2.4953 |
/// | bottom 30 m      | 10              | 30 m       | 3.99063 | 23.9438|
/// | ascent 30→5 m    | 25/9 = 2.778    | 17.5 m     | 2.74453 | 4.5742 |
/// | stop 5 m         | 3               | 5 m        | 1.49844 | 2.6972 |
/// | ascent 5→0 m     | 5/9 = 0.556     | 2.5 m      | 1.24922 | 0.4164 |
/// | total            | 18.0            |            |         | 34.1269|
///
/// 34.127 cu ft × 38.76 = 1322.75 psi used; surface with 1677.25 psi.
/// Rule of thirds: turn at 2000 psi; usable 2000 psi ≥ 1322.75, so the plan
/// is fine; the least start pressure that works is 1.5 × 1322.75 = 1984.1 psi.
#[test]
fn al80_square_dive_at_30m() {
    let r = plan_dive(&al80_plan(
        vec![Block {
            depth_m: 30.0,
            minutes: 10.0,
        }],
        AIR,
    ))
    .unwrap();

    let level = r
        .segments
        .iter()
        .find(|s| s.kind == SegmentKind::Level)
        .unwrap();
    assert_near(
        litres_to_cuft(level.gas_l),
        23.943_774,
        1e-6,
        "bottom cu ft",
    );
    assert_near(bar_to_psi(level.gas_bar), 928.053, 1e-3, "bottom psi");

    let legs: Vec<f64> = r.segments.iter().map(|s| litres_to_cuft(s.gas_l)).collect();
    let expected = [2.495_315, 23.943_774, 4.574_223, 2.697_189, 0.416_406];
    assert_eq!(legs.len(), expected.len());
    for (k, (got, want)) in legs.iter().zip(expected).enumerate() {
        assert_near(*got, want, 1e-6, &format!("leg {k} cu ft"));
    }
    assert_near(r.runtime_min, 18.0, 1e-9, "runtime");
    assert_near(
        litres_to_cuft(r.gas.used_l),
        34.126_906,
        1e-6,
        "total cu ft",
    );
    assert_near(bar_to_psi(r.gas.used_bar), 1322.748, 1e-3, "total psi");
    assert_near(bar_to_psi(r.gas.end_bar), 1677.252, 1e-3, "end psi");
    assert_eq!(r.gas.rule, ReserveRule::Thirds);
    assert_near(
        bar_to_psi(r.gas.turn_pressure_bar.unwrap()),
        2000.0,
        1e-6,
        "turn psi",
    );
    assert_near(
        bar_to_psi(r.gas.required_start_bar),
        1984.122,
        1e-3,
        "required start psi",
    );
    assert!(r.gas.sufficient);
}

/// Metric square dive: 12 L cylinder, SAC 20 L/min, 20 min at 18 m.
/// ATA at 18 m = (1.01325 + 18 × 0.101008495) / 1.01325 = 2.79438.
/// Bottom gas = 20 × 20 × 2.79438 = 1117.75 L = 1117.75 / 12 = 93.15 bar.
#[test]
fn metric_square_dive_at_18m() {
    let mut p = PlanInput::new(
        vec![Block {
            depth_m: 18.0,
            minutes: 20.0,
        }],
        AIR,
        Cylinder::metric("12 L", 12.0, 232.0),
        200.0,
        20.0,
    );
    p.reserve = ReserveRule::Fixed { reserve_bar: 50.0 };
    let r = plan_dive(&p).unwrap();
    let level = &r.segments[1];
    assert_eq!(level.kind, SegmentKind::Level);
    assert_near(level.gas_l, 1117.751, 1e-3, "bottom litres");
    assert_near(level.gas_bar, 93.146, 1e-3, "bottom bar");
    // Fixed 50 bar reserve: need used + 50 bar to start.
    assert_near(
        r.gas.required_start_bar,
        r.gas.used_bar + 50.0,
        1e-9,
        "required start",
    );
}

// ---------------------------------------------------------------------------
// Maximum operating depth and best mix.
// ---------------------------------------------------------------------------

/// MOD = (ppO2 / FO2 − surface) / bar-per-metre.
///
/// EAN32 at 1.4: 1.4 / 0.32 = 4.375 bar → (4.375 − 1.01325) / 0.101008 = 33.28 m
/// (109.2 ft); tables print 33.2 m / 109 ft after rounding down.
/// EAN36 at 1.4: 3.8889 bar → 28.47 m (93.4 ft). Note: with this salt-water
/// density this is 28.47 m, not 28.6 m; the "≈ 29 m / 95 ft" in agency tables
/// comes from the 10 m-per-bar and 33 ft-per-atm approximations.
/// Air (20.9 %) at 1.4: 6.6986 bar → 56.29 m. EAN32 at 1.6: 39.47 m.
#[test]
fn maximum_operating_depths() {
    let env = sea();
    let ean32 = GasMix::nitrox(32.0).unwrap();
    let ean36 = GasMix::nitrox(36.0).unwrap();

    let m32 = ean32.mod_m(1.4, &env);
    assert_near(m32, 33.281_854, 1e-5, "EAN32 MOD");
    assert_eq!(floor1(m32), 33.2);
    assert_eq!(metres_to_feet(m32).floor(), 109.0);

    let m36 = ean36.mod_m(1.4, &env);
    assert_near(m36, 28.469_278, 1e-5, "EAN36 MOD");
    assert_eq!(floor1(m36), 28.4);
    assert_eq!(metres_to_feet(m36).floor(), 93.0);

    assert_near(AIR.mod_m(1.4, &env), 56.285_509, 1e-5, "air MOD 1.4");
    assert_near(ean32.mod_m(1.6, &env), 39.469_453, 1e-5, "EAN32 MOD 1.6");
    assert_near(ean36.mod_m(1.6, &env), 33.969_365, 1e-5, "EAN36 MOD 1.6");
}

/// Best mix for 30 m at 1.4: 1.4 / 4.0435 bar = 34.6 % → EAN34 (round down).
/// For 40 m: 1.4 / 5.0536 = 27.7 % → EAN27. For 18 m: 1.4 / 2.8313 = 49.4 % → EAN49.
#[test]
fn best_mix() {
    let env = sea();
    assert_eq!(best_nitrox_percent(30.0, 1.4, &env), 34.0);
    assert_eq!(best_nitrox_percent(40.0, 1.4, &env), 27.0);
    assert_eq!(best_nitrox_percent(18.0, 1.4, &env), 49.0);
}

// ---------------------------------------------------------------------------
// Solo bailout.
// ---------------------------------------------------------------------------

/// From 30 m with SAC 0.6 cu ft/min doubled to 1.2 when stressed:
/// 1 min sorting the problem at 30 m: 1.2 × 3.99063 = 4.7888 cu ft
/// ascent 30→5 m, 2.778 min at 2.74453 ATA: 9.1484 cu ft
/// stop 3 min at 5 m, 1.49844 ATA: 5.3944 cu ft
/// ascent 5→0 m, 0.556 min at 1.24922 ATA: 0.8328 cu ft
/// total 20.164 cu ft: an AL19 is too small, an AL30 is the smallest pony.
#[test]
fn bailout_from_30m() {
    let r = plan_dive(&al80_plan(
        vec![Block {
            depth_m: 30.0,
            minutes: 10.0,
        }],
        AIR,
    ))
    .unwrap();
    assert_near(
        litres_to_cuft(r.bailout.stressed_sac_l_min),
        1.2,
        1e-12,
        "stressed SAC",
    );
    assert_near(
        litres_to_cuft(r.bailout.required_l),
        20.164_390,
        1e-6,
        "bailout cu ft",
    );
    assert!(r
        .bailout
        .recommended_pony
        .as_deref()
        .unwrap()
        .starts_with("AL30"));
}

// ---------------------------------------------------------------------------
// No-decompression limits against published tables.
// ---------------------------------------------------------------------------

/// The table-style limit, the same way the TypeScript validation computes it
/// (`packages/engine/src/ndl.ts::maxBottomTime`): minutes from leaving the
/// surface to leaving the bottom, descent included. Returns (limit, descent);
/// limit is infinite when unlimited.
fn max_bottom_time(
    depth_m: f64,
    gas: &GasMix,
    env: &Environment,
    descent_rate: f64,
    gf_high: f64,
) -> (f64, f64) {
    let surface = env.surface_pressure_bar;
    let start = saturated_tissues(surface);
    let descent = depth_m / descent_rate;
    let descend_for = |t: f64| {
        load(
            &start,
            surface,
            env.depth_to_pressure(descent_rate * t),
            t,
            gas,
        )
    };
    let at_bottom = ndl_minutes(
        &descend_for(descent),
        env.depth_to_pressure(depth_m),
        gas,
        gf_high,
        surface,
    );
    match at_bottom {
        None => (f64::INFINITY, descent),
        Some(m) if m > 0.0 => (descent + m, descent),
        Some(_) => {
            // Over the limit before reaching the bottom: bisect inside the descent.
            let (mut low, mut high) = (0.0, descent);
            while high - low > 1.0 / 600.0 {
                let mid = (low + high) / 2.0;
                if ceiling_bar(&descend_for(mid), gf_high) > surface {
                    high = mid;
                } else {
                    low = mid;
                }
            }
            (low, descent)
        }
    }
}

/// Dugong checks the ceiling at whole minutes of runtime during the descent,
/// then every whole minute at the bottom, and reports one minute less than the
/// first check over the limit (port of `dugongRounding` in
/// packages/engine/validation/compare.ts).
fn dugong_rounding(crossing: f64, descent: f64) -> f64 {
    if !crossing.is_finite() {
        return crossing;
    }
    let first_whole_minute_over = crossing.floor() + 1.0;
    let first_check_over = if first_whole_minute_over <= descent {
        first_whole_minute_over
    } else if crossing < descent {
        descent
    } else {
        descent + (crossing - descent).floor() + 1.0
    };
    (first_check_over + 1e-9).floor() - 1.0
}

/// Dugong Gas Planner (scuba-physics, MIT), an independent Bühlmann ZH-L16C
/// implementation. Published no-deco tests at commit a1db02a, descent
/// 20 m/min, air. Columns: depth m, Dugong's printed limit, and the exact
/// limit the TypeScript engine computes (docs/validation.md), which this
/// Rust port must reproduce.
/// (depth m, Dugong's printed limit, exact limit from the TypeScript engine).
type DugongRow = (f64, f64, f64);

const DUGONG: &[(&str, WaterType, f64, &[DugongRow])] = &[
    (
        "salt GF 100",
        WaterType::Salt,
        1.0,
        &[
            (10.0, 403.0, 403.70),
            (12.0, 173.0, 174.26),
            (15.0, 87.0, 88.17),
            (18.0, 57.0, 58.61),
            (21.0, 40.0, 40.26),
            (24.0, 28.0, 28.66),
            (27.0, 21.0, 21.55),
            (30.0, 16.0, 16.87),
            (33.0, 13.0, 14.13),
            (36.0, 10.0, 11.74),
            (39.0, 9.0, 10.10),
            (42.0, 8.0, 8.98),
            (100.0, 5.0, 5.01),
        ],
    ),
    (
        "fresh GF 100",
        WaterType::Fresh,
        1.0,
        &[
            (10.0, 473.0, 473.94),
            (12.0, 195.0, 196.42),
            (15.0, 94.0, 95.04),
            (18.0, 61.0, 62.87),
            (21.0, 43.0, 43.16),
            (24.0, 30.0, 30.81),
            (27.0, 23.0, 23.47),
            (30.0, 17.0, 17.98),
            (33.0, 14.0, 14.91),
            (36.0, 11.0, 12.53),
            (39.0, 9.0, 10.67),
            (42.0, 9.0, 9.43),
            (100.0, 5.0, 5.09),
        ],
    ),
    (
        "fresh GF 40/85",
        WaterType::Fresh,
        0.85,
        &[
            (10.0, 268.0, 269.08),
            (12.0, 134.0, 135.27),
            (15.0, 72.0, 72.82),
            (18.0, 45.0, 46.07),
            (21.0, 30.0, 30.81),
            (24.0, 21.0, 22.09),
            (27.0, 16.0, 16.71),
            (30.0, 13.0, 13.67),
            (33.0, 10.0, 11.05),
            (36.0, 8.0, 9.46),
            (39.0, 7.0, 8.38),
            (42.0, 7.0, 7.59),
            (100.0, 4.0, 4.71),
        ],
    ),
];

#[test]
fn ndl_matches_dugong_buhlmann_tables() {
    for (variant, water, gf, rows) in DUGONG {
        let env = Environment::new(0.0, *water);
        for &(depth, published, ts_exact) in *rows {
            let (exact, descent) = max_bottom_time(depth, &AIR, &env, 20.0, *gf);
            // Same model, same arithmetic: agrees with the TypeScript engine to
            // the 2 decimals printed in docs/validation.md.
            assert_near(
                exact,
                ts_exact,
                0.006,
                &format!("{variant} {depth} m exact"),
            );
            assert_eq!(
                dugong_rounding(exact, descent),
                published,
                "{variant} {depth} m: exact {exact:.2} does not round to Dugong's {published}"
            );
        }
    }
}

/// The two depths every diver knows. Air, salt water, GF 100, descent
/// 20 m/min: 18 m ≈ 58.6 min and 30 m ≈ 16.9 min, inside the published
/// Bühlmann range (Dugong 57 / 16) and below the U.S. Navy Rev 7 values
/// (60 fsw: 63 min, 100 fsw: 25 min) as Bühlmann is expected to be.
/// Counted from arrival at the bottom (what `plan_dive` reports as NDL on
/// arrival), 30 m is about 1.5 min shorter.
#[test]
fn air_ndl_at_18_and_30_m() {
    let env = sea();
    let (ndl18, _) = max_bottom_time(18.0, &AIR, &env, 20.0, 1.0);
    let (ndl30, _) = max_bottom_time(30.0, &AIR, &env, 20.0, 1.0);
    assert!((57.0..=60.0).contains(&ndl18), "18 m: {ndl18}");
    assert!((16.0..=18.0).contains(&ndl30), "30 m: {ndl30}");
    assert!(ndl18 < 63.0 && ndl30 < 25.0);

    // Through the planner: GF 100, the same 20 m/min descent.
    let mut p = al80_plan(
        vec![Block {
            depth_m: 30.0,
            minutes: 1.0,
        }],
        AIR,
    );
    p.gf_high = 1.0;
    p.descent_rate_m_min = 20.0;
    let r = plan_dive(&p).unwrap();
    let on_arrival = r.segments[1].ndl_min.unwrap();
    assert_near(
        on_arrival + 1.5,
        ndl30,
        1e-9,
        "planner NDL on arrival + descent",
    );
}

/// U.S. Navy Diving Manual Rev 7, Table 9-7 (descent 75 fsw/min): Bühlmann
/// GF 100 is documented to be more conservative than the Navy from 45 to
/// 140 fsw, and within 3 minutes from 150 to 190 fsw.
#[test]
fn ndl_relation_to_us_navy_rev7() {
    let env = sea();
    let rate = feet_to_metres(75.0);
    let navy: &[(f64, f64)] = &[
        (45.0, 125.0),
        (50.0, 92.0),
        (60.0, 63.0),
        (70.0, 48.0),
        (80.0, 39.0),
        (90.0, 33.0),
        (100.0, 25.0),
        (110.0, 20.0),
        (120.0, 15.0),
        (130.0, 12.0),
        (140.0, 10.0),
        (150.0, 8.0),
        (160.0, 7.0),
        (170.0, 6.0),
        (180.0, 6.0),
        (190.0, 5.0),
    ];
    for &(fsw, published) in navy {
        let (ours, _) = max_bottom_time(feet_to_metres(fsw), &AIR, &env, rate, 1.0);
        if fsw <= 140.0 {
            assert!(
                ours < published,
                "{fsw} fsw: ours {ours:.1} ≥ Navy {published}"
            );
        } else {
            assert!((ours - published).abs() < 3.0, "{fsw} fsw: ours {ours:.1}");
        }
    }
    // 10-20 fsw: unlimited for both.
    for fsw in [10.0, 15.0, 20.0] {
        let (ours, _) = max_bottom_time(feet_to_metres(fsw), &AIR, &env, rate, 1.0);
        assert!(ours.is_infinite(), "{fsw} fsw: {ours}");
    }
}

/// Huggins (1992): six tables at 100 fsw span 8 to 25 min; GF 100 falls inside.
/// PADI RDP: 50 ft 80 min, 60 ft 55 min; the planner's default GF 85 is
/// more conservative than both (descent 60 ft/min).
#[test]
fn ndl_against_huggins_and_padi() {
    let env = sea();
    let rate = feet_to_metres(60.0);
    let (at100, _) = max_bottom_time(feet_to_metres(100.0), &AIR, &env, rate, 1.0);
    assert!((8.0..=25.0).contains(&at100), "{at100}");
    for (ft, rdp) in [(50.0, 80.0), (60.0, 55.0)] {
        let (gf85, _) = max_bottom_time(feet_to_metres(ft), &AIR, &env, rate, 0.85);
        assert!(gf85 < rdp, "{ft} ft: GF 85 {gf85:.1} ≥ RDP {rdp}");
    }
}

/// Nitrox buys bottom time: at 30 m, GF 100, EAN32 roughly doubles the air
/// limit (≈ 17 → ≈ 30+ min), the reason recreational nitrox exists.
#[test]
fn ean32_extends_ndl_at_30m() {
    let env = sea();
    let (air, _) = max_bottom_time(30.0, &AIR, &env, 20.0, 1.0);
    let (ean32, _) = max_bottom_time(30.0, &GasMix::nitrox(32.0).unwrap(), &env, 20.0, 1.0);
    assert!(ean32 > air * 1.6, "air {air:.1}, EAN32 {ean32:.1}");
}

/// Safety-stop config is honoured in the reference dive above.
#[test]
fn default_safety_stop_is_three_minutes_at_five_metres() {
    let p = al80_plan(
        vec![Block {
            depth_m: 30.0,
            minutes: 10.0,
        }],
        AIR,
    );
    assert_eq!(
        p.safety_stop,
        Some(Stop {
            depth_m: 5.0,
            minutes: 3.0
        })
    );
}
