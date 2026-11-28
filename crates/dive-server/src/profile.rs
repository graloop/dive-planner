//! The diver's saved settings and how they turn into a plan.

use dive_core::cylinder::preset;
use dive_core::gas::AIR;
use dive_core::plan::Stop;
use dive_core::units::{cuft_to_litres, psi_to_bar};
use dive_core::{Block, Cylinder, Environment, GasMix, PlanInput, ReserveRule, WaterType};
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
    Psi,
    Bar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum VolumeUnit {
    #[default]
    Cuft,
    L,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Units {
    pub depth: DepthUnit,
    pub pressure: PressureUnit,
    pub volume: VolumeUnit,
}

impl Units {
    /// Units for depths and pressures in the engine's warning messages.
    pub fn display(&self) -> dive_core::units::DisplayUnits {
        use dive_core::units as u;
        u::DisplayUnits {
            depth: match self.depth {
                DepthUnit::M => u::DepthUnit::M,
                DepthUnit::Ft => u::DepthUnit::Ft,
            },
            pressure: match self.pressure {
                PressureUnit::Bar => u::PressureUnit::Bar,
                PressureUnit::Psi => u::PressureUnit::Psi,
            },
        }
    }
}

/// A named list of depth blocks the diver wants to keep.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPlan {
    pub name: String,
    pub blocks: Vec<Block>,
}

/// Everything the planner needs besides the depth blocks. Missing fields in
/// stored or submitted JSON take their defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub units: Units,
    /// Surface air consumption, litres/min.
    pub sac_l_min: f64,
    pub gas: GasMix,
    pub cylinder: Cylinder,
    /// Preset id the cylinder came from (`None` for custom / imported cylinders).
    pub cylinder_id: Option<String>,
    pub start_pressure_bar: f64,
    pub max_ppo2: f64,
    pub gf_high: f64,
    pub reserve: ReserveRule,
    pub safety_stop: Option<Stop>,
    pub descent_rate_m_min: f64,
    pub ascent_rate_m_min: f64,
    pub water: WaterType,
    pub altitude_m: f64,
    pub stressed_sac_factor: f64,
    /// Minutes at depth to sort out a problem before ascending (bailout sizing).
    pub problem_solving_min: f64,
    pub plans: Vec<SavedPlan>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            units: Units::default(),
            sac_l_min: cuft_to_litres(0.6),
            gas: AIR,
            cylinder: preset("al80").expect("al80 preset exists"),
            cylinder_id: Some("al80".into()),
            start_pressure_bar: psi_to_bar(3000.0),
            max_ppo2: 1.4,
            gf_high: 0.85,
            reserve: ReserveRule::Thirds,
            safety_stop: Some(Stop {
                depth_m: 5.0,
                minutes: 3.0,
            }),
            descent_rate_m_min: 18.0,
            ascent_rate_m_min: 9.0,
            water: WaterType::Salt,
            altitude_m: 0.0,
            stressed_sac_factor: 2.0,
            problem_solving_min: 1.0,
            plans: Vec::new(),
        }
    }
}

fn check(ok: bool, msg: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(msg.to_string())
    }
}

fn in_range(v: f64, lo: f64, hi: f64) -> bool {
    v.is_finite() && v >= lo && v <= hi
}

impl Profile {
    pub fn environment(&self) -> Environment {
        Environment::new(self.altitude_m, self.water)
    }

    /// A plan for `blocks` using every setting from this profile.
    pub fn plan_input(&self, blocks: Vec<Block>) -> PlanInput {
        PlanInput {
            blocks,
            gas: self.gas,
            cylinder: self.cylinder.clone(),
            start_pressure_bar: self.start_pressure_bar,
            sac_l_min: self.sac_l_min,
            descent_rate_m_min: self.descent_rate_m_min,
            ascent_rate_m_min: self.ascent_rate_m_min,
            safety_stop: self.safety_stop,
            max_ppo2: self.max_ppo2,
            environment: self.environment(),
            gf_high: self.gf_high,
            reserve: self.reserve,
            stressed_sac_factor: self.stressed_sac_factor,
            problem_solving_min: self.problem_solving_min,
            display: self.units.display(),
        }
    }

