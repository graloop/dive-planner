//! Bühlmann ZH-L16C tissue model with gradient factors, used here to check
//! that a plan stays within no-decompression limits. Port of the TypeScript
//! engine in `packages/engine`, which is validated against published tables.

use crate::gas::{GasMix, AIR};

/// Water vapour pressure in the lungs at 37 °C, as used by Bühlmann.
pub const WATER_VAPOUR_PRESSURE_BAR: f64 = 0.0627;

#[derive(Debug, Clone, Copy)]
pub struct Compartment {
    pub n2_half_time: f64,
    pub n2_a: f64,
    pub n2_b: f64,
    pub he_half_time: f64,
    pub he_a: f64,
    pub he_b: f64,
}

const fn row(
    n2_half_time: f64,
    n2_a: f64,
    n2_b: f64,
    he_half_time: f64,
    he_a: f64,
    he_b: f64,
) -> Compartment {
    Compartment {
        n2_half_time,
        n2_a,
        n2_b,
        he_half_time,
        he_a,
        he_b,
    }
}

/// ZH-L16C (compartment 1 uses the 1b half-time of 5 min).
pub const ZHL16C: [Compartment; 16] = [
    row(5.0, 1.1696, 0.5578, 1.88, 1.6189, 0.477),
    row(8.0, 1.0, 0.6514, 3.02, 1.383, 0.5747),
    row(12.5, 0.8618, 0.7222, 4.72, 1.1919, 0.6527),
    row(18.5, 0.7562, 0.7825, 6.99, 1.0458, 0.7223),
    row(27.0, 0.62, 0.8126, 10.21, 0.922, 0.7582),
    row(38.3, 0.5043, 0.8434, 14.48, 0.8205, 0.7957),
    row(54.3, 0.441, 0.8693, 20.53, 0.7305, 0.8279),
    row(77.0, 0.4, 0.891, 29.11, 0.6502, 0.8553),
    row(109.0, 0.375, 0.9092, 41.2, 0.595, 0.8757),
    row(146.0, 0.35, 0.9222, 55.19, 0.5545, 0.8903),
    row(187.0, 0.3295, 0.9319, 70.69, 0.5333, 0.8997),
    row(239.0, 0.3065, 0.9403, 90.34, 0.5189, 0.9073),
    row(305.0, 0.2835, 0.9477, 115.29, 0.5181, 0.9122),
    row(390.0, 0.261, 0.9544, 147.42, 0.5176, 0.9171),
    row(498.0, 0.248, 0.9602, 188.24, 0.5172, 0.9217),
    row(635.0, 0.2327, 0.9653, 240.03, 0.5119, 0.9267),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TissueLoad {
    pub n2: f64,
    pub he: f64,
}

pub type Tissues = [TissueLoad; 16];

/// A diver who has been breathing air at the surface for a long time.
pub fn saturated_tissues(surface_bar: f64) -> Tissues {
    let n2 = (surface_bar - WATER_VAPOUR_PRESSURE_BAR) * AIR.n2();
    [TissueLoad { n2, he: 0.0 }; 16]
}

/// Schreiner equation (Haldane when `rate` is 0).
pub fn schreiner(p_tissue: f64, p_inspired: f64, rate: f64, t: f64, half_time: f64) -> f64 {
    let k = std::f64::consts::LN_2 / half_time;
    p_inspired + rate * (t - 1.0 / k) - (p_inspired - p_tissue - rate / k) * (-k * t).exp()
}

/// Tissue loads after moving linearly from `start_bar` to `end_bar` over `minutes`.
pub fn load(
    tissues: &Tissues,
    start_bar: f64,
    end_bar: f64,
    minutes: f64,
    gas: &GasMix,
) -> Tissues {
    if minutes <= 0.0 {
        return *tissues;
    }
    let inspired = start_bar - WATER_VAPOUR_PRESSURE_BAR;
    let rate = (end_bar - start_bar) / minutes;
    let mut out = *tissues;
    for (i, c) in ZHL16C.iter().enumerate() {
        out[i].n2 = schreiner(
            tissues[i].n2,
            inspired * gas.n2(),
            rate * gas.n2(),
            minutes,
            c.n2_half_time,
        );
        out[i].he = schreiner(
            tissues[i].he,
            inspired * gas.he,
            rate * gas.he,
            minutes,
            c.he_half_time,
        );
    }
    out
}

fn coefficients(l: &TissueLoad, c: &Compartment) -> (f64, f64) {
    let total = l.n2 + l.he;
    if total <= 0.0 {
        return (c.n2_a, c.n2_b);
    }
    (
        (c.n2_a * l.n2 + c.he_a * l.he) / total,
        (c.n2_b * l.n2 + c.he_b * l.he) / total,
    )
}

/// Highest tolerated ambient pressure (bar) over all compartments at a gradient factor.
pub fn ceiling_bar(tissues: &Tissues, gf: f64) -> f64 {
    tissues
        .iter()
        .zip(ZHL16C.iter())
        .map(|(l, c)| {
            let (a, b) = coefficients(l, c);
            (l.n2 + l.he - a * gf) / (gf / b - gf + 1.0)
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

/// Surfacing GF: how close the tissues would be to their raw M-values on surfacing (0..1+).
pub fn surfacing_gf(tissues: &Tissues, surface_bar: f64) -> f64 {
    tissues
        .iter()
        .zip(ZHL16C.iter())
        .map(|(l, c)| {
            let (a, b) = coefficients(l, c);
            let m = a + surface_bar / b;
            (l.n2 + l.he - surface_bar) / (m - surface_bar)
        })
        .fold(0.0, f64::max)
}

const MAX_SEARCH_MIN: f64 = 7.0 * 24.0 * 60.0;

/// Minutes the diver can still stay at `depth_bar` before the ceiling (at
/// `gf_high`) rises above the surface. `None` means unlimited.
/// Exact NDL when neither the gas nor the tissues hold helium. Each
/// compartment's a and b are then fixed, so the surfacing limit is a fixed
/// tissue pressure and the Haldane equation can be solved for time directly.
fn ndl_nitrogen_closed_form(
    tissues: &Tissues,
    depth_bar: f64,
    gas: &GasMix,
    gf: f64,
    surface_bar: f64,
) -> Option<f64> {
    let inspired = (depth_bar - WATER_VAPOUR_PRESSURE_BAR) * gas.n2();
    let mut ndl: Option<f64> = None;
    for (load, c) in tissues.iter().zip(ZHL16C.iter()) {
        // Highest tissue pressure whose tolerated ambient pressure is still the surface.
        let limit = surface_bar * (gf / c.n2_b - gf + 1.0) + c.n2_a * gf;
        if load.n2 > limit {
            return Some(0.0);
        }
        if inspired <= limit {
            continue; // this compartment never reaches its limit at this depth
        }
        let k = std::f64::consts::LN_2 / c.n2_half_time;
        let t = -((limit - inspired) / (load.n2 - inspired)).ln() / k;
        ndl = Some(ndl.map_or(t, |m: f64| m.min(t)));
    }
    ndl
}

pub fn ndl_minutes(
    tissues: &Tissues,
    depth_bar: f64,
    gas: &GasMix,
    gf_high: f64,
    surface_bar: f64,
) -> Option<f64> {
    let over =
        |t: f64| ceiling_bar(&load(tissues, depth_bar, depth_bar, t, gas), gf_high) > surface_bar;
    if over(0.0) {
        return Some(0.0);
    }
    let nitrogen_only = gas.he == 0.0 && tissues.iter().all(|l| l.he == 0.0);
    if nitrogen_only {
        return ndl_nitrogen_closed_form(tissues, depth_bar, gas, gf_high, surface_bar);
    }
    let (mut low, mut high) = (0.0, 1.0);
    while !over(high) {
        if high >= MAX_SEARCH_MIN {
            return None;
        }
        low = high;
        high += 1.0;
    }
    while high - low > 1.0 / 600.0 {
        let mid = (low + high) / 2.0;
        if over(mid) {
            high = mid;
        } else {
            low = mid;
        }
    }
    Some(low)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::environment::Environment;

    /// Reference values from the TypeScript engine's validation against
    /// Dugong scuba-physics: air, salt water, sea level, GF 100, NDL at depth
    /// counted from arrival at the bottom with instant descent is close to
    /// the published table values (30 m ≈ 16-17 min, 18 m ≈ 51-58 min).
    #[test]
    fn ndl_air_is_in_published_range() {
        let env = Environment::default();
        let s = env.surface_pressure_bar;
        let t = saturated_tissues(s);
        let ndl30 = ndl_minutes(&t, env.depth_to_pressure(30.0), &AIR, 1.0, s).unwrap();
        assert!((15.0..=20.0).contains(&ndl30), "{ndl30}");
        let ndl18 = ndl_minutes(&t, env.depth_to_pressure(18.0), &AIR, 1.0, s).unwrap();
        assert!((48.0..=62.0).contains(&ndl18), "{ndl18}");
        // Shallow enough: unlimited.
        assert!(ndl_minutes(&t, env.depth_to_pressure(5.0), &AIR, 1.0, s).is_none());
    }

    #[test]
    fn lower_gf_and_deeper_are_shorter() {
        let env = Environment::default();
        let s = env.surface_pressure_bar;
        let t = saturated_tissues(s);
        let p = env.depth_to_pressure(25.0);
        let a = ndl_minutes(&t, p, &AIR, 1.0, s).unwrap();
        let b = ndl_minutes(&t, p, &AIR, 0.85, s).unwrap();
        let c = ndl_minutes(&t, env.depth_to_pressure(35.0), &AIR, 1.0, s).unwrap();
        assert!(b < a && c < a);
    }

    #[test]
    fn nitrox_extends_ndl() {
        let env = Environment::default();
        let s = env.surface_pressure_bar;
        let t = saturated_tissues(s);
        let p = env.depth_to_pressure(30.0);
        let air = ndl_minutes(&t, p, &AIR, 0.85, s).unwrap();
        let ean32 = ndl_minutes(&t, p, &GasMix::nitrox(32.0).unwrap(), 0.85, s).unwrap();
        assert!(ean32 > air + 5.0);
    }

    #[test]
    fn closed_form_matches_bisection() {
        let env = Environment::default();
        let s = env.surface_pressure_bar;
        // Pre-load the tissues with a dive so compartments start unequal.
        let start = load(
            &saturated_tissues(s),
            s,
            env.depth_to_pressure(25.0),
            15.0,
            &AIR,
        );
        for gas in [
            AIR,
            GasMix::nitrox(32.0).unwrap(),
            GasMix::nitrox(36.0).unwrap(),
        ] {
            for depth in [9.0, 12.0, 18.0, 24.0, 30.0, 40.0, 50.0] {
                for gf in [0.7, 0.85, 1.0] {
                    let p = env.depth_to_pressure(depth);
                    let exact = ndl_nitrogen_closed_form(&start, p, &gas, gf, s);
                    // Brute force: bisection on the ceiling, as for helium mixes.
                    let over = |t: f64| ceiling_bar(&load(&start, p, p, t, &gas), gf) > s;
                    let scanned = if over(0.0) {
                        Some(0.0)
                    } else if !over(MAX_SEARCH_MIN) {
                        None
                    } else {
                        let (mut lo, mut hi) = (0.0, MAX_SEARCH_MIN);
                        while hi - lo > 1e-6 {
                            let mid = (lo + hi) / 2.0;
                            if over(mid) {
                                hi = mid
                            } else {
                                lo = mid
                            }
                        }
                        Some(lo)
                    };
                    match (exact, scanned) {
                        (None, None) => {}
                        (Some(a), Some(b)) => {
                            assert!((a - b).abs() < 1e-4, "{depth} m gf {gf}: {a} vs {b}")
                        }
                        other => panic!("{depth} m gf {gf}: {other:?}"),
                    }
                }
            }
        }
    }
}
