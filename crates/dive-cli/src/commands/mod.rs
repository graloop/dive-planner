//! One module per subcommand. Each returns the text to print.

pub mod gas;
pub mod import;
pub mod plan;
pub mod tanks;

use dive_core::{Environment, WaterType};

use crate::quantity::Units;
use crate::EnvArgs;

pub fn environment(args: &EnvArgs, units: Units) -> Environment {
    let water = if args.fresh {
        WaterType::Fresh
    } else {
        WaterType::Salt
    };
    let altitude_m = args.altitude.map(|a| a.metres(units)).unwrap_or(0.0);
    Environment::new(altitude_m, water)
}

/// "salt water, sea level" / "fresh water, 300 m altitude".
pub fn describe_environment(args: &EnvArgs, units: Units) -> String {
    let water = if args.fresh {
        "fresh water"
    } else {
        "salt water"
    };
    match args.altitude.map(|a| a.metres(units)) {
        Some(m) if m > 0.0 => format!(
            "{water}, {} altitude",
            crate::display::Fmt { units }.depth(m)
        ),
        _ => format!("{water}, sea level"),
    }
}

/// "EAN34", "Air" for 21 %, "Oxygen" for 100 %.
pub fn nitrox_name(percent: f64) -> String {
    match dive_core::GasMix::nitrox(percent) {
        Ok(g) => g.name(),
        Err(_) => format!("{percent:.0}% O2"),
    }
}
