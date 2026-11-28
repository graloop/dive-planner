//! Parsing quantities typed on the command line: `30m`, `100ft`, `3000psi`,
//! `200bar`, `0.6cuft`, `17l`, `30m:10`, `thirds`, `500psi`...
//!
//! A bare number has no unit yet; it takes the default for the chosen
//! `--units` when the value is resolved (feet/psi/cu ft for imperial,
//! metres/bar/litres for metric). Clap parses each flag on its own, so the
//! unit is resolved later rather than at parse time.

use std::str::FromStr;

use clap::ValueEnum;
use dive_core::plan::ReserveRule;
use dive_core::units::{cuft_to_litres, feet_to_metres, psi_to_bar};

/// Display units, and the default unit for bare numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Units {
    /// Feet, psi, cubic feet.
    Imperial,
    /// Metres, bar, litres.
    Metric,
}

/// Splits "30.5ft" into (30.5, "ft"). The unit is lowercased with spaces removed.
fn split_number(text: &str) -> Result<(f64, String), String> {
    let s: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let end = s
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+'))))
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    let (number, unit) = s.split_at(end);
    if number.is_empty() {
        return Err(format!("\"{}\" does not start with a number", text.trim()));
    }
    let value: f64 = number
        .parse()
        .map_err(|_| format!("\"{number}\" is not a number"))?;
    if !value.is_finite() {
        return Err(format!("\"{number}\" is not a number"));
    }
    if value < 0.0 {
        return Err(format!("\"{}\" must not be negative", text.trim()));
    }
    Ok((value, unit.to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthUnit {
    Metres,
    Feet,
}

/// A depth or altitude: `30m`, `100ft`, `30`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Length {
    pub value: f64,
    pub unit: Option<LengthUnit>,
}

impl Length {
    pub fn metres(self, default: Units) -> f64 {
        let unit = self.unit.unwrap_or(match default {
            Units::Imperial => LengthUnit::Feet,
            Units::Metric => LengthUnit::Metres,
        });
        match unit {
            LengthUnit::Metres => self.value,
            LengthUnit::Feet => feet_to_metres(self.value),
        }
    }
}

impl FromStr for Length {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (value, unit) = split_number(text)?;
        let unit = match unit.as_str() {
            "" => None,
            "m" | "meter" | "meters" | "metre" | "metres" => Some(LengthUnit::Metres),
            "ft" | "feet" | "foot" | "'" => Some(LengthUnit::Feet),
            other => {
                return Err(format!(
                    "unknown length unit \"{other}\" in \"{}\": use m or ft",
                    text.trim()
                ))
            }
        };
        Ok(Length { value, unit })
    }
}

/// A speed in depth per minute: `18m`, `30ft`, `9m/min`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rate(pub Length);

impl Rate {
    pub fn metres_per_min(self, default: Units) -> f64 {
        self.0.metres(default)
    }
}

impl FromStr for Rate {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let lower = text.trim().to_ascii_lowercase();
        let body = if let Some(n) = lower.strip_suffix("fpm") {
            format!("{n}ft")
        } else if let Some(n) = lower.strip_suffix("mpm") {
            format!("{n}m")
        } else {
            lower.strip_suffix("/min").unwrap_or(&lower).to_string()
        };
        let length: Length = body.parse()?;
        if length.value == 0.0 {
            return Err("rate must be greater than zero".into());
        }
        Ok(Rate(length))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PressureUnit {
    Bar,
    Psi,
}

/// A gauge pressure: `3000psi`, `200bar`, `200`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pressure {
    pub value: f64,
    pub unit: Option<PressureUnit>,
}

impl Pressure {
    pub fn bar(self, default: Units) -> f64 {
        let unit = self.unit.unwrap_or(match default {
            Units::Imperial => PressureUnit::Psi,
            Units::Metric => PressureUnit::Bar,
        });
        match unit {
            PressureUnit::Bar => self.value,
            PressureUnit::Psi => psi_to_bar(self.value),
        }
    }
}

impl FromStr for Pressure {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (value, unit) = split_number(text)?;
        let unit = match unit.as_str() {
            "" => None,
            "bar" | "b" => Some(PressureUnit::Bar),
            "psi" | "psig" => Some(PressureUnit::Psi),
            other => {
                return Err(format!(
                    "unknown pressure unit \"{other}\" in \"{}\": use psi or bar",
                    text.trim()
                ))
            }
        };
        Ok(Pressure { value, unit })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeUnit {
    Litres,
    CubicFeet,
}

/// Surface air consumption per minute: `0.6cuft`, `17l`, `17l/min`, `0.6`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sac {
    pub value: f64,
    pub unit: Option<VolumeUnit>,
}

impl Sac {
    pub fn litres_per_min(self, default: Units) -> f64 {
        let unit = self.unit.unwrap_or(match default {
            Units::Imperial => VolumeUnit::CubicFeet,
            Units::Metric => VolumeUnit::Litres,
        });
        match unit {
            VolumeUnit::Litres => self.value,
            VolumeUnit::CubicFeet => cuft_to_litres(self.value),
        }
    }
}

impl FromStr for Sac {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (value, unit) = split_number(text)?;
        let unit = unit.strip_suffix("/min").unwrap_or(&unit);
        let unit = match unit {
            "" => None,
            "l" | "lpm" | "litre" | "litres" | "liter" | "liters" => Some(VolumeUnit::Litres),
            "cuft" | "cf" | "cfm" | "ft3" | "cu.ft" | "cu.ft." => Some(VolumeUnit::CubicFeet),
            other => {
                return Err(format!(
                    "unknown volume unit \"{other}\" in \"{}\": use cuft or l (per minute)",
                    text.trim()
                ))
            }
        };
        if value == 0.0 {
            return Err("SAC must be greater than zero".into());
        }
        Ok(Sac { value, unit })
    }
}

