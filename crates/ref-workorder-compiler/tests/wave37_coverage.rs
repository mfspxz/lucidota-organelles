use ref_workorder_compiler::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    // Typo'd batch_size must not silently default to 8.
    assert!(handle_op("compile", &json!({"workflows": ["a"], "batch_siz": 1})).is_err());
    assert!(handle_op("compile", &json!({"workflows": [], "generated": "x"})).is_err());
    // latest: stray top-level and candidate fields are not dropped.
    assert!(handle_op(
        "latest",
        &json!({"candidates": [{"path": "a", "mtime": 1}], "batch_size": 2})
    )
    .is_err());
    assert!(handle_op(
        "latest",
        &json!({"candidates": [{"path": "a", "mtime": 1, "size": 9}]})
    )
    .is_err());
    assert!(handle_op("compile", &json!([1])).is_err());
    assert!(handle_op("latest", &json!({"candidates": [["a", 1]]})).is_err());
}

#[test]
fn caps_enforced() {
    let workflows: Vec<_> = (0..100_001).map(|i| json!(i)).collect();
    assert!(handle_op("compile", &json!({"workflows": workflows})).is_err());
    let cands: Vec<_> = (0..100_001)
        .map(|i| json!({"path": format!("p{i}"), "mtime": i}))
        .collect();
    assert!(handle_op("latest", &json!({"candidates": cands})).is_err());
    let long = "x".repeat(1_000_001);
    assert!(handle_op("compile", &json!({"workflows": [], "source_path": long})).is_err());
}

#[test]
fn defaults_and_passthrough_preserved() {
    // Workflow elements pass through untouched, incl. nested objects.
    let out = handle_op(
        "compile",
        &json!({"workflows": [{"id": 1, "extra": [true]}], "generated_at": null}),
    )
    .unwrap();
    assert_eq!(out["batch_size"], json!(8));
    assert_eq!(out["workflows"], json!([{"id": 1, "extra": [true]}]));
    assert_eq!(out["generated_at"], json!(null));
}

#[test]
fn batch_size_larger_than_workflows_exact() {
    let out = handle_op(
        "compile",
        &json!({"workflows": ["a", "b"], "batch_size": 1000000}),
    )
    .unwrap();
    assert_eq!(out["batch_count"], json!(1));
    assert_eq!(out["batches"], json!([["a", "b"]]));
}

#[test]
fn latest_negative_mtime_exact() {
    let out = handle_op(
        "latest",
        &json!({"candidates": [{"path": "a", "mtime": -5.0}, {"path": "b", "mtime": -1.0}]}),
    )
    .unwrap();
    assert_eq!(out["path"], json!("b"));
}
