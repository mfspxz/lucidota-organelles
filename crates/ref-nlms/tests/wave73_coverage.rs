use ref_nlms::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_predict_update_train() {
    let o = handle_op("predict", &json!({"weights":[1,2],"x":[3,4]})).unwrap();
    assert_eq!(o["prediction"], json!(11.0));
    let o = handle_op(
        "update",
        &json!({"weights":[0,0],"x":[1,0],"target":1,"mu":1,"eps":0.000000001}),
    )
    .unwrap();
    assert_eq!(o["error"], json!(1.0));
    let o = handle_op("train", &json!({"weights":[0],"samples":[[[1],1],[[1],1]]})).unwrap();
    assert_eq!(o["n_samples"], json!(2));
}
#[test]
fn defect_manifest_schemas_closed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert!(c["input_schema"]["properties"].is_object(), "{}", c["op"]);
    }
    let upd = &m["contracts"][1]["input_schema"]["properties"];
    assert!(upd.get("mu").is_some() && upd.get("eps").is_some() && upd.get("target").is_some());
    let tr = &m["contracts"][2]["input_schema"]["properties"];
    assert!(tr.get("samples").is_some() && tr.get("mu").is_some());
}
#[test]
fn defect_exact_integer_beyond_2pow53() {
    assert!(handle_op("predict", &json!({"weights":[9007199254740993u64],"x":[1]})).is_err());
    assert!(handle_op(
        "predict",
        &json!({"weights":[1],"x":[-9007199254740993i64]})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"weights":[0],"x":[1],"target":9007199254740993u64})
    )
    .is_err());
    assert!(handle_op(
        "train",
        &json!({"weights":[0],"samples":[[[9007199254740993u64],1]]})
    )
    .is_err());
}
#[test]
fn defect_mistyped_optionals_not_masked() {
    let e = handle_op("update", &json!({"mu":"x"})).unwrap_err();
    assert!(e.message.contains("mu"), "{}", e.message);
    let e = handle_op(
        "update",
        &json!({"weights":"x","x":[1],"target":1,"eps":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("eps"), "{}", e.message);
    let e = handle_op("train", &json!({"mu":"x"})).unwrap_err();
    assert!(e.message.contains("mu"), "{}", e.message);
}
#[test]
fn defect_dimension_cap_from_shape_before_conversion() {
    let mut w: Vec<_> = vec![json!(0); 1_000_000];
    w.push(json!("x"));
    let e = handle_op("predict", &json!({"weights":w,"x":[1]})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
    let mut s: Vec<_> = (0..100_000).map(|_| json!([[1], 1])).collect();
    s.push(json!("x"));
    let e = handle_op("train", &json!({"weights":[0],"samples":s})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
#[test]
fn guard_absent_optionals_and_zero_error() {
    let o = handle_op("update", &json!({"weights":[1],"x":[1],"target":1})).unwrap();
    assert_eq!(o["error"], json!(0.0));
    assert_eq!(o["weights"], json!([1.0]));
    let o = handle_op("predict", &json!({"weights":[-0.0],"x":[1]})).unwrap();
    assert_eq!(o["prediction"].to_string(), "0.0");
}
