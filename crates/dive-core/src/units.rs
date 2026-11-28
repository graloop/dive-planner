//! Unit conversions. The engine works in metres, bar and litres.

pub const BAR_PER_PSI: f64 = 0.068_947_572_93;
pub const PSI_PER_BAR: f64 = 1.0 / BAR_PER_PSI;
pub const LITRES_PER_CUBIC_FOOT: f64 = 28.316_846_592;
pub const METRES_PER_FOOT: f64 = 0.3048;

pub fn psi_to_bar(psi: f64) -> f64 {
    psi * BAR_PER_PSI
}
pub fn bar_to_psi(bar: f64) -> f64 {
    bar * PSI_PER_BAR
}
pub fn cuft_to_litres(cuft: f64) -> f64 {
    cuft * LITRES_PER_CUBIC_FOOT
}
pub fn litres_to_cuft(litres: f64) -> f64 {
    litres / LITRES_PER_CUBIC_FOOT
}
pub fn feet_to_metres(ft: f64) -> f64 {
    ft * METRES_PER_FOOT
}
pub fn metres_to_feet(m: f64) -> f64 {
    m / METRES_PER_FOOT
}

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DepthUnit {
    #[default]
    M,
    Ft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PressureUnit {
    #[default]
    Bar,
    Psi,
}

/// Units the engine uses when it writes human-readable messages (warnings).
/// Numbers in results stay SI regardless.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DisplayUnits {
    #[serde(default)]
    pub depth: DepthUnit,
    #[serde(default)]
    pub pressure: PressureUnit,
}

impl DisplayUnits {
    pub const METRIC: Self = Self {
        depth: DepthUnit::M,
        pressure: PressureUnit::Bar,
    };
    pub const IMPERIAL: Self = Self {
        depth: DepthUnit::Ft,
        pressure: PressureUnit::Psi,
    };

    /// "30 m" or "98 ft", rounded to whole units.
    pub fn depth(&self, m: f64) -> String {
        match self.depth {
            DepthUnit::M => format!("{m:.0} m"),
            DepthUnit::Ft => format!("{:.0} ft", metres_to_feet(m)),
        }
    }

    /// "33.2 m" or "109 ft": a tenth of a metre, whole feet.
    pub fn depth_precise(&self, m: f64) -> String {
        match self.depth {
            DepthUnit::M => format!("{m:.1} m"),
            DepthUnit::Ft => format!("{:.0} ft", metres_to_feet(m)),
        }
    }

    /// "200 bar" or "2901 psi".
    pub fn pressure(&self, bar: f64) -> String {
        match self.pressure {
            PressureUnit::Bar => format!("{bar:.0} bar"),
            PressureUnit::Psi => format!("{:.0} psi", bar_to_psi(bar)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        assert!((bar_to_psi(psi_to_bar(3000.0)) - 3000.0).abs() < 1e-9);
        assert!((litres_to_cuft(cuft_to_litres(80.0)) - 80.0).abs() < 1e-9);
        assert!((metres_to_feet(30.0) - 98.425).abs() < 1e-3);
        assert!((bar_to_psi(200.0) - 2900.75).abs() < 0.01);
    }

    #[test]
    fn display_units() {
        assert_eq!(DisplayUnits::IMPERIAL.depth(30.0), "98 ft");
        assert_eq!(DisplayUnits::METRIC.depth_precise(33.28), "33.3 m");
        assert_eq!(
            DisplayUnits::IMPERIAL.pressure(psi_to_bar(3000.0)),
            "3000 psi"
        );
        assert_eq!(DisplayUnits::METRIC.pressure(200.0), "200 bar");
    }
}
