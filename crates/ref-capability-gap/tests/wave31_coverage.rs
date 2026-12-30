//! Wave31 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_capability_gap::{handle_op, normalize_id};
use serde_json::json;

#[test]
fn exact_gap_coverage_hashes() {
    let o = handle_op(
        "gap",
        &json!({"required": ["A", "b", "C"], "available": ["b", "d"]}),
    )
    .unwrap();
    assert_eq!(o["missing"], json!(["a", "c"]));
    assert_eq!(o["present"], json!(["b"]));
    assert_eq!(o["surplus"], json!(["d"]));
    assert!((o["coverage"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-15);
    assert_eq!(o["complete"], false);
    assert_eq!(
        o["hashes"]["missing"],
        "b72cf6d7918130f75347ff0f8b6e9fde004ee6d7fc26af90a349707207f72750"
    );
    assert_eq!(
        o["hashes"]["required"],
        "880553fca8fcea94e325ee2cfb48e5a985cc797f39a14cc6d3cedecfeb2ae4d2"
    );
}

#[test]
fn newline_id_rejected_hash_ambiguity() {
    // {"a\nb"} and {"a","b"} would hash identically (one id per line).
    assert!(normalize_id("a\nb").is_err());
    assert!(normalize_id("a\rb").is_err());
    assert!(normalize_id("a\u{1}b").is_err());
    assert!(handle_op("gap", &json!({"required": ["a\nb"], "available": []})).is_err());
}

#[test]
fn list_and_id_bounds() {
    let big: Vec<String> = (0..10_001).map(|i| format!("id{i}")).collect();
    assert!(handle_op("gap", &json!({"required": big, "available": []})).is_err());
    let long = "x".repeat(257);
    assert!(normalize_id(&long).is_err());
    assert!(normalize_id(&"x".repeat(256)).is_ok());
}

#[test]
fn frequency_exact_and_bounds() {
    let o = handle_op(
        "frequency",
        &json!({"items": ["B", "a", "b", "A", "c", "a"]}),
    )
    .unwrap();
    assert_eq!(o["total"], 6);
    assert_eq!(o["distinct"], 3);
    assert_eq!(o["counts"][0], json!({"id": "a", "count": 3}));
    assert_eq!(o["counts"][1], json!({"id": "b", "count": 2}));
    assert_eq!(o["counts"][2], json!({"id": "c", "count": 1}));
    let big: Vec<String> = (0..10_001).map(|i| format!("id{i}")).collect();
    assert!(handle_op("frequency", &json!({"items": big})).is_err());
}

#[test]
fn non_object_and_mistyped_rejected() {
    assert!(handle_op("gap", &json!([])).is_err());
    assert!(handle_op("gap", &json!("x")).is_err());
    assert!(handle_op("frequency", &json!({"items": "a"})).is_err());
    assert!(handle_op("gap", &json!({"required": ["a"]})).is_err());
}

#[test]
fn empty_required_and_normalized_duplicates() {
    let o = handle_op(
        "gap",
        &json!({"required": [], "available": ["A_B", "a b", "a-b"]}),
    )
    .unwrap();
    assert_eq!(o["coverage"], 1.0);
    assert_eq!(o["complete"], true);
    assert_eq!(o["counts"]["available"], 1);
    assert_eq!(o["counts"]["duplicates_dropped"], 2);
    assert_eq!(
        o["hashes"]["missing"],
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}
