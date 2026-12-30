//! Wave67: closed schemas, optionals parsed first, padded path, exact mtime.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_workorder_compiler::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("compile", &json!({"workflows":[1,2,3],"batch_size":2})).unwrap();
    assert_eq!(o["batch_count"], 2);
    assert_eq!(o["workflow_count"], 3);
    assert_eq!(o["batches"], json!([[1, 2], [3]]));
    let l = handle_op(
        "latest",
        &json!({"candidates":[
        {"path":"/a","mtime":1},{"path":"/b","mtime":2},{"path":"/c","mtime":2}]}),
    )
    .unwrap();
    assert_eq!(l["path"], "/c");
}
#[test]
fn schema_closed_optionals_declared() {
    let want: [(&str, &[&str]); 2] = [
        (
            "compile",
            &["workflows", "batch_size", "generated_at", "source_path"],
        ),
        ("latest", &["candidates", "source_dir"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in want.iter().find(|(op, _)| *op == c.op).unwrap().1 {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        if c.op == "compile" {
            assert_eq!(
                c.input_schema["properties"]["workflows"]["maxItems"],
                100000
            );
        }
        if c.op == "latest" {
            assert_eq!(
                c.input_schema["properties"]["candidates"]["maxItems"],
                100000
            );
            let item = &c.input_schema["properties"]["candidates"]["items"];
            assert_eq!(item["additionalProperties"], false);
            for f in ["path", "mtime"] {
                assert!(item["properties"].get(f).is_some(), "candidate {f}");
            }
        }
    }
}
#[test]
fn mistyped_optionals_not_masked_by_workflows() {
    let e = handle_op("compile", &json!({"workflows":"x","batch_size":"y"})).unwrap_err();
    assert!(e.message.contains("batch_size"), "{}", e.message);
    let e = handle_op("compile", &json!({"workflows":"x","generated_at":5})).unwrap_err();
    assert!(e.message.contains("generated_at"), "{}", e.message);
}
#[test]
fn padded_candidate_path_rejected() {
    assert!(handle_op("latest", &json!({"candidates":[{"path":" /a","mtime":1}]})).is_err());
    assert!(handle_op("latest", &json!({"candidates":[{"path":"/a ","mtime":1}]})).is_err());
}
#[test]
fn mtime_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "latest",
        &json!({"candidates":[
        {"path":"/a","mtime":big},{"path":"/b","mtime":9007199254740992u64}]})
    )
    .is_err());
}
#[test]
fn guard_null_passthrough_and_empty() {
    let o = handle_op(
        "compile",
        &json!({"workflows":[],
        "generated_at":null,"source_path":null}),
    )
    .unwrap();
    assert_eq!(o["batch_count"], 0);
    assert_eq!(o["generated_at"], json!(null));
    assert_eq!(o["batch_size"], 8);
    assert!(handle_op("latest", &json!({"candidates":[]})).is_err());
}
