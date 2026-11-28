//! JSON API handlers.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Query, Request, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use dive_core::cylinder::{pony_presets, preset, presets};
use dive_core::gas::best_nitrox_percent;
use dive_core::import::{parse_uddf, ImportReport};
use dive_core::units::{bar_to_psi, litres_to_cuft, metres_to_feet, psi_to_bar};
use dive_core::{plan_dive, Cylinder, GasMix, PlanInput, PlanResult};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::profile::Profile;
use crate::store::LastImport;
use crate::{AppState, MAX_IMPORT_BYTES};

type AppResult<T> = Result<T, ApiError>;
type St = State<Arc<AppState>>;

/// An error answered as `{ "error": message }` with a status code.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }
    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }
    fn unprocessable(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNPROCESSABLE_ENTITY, message)
    }
    fn internal(context: &str, err: impl std::fmt::Display) -> Self {
        tracing::error!("{context}: {err}");
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("{context}: {err}"),
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

fn parse_json<T: DeserializeOwned>(body: &[u8]) -> AppResult<T> {
    serde_json::from_slice(body).map_err(|e| ApiError::bad_request(format!("invalid JSON: {e}")))
}

pub async fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "not found")
}

pub async fn health() -> Json<Value> {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") }))
}

// ---------------------------------------------------------------- profile

pub async fn get_profile(State(state): St) -> Json<Profile> {
    Json(state.profile.lock().await.clone())
}

pub async fn put_profile(State(state): St, body: Bytes) -> AppResult<Json<Profile>> {
    let profile: Profile = parse_json(&body)?;
    profile.validate().map_err(ApiError::bad_request)?;
    let mut current = state.profile.lock().await;
    state
        .store
        .save_profile(&profile)
        .await
        .map_err(|e| ApiError::internal("could not save the profile", e))?;
    *current = profile.clone();
    Ok(Json(profile))
}

// -------------------------------------------------------------- cylinders

#[derive(Debug, Serialize, Deserialize)]
pub struct CylinderInfo {
    pub id: String,
    pub name: String,
    pub water_volume_l: f64,
    pub working_pressure_bar: f64,
    pub working_pressure_psi: f64,
    /// Free gas held at working pressure.
    pub rated_l: f64,
    pub rated_cuft: f64,
}

fn info(id: &str, c: Cylinder) -> CylinderInfo {
    CylinderInfo {
        id: id.to_string(),
        rated_l: c.rated_gas_l(),
        rated_cuft: litres_to_cuft(c.rated_gas_l()),
        working_pressure_psi: bar_to_psi(c.working_pressure_bar),
        water_volume_l: c.water_volume_l,
        working_pressure_bar: c.working_pressure_bar,
        name: c.name,
    }
}

pub async fn cylinders() -> Json<Value> {
    let list = |v: Vec<(&str, Cylinder)>| -> Vec<CylinderInfo> {
        v.into_iter().map(|(id, c)| info(id, c)).collect()
    };
    Json(json!({ "cylinders": list(presets()), "ponies": list(pony_presets()) }))
}

// ------------------------------------------------------------------- plan

/// Builds the plan input: the profile supplies every field the request leaves
/// out. As a convenience `gas` may be a name ("ean32") and `cylinder` a preset
/// id ("al80").
pub fn plan_input_from(profile: &Profile, body: Value) -> AppResult<PlanInput> {
    let Value::Object(mut req) = body else {
        return Err(ApiError::bad_request("the plan must be a JSON object"));
    };
    if let Some(Value::String(name)) = req.get("gas") {
        let gas = GasMix::parse(name).map_err(|e| ApiError::unprocessable(e.to_string()))?;
        req.insert("gas".into(), json!(gas));
    }
    if let Some(Value::String(id)) = req.get("cylinder") {
        let cyl = preset(id)
            .ok_or_else(|| ApiError::unprocessable(format!("unknown cylinder preset \"{id}\"")))?;
        req.insert("cylinder".into(), json!(cyl));
    }
    let Value::Object(mut merged) = json!(profile.plan_input(Vec::new())) else {
        unreachable!("PlanInput serializes to an object");
    };
    merged.extend(req);
    serde_json::from_value(Value::Object(merged))
        .map_err(|e| ApiError::bad_request(format!("invalid plan: {e}")))
}

pub async fn plan(State(state): St, body: Bytes) -> AppResult<Json<PlanResult>> {
    let body: Value = parse_json(&body)?;
    let input = {
        let profile = state.profile.lock().await;
        plan_input_from(&profile, body)?
    };
    plan_dive(&input)
        .map(Json)
        .map_err(|e| ApiError::unprocessable(e.to_string()))
}

// -------------------------------------------------------------- gas / MOD