/// A depth and a time in minutes: `30m:10`, `100ft:10`, `30:10min`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthTime {
    pub depth: Length,
    pub minutes: f64,
}

impl FromStr for DepthTime {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        let (depth, time) = text.split_once(':').ok_or_else(|| {
            format!(
                "\"{}\" should look like 30m:10 (depth:minutes)",
                text.trim()
            )
        })?;
        let depth: Length = depth.parse()?;
        let (minutes, unit) = split_number(time)?;
        if !matches!(unit.as_str(), "" | "min" | "mins" | "minute" | "minutes") {
            return Err(format!(
                "\"{}\": the time after ':' is in minutes, e.g. 30m:10",
                text.trim()
            ));
        }
        Ok(DepthTime { depth, minutes })
    }
}

/// `--reserve`: `thirds`, `halves`, or a fixed pressure such as `500psi`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reserve {
    Thirds,
    Halves,
    Fixed(Pressure),
}

impl Reserve {
    pub fn rule(self, default: Units) -> ReserveRule {
        match self {
            Reserve::Thirds => ReserveRule::Thirds,
            Reserve::Halves => ReserveRule::Halves,
            Reserve::Fixed(p) => ReserveRule::Fixed {
                reserve_bar: p.bar(default),
            },
        }
    }
}

impl FromStr for Reserve {
    type Err = String;
    fn from_str(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "thirds" | "third" | "1/3" => Ok(Reserve::Thirds),
            "halves" | "half" | "1/2" => Ok(Reserve::Halves),
            _ => text.parse().map(Reserve::Fixed).map_err(|e| {
                format!("{e} (use thirds, halves, or a pressure such as 500psi or 35bar)")
            }),
        }
    }
}

/// Gradient factor high: `85`, `85%` or `0.85`, returned as a fraction.
pub fn parse_gf(text: &str) -> Result<f64, String> {
    let (value, unit) = split_number(text)?;
    if !(unit.is_empty() || unit == "%") {
        return Err(format!("\"{}\": use a percentage such as 85", text.trim()));
    }
    let fraction = if value > 1.0 { value / 100.0 } else { value };
    if !(0.3..=1.0).contains(&fraction) {
        return Err("GF high must be between 30 and 100".into());
    }
    Ok(fraction)
}

