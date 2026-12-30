use ref_dense_assoc::handle_op;
use serde_json::json;
const ID2: [[i32; 2]; 2] = [[1, 0], [0, 1]];
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op("energy", &json!({"xi":[1,0],"M":ID2,"bogus":1})).is_err());
    assert!(
        handle_op("energy", &json!({"xi":[1,0],"M":ID2,"betta":2})).is_err(),
        "typo beta silently defaulted"
    );
    assert!(
        handle_op("retrieve", &json!({"xi":[1,0],"M":ID2,"toll":0.1})).is_err(),
        "typo tol"
    );
    assert!(
        handle_op("capacity", &json!({"d":4,"beta":2})).is_err(),
        "beta unused by capacity"
    );
    assert!(handle_op(
        "store_patterns",
        &json!({"patterns":[[1]],"noise":[[0]],"beta":2})
    )
    .is_err());
    assert!(handle_op("energy", &json!([1, 2])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("energyy", &json!({})).unwrap_err().code,
        "not_found"
    );
    assert_eq!(
        handle_op("nope", &json!({"beta":"x"})).unwrap_err().code,
        "not_found",
        "unknown op reported before beta validation"
    );
}
#[test]
fn work_caps_retrieve_attention() {
    let q = vec![vec![0.0; 10]; 1000];
    let inp = json!({"Q": q, "K": vec![vec![0.0;10];1000], "V": vec![vec![0.0;10];1000]});
    assert!(
        handle_op("attention", &inp).is_err(),
        "attention q*k*dim work cap"
    );
    let mut xi = vec![0.0; 20];
    xi[0] = 1.0;
    let m: Vec<Vec<f64>> = (0..20)
        .map(|i| (0..20).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    assert!(
        handle_op(
            "retrieve",
            &json!({"xi":xi,"M":m,"steps":100000,"tol":1e-300})
        )
        .is_err(),
        "retrieve steps*rows*dim work cap"
    );
}
#[test]
fn matrix_elements_capped() {
    let big = vec![vec![0.0; 400]; 400];
    assert!(
        handle_op(
            "store_patterns",
            &json!({"patterns":big,"noise":vec![vec![0.0;400];400]})
        )
        .is_err(),
        "160k-element matrix"
    );
}
#[test]
fn negative_zero_outputs_normalized() {
    let out = handle_op(
        "store_patterns",
        &json!({"patterns":[[-0.0]],"noise":[[-0.0]]}),
    )
    .unwrap();
    assert!(
        !out["patterns"][0][0].as_f64().unwrap().is_sign_negative(),
        "-0.0 stored pattern"
    );
    let out = handle_op("update", &json!({"xi":[-0.0],"M":[[1]]})).unwrap();
    assert!(
        !out["xi"][0].as_f64().unwrap().is_sign_negative(),
        "-0.0 update"
    );
    let out = handle_op(
        "attention",
        &json!({"Q":[[0]],"K":[[0]],"V":[[-0.0]],"beta":1}),
    )
    .unwrap();
    assert!(
        !out["output"][0][0].as_f64().unwrap().is_sign_negative(),
        "-0.0 attention"
    );
}
#[test]
fn valid_defaults_preserved() {
    let out = handle_op("energy", &json!({"xi":[1,0],"M":ID2})).unwrap();
    assert!((out["energy"].as_f64().unwrap() + 0.8132616875182228).abs() < 1e-12);
    assert!(handle_op("retrieve", &json!({"xi":[1,0],"M":ID2})).is_ok());
    assert!(
        handle_op("capacity", &json!({"d":4.0})).is_ok(),
        "integral float d preserved"
    );
}
