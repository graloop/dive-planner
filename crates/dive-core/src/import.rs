//! Importing logged dives (Shearwater Cloud UDDF export) to learn the diver's
//! real SAC, gases and cylinders.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::gas::GasMix;

mod uddf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedCylinder {
    /// Internal (water) volume, litres.
    pub water_volume_l: f64,
    /// Working pressure if the log has it, bar.
    pub working_pressure_bar: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportedDive {
    pub id: Option<String>,
    /// ISO 8601 date-time as written in the log.
    pub datetime: Option<String>,
    pub max_depth_m: f64,
    pub average_depth_m: f64,
    pub duration_min: f64,
    pub gas: Option<GasMix>,
    pub cylinder: Option<ImportedCylinder>,
    pub start_pressure_bar: Option<f64>,
    pub end_pressure_bar: Option<f64>,
    /// Surface air consumption, L/min. `None` when pressures or cylinder size are missing.
    pub sac_l_min: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ImportReport {
    /// Dive computer model / serial if present.
    pub computer: Option<String>,
    pub dives: Vec<ImportedDive>,
    /// Gas-weighted average SAC over dives that have one (total litres / total
    /// surface-equivalent minutes), L/min.
    pub average_sac_l_min: Option<f64>,
    /// Distinct gases seen, most-used first.
    pub gases: Vec<GasMix>,
    /// Distinct cylinders seen, most-used first.
    pub cylinders: Vec<ImportedCylinder>,
    /// Dives skipped or partially read, in plain language.
    pub notes: Vec<String>,
}

#[derive(Debug, Error, PartialEq)]
pub enum ImportError {
    #[error("not a UDDF file: {0}")]
    NotUddf(String),
    #[error("could not read the XML: {0}")]
    Xml(String),
    #[error("the file has no dives")]
    NoDives,
}

/// Parses a UDDF document (Shearwater Cloud: Export → UDDF).
///
/// Fails only when the text is not XML, the root element is not `<uddf>`, or
/// there are no dives. Anything else that is missing or odd (no tank size, no
/// pressures, a sidemount dive, ...) keeps the dive and adds a note.
pub fn parse_uddf(xml: &str) -> Result<ImportReport, ImportError> {
    uddf::parse(xml)
}
