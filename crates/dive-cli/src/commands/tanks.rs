//! `dive tanks`

use dive_core::cylinder::{pony_presets, presets};
use dive_core::units::{bar_to_psi, litres_to_cuft};
use dive_core::Cylinder;
use serde::Serialize;

use crate::display::{table, Align};
use crate::{CliError, Context};

#[derive(Debug, Serialize)]
struct TankRow {
    id: &'static str,
    name: String,
    /// Free gas at working pressure.
    rated_cuft: f64,
    rated_l: f64,
    working_psi: f64,
    working_bar: f64,
    water_volume_l: f64,
    pony: bool,
}

fn row(id: &'static str, c: Cylinder, pony: bool) -> TankRow {
    TankRow {
        id,
        rated_cuft: litres_to_cuft(c.rated_gas_l()),
        rated_l: c.rated_gas_l(),
        working_psi: bar_to_psi(c.working_pressure_bar),
        working_bar: c.working_pressure_bar,
        water_volume_l: c.water_volume_l,
        name: c.name,
        pony,
    }
}

pub fn run(ctx: &Context) -> Result<String, CliError> {
    let main: Vec<TankRow> = presets()
        .into_iter()
        .map(|(id, c)| row(id, c, false))
        .collect();
    // Ponies that are not already main presets.
    let ponies: Vec<TankRow> = pony_presets()
        .into_iter()
        .filter(|(id, _)| !main.iter().any(|m| m.id == *id))
        .map(|(id, c)| row(id, c, true))
        .collect();
    if ctx.json {
        let all: Vec<&TankRow> = main.iter().chain(ponies.iter()).collect();
        return Ok(serde_json::to_string_pretty(&all)? + "\n");
    }

    let s = &ctx.style;
    let render = |rows: &[TankRow]| {
        let cells: Vec<Vec<String>> = rows
            .iter()
            .map(|t| {
                vec![
                    t.id.to_string(),
                    t.name.clone(),
                    format!("{:.1}", t.rated_cuft),
                    format!("{:.0}", t.working_psi),
                    format!("{:.0}", t.working_bar),
                    format!("{:.1}", t.water_volume_l),
                ]
            })
            .collect();
        table(
            &["Id", "Name", "Cu ft", "psi", "bar", "Water L"],
            &[
                Align::Left,
                Align::Left,
                Align::Right,
                Align::Right,
                Align::Right,
                Align::Right,
            ],
            &cells,
            s,
        )
    };
    let mut out = String::new();
    out.push_str(&render(&main));
    out.push('\n');
    out.push_str(&s.bold("Pony / bailout cylinders"));
    out.push('\n');
    out.push_str(&render(&ponies));
    out.push('\n');
    out.push_str(&s.dim(
        "Use with `dive plan --tank <id>`. Cu ft = free gas at working pressure; Water L = internal volume.",
    ));
    out.push('\n');
    Ok(out)
}
