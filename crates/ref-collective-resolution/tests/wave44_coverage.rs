use ref_collective_resolution::handle_op;
use serde_json::json;
fn inp(pairs: serde_json::Value) -> serde_json::Value {
    json!({"records":["a","b","c"],"pairs":pairs})
}
#[test]
fn valid_semantics_preserved() {
    // missing pairs weigh 0, no evidence no merge, score exact
    let o = handle_op("resolve", &inp(json!([]))).unwrap();
    assert_eq!(o["clusters"], json!([["a"], ["b"], ["c"]]));
    assert_eq!(o["margin"], json!(0.0));
    let mut v = inp(json!([{"a":"a","b":"b","weight":2.0}]));
    v["clusters"] = json!([["a", "b"], ["c"]]);
    let o = handle_op("score", &v).unwrap();
    assert_eq!(o["is_optimal"], json!(true));
    assert_eq!(o["gap_to_optimal"], json!(0.0));
}
#[test]
fn unknown_fields_rejected() {
    let mut v = inp(json!([]));
    v["recordz"] = json!([]);
    assert!(handle_op("resolve", &v).is_err());
    // clusters is cross-op in resolve, silently dropped
    let mut v = inp(json!([]));
    v["clusters"] = json!([["a"], ["b"], ["c"]]);
    assert!(handle_op("resolve", &v).is_err());
    // extra pair field silently dropped
    assert!(handle_op(
        "resolve",
        &inp(json!([{"a":"a","b":"b","weight":1.0,"weigth":9.0}]))
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("resolve", &json!([1])).is_err());
    assert!(handle_op("resolve", &json!("x")).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    // record identity strings unbounded
    let v = json!({"records":["x".repeat(1_000_001)],"pairs":[]});
    assert!(handle_op("resolve", &v).is_err());
    // pairs array unbounded (duplicates only detected after scanning)
    let pairs: Vec<_> = (0..100_001)
        .map(|_| json!({"a":"a","b":"b","weight":1.0}))
        .collect();
    assert!(handle_op("resolve", &inp(json!(pairs))).is_err());
}
#[test]
fn padded_or_blank_record_identity_rejected() {
    for recs in [json!([" a", "b"]), json!(["a ", "b"]), json!(["  ", "b"])] {
        assert!(
            handle_op("resolve", &json!({"records":recs,"pairs":[]})).is_err(),
            "{recs}"
        );
    }
    // padded cluster member was unknown-record error already; blank too
    let mut v = inp(json!([]));
    v["clusters"] = json!([["a"], ["b"], [" c"]]);
    assert!(handle_op("score", &v).is_err());
}
#[test]
fn numeric_edges_overflow_and_negative_margin() {
    // objective overflowed to inf, serialized as null, margin NaN null
    assert!(handle_op(
        "resolve",
        &inp(json!([
            {"a":"a","b":"b","weight":1e308},
            {"a":"a","b":"c","weight":1e308},
            {"a":"b","b":"c","weight":1e308}]))
    )
    .is_err());
    // 1e-12 absolute tie epsilon chose a strictly worse partition:
    // {a,c} objective 1.0 beats {a,b} 1-5e-13, margin went negative
    let o = handle_op(
        "resolve",
        &inp(json!([
            {"a":"a","b":"b","weight":0.9999999999995},
            {"a":"a","b":"c","weight":1.0},
            {"a":"b","b":"c","weight":-10.0}])),
    )
    .unwrap();
    assert_eq!(o["objective"], json!(1.0));
    assert!(o["margin"].as_f64().unwrap() >= 0.0);
    // -0.0 weight normalized in conflicts/objective
    let mut v = inp(json!([{"a":"a","b":"b","weight":-0.0}]));
    v["clusters"] = json!([["a", "b"], ["c"]]);
    let o = handle_op("score", &v).unwrap();
    assert!(o["objective"].as_f64().unwrap().is_sign_positive());
}
