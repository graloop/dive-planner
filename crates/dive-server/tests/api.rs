use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use base64::Engine;
use dive_core::import::{ImportReport, ImportedCylinder};
use dive_core::GasMix;
use dive_server::store::{LastImport, LAST_IMPORT_FILE, PROFILE_FILE};
use dive_server::{router, AppState, Config};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tempfile::TempDir;
use tower::ServiceExt;

fn app_with(dir: &TempDir, password: Option<&str>) -> Router {
    let state: Arc<AppState> =
        AppState::new(dir.path(), password.map(str::to_owned)).expect("state");
    router(state)
}

fn app() -> (TempDir, Router) {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir, None);
    (dir, app)
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, Vec<u8>) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
    (status, body)
}

async fn get_json(app: &Router, uri: &str) -> (StatusCode, Value) {
    let (s, b) = send(app, Request::get(uri).body(Body::empty()).unwrap()).await;
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

async fn send_json(app: &Router, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let (s, b) = send(app, req).await;
    (s, serde_json::from_slice(&b).unwrap_or(Value::Null))
}

fn approx(v: &Value, expected: f64, tol: f64) -> bool {
    (v.as_f64().unwrap() - expected).abs() < tol
}

#[tokio::test]
async fn health() {
    let (_d, app) = app();
    let (s, v) = get_json(&app, "/api/health").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["status"], "ok");
}

#[tokio::test]
async fn profile_defaults_and_roundtrip() {
    let (dir, app) = app();
    let (s, mut p) = get_json(&app, "/api/profile").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["units"]["pressure"], "psi");
    assert_eq!(p["units"]["volume"], "cuft");
    assert_eq!(p["units"]["depth"], "m");
    assert_eq!(p["cylinder_id"], "al80");
    assert!(approx(&p["sac_l_min"], 16.99, 0.01));
    assert!(approx(&p["start_pressure_bar"], 206.84, 0.01));
    assert_eq!(p["reserve"]["kind"], "thirds");

    p["units"]["depth"] = json!("ft");
    p["max_ppo2"] = json!(1.3);
    p["gas"] = json!({"o2": 0.32, "he": 0.0});
    p["plans"] = json!([{"name": "Reef", "blocks": [{"depth_m": 18, "minutes": 40}]}]);
    let (s, saved) = send_json(&app, Method::PUT, "/api/profile", p.clone()).await;
    assert_eq!(s, StatusCode::OK, "{saved}");
    let (_, again) = get_json(&app, "/api/profile").await;
    assert_eq!(again["units"]["depth"], "ft");
    assert_eq!(again["max_ppo2"], 1.3);
    assert_eq!(again["plans"][0]["name"], "Reef");

    // Persisted to disk, and a fresh server picks it up.
    assert!(dir.path().join(PROFILE_FILE).exists());
    let app2 = app_with(&dir, None);
    let (_, reloaded) = get_json(&app2, "/api/profile").await;
    assert_eq!(reloaded, again);
}

