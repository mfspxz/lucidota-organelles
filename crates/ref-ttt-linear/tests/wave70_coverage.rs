//! Wave70: closed schemas, exact-integer bound, caps/work budget, optional order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_ttt_linear::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let loss = handle_op("loss", &json!({"W":[[1,2],[3,4]],"x":[1,1]})).unwrap();
    assert_eq!(loss["loss"], json!(40.0));
    let step = handle_op(
        "step",
        &json!({"W":[[1,2],[3,4]],"x":[1,1],"eta":0.01,"target":[3,7]}),
    )
    .unwrap();
    assert_eq!(step["W"], json!([[1.0, 2.0], [3.0, 4.0]]));
    let seq = handle_op("sequence", &json!({"W0":[[0]],"x_seq":[[1]],"eta":0.1})).unwrap();
    assert_eq!(seq["H"], json!([[0.2]]));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    for f in ["eta", "target"] {
        assert!(
            m.contracts[0].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
    assert!(m.contracts[4].input_schema["properties"]
        .get("eta")
        .is_some());
}
#[test]
fn exact_integer_bound_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("loss", &json!({"W":[[big]],"x":[1]})).is_err());
    assert!(handle_op("loss", &json!({"W":[[1]],"x":[big]})).is_err());
    assert!(handle_op("loss", &json!({"W":[[1]],"x":[1],"target":[big]})).is_err());
    assert!(handle_op("step", &json!({"W":[[1]],"x":[1],"eta":big})).is_err());
}
#[test]
fn caps_before_conversion_and_sequence_work_budget() {
    // Over-cap matrix must be refused by the cap, not by converting
    // 100001 mistyped rows first.
    let w: Vec<_> = (0..100_001).map(|_| json!(["x"])).collect();
    let e = handle_op("loss", &json!({"W":w,"x":[1]})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
    // Sequence work = steps x W elements: 2000 x 10000 = 20M > budget.
    let w0: Vec<_> = (0..100).map(|_| vec![0.0; 100]).collect();
    let x_seq: Vec<_> = (0..2000).map(|_| vec![0.0; 100]).collect();
    assert!(handle_op("sequence", &json!({"W0":w0,"x_seq":x_seq,"eta":0})).is_err());
}
#[test]
fn mistyped_optionals_not_masked() {
    let e = handle_op("loss", &json!({"eta":"x"})).unwrap_err();
    assert!(e.message.contains("eta"), "{}", e.message);
    let e = handle_op("loss", &json!({"target":"x"})).unwrap_err();
    assert!(e.message.contains("target"), "{}", e.message);
    let e = handle_op("sequence", &json!({"eta":"x"})).unwrap_err();
    assert!(e.message.contains("eta"), "{}", e.message);
}
#[test]
fn guard_negative_zero_and_default_eta() {
    let g = handle_op("grad", &json!({"W":[[1]],"x":[0],"target":[1]})).unwrap();
    assert!(g["grad"][0][0].as_f64().unwrap().is_sign_positive());
    let d = handle_op("step", &json!({"W":[[1]],"x":[1],"target":[0]})).unwrap();
    assert!(d["W"][0][0].as_f64().unwrap() < 1.0); // default eta 0.01 applied
}
