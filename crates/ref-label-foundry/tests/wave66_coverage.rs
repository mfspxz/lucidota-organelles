//! Wave66: closed schemas (threshold declared), optional parsed first,
//! padded identities refused. Composition: 1 valid + 3 defect + 2 guard.
use ref_label_foundry::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":"a","label":1},{"doc_id":"a","label":0},{"doc_id":"a","label":1}]]}),
    )
    .unwrap();
    assert_eq!(o["labels"][0]["label"], json!(1));
    let e = handle_op(
        "errors",
        &json!({"docs":[{"id":"a"}],"given":[0],"probs":[0.9]}),
    )
    .unwrap();
    assert_eq!(e["errors"][0]["doc_id"], json!("a"));
}
#[test]
fn schema_closed_optional_declared() {
    let want: [(&str, &[&str]); 2] = [
        ("aggregate", &["batches"]),
        ("errors", &["docs", "given", "probs", "threshold"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        if c.op == "errors" {
            assert_eq!(c.input_schema["properties"]["docs"]["maxItems"], 100000);
        }
    }
}
#[test]
fn mistyped_optional_not_masked_by_arrays() {
    let e = handle_op(
        "errors",
        &json!({"docs":"x","given":[],"probs":[],"threshold":"y"}),
    )
    .unwrap_err();
    assert!(e.message.contains("threshold"), "{}", e.message);
    let e = handle_op(
        "errors",
        &json!({"docs":[],"given":[0],"probs":[],"threshold":2}),
    )
    .unwrap_err();
    assert!(e.message.contains("threshold"), "{}", e.message);
}
#[test]
fn padded_identities_refused() {
    // " a " must not split votes away from "a" or pose as a distinct doc.
    assert!(handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":"a","label":1},{"doc_id":" a ","label":0}]]})
    )
    .is_err());
    assert!(handle_op(
        "errors",
        &json!({"docs":[{"id":" a "}],"given":[0],"probs":[0.9]})
    )
    .is_err());
}
#[test]
fn guard_abstain_only_and_empty_batches() {
    let o = handle_op(
        "aggregate",
        &json!({"batches":[[{"doc_id":"a","label":-1}],[]]}),
    )
    .unwrap();
    assert_eq!(o["labels"].as_array().unwrap().len(), 0);
    let o = handle_op("aggregate", &json!({"batches":[]})).unwrap();
    assert_eq!(o["labels"].as_array().unwrap().len(), 0);
}
#[test]
fn guard_threshold_zero_includes_all() {
    let e = handle_op(
        "errors",
        &json!({"docs":[{"id":"a"},{"id":"b"}],"given":[0,1],"probs":[0.0,1.0],"threshold":0.0}),
    )
    .unwrap();
    assert_eq!(e["errors"].as_array().unwrap().len(), 2);
}
