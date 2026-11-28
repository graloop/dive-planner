//! Breathing gases, maximum operating depth and best mix.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::environment::Environment;

/// A breathing gas as fractions of oxygen and helium; the rest is nitrogen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GasMix {
    pub o2: f64,
    #[serde(default)]
    pub he: f64,
}

#[derive(Debug, Error, PartialEq)]
pub enum GasError {
    #[error("invalid gas: O2 {o2}%, He {he}% (O2 must be 1-100%, O2+He at most 100%)")]
    Invalid { o2: f64, he: f64 },
    #[error("cannot read gas \"{0}\": use air, ean32, 32, 32/0, tx18/45 or oxygen")]
    Unparseable(String),
}

/// Air as planners model it: 20.9 % O2, argon counted as nitrogen.
pub const AIR: GasMix = GasMix { o2: 0.209, he: 0.0 };

impl GasMix {
    pub fn new(o2: f64, he: f64) -> Result<Self, GasError> {
        let gas = GasMix { o2, he };
        gas.validate()?;
        Ok(gas)
    }

    pub fn nitrox(percent_o2: f64) -> Result<Self, GasError> {
        Self::new(percent_o2 / 100.0, 0.0)
    }

    pub fn validate(&self) -> Result<(), GasError> {
        let ok = self.o2 > 0.0
            && self.o2 <= 1.0
            && self.he >= 0.0
            && self.he < 1.0
            && self.o2 + self.he <= 1.0 + 1e-9;
        if ok {
            Ok(())
        } else {
            Err(GasError::Invalid {
                o2: self.o2 * 100.0,
                he: self.he * 100.0,
            })
        }
    }

    pub fn n2(&self) -> f64 {
        (1.0 - self.o2 - self.he).max(0.0)
    }

    /// "Air", "EAN32", "Oxygen" or "Tx 18/45".
    pub fn name(&self) -> String {
        let o2 = (self.o2 * 100.0).round() as i64;
        let he = (self.he * 100.0).round() as i64;
        if he > 0 {
            format!("Tx {o2}/{he}")
        } else if o2 == 21 {
            "Air".into()
        } else if o2 == 100 {
            "Oxygen".into()
        } else {
            format!("EAN{o2}")
        }
    }

    pub fn ppo2(&self, ambient_bar: f64) -> f64 {
        self.o2 * ambient_bar
    }

    /// Maximum operating depth (m): deepest point where ppO2 stays at or below `max_ppo2`.
    pub fn mod_m(&self, max_ppo2: f64, env: &Environment) -> f64 {
        env.pressure_to_depth(max_ppo2 / self.o2).max(0.0)
    }

    /// Equivalent narcotic depth (m), counting O2 as narcotic (the common convention).
    pub fn end_m(&self, depth_m: f64, env: &Environment) -> f64 {
        env.pressure_to_depth(env.depth_to_pressure(depth_m) * (1.0 - self.he))
            .max(0.0)
    }

    /// Parses "air", "oxygen"/"o2", "ean32"/"nx32"/"32", "32/0", "tx18/45", "18/45".
    pub fn parse(text: &str) -> Result<Self, GasError> {
        let s = text.trim().to_ascii_lowercase().replace([' ', '%'], "");
        let bad = || GasError::Unparseable(text.to_string());
        match s.as_str() {
            "air" => return Ok(AIR),
            "oxygen" | "o2" => return Self::new(1.0, 0.0),
            _ => {}
        }
        // Longest prefixes first so "eanx32" strips "eanx", not "ean".
        let body = ["trimix", "eanx", "ean", "nx", "tx"]
            .iter()
            .find_map(|p| s.strip_prefix(p))
            .unwrap_or(&s);
        let mut parts = body.split('/');
        let o2: f64 = parts.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let he: f64 = match parts.next() {
            Some(p) => p.parse().map_err(|_| bad())?,
            None => 0.0,
        };
        if parts.next().is_some() {
            return Err(bad());
        }
        Self::new(o2 / 100.0, he / 100.0)
    }
}

/// Richest nitrox (whole percent, rounded down) whose ppO2 stays at or below
/// `max_ppo2` at `depth_m`. Capped at 100 % and never below 21 %... unless the
/// depth is so deep that even air is too rich, in which case the true (hypoxic
/// territory) percentage is returned so the caller can warn.
pub fn best_nitrox_percent(depth_m: f64, max_ppo2: f64, env: &Environment) -> f64 {
    let fo2 = max_ppo2 / env.depth_to_pressure(depth_m);
    (fo2 * 100.0).floor().min(100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mod_of_ean32_at_1_4_is_about_33m() {
        let env = Environment::default();
        let ean32 = GasMix::nitrox(32.0).unwrap();
        let m = ean32.mod_m(1.4, &env);
        assert!((m - 33.2).abs() < 0.2, "{m}");
        // Air at 1.4: ~56 m
        assert!((AIR.mod_m(1.4, &env) - 56.3).abs() < 0.5);
    }

    #[test]
    fn parses_common_names() {
        assert_eq!(GasMix::parse("Air").unwrap(), AIR);
        assert_eq!(GasMix::parse("EAN32").unwrap().o2, 0.32);
        assert_eq!(GasMix::parse("nx36").unwrap().o2, 0.36);
        assert_eq!(GasMix::parse("32").unwrap().o2, 0.32);
        let tx = GasMix::parse("Tx18/45").unwrap();
        assert_eq!((tx.o2, tx.he), (0.18, 0.45));
        assert_eq!(GasMix::parse("oxygen").unwrap().o2, 1.0);
        assert!(GasMix::parse("banana").is_err());
        assert!(GasMix::parse("80/30").is_err());
    }

    #[test]
    fn names() {
        assert_eq!(AIR.name(), "Air");
        assert_eq!(GasMix::nitrox(32.0).unwrap().name(), "EAN32");
        assert_eq!(GasMix::new(0.18, 0.45).unwrap().name(), "Tx 18/45");
    }

    #[test]
    fn best_mix_for_30m() {
        let env = Environment::default();
        assert_eq!(best_nitrox_percent(30.0, 1.4, &env), 34.0);
    }

    #[test]
    fn end_with_helium_is_shallower() {
        let env = Environment::default();
        let tx = GasMix::new(0.21, 0.35).unwrap();
        assert!(tx.end_m(60.0, &env) < 40.0);
        assert!((AIR.end_m(30.0, &env) - 30.0).abs() < 1e-9);
    }
}