#[tokio::test]
async fn profile_put_rejects_bad_values() {
    let (_d, app) = app();
    let (s, v) = send_json(&app, Method::PUT, "/api/profile", json!({"max_ppo2": 2.5})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("ppO2"), "{v}");

    let req = Request::put("/api/profile")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{not json"))
        .unwrap();
    let (s, _) = send(&app, req).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn cylinders_list() {
    let (_d, app) = app();
    let (s, v) = get_json(&app, "/api/cylinders").await;
    assert_eq!(s, StatusCode::OK);
    let al80 = v["cylinders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "al80")
        .unwrap();
    assert!(approx(&al80["rated_cuft"], 77.4, 1e-6));
    assert!(approx(&al80["working_pressure_psi"], 3000.0, 1e-6));
    assert!(v["ponies"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["id"] == "al19"));
}

#[tokio::test]
async fn plan_full_input() {
    let (_d, app) = app();
    let body = json!({
        "blocks": [{"depth_m": 30, "minutes": 10}, {"depth_m": 18, "minutes": 15}],
        "gas": {"o2": 0.32},
        "cylinder": {"name": "AL80", "water_volume_l": 11.1, "working_pressure_bar": 207},
        "start_pressure_bar": 207,
        "sac_l_min": 17
    });
    let (s, v) = send_json(&app, Method::POST, "/api/plan", body).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["max_depth_m"], 30.0);
    assert_eq!(v["limits"]["gas_name"], "EAN32");
    assert!(approx(&v["limits"]["mod_m"], 33.2, 0.2));
    assert!(v["gas"]["used_l"].as_f64().unwrap() > 0.0);
    assert!(v["segments"].as_array().unwrap().len() >= 5);
}

#[tokio::test]
async fn plan_uses_profile_defaults_and_shorthands() {
    let (_d, app) = app();
    let body = json!({
        "blocks": [{"depth_m": 30, "minutes": 10}, {"depth_m": 18, "minutes": 15}],
        "gas": "ean32",
        "cylinder": "al80"
    });
    let (s, v) = send_json(&app, Method::POST, "/api/plan", body).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    // Profile default start pressure (3000 psi) applies.
    assert!(approx(&v["gas"]["start_bar"], 206.84, 0.01));
    assert_eq!(v["gas"]["rule"]["kind"], "thirds");
    assert!(v["gas"]["turn_pressure_bar"].is_number());
}

#[tokio::test]
async fn plan_errors_are_422() {
    let (_d, app) = app();
    let (s, v) = send_json(&app, Method::POST, "/api/plan", json!({"blocks": []})).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["error"].as_str().unwrap().contains("block"), "{v}");

    let (s, _) = send_json(
        &app,
        Method::POST,
        "/api/plan",
        json!({"blocks": [{"depth_m": -5, "minutes": 10}]}),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);

    let (s, _) = send_json(
        &app,
        Method::POST,
        "/api/plan",
        json!({"blocks": [{"depth_m": 10, "minutes": 10}], "gas": "banana"}),
    )
    .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn mod_and_best_mix() {
    let (_d, app) = app();
    let (s, v) = get_json(&app, "/api/mod?gas=ean32&ppo2=1.4").await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(approx(&v["mod_m"], 33.2, 0.2));
    assert!(approx(&v["mod_ft"], 33.2 / 0.3048, 1.0));
    assert!(v["mod_contingency_m"].as_f64().unwrap() > 39.0);
    assert_eq!(v["hypoxic"], false);
    assert!(v["min_depth_m"].is_null());

    let (s, v2) = get_json(&app, "/api/mod?o2=32&ppo2=1.4").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v2["mod_m"], v["mod_m"]);

    let (_, tx) = get_json(&app, "/api/mod?gas=tx10/70&ppo2=1.4").await;
    assert_eq!(tx["hypoxic"], true);
    assert!(tx["min_depth_m"].as_f64().unwrap() > 5.0);
    assert!(tx["end_at_mod_m"].as_f64().unwrap() < tx["mod_m"].as_f64().unwrap());

    let (s, _) = get_json(&app, "/api/mod?gas=banana").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = get_json(&app, "/api/mod").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, b) = get_json(&app, "/api/best-mix?depth_m=30&ppo2=1.4").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(b["best_nitrox_percent"], 34.0);
    assert_eq!(b["recommended"], "EAN34");

    let (_, deep) = get_json(&app, "/api/best-mix?depth_m=70&ppo2=1.4").await;
    assert!(deep["recommended"].is_null());
    assert!(deep["note"].is_string());
}

