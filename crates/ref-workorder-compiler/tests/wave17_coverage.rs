use ref_workorder_compiler::handle_op;
use serde_json::json;

#[test]
fn compile_batches_exact() {
    let out = handle_op(
        "compile",
        &json!({"workflows": ["a", "b", "c", "d", "e"], "batch_size": 2,
                "generated_at": "2026-12-29T00:00:00Z", "source_path": "/tmp/gaps"}),
    )
    .unwrap();
    assert_eq!(out["workflow_count"], json!(5));
    assert_eq!(out["batch_size"], json!(2));
    assert_eq!(out["batch_count"], json!(3));
    assert_eq!(out["batches"], json!([["a", "b"], ["c", "d"], ["e"]]));
    assert_eq!(out["generated_at"], json!("2026-12-29T00:00:00Z"));
    assert_eq!(out["source_path"], json!("/tmp/gaps"));
}

#[test]
fn compile_defaults_exact() {
    // Absent batch_size defaults to 8; absent metadata stays null.
    let out = handle_op("compile", &json!({"workflows": [1, 2, 3]})).unwrap();
    assert_eq!(out["batch_size"], json!(8));
    assert_eq!(out["batches"], json!([[1, 2, 3]]));
    assert_eq!(out["generated_at"], json!(null));
    assert_eq!(out["source_path"], json!(null));
    let empty = handle_op("compile", &json!({"workflows": []})).unwrap();
    assert_eq!(empty["workflow_count"], json!(0));
    assert_eq!(empty["batch_count"], json!(0));
    assert_eq!(empty["batches"], json!([]));
}

#[test]
fn latest_exact() {
    let out = handle_op(
        "latest",
        &json!({"candidates": [
            {"path": "old", "mtime": 10.0},
            {"path": "new-a", "mtime": 20.5},
            {"path": "new-b", "mtime": 20.5},
            {"path": "mid", "mtime": 15}
        ]}),
    )
    .unwrap();
    // Equal mtimes: sorted(...)[-1] stability means the later one wins.
    assert_eq!(out["path"], json!("new-b"));
    assert!(handle_op("latest", &json!({"candidates": [], "source_dir": "/x"})).is_err());
}

#[test]
fn compile_malformed_workflows_rejected() {
    assert!(handle_op("compile", &json!({})).is_err());
    assert!(handle_op("compile", &json!({"workflows": "a,b"})).is_err());
    assert!(handle_op("compile", &json!({"workflows": {"a": 1}})).is_err());
    assert!(handle_op("compile", &json!({"workflows": null})).is_err());
}

#[test]
fn compile_malformed_batch_and_metadata_rejected() {
    for bad in [
        json!(0),
        json!(-1),
        json!(2.5),
        json!("2"),
        json!(true),
        json!(null),
    ] {
        assert!(
            handle_op("compile", &json!({"workflows": ["a"], "batch_size": bad})).is_err(),
            "batch_size {bad}"
        );
    }
    assert!(handle_op("compile", &json!({"workflows": [], "generated_at": 123})).is_err());
    assert!(handle_op("compile", &json!({"workflows": [], "source_path": ["x"]})).is_err());
}

#[test]
fn latest_malformed_candidates_rejected() {
    assert!(handle_op("latest", &json!({"candidates": [{"path": "a"}]})).is_err());
    assert!(handle_op(
        "latest",
        &json!({"candidates": [{"path": "a", "mtime": "20"}]})
    )
    .is_err());
    assert!(handle_op("latest", &json!({"candidates": [{"mtime": 1}]})).is_err());
    assert!(handle_op(
        "latest",
        &json!({"candidates": [{"path": "  ", "mtime": 1}]})
    )
    .is_err());
    assert!(handle_op("latest", &json!({"candidates": ["a"]})).is_err());
    assert!(handle_op("latest", &json!({"candidates": [], "source_dir": 42})).is_err());
}
