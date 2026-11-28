//! Dive planning engine.
//!
//! Everything inside the engine is SI-ish: depths in metres, pressures in bar
//! (absolute unless the name says otherwise), gas volumes in litres at surface
//! pressure, times in minutes. Convert at the edges with [`units`].
//!
//! This is a planning aid for trained divers, not a dive computer.

pub mod cylinder;
pub mod deco;
pub mod environment;
pub mod gas;
pub mod import;
pub mod plan;
pub mod units;

pub use cylinder::{Cylinder, CYLINDER_PRESETS};
pub use environment::{Environment, WaterType};
pub use gas::GasMix;
pub use plan::{plan_dive, Block, PlanError, PlanInput, PlanResult, ReserveRule};
