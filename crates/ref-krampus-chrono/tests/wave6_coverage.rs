// Wave6 thin-coverage: ref-krampus-chrono had 1 manifest test / 410 src LOC.
use ref_krampus_chrono::handle_op;
use serde_json::json;

#[test]
fn parse_iso_date_exact_epoch() {
    let r = handle_op("parse", &json!({"raw": "2026-12-29"})).unwrap();
    assert_eq!(r["epoch"], 1798502400.0);
    assert_eq!(r["iso"], "2026-12-29T00:00:00Z");
}

#[test]
fn parse_leap_day_and_offset() {
    let r = handle_op("parse", &json!({"raw": "2024-02-29T12:30:15Z"})).unwrap();
    assert_eq!(r["epoch"], 1709209815.0);
    // +01:00 local 01:00 is 00:00 UTC.
    let r = handle_op("parse", &json!({"raw": "2026-01-01T01:00:00+01:00"})).unwrap();
    assert_eq!(r["epoch"], 1767225600.0);
    assert_eq!(r["iso"], "2026-01-01T00:00:00Z");
}

#[test]
fn parse_month_name_and_invalid_dates_are_null() {
    let r = handle_op("parse", &json!({"raw": "December 29th, 2026"})).unwrap();
    assert_eq!(r["epoch"], 1798502400.0);
    for bad in ["2023-02-29", "2026-13-01", "2026-04-31", "not a date", ""] {
        let r = handle_op("parse", &json!({"raw": bad})).unwrap();
        assert!(r["epoch"].is_null(), "{bad}");
        assert!(r["iso"].is_null(), "{bad}");
    }
}

#[test]
fn file_date_frontmatter_beats_path_and_mtime_fallback() {
    let r = handle_op(
        "file_date",
        &json!({"path": "notes/2025-06-15_report.md",
                "text": "date: 2026-12-29\nbody", "mtime": 1000.0}),
    )
    .unwrap();
    assert_eq!(r["source"], "content_frontmatter");
    assert_eq!(r["timestamp_epoch"], 1798502400.0);
    assert_eq!(r["confidence_bps"], 9500);
    assert!(r["candidate_count"].as_u64().unwrap() >= 2);

    let r = handle_op(
        "file_date",
        &json!({"path": "x.md", "text": "", "mtime": 1767225600.0}),
    )
    .unwrap();
    assert_eq!(r["source"], "os_mtime");
    assert_eq!(r["confidence_bps"], 3500);

    let r = handle_op("file_date", &json!({"path": "x.md", "text": ""})).unwrap();
    assert_eq!(r["source"], "missing");
    assert_eq!(r["timestamp_epoch"], 0.0);
}

#[test]
fn circadian_curve_normalized_and_empty() {
    let r = handle_op(
        "circadian",
        &json!({"timestamps": [0.0], "bins": 4, "sigma": 1.35}),
    )
    .unwrap();
    let curve: Vec<f64> = serde_json::from_value(r["curve"].clone()).unwrap();
    assert_eq!(curve.len(), 4);
    assert!((curve[0] - 1.0).abs() < 1e-12, "{curve:?}");
    assert!(curve.iter().all(|v| (0.0..=1.0).contains(v)));
    assert!(curve.iter().any(|v| *v == 0.0));

    let r = handle_op("circadian", &json!({"timestamps": [], "bins": 3})).unwrap();
    assert_eq!(r["curve"], json!([0.0, 0.0, 0.0]));
    assert!(handle_op("circadian", &json!({"timestamps": [0.0], "bins": 0})).is_err());
}

#[test]
fn circadian_match_identical_scores_100() {
    let inp = json!({"a_times": [0.0, 3600.0], "b_times": [0.0, 3600.0], "bins": 24});
    let r = handle_op("circadian_match", &inp).unwrap();
    assert!((r["pearson_r"].as_f64().unwrap() - 1.0).abs() < 1e-9);
    assert!((r["dead_zone_overlap"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert!((r["score"].as_f64().unwrap() - 100.0).abs() < 1e-9);
    assert!(handle_op("nope", &json!({})).is_err());
}