#[derive(Debug, Deserialize)]
pub struct ModQuery {
    pub gas: Option<String>,
    pub o2: Option<f64>,
    pub he: Option<f64>,
    pub ppo2: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ModResponse {
    pub gas: GasMix,
    pub gas_name: String,
    pub ppo2: f64,
    pub mod_m: f64,
    pub mod_ft: f64,
    pub contingency_ppo2: f64,
    pub mod_contingency_m: f64,
    pub mod_contingency_ft: f64,
    pub hypoxic: bool,
    /// Shallowest breathable depth (ppO2 0.16) for hypoxic mixes.
    pub min_depth_m: Option<f64>,
    pub min_depth_ft: Option<f64>,
    /// Equivalent narcotic depth at the MOD (O2 counted as narcotic).
    pub end_at_mod_m: f64,
    pub end_at_mod_ft: f64,
}

/// Fractions or percentages: values above 1 are read as percent.
fn fraction(v: f64) -> f64 {
    if v > 1.0 {
        v / 100.0
    } else {
        v
    }
}

fn check_ppo2(ppo2: f64) -> AppResult<f64> {
    if ppo2.is_finite() && (0.2..=2.0).contains(&ppo2) {
        Ok(ppo2)
    } else {
        Err(ApiError::bad_request("ppo2 must be between 0.2 and 2.0"))
    }
}

pub async fn mod_calc(State(state): St, Query(q): Query<ModQuery>) -> AppResult<Json<ModResponse>> {
    let (env, default_ppo2) = {
        let p = state.profile.lock().await;
        (p.environment(), p.max_ppo2)
    };
    let gas = match (&q.gas, q.o2) {
        (Some(name), _) if !name.trim().is_empty() => GasMix::parse(name),
        (_, Some(o2)) => GasMix::new(fraction(o2), fraction(q.he.unwrap_or(0.0))),
        _ => {
            return Err(ApiError::bad_request(
                "give gas=ean32 (or air, tx18/45) or o2=32&he=0",
            ))
        }
    }
    .map_err(|e| ApiError::bad_request(e.to_string()))?;
    let ppo2 = check_ppo2(q.ppo2.unwrap_or(default_ppo2))?;
    let mod_m = gas.mod_m(ppo2, &env);
    let mod_contingency_m = gas.mod_m(1.6, &env);
    let min_depth = env.pressure_to_depth(0.16 / gas.o2);
    let hypoxic = min_depth > 0.0;
    let end_at_mod_m = gas.end_m(mod_m, &env);
    Ok(Json(ModResponse {
        gas_name: gas.name(),
        gas,
        ppo2,
        mod_m,
        mod_ft: metres_to_feet(mod_m),
        contingency_ppo2: 1.6,
        mod_contingency_m,
        mod_contingency_ft: metres_to_feet(mod_contingency_m),
        hypoxic,
        min_depth_m: hypoxic.then_some(min_depth),
        min_depth_ft: hypoxic.then(|| metres_to_feet(min_depth)),
        end_at_mod_m,
        end_at_mod_ft: metres_to_feet(end_at_mod_m),
    }))
}

#[derive(Debug, Deserialize)]
pub struct BestMixQuery {
    pub depth_m: Option<f64>,
    pub depth_ft: Option<f64>,
    pub ppo2: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct BestMixResponse {
    pub depth_m: f64,
    pub depth_ft: f64,
    pub ppo2: f64,
    /// Richest O2 % (rounded down) within the ppO2 limit; below 21 means even air is too rich.
    pub best_nitrox_percent: f64,
    /// "EAN34", or `None` when no nitrox works at that depth.
    pub recommended: Option<String>,
    /// MOD of the recommended mix at the requested ppO2.
    pub mod_m: Option<f64>,
    pub mod_ft: Option<f64>,
    /// ppO2 of air at that depth, for comparison.
    pub air_ppo2: f64,
    pub note: Option<String>,
}

pub async fn best_mix(
    State(state): St,
    Query(q): Query<BestMixQuery>,
) -> AppResult<Json<BestMixResponse>> {
    let (env, default_ppo2) = {
        let p = state.profile.lock().await;
        (p.environment(), p.max_ppo2)
    };
    let depth_m = match (q.depth_m, q.depth_ft) {
        (Some(m), _) => m,
        (None, Some(ft)) => dive_core::units::feet_to_metres(ft),
        _ => return Err(ApiError::bad_request("give depth_m=30 or depth_ft=100")),
    };
    if !(depth_m.is_finite() && (0.0..=200.0).contains(&depth_m)) {
        return Err(ApiError::bad_request("depth must be between 0 and 200 m"));
    }
    let ppo2 = check_ppo2(q.ppo2.unwrap_or(default_ppo2))?;
    let pct = best_nitrox_percent(depth_m, ppo2, &env);
    let (recommended, mod_m, note) = if pct < 21.0 {
        (
            None,
            None,
            Some(format!(
                "Even air is above ppO2 {ppo2:.2} at this depth. It needs a hypoxic trimix, which this planner does not cover."
            )),
        )
    } else {
        let gas = GasMix::nitrox(pct).map_err(|e| ApiError::internal("best mix", e))?;
        let note = (pct >= 100.0).then(|| "Pure oxygen stays within the limit here.".to_string());
        (Some(gas.name()), Some(gas.mod_m(ppo2, &env)), note)
    };
    Ok(Json(BestMixResponse {
        depth_m,
        depth_ft: metres_to_feet(depth_m),
        ppo2,
        best_nitrox_percent: pct,
        recommended,
        mod_m,
        mod_ft: mod_m.map(metres_to_feet),
        air_ppo2: dive_core::gas::AIR.ppo2(env.depth_to_pressure(depth_m)),
        note,
    }))
}

// ----------------------------------------------------------------- import

/// Reads the upload: raw XML body, or multipart/form-data with a file field.
async fn upload_bytes(req: Request) -> AppResult<(Bytes, Option<String>)> {
    let is_multipart = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("multipart/form-data"));
    if !is_multipart {
        let bytes = axum::body::to_bytes(req.into_body(), MAX_IMPORT_BYTES)
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "the file is too large (50 MB at most)",
                )
            })?;
        return Ok((bytes, None));
    }
    let mut form = Multipart::from_request(req, &())
        .await
        .map_err(|e| ApiError::bad_request(e.body_text()))?;
    while let Some(field) = form
        .next_field()
        .await
        .map_err(|e| ApiError::bad_request(e.body_text()))?
    {
        let file_name = field.file_name().map(str::to_owned);
        if file_name.is_some() || field.name() == Some("file") {
            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError::bad_request(e.body_text()))?;
            return Ok((bytes, file_name));
        }
    }
    Err(ApiError::bad_request("the form has no file field"))
}

