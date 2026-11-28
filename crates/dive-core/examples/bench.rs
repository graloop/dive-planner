//! Rough timing of the planner: `cargo run --release -p dive-core --example bench`.
use std::time::Instant;

use dive_core::cylinder::preset;
use dive_core::deco::{ndl_minutes, saturated_tissues};
use dive_core::{plan_dive, Block, Environment, GasMix, PlanInput};

fn main() {
    let env = Environment::default();
    let s = env.surface_pressure_bar;
    let t = saturated_tissues(s);
    let air = GasMix::parse("air").unwrap();

    let n = 2_000;
    let start = Instant::now();
    let mut acc = 0.0;
    for i in 0..n {
        let depth = 10.0 + (i % 40) as f64;
        acc += ndl_minutes(&t, env.depth_to_pressure(depth), &air, 0.85, s).unwrap_or(0.0);
    }
    let per = start.elapsed() / n;
    println!("ndl_minutes: {per:?} per call (checksum {acc:.1})");

    let input = PlanInput::new(
        vec![
            Block {
                depth_m: 30.0,
                minutes: 10.0,
            },
            Block {
                depth_m: 18.0,
                minutes: 15.0,
            },
            Block {
                depth_m: 12.0,
                minutes: 10.0,
            },
        ],
        GasMix::parse("ean32").unwrap(),
        preset("al80").unwrap(),
        207.0,
        17.0,
    );
    let n = 2_000;
    let start = Instant::now();
    for _ in 0..n {
        std::hint::black_box(plan_dive(std::hint::black_box(&input)).unwrap());
    }
    println!("plan_dive (3 blocks): {:?} per call", start.elapsed() / n);
}
