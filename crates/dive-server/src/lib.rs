//! Self-hosted dive planner: JSON API over `dive-core` plus an embedded web UI.

pub mod api;
pub mod auth;
pub mod healthcheck;
pub mod profile;
pub mod store;
mod ui;

use std::convert::Infallible;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::Router;
use tokio::sync::Mutex;
use tower_http::compression::{CompressionLayer, CompressionLevel};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;

use crate::profile::Profile;
use crate::store::Store;

/// Largest UDDF upload accepted (Shearwater exports of many dives get big).
pub const MAX_IMPORT_BYTES: usize = 50 * 1024 * 1024;

/// Largest request body everywhere else (profiles and plans are a few KB).
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// Time allowed for a request, body included.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Time allowed for a UDDF upload (50 MB from a phone on a slow uplink).
pub const IMPORT_TIMEOUT: Duration = Duration::from_secs(300);

/// Runtime settings, read from the environment.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `DIVE_PLANNER_ADDR`, default `0.0.0.0:8080`.
    pub addr: String,
    /// `DIVE_PLANNER_DATA`, default `./data`.
    pub data_dir: PathBuf,
    /// `DIVE_PLANNER_PASSWORD`; when set, HTTP Basic auth is required.
    pub password: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            addr: "0.0.0.0:8080".into(),
            data_dir: PathBuf::from("./data"),
            password: None,
        }
    }
}

impl Config {
    pub fn from_env() -> Self {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// Like [`Config::from_env`] but reads variables through `get` (for tests).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let d = Self::default();
        let non_empty = |k: &str| get(k).filter(|v| !v.trim().is_empty());
        Self {
            addr: non_empty("DIVE_PLANNER_ADDR").unwrap_or(d.addr),
            data_dir: non_empty("DIVE_PLANNER_DATA")
                .map(PathBuf::from)
                .unwrap_or(d.data_dir),
            // A password is used verbatim (spaces included) but empty means none.
            password: get("DIVE_PLANNER_PASSWORD").filter(|v| !v.is_empty()),
        }
    }
}

pub struct AppState {
    pub store: Store,
    pub profile: Mutex<Profile>,
    pub password: Option<String>,
}

impl AppState {
    /// Opens (and creates) the data directory and loads the saved profile.
    pub fn new(data_dir: impl Into<PathBuf>, password: Option<String>) -> io::Result<Arc<Self>> {
        let store = Store::open(data_dir)?;
        let profile = store.load_profile()?;
        Ok(Arc::new(Self {
            store,
            profile: Mutex::new(profile),
            password,
        }))
    }
}

/// The whole application: API, web UI and (optional) password check.
///
/// `/api/health` is always reachable without the password so container and
/// uptime checks work; every other route needs it when one is set.
pub fn router(state: Arc<AppState>) -> Router {
    let timeout = |d| TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, d);
    Router::new()
        .route("/", get(ui::index))
        .route("/app.js", get(ui::script))
        .route("/style.css", get(ui::style))
        .route("/favicon.svg", get(ui::favicon))
        .route("/api/profile", get(api::get_profile).put(api::put_profile))
        .route("/api/cylinders", get(api::cylinders))
        .route("/api/plan", post(api::plan))
        .route("/api/mod", get(api::mod_calc))
        .route("/api/best-mix", get(api::best_mix))
        .route("/api/import/last", get(api::last_import))
        .route("/api/import/apply", post(api::import_apply))
        // Applies to the routes above only.
        .layer(timeout(REQUEST_TIMEOUT))
        .route(
            "/api/import/uddf",
            post(api::import_uddf)
                .layer::<_, Infallible>(DefaultBodyLimit::max(MAX_IMPORT_BYTES))
                .layer::<_, Infallible>(timeout(IMPORT_TIMEOUT)),
        )
        .fallback(api::not_found)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_password,
        ))
        // Added after the auth layer, so not wrapped by it.
        .route("/api/health", get(api::health))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        // gzip only: brotli was 4-8% smaller but added ~1 MB to the binary and
        // cost noticeably more CPU. Level 5 is within 1% of gzip's default size.
        .layer(
            CompressionLayer::new()
                .gzip(true)
                .quality(CompressionLevel::Precise(5)),
        )
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
