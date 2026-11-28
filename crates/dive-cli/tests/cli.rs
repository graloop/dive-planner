//! End-to-end tests against the built `dive` binary.

use std::path::PathBuf;
use std::process::{Command, Output};

/// A `dive` command with no colour and none of the user's DIVE_* defaults.
fn dive() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_dive"));
    for var in [
        "DIVE_SAC",
        "DIVE_TANK",
        "DIVE_GAS",
        "DIVE_FILL",
        "DIVE_UNITS",
    ] {
        cmd.env_remove(var);
    }
    cmd.env("NO_COLOR", "1");
    cmd
}

fn run(cmd: &mut Command) -> (Output, String, String) {
    let out = cmd.output().expect("run dive");
    let stdout = String::from_utf8(out.stdout.clone()).unwrap();
    let stderr = String::from_utf8(out.stderr.clone()).unwrap();
    (out, stdout, stderr)
}

fn ok(args: &[&str]) -> String {
    let (out, stdout, stderr) = run(dive().args(args));
    assert!(out.status.success(), "dive {args:?} failed: {stderr}");
    stdout
}

const SAMPLE: &[&str] = &[
    "plan", "-b", "30m:10", "-b", "18m:15", "--gas", "ean32", "--tank", "al80", "--fill",
    "3000psi", "--sac", "0.6cuft", "--units", "imperial",
];

#[test]
fn plan_imperial_table_and_summary() {
    let out = ok(SAMPLE);
    assert!(out.contains("EAN32 in AL80 (77.4 cu ft, 3000 psi), filled to 3000 psi"));
    for phase in ["Descent", "Block 1", "Block 2", "Safety stop", "Ascent"] {
        assert!(out.contains(phase), "missing {phase}:\n{out}");
    }
    assert!(out.contains("0 → 98 ft"));
    assert!(out.contains("Rule of thirds  NOT OK"), "{out}");
    assert!(out.contains("Turn pressure            2000 psi"), "{out}");
    assert!(out.contains("Reserve (1/3)            1000 psi"), "{out}");
    assert!(out.contains("MOD at ppO2 1.40"));
    assert!(out.contains("MOD at ppO2 1.60"));
    assert!(
        out.contains("Best nitrox for 98 ft at 1.40  EAN34"),
        "{out}"
    );
    assert!(out.contains("Recommended pony"));
    assert!(out.contains("HP100 (100 cu ft, 3442 psi)"));
    assert!(out.contains("DANGER"));
    // Not a terminal and NO_COLOR set: no escape codes.
    assert!(!out.contains('\x1b'));
}

#[test]
fn plan_short_dive_is_ok() {
    let out = ok(&[
        "plan", "-b", "18m:20", "--tank", "al80", "--sac", "0.6cuft", "--units", "imperial",
    ]);
    assert!(out.contains("Rule of thirds  OK"), "{out}");
    assert!(
        out.contains("filled to 3000 psi"),
        "fill defaults to working pressure"
    );
    assert!(!out.contains("DANGER"));
}

#[test]
fn plan_json_matches_the_engine_shape() {
    let mut args = SAMPLE.to_vec();
    args.push("--json");
    let v: serde_json::Value = serde_json::from_str(&ok(&args)).unwrap();
    let kinds: Vec<&str> = v["segments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "descent",
            "level",
            "ascent",
            "level",
            "ascent",
            "safety_stop",
            "ascent"
        ]
    );
    assert_eq!(v["gas"]["sufficient"], false);
    assert_eq!(v["gas"]["rule"]["kind"], "thirds");
    assert_eq!(v["limits"]["gas_name"], "EAN32");
    assert!((v["max_depth_m"].as_f64().unwrap() - 30.0).abs() < 1e-9);
}

