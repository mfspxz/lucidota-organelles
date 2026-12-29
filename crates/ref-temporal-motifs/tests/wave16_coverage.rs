use ref_temporal_motifs::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn sessionize_exact() {
    // Sorted by t; gap boundary is strict >: 1800-0 == gap stays,
    // 3601-1800 > gap splits, 7200-3601 > gap splits.
    let out = handle_op(
        "sessionize",
        &json!({"gap_seconds": 1800, "events": [
            {"t": 7200, "type": "d"}, {"t": 0, "type": "a"},
            {"t": 3601, "type": "c"}, {"t": 1800, "type": "b"}]}),
    )
    .unwrap();
    assert_eq!(out["n_sessions"], json!(3));
    assert_eq!(out["sizes"], json!([2, 1, 1]));
    assert_eq!(out["sessions"][0][0]["type"], json!("a"));
    assert_eq!(out["sessions"][0][1]["type"], json!("b"));
    assert_eq!(out["sessions"][1][0]["type"], json!("c"));
    assert_eq!(out["sessions"][2][0]["type"], json!("d"));
    let empty = handle_op("sessionize", &json!({"events": []})).unwrap();
    assert_eq!(empty["n_sessions"], json!(0));
    assert_eq!(empty["sizes"], json!([]));
    // Default gap 1800: 0 and 1801 split.
    let dflt = handle_op(
        "sessionize",
        &json!({"events": [{"t": 0}, {"t": 1801}]}),
    )
    .unwrap();
    assert_eq!(dflt["sizes"], json!([1, 1]));
}

#[test]
fn bursts_exact() {
    // counts a=3,b=1,c=2: mean 2, var (1+1+0)/3, sd sqrt(2/3);
    // filter count >= mean keeps a (z=1/sd) and c (z=0), drops b.
    let out = handle_op(
        "bursts",
        &json!({"events": [
            {"type": "a"}, {"type": "b"}, {"type": "a"},
            {"type": "c"}, {"type": "a"}, {"type": "c"}]}),
    )
    .unwrap();
    let bursts = out["bursts"].as_array().unwrap();
    assert_eq!(bursts.len(), 2);
    assert_eq!(bursts[0]["key"], json!("a"));
    assert_eq!(bursts[0]["count"], json!(3));
    approx(bursts[0]["z_score"].as_f64().unwrap(), 1.224744871391589);
    assert_eq!(bursts[1]["key"], json!("c"));
    assert_eq!(bursts[1]["count"], json!(2));
    approx(bursts[1]["z_score"].as_f64().unwrap(), 0.0);
    // Single key: sd 0 falls back to 1, z = 0.
    let one = handle_op(
        "bursts",
        &json!({"key": "kind", "events": [{"kind": "x"}, {"kind": "x"}]}),
    )
    .unwrap();
    assert_eq!(one["bursts"][0]["key"], json!("x"));
    approx(one["bursts"][0]["z_score"].as_f64().unwrap(), 0.0);
    let empty = handle_op("bursts", &json!({"events": []})).unwrap();
    assert_eq!(empty["bursts"], json!([]));
}

#[test]
fn motifs_exact() {
    let out = handle_op(
        "motifs",
        &json!({"min_support": 2, "sessions": [
            [{"type": "a"}, {"type": "b"}],
            [{"type": "a"}, {"type": "b"}],
            [{"type": "a"}, {"type": "c"}],
            [{"type": "a"}, {"type": "b"}]]}),
    )
    .unwrap();
    assert_eq!(
        out["motifs"],
        json!([{"pattern": ["a", "b"], "support": 3}])
    );
    // Default min_support 2.
    let dflt = handle_op(
        "motifs",
        &json!({"sessions": [[{"type": "x"}], [{"type": "x"}], [{"type": "y"}]]}),
    )
    .unwrap();
    assert_eq!(
        dflt["motifs"],
        json!([{"pattern": ["x"], "support": 2}])
    );
    let none = handle_op(
        "motifs",
        &json!({"min_support": 5, "sessions": [[{"type": "x"}]]}),
    )
    .unwrap();
    assert_eq!(none["motifs"], json!([]));
}

#[test]
fn sessionize_malformed_rejected() {
    for bad in [
        json!({"gap_seconds": -1, "events": [{"t": 0}, {"t": 1}]}),
        json!({"gap_seconds": "1800", "events": []}),
        json!({"gap_seconds": null, "events": []}),
        json!({"events": [{"type": "a"}]}),
        json!({"events": [{"t": "0"}]}),
        json!({"events": [{"t": null}]}),
        json!({"events": [7]}),
        json!({"events": {}}),
        json!({}),
    ] {
        assert!(handle_op("sessionize", &bad).is_err(), "{bad}");
    }
}

#[test]
fn bursts_malformed_rejected() {
    for bad in [
        json!({"key": 7, "events": [{"type": "a"}]}),
        json!({"key": "", "events": [{"type": "a"}]}),
        json!({"key": null, "events": [{"type": "a"}]}),
        json!({"events": [{"type": "a"}, {"other": "b"}]}),
        json!({"events": [{"type": 7}]}),
        json!({"events": [{"type": null}]}),
        json!({"events": [{"type": ["a"]}]}),
        json!({"events": [7]}),
        json!({"events": {}}),
    ] {
        assert!(handle_op("bursts", &bad).is_err(), "{bad}");
    }
}

#[test]
fn motifs_malformed_rejected() {
    for bad in [
        json!({"min_support": 0, "sessions": [[{"type": "a"}]]}),
        json!({"min_support": -1, "sessions": [[{"type": "a"}]]}),
        json!({"min_support": 1.5, "sessions": [[{"type": "a"}]]}),
        json!({"min_support": "2", "sessions": [[{"type": "a"}]]}),
        json!({"min_support": true, "sessions": [[{"type": "a"}]]}),
        json!({"key": 7, "sessions": [[{"type": "a"}]]}),
        json!({"key": "", "sessions": [[{"type": "a"}]]}),
        json!({"sessions": [[{"type": "a"}], [7]]}),
        json!({"sessions": [[{"other": "a"}]]}),
        json!({"sessions": [[{"type": 7}]]}),
        json!({"sessions": [[]]}),
        json!({"sessions": {}}),
        json!({}),
    ] {
        assert!(handle_op("motifs", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
