//! Cylinders: internal (water) volume and rated working pressure.
//! Gas held = water volume × pressure (ideal gas).

use serde::{Deserialize, Serialize};

use crate::units::{cuft_to_litres, psi_to_bar};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cylinder {
    pub name: String,
    pub water_volume_l: f64,
    pub working_pressure_bar: f64,
}

impl Cylinder {
    pub fn metric(name: &str, water_volume_l: f64, working_pressure_bar: f64) -> Self {
        Self {
            name: name.into(),
            water_volume_l,
            working_pressure_bar,
        }
    }

    /// Imperial cylinders are sold by the gas they hold at working pressure
    /// (an AL80 holds 77.4 cu ft at 3000 psi).
    pub fn imperial(name: &str, rated_cuft: f64, working_psi: f64) -> Self {
        let working_pressure_bar = psi_to_bar(working_psi);
        Self {
            name: name.into(),
            water_volume_l: cuft_to_litres(rated_cuft) / working_pressure_bar,
            working_pressure_bar,
        }
    }

    /// Free gas (litres at surface pressure) held at a gauge pressure.
    pub fn gas_l(&self, pressure_bar: f64) -> f64 {
        self.water_volume_l * pressure_bar
    }

    /// Pressure drop when `volume_l` of free gas leaves the cylinder.
    pub fn pressure_for_l(&self, volume_l: f64) -> f64 {
        volume_l / self.water_volume_l
    }

    pub fn rated_gas_l(&self) -> f64 {
        self.gas_l(self.working_pressure_bar)
    }
}

/// (id, constructor) pairs so callers can look presets up by a short id.
pub fn presets() -> Vec<(&'static str, Cylinder)> {
    vec![
        (
            "al40",
            Cylinder::imperial("AL40 (40 cu ft, 3000 psi)", 40.0, 3000.0),
        ),
        (
            "al63",
            Cylinder::imperial("AL63 (63 cu ft, 3000 psi)", 63.0, 3000.0),
        ),
        (
            "al80",
            Cylinder::imperial("AL80 (77.4 cu ft, 3000 psi)", 77.4, 3000.0),
        ),
        (
            "hp80",
            Cylinder::imperial("HP80 (80 cu ft, 3442 psi)", 80.0, 3442.0),
        ),
        (
            "hp100",
            Cylinder::imperial("HP100 (100 cu ft, 3442 psi)", 100.0, 3442.0),
        ),
        (
            "hp120",
            Cylinder::imperial("HP120 (120 cu ft, 3442 psi)", 120.0, 3442.0),
        ),
        (
            "lp85",
            Cylinder::imperial("LP85 (85 cu ft, 2640 psi)", 85.0, 2640.0),
        ),
        (
            "lp95",
            Cylinder::imperial("LP95 (95 cu ft, 2640 psi)", 95.0, 2640.0),
        ),
        (
            "d-hp100",
            Cylinder::imperial("Double HP100 (200 cu ft, 3442 psi)", 200.0, 3442.0),
        ),
        (
            "d-lp85",
            Cylinder::imperial("Double LP85 (170 cu ft, 2640 psi)", 170.0, 2640.0),
        ),
        ("10l232", Cylinder::metric("10 L, 232 bar", 10.0, 232.0)),
        ("12l232", Cylinder::metric("12 L, 232 bar", 12.0, 232.0)),
        ("12l300", Cylinder::metric("12 L, 300 bar", 12.0, 300.0)),
        ("15l232", Cylinder::metric("15 L, 232 bar", 15.0, 232.0)),
        (
            "d12l232",
            Cylinder::metric("Twin 12 L, 232 bar", 24.0, 232.0),
        ),
    ]
}

/// Common pony / bailout cylinders for solo diving, smallest first.
pub fn pony_presets() -> Vec<(&'static str, Cylinder)> {
    vec![
        (
            "al13",
            Cylinder::imperial("AL13 pony (13 cu ft, 3000 psi)", 13.0, 3000.0),
        ),
        (
            "al19",
            Cylinder::imperial("AL19 pony (19 cu ft, 3000 psi)", 19.0, 3000.0),
        ),
        (
            "al30",
            Cylinder::imperial("AL30 pony (30 cu ft, 3000 psi)", 30.0, 3000.0),
        ),
        (
            "al40",
            Cylinder::imperial("AL40 (40 cu ft, 3000 psi)", 40.0, 3000.0),
        ),
        (
            "al63",
            Cylinder::imperial("AL63 (63 cu ft, 3000 psi)", 63.0, 3000.0),
        ),
        (
            "al80",
            Cylinder::imperial("AL80 (77.4 cu ft, 3000 psi)", 77.4, 3000.0),
        ),
    ]
}

/// Ids of [`presets`], for documentation and UIs.
pub const CYLINDER_PRESETS: &[&str] = &[
    "al40", "al63", "al80", "hp80", "hp100", "hp120", "lp85", "lp95", "d-hp100", "d-lp85",
    "10l232", "12l232", "12l300", "15l232", "d12l232",
];

pub fn preset(id: &str) -> Option<Cylinder> {
    let id = id.trim().to_ascii_lowercase();
    presets()
        .into_iter()
        .chain(pony_presets())
        .find(|(k, _)| *k == id)
        .map(|(_, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::units::{bar_to_psi, litres_to_cuft};

    #[test]
    fn al80_full_holds_77_4_cuft() {
        let al80 = preset("AL80").unwrap();
        let full = al80.gas_l(al80.working_pressure_bar);
        assert!((litres_to_cuft(full) - 77.4).abs() < 1e-9);
        // ~38.7 psi per cu ft
        let psi_per_cuft = bar_to_psi(al80.pressure_for_l(crate::units::cuft_to_litres(1.0)));
        assert!((psi_per_cuft - 3000.0 / 77.4).abs() < 1e-6);
    }

    #[test]
    fn preset_ids_all_resolve() {
        for id in CYLINDER_PRESETS {
            assert!(preset(id).is_some(), "{id}");
        }
    }
}