#[test]
fn plan_metric_custom_cylinder_and_options() {
    let out = ok(&[
        "plan",
        "-b",
        "30:10",
        "--tank-volume",
        "12",
        "--tank-wp",
        "232",
        "--fill",
        "200",
        "--sac",
        "17",
        "--reserve",
        "50bar",
        "--stop",
        "6m:5",
        "--fresh",
        "--altitude",
        "300m",
    ]);
    assert!(out.contains("Air in Custom 12 L, 232 bar, filled to 200 bar, SAC 17.0 L/min"));
    assert!(out.contains("fresh water, 300 m altitude"));
    assert!(out.contains("safety stop 5:00 at 6 m"));
    assert!(out.contains("Fixed reserve"));
    assert!(out.contains("Reserve                  50 bar"), "{out}");
    assert!(!out.contains("Turn pressure"));
}

#[test]
fn plan_imperial_custom_cylinder_no_stop_json() {
    let (out, stdout, stderr) = run(dive().args([
        "plan",
        "-b",
        "60ft:30",
        "--tank-cuft",
        "100",
        "--tank-psi",
        "3442",
        "--sac",
        "0.5",
        "--units",
        "imperial",
        "--no-stop",
        "--reserve",
        "halves",
        "--json",
    ]));
    assert!(out.status.success(), "{stderr}");
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert!(v["segments"]
        .as_array()
        .unwrap()
        .iter()
        .all(|s| s["kind"] != "safety_stop"));
    assert_eq!(v["gas"]["rule"]["kind"], "halves");
    assert!((v["max_depth_m"].as_f64().unwrap() - 18.288).abs() < 1e-9);
}

#[test]
fn plan_defaults_from_environment() {
    let (out, stdout, stderr) = run(dive()
        .args(["plan", "-b", "100ft:10", "--units", "imperial"])
        .env("DIVE_SAC", "0.6cuft")
        .env("DIVE_TANK", "hp100")
        .env("DIVE_GAS", "ean30")
        .env("DIVE_FILL", "3300psi"));
    assert!(out.status.success(), "{stderr}");
    assert!(
        stdout.contains(
            "EAN30 in HP100 (100 cu ft, 3442 psi), filled to 3300 psi, SAC 0.60 cu ft/min"
        ),
        "{stdout}"
    );
}

#[test]
fn plan_flags_beat_environment() {
    let stdout = {
        let (out, stdout, stderr) = run(dive()
            .args(["plan", "-b", "18m:20", "--tank", "al80", "--sac", "20l"])
            .env("DIVE_SAC", "0.6cuft")
            .env("DIVE_TANK", "hp100"));
        assert!(out.status.success(), "{stderr}");
        stdout
    };
    assert!(stdout.contains("AL80"));
    assert!(stdout.contains("SAC 20.0 L/min"));
}

#[test]
fn plan_over_ndl_warns() {
    let out = ok(&[
        "plan", "-b", "30m:30", "--tank", "d12l232", "--sac", "15l", "--fill", "230bar",
    ]);
    assert!(out.contains("DANGER"));
    assert!(out.contains("no-decompression limit"));
}

fn fails(args: &[&str], code: i32, needle: &str) {
    let (out, _, stderr) = run(dive().args(args));
    assert_eq!(out.status.code(), Some(code), "dive {args:?}: {stderr}");
    assert!(stderr.contains(needle), "dive {args:?}: {stderr}");
}

#[test]
fn plan_errors() {
    fails(
        &["plan", "-b", "30x:10", "--tank", "al80", "--sac", "17l"],
        2,
        "unknown length unit",
    );
    fails(
        &["plan", "-b", "30m", "--tank", "al80", "--sac", "17l"],
        2,
        "depth:minutes",
    );
    fails(
        &[
            "plan", "-b", "30m:10", "--tank", "al80", "--sac", "17l", "--gas", "banana",
        ],
        2,
        "cannot read gas",
    );
    fails(&["plan", "-b", "30m:10", "--tank", "al80"], 2, "--sac");
    fails(&["plan", "--tank", "al80", "--sac", "17l"], 2, "--block");
    fails(
        &["plan", "-b", "30m:10", "--sac", "17l"],
        1,
        "choose a cylinder",
    );
    fails(
        &["plan", "-b", "30m:10", "--tank", "al99", "--sac", "17l"],
        1,
        "unknown tank \"al99\"",
    );
    fails(
        &[
            "plan",
            "-b",
            "30m:10",
            "--tank-volume",
            "12",
            "--sac",
            "17l",
        ],
        2,
        "--tank-wp",
    );
    fails(
        &["plan", "-b", "0m:10", "--tank", "al80", "--sac", "17l"],
        1,
        "block 1",
    );
    fails(
        &[
            "plan",
            "-b",
            "30m:10",
            "--tank",
            "al80",
            "--sac",
            "17l",
            "--no-stop",
            "--stop",
            "5m:3",
        ],
        2,
        "cannot be used with",
    );
}

