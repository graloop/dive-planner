//! How depth turns into pressure. Depths in metres, pressures in bar absolute.

use serde::{Deserialize, Serialize};

pub const STANDARD_GRAVITY: f64 = 9.80665;
pub const SEA_LEVEL_PRESSURE_BAR: f64 = 1.01325;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WaterType {
    #[default]
    Salt,
    /// EN 13319 (1020 kg/m³), what many dive computers use to display depth.
    En13319,
    Fresh,
}

impl WaterType {
    pub fn density_kg_m3(self) -> f64 {
        match self {
            WaterType::Salt => 1030.0,
            WaterType::En13319 => 1020.0,
            WaterType::Fresh => 1000.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Environment {
    pub surface_pressure_bar: f64,
    pub water: WaterType,
}

impl Default for Environment {
    fn default() -> Self {
        Self::new(0.0, WaterType::Salt)
    }
}

impl Environment {
    /// `altitude_m` is clamped to the range the barometric formula is valid for.
    pub fn new(altitude_m: f64, water: WaterType) -> Self {
        Self {
            surface_pressure_bar: surface_pressure_at_altitude(altitude_m),
            water,
        }
    }

    pub fn bar_per_metre(&self) -> f64 {
        self.water.density_kg_m3() * STANDARD_GRAVITY / 100_000.0
    }

    pub fn depth_to_pressure(&self, depth_m: f64) -> f64 {
        self.surface_pressure_bar + depth_m * self.bar_per_metre()
    }

    pub fn pressure_to_depth(&self, pressure_bar: f64) -> f64 {
        (pressure_bar - self.surface_pressure_bar) / self.bar_per_metre()
    }
}

/// International Standard Atmosphere, troposphere.
pub fn surface_pressure_at_altitude(altitude_m: f64) -> f64 {
    let altitude_m = altitude_m.clamp(-500.0, 6000.0);
    const T0: f64 = 288.15;
    const LAPSE: f64 = 0.0065;
    const MOLAR_MASS_AIR: f64 = 0.028_964_4;
    const R: f64 = 8.314_459_8;
    let exponent = STANDARD_GRAVITY * MOLAR_MASS_AIR / (R * LAPSE);
    SEA_LEVEL_PRESSURE_BAR * (1.0 - LAPSE * altitude_m / T0).powf(exponent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn salt_water_at_10m_is_about_2_bar() {
        let env = Environment::default();
        assert!((env.depth_to_pressure(10.0) - 2.0233).abs() < 1e-3);
        assert!((env.pressure_to_depth(env.depth_to_pressure(33.0)) - 33.0).abs() < 1e-9);
    }

    #[test]
    fn altitude_lowers_surface_pressure() {
        let p = surface_pressure_at_altitude(1000.0);
        assert!((p - 0.8988).abs() < 1e-3);
    }
}
