//! Wave62 coverage: unknown fields, integral-float optionals,
//! validation before point conversion, cells cap (HOLD Jan1).
use ref_isolation_forest::{handle_op, manifest, score};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let o = score(&json!({"points": [[0.0], [1.0]], "trees": 1, "seed": 42})).unwrap();
    assert_eq!(o["scores"][0]["score"], 0.5);
    let o = score(&json!({"points": [[0.0], [1.0], [2.0], [3.0]]})).unwrap();
    assert_eq!(o["trees"], 100);
    assert_eq!(o["seed"], 42);
    let o = handle_op("c_factor", &json!({"n": 10})).unwrap();
    assert!((o["c"].as_f64().unwrap() - 3.8579365079365084).abs() < 1e-12);
}

#[test]
fn unknown_field_score_rejected() {
    // Typo'd "sed"/"tree" silently fell back to defaults.
    let pts = json!([[0.0], [1.0], [2.0], [3.0]]);
    assert!(score(&json!({"points": pts, "sed": 7})).is_err());
    assert!(score(&json!({"points": pts, "tree": 5})).is_err());
}

#[test]
fn unknown_field_c_factor_and_closed_schema() {
    assert!(handle_op("c_factor", &json!({"n": 10, "m": 3})).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
    }
}

#[test]
fn integral_float_optionals_accepted() {
    let pts = json!([[0.0], [1.0], [2.0], [3.0], [10.0]]);
    let o = score(&json!({"points": pts, "trees": 10.0, "subsample": 3.0, "seed": 7.0})).unwrap();
    assert_eq!(o["trees"], 10);
    assert_eq!(o["subsample"], 3);
    assert_eq!(o["seed"], 7);
    let o = handle_op("c_factor", &json!({"n": 10.0})).unwrap();
    assert_eq!(o["n"], 10);
    assert!(score(&json!({"points": pts, "trees": 1.5})).is_err());
    assert!(handle_op("c_factor", &json!({"n": 2.5})).is_err());
}

#[test]
fn optionals_and_budget_before_point_conversion() {
    // Optionals/work-budget were validated only after converting every
    // point, so point-shape errors masked them (and conversion was
    // wasted on inputs the budget would refuse).
    let e = score(&json!({"points": [[0.0], ["x"]], "trees": 0})).unwrap_err();
    assert!(e.message.contains("trees"), "{}", e.message);
    let mut pts: Vec<serde_json::Value> = (0..29_999).map(|i| json!([i as f64])).collect();
    pts.push(json!(["x"]));
    let e = score(&json!({"points": pts, "trees": 100})).unwrap_err();
    assert!(e.message.contains("work"), "{}", e.message);
}

#[test]
fn total_cells_cap_before_conversion() {
    // n x dim was unbounded (1e6 x 1024 admitted for conversion).
    // Shape alone (2000 x 1024) exceeds the cells cap, before any
    // per-row validation.
    let mut pts: Vec<serde_json::Value> = vec![json!(vec![0.0; 1024])];
    pts.extend((0..1999).map(|_| json!([0.0])));
    let e = score(&json!({"points": pts})).unwrap_err();
    assert!(e.message.contains("cells"), "{}", e.message);
}