    /// Rejects values that are physically meaningless or almost certainly typos.
    pub fn validate(&self) -> Result<(), String> {
        check(
            in_range(self.sac_l_min, 3.0, 100.0),
            "SAC must be between 3 and 100 L/min (0.1 to 3.5 cu ft/min)",
        )?;
        self.gas.validate().map_err(|e| e.to_string())?;
        check(
            !self.cylinder.name.trim().is_empty() && self.cylinder.name.len() <= 100,
            "cylinder name must be 1 to 100 characters",
        )?;
        check(
            in_range(self.cylinder.water_volume_l, 0.1, 100.0),
            "cylinder water volume must be between 0.1 and 100 L",
        )?;
        check(
            in_range(self.cylinder.working_pressure_bar, 10.0, 400.0),
            "cylinder working pressure must be between 10 and 400 bar (145 to 5800 psi)",
        )?;
        check(
            in_range(self.start_pressure_bar, 1.0, 400.0),
            "start pressure must be between 1 and 400 bar (15 to 5800 psi)",
        )?;
        check(
            in_range(self.max_ppo2, 1.0, 1.6),
            "max ppO2 must be between 1.0 and 1.6",
        )?;
        check(
            in_range(self.gf_high, 0.3, 1.0),
            "GF high must be between 30 and 100 %",
        )?;
        if let ReserveRule::Fixed { reserve_bar } = self.reserve {
            check(
                in_range(reserve_bar, 0.0, 400.0),
                "fixed reserve must be between 0 and 400 bar",
            )?;
        }
        if let Some(s) = self.safety_stop {
            check(
                in_range(s.depth_m, 0.0, 20.0),
                "safety stop depth must be between 0 and 20 m",
            )?;
            check(
                in_range(s.minutes, 0.0, 60.0),
                "safety stop time must be between 0 and 60 minutes",
            )?;
        }
        check(
            in_range(self.descent_rate_m_min, 1.0, 60.0),
            "descent rate must be between 1 and 60 m/min",
        )?;
        check(
            in_range(self.ascent_rate_m_min, 1.0, 30.0),
            "ascent rate must be between 1 and 30 m/min",
        )?;
        check(
            in_range(self.altitude_m, -500.0, 6000.0),
            "altitude must be between -500 and 6000 m",
        )?;
        check(
            in_range(self.stressed_sac_factor, 1.0, 5.0),
            "stressed SAC factor must be between 1 and 5",
        )?;
        check(
            in_range(self.problem_solving_min, 0.0, 30.0),
            "problem-solving time must be between 0 and 30 minutes",
        )?;
        check(self.plans.len() <= 200, "at most 200 saved plans")?;
        for p in &self.plans {
            check(
                !p.name.trim().is_empty() && p.name.len() <= 100,
                "saved plan names must be 1 to 100 characters",
            )?;
            check(
                !p.blocks.is_empty() && p.blocks.len() <= 50,
                "saved plans need 1 to 50 blocks",
            )?;
            for b in &p.blocks {
                check(
                    in_range(b.depth_m, 0.1, 200.0) && in_range(b.minutes, 0.0, 600.0),
                    "saved plan blocks need a depth of 0-200 m and 0-600 minutes",
                )?;
            }
        }
        // Finally let the engine itself accept the settings.
        dive_core::plan_dive(&self.plan_input(vec![Block {
            depth_m: 10.0,
            minutes: 1.0,
        }]))
        .map(|_| ())
        .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_north_american() {
        let p = Profile::default();
        p.validate().unwrap();
        assert_eq!(p.units.pressure, PressureUnit::Psi);
        assert_eq!(p.units.volume, VolumeUnit::Cuft);
        assert!((p.sac_l_min - 16.99).abs() < 0.01);
        assert!((p.start_pressure_bar - 206.84).abs() < 0.01);
    }

    #[test]
    fn partial_json_fills_defaults() {
        let p: Profile =
            serde_json::from_str(r#"{"units":{"depth":"ft"},"max_ppo2":1.3}"#).unwrap();
        assert_eq!(p.units.depth, DepthUnit::Ft);
        assert_eq!(p.units.pressure, PressureUnit::Psi);
        assert_eq!(p.max_ppo2, 1.3);
        assert_eq!(p.gf_high, 0.85);
    }

    #[test]
    fn rejects_nonsense() {
        let p = Profile {
            max_ppo2: 2.0,
            ..Profile::default()
        };
        assert!(p.validate().unwrap_err().contains("ppO2"));
    }
}
