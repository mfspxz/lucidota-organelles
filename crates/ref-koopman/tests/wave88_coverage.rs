// Wave88: ref-koopman (14 tests at wave start).
use ref_koopman::{handle_op, manifest};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("fit", &json!({"trajectory":[[1.0],[2.0],[4.0],[8.0]]})).unwrap();
    let ev = r["eigenvalues"][0][0].as_f64().unwrap();
    assert!((ev - 2.0).abs() < 1e-9, "ev={ev}");
    let f = handle_op("forecast", &json!({"K":[[2.0]],"x0":[1.0],"steps":3})).unwrap();
    assert_eq!(f["forecast"], json!([[2.0], [4.0], [8.0]]));
    let l = handle_op("lift", &json!({"x":[2.0,3.0]})).unwrap();
    assert_eq!(l["lifted"], json!([2.0, 3.0, 4.0, 9.0, 6.0]));
}

#[test]
fn defect_schemas_bare_open() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {}",
            c.op
        );
        assert!(
            c.input_schema.get("properties").is_some(),
            "op {} no properties",
            c.op
        );
    }
    let lift = m.contracts.iter().find(|c| c.op == "lift").unwrap();
    assert!(
        lift.input_schema["properties"].get("degree").is_some(),
        "degree undeclared"
    );
    let dmd = m.contracts.iter().find(|c| c.op == "dmd").unwrap();
    assert!(
        dmd.input_schema["properties"].get("rank").is_some(),
        "rank undeclared"
    );
}

#[test]
fn defect_echo_unbounded() {
    let field = "f".repeat(5000);
    let mut input = json!({"x":[1.0]});
    input[field] = json!(1);
    let e = handle_op("lift", &input).unwrap_err();
    assert!(
        e.message.len() < 200,
        "field echo {} chars",
        e.message.len()
    );
    let op = "o".repeat(5000);
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "op echo {} chars", e.message.len());
}

#[test]
fn defect_scale_blind_singular_threshold() {
    // Perfectly conditioned trajectory scaled by 1e-16: eigenvalue is
    // still 2; an absolute 1e-14 singular-value floor rejected it.
    let r = handle_op(
        "fit",
        &json!({"trajectory":[[1e-16],[2e-16],[4e-16],[8e-16]]}),
    )
    .expect("tiny-scale fit must succeed");
    let ev = r["eigenvalues"][0][0].as_f64().unwrap();
    assert!((ev - 2.0).abs() < 1e-6, "ev={ev}");
}

#[test]
fn defect_intermediate_overflow_loses_finite_result() {
    // Same dynamics scaled by 1e200: Gram entries overflow to inf and
    // the finite eigenvalue 2 was lost.
    let r = handle_op(
        "fit",
        &json!({"trajectory":[[1e200],[2e200],[4e200],[8e200]]}),
    )
    .expect("huge-scale fit must succeed");
    let ev = r["eigenvalues"][0][0].as_f64().unwrap();
    assert!((ev - 2.0).abs() < 1e-6, "ev={ev}");
    // Reconstruction MSE: squared diffs overflow the accumulator while
    // the mean itself is finite (two diffs of 1e154, mse = 1e308).
    let m = handle_op(
        "reconstruction",
        &json!({
        "K":[[0.0]], "trajectory":[[0.0],[1e154],[-1e154]]}),
    )
    .expect("finite mse");
    let mse = m["mse"].as_f64().unwrap();
    assert!(mse.is_finite() && mse > 0.9e308, "mse={mse}");
}

#[test]
fn defect_validation_order_masks_mistyped_scalars() {
    // Mistyped rank/degree must be reported even when the matrix/x is
    // also malformed (scalars validated first).
    let e = handle_op("dmd", &json!({"X":"nope","X_prime":[[1.0]],"rank":"two"})).unwrap_err();
    assert!(e.message.contains("rank"), "rank masked: {}", e.message);
    let e = handle_op("fit", &json!({"trajectory":"nope","rank":0})).unwrap_err();
    assert!(e.message.contains("rank"), "rank masked: {}", e.message);
    let e = handle_op("lift", &json!({"x":"nope","degree":"two"})).unwrap_err();
    assert!(e.message.contains("degree"), "degree masked: {}", e.message);
    let e = handle_op("forecast", &json!({"K":"nope","x0":[1.0],"steps":"three"})).unwrap_err();
    assert!(e.message.contains("steps"), "steps masked: {}", e.message);
}
