//! Shearwater Cloud UDDF export → ImportReport, end to end.
//!
//! Expected SACs were computed independently (Python, trapezoid over the same
//! samples, salt water 1030 kg/m³, 1.01325 bar surface).

use dive_core::import::{parse_uddf, ImportError, ImportReport};
use dive_core::GasMix;

const SAMPLE: &str = include_str!("fixtures/shearwater_sample.uddf");

fn report() -> ImportReport {
    parse_uddf(SAMPLE).expect("fixture parses")
}

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn reads_every_dive_with_its_summary() {
    let r = report();
    let ids: Vec<_> = r.dives.iter().map(|d| d.id.as_deref().unwrap()).collect();
    assert_eq!(ids, ["SW-1001", "SW-1002", "SW-1003", "SW-1004", "SW-1005"]);
    let d = &r.dives[0];
    assert_eq!(d.datetime.as_deref(), Some("2025-07-12T09:14:00"));
    assert_eq!(d.max_depth_m, 22.4);
    assert_eq!(d.average_depth_m, 15.78);
    assert_eq!(d.duration_min, 49.0);
    assert_eq!(d.gas, Some(GasMix { o2: 0.32, he: 0.0 }));
    assert_eq!(d.cylinder.as_ref().unwrap().water_volume_l, 11.1);
    assert_eq!(d.start_pressure_bar, Some(207.0));
    assert_eq!(d.end_pressure_bar, Some(76.0));
    assert_eq!(r.computer.as_deref(), Some("Perdix 2, serial 4F2A91C7"));
}

#[test]
fn sac_per_dive_and_weighted_average() {
    let r = report();
    let sac: Vec<_> = r.dives.iter().map(|d| d.sac_l_min).collect();
    close(sac[0].unwrap(), 11.533292734570217);
    // Pressures only in the transmitter samples (first reading is a 0 placeholder).
    close(sac[1].unwrap(), 10.632348905168303);
    assert_eq!(r.dives[1].start_pressure_bar, Some(195.0));
    assert_eq!(r.dives[1].end_pressure_bar, Some(92.0));
    // No tank size, and a 3-minute dip.
    assert_eq!(sac[2], None);
    assert_eq!(sac[3], None);
    close(sac[4].unwrap(), 13.696056111535496);
    // Total litres / total surface-equivalent minutes.
    close(r.average_sac_l_min.unwrap(), 11.918574441381455);
}

#[test]
fn gases_and_cylinders_most_used_first() {
    let r = report();
    assert_eq!(
        r.gases,
        vec![GasMix { o2: 0.32, he: 0.0 }, GasMix { o2: 0.21, he: 0.0 }]
    );
    let volumes: Vec<f64> = r.cylinders.iter().map(|c| c.water_volume_l).collect();
    assert_eq!(volumes, vec![11.1, 12.0]);
}

#[test]
fn notes_explain_the_skipped_dives() {
    let r = report();
    assert_eq!(r.notes.len(), 2, "{:?}", r.notes);
    assert!(r.notes[0].starts_with("Dive 3 (2025-07-13T08:40:00)"));
    assert!(r.notes[0].contains("no tank size"));
    assert!(r.notes[1].starts_with("Dive 4"));
    assert!(r.notes[1].contains("shorter than 5 minutes"));
}

#[test]
fn report_serializes_to_json() {
    let json = serde_json::to_value(report()).unwrap();
    assert_eq!(json["dives"].as_array().unwrap().len(), 5);
    assert_eq!(json["gases"][0]["o2"], 0.32);
    let back: ImportReport = serde_json::from_value(json).unwrap();
    assert_eq!(back, report());
}

#[test]
fn rejects_other_files() {
    assert!(matches!(
        parse_uddf("Date,Depth\n"),
        Err(ImportError::Xml(_))
    ));
    assert!(matches!(
        parse_uddf(r#"<?xml version="1.0"?><gpx version="1.1"/>"#),
        Err(ImportError::NotUddf(_))
    ));
    assert_eq!(
        parse_uddf(r#"<uddf xmlns="http://www.streit.cc/uddf/3.2/" version="3.2.0"/>"#),
        Err(ImportError::NoDives)
    );
}