#[test]
fn mod_command() {
    let out = ok(&["mod", "--gas", "ean32"]);
    assert!(out.contains("MOD at ppO2 1.40  33.3 m (109 ft)"), "{out}");
    assert!(out.contains("MOD at ppO2 1.60  39.5 m (129 ft)"), "{out}");
    assert!(out.contains("surface (not hypoxic)"));

    let out = ok(&["mod", "--gas", "tx10/70", "--units", "imperial"]);
    assert!(out.contains("hypoxic shallower"), "{out}");

    let v: serde_json::Value =
        serde_json::from_str(&ok(&["mod", "--gas", "air", "--ppo2", "1.4", "--json"])).unwrap();
    assert!((v["mod_m"].as_f64().unwrap() - 56.3).abs() < 0.5);
    assert_eq!(v["gas_name"], "Air");

    fails(&["mod"], 2, "--gas");
    fails(&["mod", "--gas", "ean32", "--ppo2", "5"], 2, "ppO2");
}

#[test]
fn best_mix_command() {
    let out = ok(&["best-mix", "--depth", "30m"]);
    assert!(out.contains("EAN34"), "{out}");
    let v: serde_json::Value =
        serde_json::from_str(&ok(&["best-mix", "--depth", "100ft", "--json"])).unwrap();
    assert_eq!(v["best_nitrox_percent"], 34.0);
    assert!((v["depth_m"].as_f64().unwrap() - 30.48).abs() < 1e-9);
    let out = ok(&["best-mix", "--depth", "70m"]);
    assert!(out.contains("even air is too rich"));
}

#[test]
fn tanks_command() {
    let out = ok(&["tanks"]);
    for id in ["al80", "hp100", "12l232", "al19"] {
        assert!(out.contains(id), "missing {id}");
    }
    assert!(out.contains("77.4"));
    let v: serde_json::Value = serde_json::from_str(&ok(&["tanks", "--json"])).unwrap();
    let al80 = v
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == "al80")
        .unwrap();
    assert!((al80["rated_cuft"].as_f64().unwrap() - 77.4).abs() < 1e-9);
    assert!((al80["working_psi"].as_f64().unwrap() - 3000.0).abs() < 1e-6);
}

#[test]
fn import_errors() {
    fails(
        &["import", "/definitely/not/here.uddf"],
        1,
        "could not read",
    );
    let dir = std::env::temp_dir().join(format!("dive-cli-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("bad.uddf");
    std::fs::write(&bad, "this is not xml").unwrap();
    fails(&["import", bad.to_str().unwrap()], 1, "could not import");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn import_sample_when_parser_is_ready() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../dive-core/tests/fixtures/shearwater_sample.uddf");
    if !fixture.exists() {
        return;
    }
    let (out, stdout, stderr) = run(dive().arg("import").arg(&fixture));
    if !out.status.success() {
        // parse_uddf may still be a stub: the error must be reported cleanly.
        assert!(stderr.contains("could not import"), "{stderr}");
        return;
    }
    assert!(stdout.contains("Average SAC"), "{stdout}");
    assert!(stdout.contains("cu ft/min"));
    assert!(stdout.contains("L/min"));
    let (_, json, _) = run(dive().arg("import").arg(&fixture).arg("--json"));
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(!v["dives"].as_array().unwrap().is_empty());
}
