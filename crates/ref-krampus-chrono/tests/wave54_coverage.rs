use ref_krampus_chrono::handle_op;
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("parse", &json!({"raw": "2026-01-01T01:00:00+01:00"})).unwrap();
    assert_eq!(r["epoch"], 1767225600.0);
    let r = handle_op("parse", &json!({"raw": "garbage"})).unwrap();
    assert!(r["epoch"].is_null());
    let r = handle_op(
        "file_date",
        &json!({"path": "x.md", "text": "", "mtime": 1767225600.0, "birthtime": 1000.0}),
    )
    .unwrap();
    assert_eq!(r["source"], "os_birthtime");
    let r = handle_op("circadian", &json!({"timestamps": [], "bins": 3})).unwrap();
    assert_eq!(r["curve"], json!([0.0, 0.0, 0.0]));
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op("parse", &json!({"raw": "2026-01-01", "tz": "UTC"})).is_err());
    assert!(handle_op("candidates", &json!({"path": "x.md", "depth": 2})).is_err());
    assert!(handle_op("circadian", &json!({"timestamps": [0.0], "bin": 4})).is_err());
    assert!(handle_op(
        "circadian_match",
        &json!({"a_times": [0.0], "b_times": [0.0], "sigma": 1.0})
    )
    .is_err());
    for bad in [json!("x"), json!([1]), json!(null)] {
        assert!(handle_op("parse", &bad).is_err(), "{bad}");
        assert!(handle_op("circadian", &bad).is_err(), "{bad}");
    }
}

#[test]
fn mistyped_shadowed_fields_rejected() {
    // text/mtime/birthtime mistypes were silently dropped to ""/None.
    assert!(handle_op("file_date", &json!({"path": "x.md", "text": 123})).is_err());
    assert!(handle_op("file_date", &json!({"path": "x.md", "mtime": "soon"})).is_err());
    assert!(handle_op("file_date", &json!({"path": "x.md", "birthtime": true})).is_err());
    assert!(handle_op("candidates", &json!({"path": "x.md", "mtime": null})).is_err());
    // bins mistypes silently defaulted to 48.
    for bad in [json!("48"), json!(1.5), json!(null), json!(-4), json!(true)] {
        assert!(
            handle_op("circadian", &json!({"timestamps": [0.0], "bins": bad})).is_err(),
            "{bad}"
        );
        assert!(
            handle_op(
                "circadian_match",
                &json!({"a_times": [0.0], "b_times": [0.0], "bins": bad})
            )
            .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn circadian_parameter_ranges_enforced() {
    for sigma in [0.0, -1.0, 1e6] {
        assert!(
            handle_op(
                "circadian",
                &json!({"timestamps": [0.0], "bins": 4, "sigma": sigma})
            )
            .is_err(),
            "sigma {sigma}"
        );
    }
    assert!(handle_op("circadian", &json!({"timestamps": [0.0], "bins": 200000})).is_err());
    for dq in [-0.1, 1.1] {
        assert!(
            handle_op(
                "circadian_match",
                &json!({"a_times": [0.0], "b_times": [0.0], "dead_quantile": dq})
            )
            .is_err(),
            "dq {dq}"
        );
    }
    // Vacuous match: both empty scored 66 via all-dead overlap.
    assert!(handle_op("circadian_match", &json!({"a_times": [], "b_times": []})).is_err());
    assert!(handle_op("circadian_match", &json!({"a_times": [], "b_times": [0.0]})).is_err());
    let big = vec![0.0; 100_001];
    assert!(handle_op("circadian", &json!({"timestamps": big})).is_err());
}

#[test]
fn os_times_range_enforced() {
    assert!(handle_op("file_date", &json!({"path": "x.md", "mtime": -5.0})).is_err());
    assert!(handle_op("file_date", &json!({"path": "x.md", "birthtime": -5.0})).is_err());
    assert!(handle_op("file_date", &json!({"path": "x.md", "mtime": 1e15})).is_err());
    assert!(handle_op("candidates", &json!({"path": "x.md", "birthtime": 1e300})).is_err());
}

#[test]
fn parse_offset_and_length_bounds() {
    // Offset components were unchecked: +99:99 shifted the epoch silently.
    for bad in [
        "2026-01-01T00:00:00+99:99",
        "2026-01-01T00:00:00+24:00",
        "2026-01-01T00:00:00+01:60",
    ] {
        let r = handle_op("parse", &json!({"raw": bad})).unwrap();
        assert!(r["epoch"].is_null(), "{bad}");
    }
    let r = handle_op("parse", &json!({"raw": "2026-01-01T14:00:00+14:00"})).unwrap();
    assert_eq!(r["epoch"], 1767225600.0);
    let big = "2026-01-01 ".repeat(400);
    assert!(handle_op("parse", &json!({"raw": big})).is_err());
    let big_path = "2026-01-01/".repeat(400);
    assert!(handle_op("candidates", &json!({"path": big_path})).is_err());
    let big_text = "x".repeat(1_000_001);
    assert!(handle_op("candidates", &json!({"path": "x.md", "text": big_text})).is_err());
}
