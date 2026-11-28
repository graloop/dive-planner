//! `dive`: the dive planner in a terminal, handy over SSH.
//!
//! A planning aid for trained divers, not a dive computer.

mod commands;
mod display;
mod quantity;

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use dive_core::GasMix;
use thiserror::Error;

use crate::display::Style;
use crate::quantity::{
    parse_gf, parse_ppo2, DepthTime, Length, Pressure, Rate, Reserve, Sac, Units,
};

#[derive(Debug, Parser)]
#[command(
    name = "dive",
    version,
    about = "Solo-diving planner in the terminal: gas plans, MOD, best mix, cylinders, log import.",
    long_about = "Solo-diving planner in the terminal: gas plans, MOD, best mix, cylinders, log import.\n\n\
        Quantities take a unit suffix (30m, 100ft, 3000psi, 200bar, 0.6cuft, 17l). A bare number \
        uses the --units default: feet/psi/cu ft for imperial, metres/bar/litres for metric.\n\n\
        This is a planning aid for trained divers, not a dive computer."
)]
struct Cli {
    /// Display units, and the unit for bare numbers.
    #[arg(long, global = true, value_enum, env = "DIVE_UNITS", default_value_t = Units::Metric)]
    units: Units,

    /// Print machine-readable JSON instead of tables.
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Plan a dive: gas use, reserve rule, MOD, solo bailout, warnings.
    #[command(
        after_help = "Example:\n  dive plan -b 30m:10 -b 18m:15 --gas ean32 --tank al80 --fill 3000psi --sac 0.6cuft --units imperial"
    )]
    Plan(Box<PlanArgs>),
    /// Maximum operating depth of a gas.
    Mod(ModArgs),
    /// Richest nitrox for a depth.
    BestMix(BestMixArgs),
    /// List the cylinder presets usable with `dive plan --tank`.
    Tanks,
    /// Read a UDDF log (Shearwater Cloud: Export > UDDF) and work out your SAC.
    Import(ImportArgs),
}

#[derive(Debug, Args)]
pub struct EnvArgs {
    /// Fresh water (default: salt).
    #[arg(long)]
    pub fresh: bool,

    /// Altitude of the dive site, e.g. 300m or 1000ft.
    #[arg(long, value_name = "HEIGHT")]
    pub altitude: Option<Length>,
}

#[derive(Debug, Args)]
pub struct PlanArgs {
    /// Depth block DEPTH:MINUTES, e.g. 30m:10 or 100ft:10. Repeat for multi-level dives.
    #[arg(short = 'b', long = "block", value_name = "DEPTH:MIN", required = true)]
    pub blocks: Vec<DepthTime>,

    /// Breathing gas: air, ean32, 32, tx18/45, oxygen.
    #[arg(long, env = "DIVE_GAS", default_value = "air", value_parser = parse_gas)]
    pub gas: GasMix,

    /// Cylinder preset id (see `dive tanks`), e.g. al80, hp100, 12l232.
    #[arg(long, env = "DIVE_TANK", value_name = "PRESET")]
    pub tank: Option<String>,

    /// Custom cylinder water volume in litres (with --tank-wp).
    #[arg(long, value_name = "LITRES", requires = "tank_wp", conflicts_with_all = ["tank_cuft", "tank_psi"])]
    pub tank_volume: Option<f64>,

    /// Custom cylinder working pressure in bar (with --tank-volume).
    #[arg(long, value_name = "BAR", requires = "tank_volume")]
    pub tank_wp: Option<f64>,

    /// Custom cylinder rated capacity in cubic feet (with --tank-psi).
    #[arg(long, value_name = "CU_FT", requires = "tank_psi")]
    pub tank_cuft: Option<f64>,

    /// Custom cylinder working pressure in psi (with --tank-cuft).
    #[arg(long, value_name = "PSI", requires = "tank_cuft")]
    pub tank_psi: Option<f64>,