#[tokio::test]
async fn import_rejects_garbage() {
    let (_d, app) = app();
    let req = Request::post("/api/import/uddf")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from("this is not a dive log"))
        .unwrap();
    let (s, b) = send(&app, req).await;
    assert_eq!(
        s,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        String::from_utf8_lossy(&b)
    );
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert!(v["error"].is_string());

    let req = Request::post("/api/import/uddf")
        .body(Body::empty())
        .unwrap();
    let (s, _) = send(&app, req).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn import_accepts_multipart_upload() {
    let (_d, app) = app();
    let boundary = "XyZboundary";
    let body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dives.uddf\"\r\n\
         Content-Type: application/xml\r\n\r\nnot really uddf\r\n--{boundary}--\r\n"
    );
    let req = Request::post("/api/import/uddf")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(body))
        .unwrap();
    let (s, _) = send(&app, req).await;
    // The file reached the parser (which rejects it), rather than failing as a bad form.
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn import_apply_updates_profile() {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir, None);

    // Nothing imported yet.
    let (s, _) = send_json(
        &app,
        Method::POST,
        "/api/import/apply",
        json!({"use_sac": true}),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let report = ImportReport {
        average_sac_l_min: Some(14.5),
        gases: vec![GasMix::nitrox(32.0).unwrap()],
        cylinders: vec![ImportedCylinder {
            water_volume_l: 11.1,
            working_pressure_bar: None,
        }],
        ..Default::default()
    };
    let last = LastImport::new(Some("x.uddf".into()), report);
    std::fs::write(
        dir.path().join(LAST_IMPORT_FILE),
        serde_json::to_vec(&last).unwrap(),
    )
    .unwrap();

    let (s, v) = get_json(&app, "/api/import/last").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["file_name"], "x.uddf");

    let (s, v) = send_json(
        &app,
        Method::POST,
        "/api/import/apply",
        json!({"use_sac": true, "gas_index": 0, "cylinder_index": 0}),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["applied"].as_array().unwrap().len(), 3);
    let (_, p) = get_json(&app, "/api/profile").await;
    assert_eq!(p["sac_l_min"], 14.5);
    assert_eq!(p["gas"]["o2"], 0.32);
    assert_eq!(p["cylinder"]["name"], "Imported 11.1 L");
    assert!(approx(&p["cylinder"]["working_pressure_bar"], 206.84, 0.01));
    assert!(p["cylinder_id"].is_null());

    let (s, _) = send_json(
        &app,
        Method::POST,
        "/api/import/apply",
        json!({"gas_index": 5}),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = send_json(&app, Method::POST, "/api/import/apply", json!({})).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn password_is_required_when_set() {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir, Some("s3cret"));

    for uri in ["/", "/app.js", "/api/profile", "/api/cylinders", "/nope"] {
        let res = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{uri}");
        assert!(res
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("Basic"));
    }
    let (s, _) = send_json(&app, Method::PUT, "/api/profile", json!({})).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let auth = |pw: &str| {
        format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("anyone:{pw}"))
        )
    };
    let req = Request::get("/api/profile")
        .header(header::AUTHORIZATION, auth("wrong"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, req).await.0, StatusCode::UNAUTHORIZED);

    let req = Request::get("/api/profile")
        .header(header::AUTHORIZATION, auth("s3cret"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, req).await.0, StatusCode::OK);
}

#[tokio::test]
async fn health_needs_no_password() {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir, Some("s3cret"));
    let (s, v) = get_json(&app, "/api/health").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["status"], "ok");
    // A wrong password does not get in the way either.
    let req = Request::get("/api/health")
        .header(header::AUTHORIZATION, "Basic Zm9vOmJhcg==")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&app, req).await.0, StatusCode::OK);
    // Only the exact path is open.
    let (s, _) = get_json(&app, "/api/health/x").await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn ui_assets_have_etags_and_revalidate() {
    let (_d, app) = app();
    for uri in ["/", "/app.js", "/style.css", "/favicon.svg"] {
        let res = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{uri}");
        let h = res.headers();
        assert_eq!(h[header::CACHE_CONTROL], "no-cache", "{uri}");
        assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff", "{uri}");
        let etag = h[header::ETAG].clone();
        assert!(
            etag.to_str().unwrap().starts_with("W/\""),
            "{uri}: weak ETag (shared by gzip and identity encodings)"
        );

        let res = app
            .clone()
            .oneshot(
                Request::get(uri)
                    .header(header::IF_NONE_MATCH, etag.clone())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_MODIFIED, "{uri}");
        assert_eq!(res.headers()[header::ETAG], etag);
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-cache");
        let body = res.into_body().collect().await.unwrap().to_bytes();
        assert!(body.is_empty());

        let req = Request::get(uri)
            .header(header::IF_NONE_MATCH, "\"stale\"")
            .body(Body::empty())
            .unwrap();
        assert_eq!(send(&app, req).await.0, StatusCode::OK, "{uri}");
    }
    let res = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert!(res.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .contains("default-src 'self'"));
}