/// A ppO2 limit in bar, sanity-checked to a range that makes sense for planning.
pub fn parse_ppo2(text: &str) -> Result<f64, String> {
    let (value, unit) = split_number(text)?;
    if !(unit.is_empty() || unit == "bar") {
        return Err(format!("\"{}\": ppO2 is in bar, e.g. 1.4", text.trim()));
    }
    if !(0.16..=2.0).contains(&value) {
        return Err("ppO2 must be between 0.16 and 2.0".into());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn lengths() {
        let m: Length = "30m".parse().unwrap();
        assert!(close(m.metres(Units::Imperial), 30.0));
        let ft: Length = "100ft".parse().unwrap();
        assert!(close(ft.metres(Units::Metric), 30.48));
        let bare: Length = "100".parse().unwrap();
        assert_eq!(bare.unit, None);
        assert!(close(bare.metres(Units::Imperial), 30.48));
        assert!(close(bare.metres(Units::Metric), 100.0));
        assert!(close(
            "4.5 M".parse::<Length>().unwrap().metres(Units::Imperial),
            4.5
        ));
        assert!(close(
            "60 feet".parse::<Length>().unwrap().metres(Units::Metric),
            18.288
        ));
        assert!("30 yards".parse::<Length>().is_err());
        assert!("m30".parse::<Length>().is_err());
        assert!("-5m".parse::<Length>().is_err());
        assert!("".parse::<Length>().is_err());
        assert!("1.2.3m".parse::<Length>().is_err());
    }

    #[test]
    fn pressures() {
        let psi: Pressure = "3000psi".parse().unwrap();
        assert!(close(psi.bar(Units::Metric), psi_to_bar(3000.0)));
        let bar: Pressure = "200bar".parse().unwrap();
        assert!(close(bar.bar(Units::Imperial), 200.0));
        let bare: Pressure = "3000".parse().unwrap();
        assert!(close(bare.bar(Units::Imperial), psi_to_bar(3000.0)));
        assert!(close(bare.bar(Units::Metric), 3000.0));
        assert!(close(
            "232 BAR".parse::<Pressure>().unwrap().bar(Units::Imperial),
            232.0
        ));
        assert!("200atm".parse::<Pressure>().is_err());
    }

    #[test]
    fn sacs() {
        let cuft: Sac = "0.6cuft".parse().unwrap();
        assert!(close(
            cuft.litres_per_min(Units::Metric),
            cuft_to_litres(0.6)
        ));
        let l: Sac = "17l".parse().unwrap();
        assert!(close(l.litres_per_min(Units::Imperial), 17.0));
        assert!(close(
            "17 L/min"
                .parse::<Sac>()
                .unwrap()
                .litres_per_min(Units::Imperial),
            17.0
        ));
        assert!(close(
            "0.6 cu ft/min"
                .parse::<Sac>()
                .unwrap()
                .litres_per_min(Units::Metric),
            cuft_to_litres(0.6)
        ));
        let bare: Sac = "0.6".parse().unwrap();
        assert!(close(
            bare.litres_per_min(Units::Imperial),
            cuft_to_litres(0.6)
        ));
        assert!("0cuft".parse::<Sac>().is_err());
        assert!("17gal".parse::<Sac>().is_err());
    }

    #[test]
    fn depth_times() {
        let b: DepthTime = "30m:10".parse().unwrap();
        assert!(close(b.depth.metres(Units::Imperial), 30.0));
        assert!(close(b.minutes, 10.0));
        let b: DepthTime = "100ft:12.5".parse().unwrap();
        assert!(close(b.depth.metres(Units::Metric), 30.48));
        assert!(close(b.minutes, 12.5));
        let b: DepthTime = "18 : 15min".parse().unwrap();
        assert_eq!(b.depth.unit, None);
        assert!(close(b.minutes, 15.0));
        assert!("30m".parse::<DepthTime>().is_err());
        assert!("30m:".parse::<DepthTime>().is_err());
        assert!("30m:10h".parse::<DepthTime>().is_err());
        assert!("30x:10".parse::<DepthTime>().is_err());
    }

    #[test]
    fn rates() {
        let r: Rate = "18m".parse().unwrap();
        assert!(close(r.metres_per_min(Units::Imperial), 18.0));
        let r: Rate = "30ft/min".parse().unwrap();
        assert!(close(r.metres_per_min(Units::Metric), 9.144));
        assert!(close(
            "60fpm"
                .parse::<Rate>()
                .unwrap()
                .metres_per_min(Units::Metric),
            18.288
        ));
        assert!("0m".parse::<Rate>().is_err());
    }

    #[test]
    fn reserves() {
        assert_eq!("thirds".parse::<Reserve>().unwrap(), Reserve::Thirds);
        assert_eq!("Halves".parse::<Reserve>().unwrap(), Reserve::Halves);
        let r: Reserve = "500psi".parse().unwrap();
        match r.rule(Units::Metric) {
            ReserveRule::Fixed { reserve_bar } => assert!(close(reserve_bar, psi_to_bar(500.0))),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            "35bar".parse::<Reserve>().unwrap().rule(Units::Imperial),
            ReserveRule::Fixed { reserve_bar: 35.0 }
        );
        assert!("quarters".parse::<Reserve>().is_err());
    }

    #[test]
    fn gf_and_ppo2() {
        assert!(close(parse_gf("85").unwrap(), 0.85));
        assert!(close(parse_gf("70%").unwrap(), 0.70));
        assert!(close(parse_gf("0.9").unwrap(), 0.9));
        assert!(parse_gf("20").is_err());
        assert!(parse_gf("150").is_err());
        assert!(close(parse_ppo2("1.4").unwrap(), 1.4));
        assert!(parse_ppo2("3").is_err());
        assert!(parse_ppo2("abc").is_err());
    }
}