    /// Start pressure, e.g. 3000psi or 200bar [default: the cylinder's working pressure].
    #[arg(long, env = "DIVE_FILL", value_name = "PRESSURE")]
    pub fill: Option<Pressure>,

    /// Surface air consumption per minute, e.g. 0.6cuft or 17l.
    #[arg(long, env = "DIVE_SAC", value_name = "VOLUME")]
    pub sac: Sac,

    /// Working ppO2 limit for the bottom.
    #[arg(long, default_value = "1.4", value_parser = parse_ppo2)]
    pub ppo2: f64,

    /// Gradient factor high for the no-decompression check, in percent.
    #[arg(long, value_name = "PERCENT", default_value = "85", value_parser = parse_gf)]
    pub gf: f64,

    /// Reserve rule: thirds, halves, or a fixed pressure such as 500psi or 35bar.
    #[arg(long, default_value = "thirds", value_name = "RULE")]
    pub reserve: Reserve,

    /// Skip the safety stop.
    #[arg(long, conflicts_with = "stop")]
    pub no_stop: bool,

    /// Safety stop DEPTH:MINUTES [default: 5m:3].
    #[arg(long, value_name = "DEPTH:MIN")]
    pub stop: Option<DepthTime>,

    /// Descent rate per minute, e.g. 18m or 60ft [default: 18 m/min].
    #[arg(long, value_name = "RATE")]
    pub descent: Option<Rate>,

    /// Ascent rate per minute, e.g. 9m or 30ft [default: 9 m/min].
    #[arg(long, value_name = "RATE")]
    pub ascent: Option<Rate>,

    #[command(flatten)]
    pub env: EnvArgs,
}

#[derive(Debug, Args)]
pub struct ModArgs {
    /// Gas: air, ean32, 32, tx18/45, oxygen.
    #[arg(long, value_parser = parse_gas)]
    pub gas: GasMix,

    /// Working ppO2 limit.
    #[arg(long, default_value = "1.4", value_parser = parse_ppo2)]
    pub ppo2: f64,

    #[command(flatten)]
    pub env: EnvArgs,
}

#[derive(Debug, Args)]
pub struct BestMixArgs {
    /// Planned maximum depth, e.g. 30m or 100ft.
    #[arg(long, value_name = "DEPTH")]
    pub depth: Length,

    /// Working ppO2 limit.
    #[arg(long, default_value = "1.4", value_parser = parse_ppo2)]
    pub ppo2: f64,

    #[command(flatten)]
    pub env: EnvArgs,
}

#[derive(Debug, Args)]
pub struct ImportArgs {
    /// UDDF file to read.
    pub file: PathBuf,
}

fn parse_gas(text: &str) -> Result<GasMix, String> {
    GasMix::parse(text).map_err(|e| e.to_string())
}

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Usage(String),
    #[error(transparent)]
    Plan(#[from] dive_core::PlanError),
    #[error("could not import {path}: {source}")]
    Import {
        path: String,
        source: dive_core::import::ImportError,
    },
    #[error("could not read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("could not write JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// What a command needs besides its own arguments.
#[derive(Debug, Clone, Copy)]
pub struct Context {
    pub units: Units,
    pub json: bool,
    pub style: Style,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ctx = Context {
        units: cli.units,
        json: cli.json,
        style: Style::stdout(),
    };
    let result = match &cli.command {
        Command::Plan(args) => commands::plan::run(args, &ctx),
        Command::Mod(args) => commands::gas::run_mod(args, &ctx),
        Command::BestMix(args) => commands::gas::run_best_mix(args, &ctx),
        Command::Tanks => commands::tanks::run(&ctx),
        Command::Import(args) => commands::import::run(args, &ctx),
    };
    match result {
        Ok(text) => {
            // A closed pipe (`dive tanks | head`) is not an error worth reporting.
            let _ = std::io::stdout().lock().write_all(text.as_bytes());
            ExitCode::SUCCESS
        }
        Err(e) => {
            let style = Style::stderr();
            eprintln!("{} {e}", style.red("error:"));
            ExitCode::FAILURE
        }
    }
}