#[tokio::test]
async fn responses_are_compressed() {
    let (_d, app) = app();
    for (uri, enc) in [
        ("/app.js", "gzip"),
        ("/", "gzip"),
        ("/api/cylinders", "gzip"),
    ] {
        let res = app
            .clone()
            .oneshot(
                Request::get(uri)
                    .header(header::ACCEPT_ENCODING, enc)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{uri}");
        assert_eq!(res.headers()[header::CONTENT_ENCODING], enc, "{uri}");
    }
    // No Accept-Encoding, no compression.
    let res = app
        .clone()
        .oneshot(Request::get("/app.js").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert!(res.headers().get(header::CONTENT_ENCODING).is_none());
}

#[tokio::test]
async fn body_limits() {
    let (_d, app) = app();
    // 2 MB of JSON is too much for the profile...
    let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(2 * 1024 * 1024));
    let req = Request::put("/api/profile")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(big.clone()))
        .unwrap();
    assert_eq!(send(&app, req).await.0, StatusCode::PAYLOAD_TOO_LARGE);
    // ...but the import route accepts it (and rejects it as not UDDF).
    let req = Request::post("/api/import/uddf")
        .header(header::CONTENT_TYPE, "application/xml")
        .body(Body::from(big))
        .unwrap();
    let (s, _) = send(&app, req).await;
    assert_ne!(s, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn concurrent_profile_puts_do_not_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(&dir, None);
    let (_, base) = get_json(&app, "/api/profile").await;
    let mut tasks = Vec::new();
    for i in 0..16 {
        let app = app.clone();
        let mut p = base.clone();
        p["sac_l_min"] = json!(10.0 + f64::from(i));
        tasks.push(tokio::spawn(async move {
            send_json(&app, Method::PUT, "/api/profile", p).await.0
        }));
    }
    for t in tasks {
        assert_eq!(t.await.unwrap(), StatusCode::OK);
    }
    let on_disk: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join(PROFILE_FILE)).unwrap()).unwrap();
    let (_, served) = get_json(&app, "/api/profile").await;
    assert_eq!(on_disk, served);
}

#[tokio::test(flavor = "multi_thread")]
async fn healthcheck_against_a_live_server() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::new(dir.path(), Some("s3cret".into())).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, router(state)).await });

    let configured = format!("0.0.0.0:{}", addr.port());
    let ok = tokio::task::spawn_blocking(move || dive_server::healthcheck::check(&configured))
        .await
        .unwrap();
    assert_eq!(ok, Ok(()));
    server.abort();
    let _ = server.await;

    // Nothing listening any more.
    let configured = format!("127.0.0.1:{}", addr.port());
    let err = tokio::task::spawn_blocking(move || dive_server::healthcheck::check(&configured))
        .await
        .unwrap();
    assert!(err.is_err());
}

#[tokio::test]
async fn ui_is_served() {
    let (_d, app) = app();
    let res = app
        .clone()
        .oneshot(Request::get("/").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .starts_with("text/html"));
    let html =
        String::from_utf8(res.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert!(html.contains("<title>Dive Planner</title>"));
    assert!(html.contains("app.js"));

    for (uri, ct) in [("/app.js", "text/javascript"), ("/style.css", "text/css")] {
        let res = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{uri}");
        assert!(res.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with(ct));
    }
    let (s, _) = get_json(&app, "/api/nope").await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[test]
fn config_from_env() {
    let c = Config::from_lookup(|_| None);
    assert_eq!(c.addr, "0.0.0.0:8080");
    assert_eq!(c.data_dir, std::path::PathBuf::from("./data"));
    assert_eq!(c.password, None);

    let c = Config::from_lookup(|k| match k {
        "DIVE_PLANNER_ADDR" => Some("127.0.0.1:9000".into()),
        "DIVE_PLANNER_DATA" => Some("/srv/dive".into()),
        "DIVE_PLANNER_PASSWORD" => Some("pw".into()),
        _ => None,
    });
    assert_eq!(c.addr, "127.0.0.1:9000");
    assert_eq!(c.password.as_deref(), Some("pw"));

    let c = Config::from_lookup(|k| (k == "DIVE_PLANNER_PASSWORD").then(String::new));
    assert_eq!(c.password, None);
}

#[tokio::test]
async fn corrupt_profile_falls_back_to_defaults() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join(PROFILE_FILE), "{ broken").unwrap();
    let app = app_with(&dir, None);
    let (s, p) = get_json(&app, "/api/profile").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p["cylinder_id"], "al80");
    assert!(dir.path().join("profile.json.bad").exists());
}