pub async fn import_uddf(State(state): St, req: Request) -> AppResult<Json<ImportReport>> {
    let (bytes, file_name) = upload_bytes(req).await?;
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Err(ApiError::bad_request("the upload is empty"));
    }
    let report = tokio::task::spawn_blocking(move || {
        let text = String::from_utf8_lossy(&bytes);
        parse_uddf(text.trim_start_matches('\u{feff}'))
    })
    .await
    .map_err(|e| ApiError::internal("import failed", e))?
    .map_err(|e| ApiError::unprocessable(e.to_string()))?;
    let last = LastImport::new(file_name, report);
    state
        .store
        .save_last_import(&last)
        .await
        .map_err(|e| ApiError::internal("could not save the import", e))?;
    Ok(Json(last.report))
}

pub async fn last_import(State(state): St) -> AppResult<Json<Value>> {
    let last = state
        .store
        .load_last_import()
        .map_err(|e| ApiError::internal("could not read the last import", e))?;
    Ok(Json(json!(last)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ApplyRequest {
    pub use_sac: bool,
    pub gas_index: Option<usize>,
    pub cylinder_index: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ApplyResponse {
    pub profile: Profile,
    /// What changed, in plain language.
    pub applied: Vec<String>,
}

/// Turns an imported cylinder (water volume, maybe working pressure) into one
/// the planner can use; working pressure defaults to 3000 psi.
pub fn imported_cylinder(c: &dive_core::import::ImportedCylinder) -> Cylinder {
    let working_pressure_bar = c
        .working_pressure_bar
        .filter(|p| p.is_finite() && *p > 0.0)
        .unwrap_or_else(|| psi_to_bar(3000.0));
    Cylinder {
        name: format!("Imported {:.1} L", c.water_volume_l),
        water_volume_l: c.water_volume_l,
        working_pressure_bar,
    }
}

pub async fn import_apply(State(state): St, body: Bytes) -> AppResult<Json<ApplyResponse>> {
    let req: ApplyRequest = parse_json(&body)?;
    if !req.use_sac && req.gas_index.is_none() && req.cylinder_index.is_none() {
        return Err(ApiError::bad_request(
            "nothing to apply: set use_sac, gas_index or cylinder_index",
        ));
    }
    let last = state
        .store
        .load_last_import()
        .map_err(|e| ApiError::internal("could not read the last import", e))?
        .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "import a UDDF file first"))?;
    let report = &last.report;

    let mut current = state.profile.lock().await;
    let mut profile = current.clone();
    let mut applied = Vec::new();
    if req.use_sac {
        let sac = report.average_sac_l_min.ok_or_else(|| {
            ApiError::unprocessable("the import has no SAC (pressures or cylinder size missing)")
        })?;
        profile.sac_l_min = sac;
        applied.push(format!(
            "SAC set to {:.1} L/min ({:.2} cu ft/min)",
            sac,
            litres_to_cuft(sac)
        ));
    }
    if let Some(i) = req.gas_index {
        let gas = *report
            .gases
            .get(i)
            .ok_or_else(|| ApiError::bad_request(format!("no imported gas #{i}")))?;
        profile.gas = gas;
        applied.push(format!("gas set to {}", gas.name()));
    }
    if let Some(i) = req.cylinder_index {
        let c = report
            .cylinders
            .get(i)
            .ok_or_else(|| ApiError::bad_request(format!("no imported cylinder #{i}")))?;
        profile.cylinder = imported_cylinder(c);
        profile.cylinder_id = None;
        applied.push(format!("cylinder set to {}", profile.cylinder.name));
    }
    profile.validate().map_err(ApiError::unprocessable)?;
    state
        .store
        .save_profile(&profile)
        .await
        .map_err(|e| ApiError::internal("could not save the profile", e))?;
    *current = profile.clone();
    Ok(Json(ApplyResponse { profile, applied }))
}
