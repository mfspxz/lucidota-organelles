//! Wave65: closed schemas (k declared), exact-integer bound on
//! vector components, optional k parsed before document checks.
//! Composition: 1 valid + 3 defect + 2 guard/property.
use ref_semantic_neighbors::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "neighbors",
        &json!({"documents":{"a":[1,0],"b":[1,0],"c":[0,1]},"doc_id":"a","k":2}),
    )
    .unwrap();
    assert_eq!(o["neighbors"][0]["id"], json!("b"));
    assert_eq!(o["neighbors"][0]["score"].as_f64().unwrap(), 1.0);
    assert_eq!(o["neighbors"][1]["id"], json!("c"));
    assert_eq!(o["n_documents"], json!(3));
}
#[test]
fn schema_closed_optional_declared() {
    let want: &[(&str, &[&str])] = &[
        ("neighbors", &["documents", "doc_id", "k"]),
        ("cosine", &["a", "b"]),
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
    }
}
#[test]
fn integer_beyond_exact_f64_rejected_not_rounded() {
    assert!(handle_op("cosine", &json!({"a":[9007199254740993u64,0],"b":[1,0]})).is_err());
    assert!(handle_op("cosine", &json!({"a":[1,0],"b":[-9007199254740993i64,0]})).is_err());
    let o = handle_op("cosine", &json!({"a":[9007199254740992u64,0],"b":[1,0]})).unwrap();
    assert_eq!(o["cosine"].as_f64().unwrap(), 1.0);
}
#[test]
fn mistyped_optional_k_not_masked_by_documents() {
    let e = handle_op(
        "neighbors",
        &json!({"documents":{" ":[1],"a":[1]},"doc_id":"a","k":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("k must"), "{}", e.message);
}
#[test]
fn guard_k_beyond_documents_returns_all_others() {
    let o = handle_op(
        "neighbors",
        &json!({"documents":{"a":[1,0],"b":[0,1]},"doc_id":"a","k":100}),
    )
    .unwrap();
    assert_eq!(o["neighbors"].as_array().unwrap().len(), 1);
    assert_eq!(o["neighbors"][0]["id"], json!("b"));
}
#[test]
fn guard_cosine_bounds_orthogonal_antiparallel() {
    let o = handle_op("cosine", &json!({"a":[1,0],"b":[0,1]})).unwrap();
    assert_eq!(o["cosine"].as_f64().unwrap(), 0.0);
    let o = handle_op("cosine", &json!({"a":[1,2],"b":[-2,-4]})).unwrap();
    assert!((o["cosine"].as_f64().unwrap() + 1.0).abs() < 1e-12);
}
