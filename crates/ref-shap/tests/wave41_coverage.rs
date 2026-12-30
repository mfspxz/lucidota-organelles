use ref_shap::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected_all_ops() {
    assert!(handle_op(
        "kernel_weight",
        &json!({"subset_size":0,"feature_count":3,"extra":1})
    )
    .is_err());
    assert!(handle_op(
        "exact_shapley",
        &json!({"values":[0,1],"feature_index":0,"feature_count":1,"tensor":[]})
    )
    .is_err());
    assert!(handle_op(
        "mean_abs",
        &json!({"feature_names":["a"],"tensor":[[1,0]],"extra":1})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_nonobject_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    for op in ["kernel_weight", "exact_shapley", "mean_abs"] {
        assert!(handle_op(op, &json!([])).is_err(), "{op}");
    }
    assert_eq!(
        handle_op("tree_tensor", &json!({})).unwrap_err().code,
        "rejected"
    );
}
#[test]
fn caps_rejected() {
    // values 2^17 = 131072 > 100k collection cap.
    assert!(handle_op(
        "exact_shapley",
        &json!({"values":vec![0;131_072],"feature_index":0,"feature_count":17})
    )
    .is_err());
    let rows: Vec<Vec<i64>> = vec![vec![1, 0]; 100_001];
    assert!(handle_op("mean_abs", &json!({"feature_names":["a"],"tensor":rows})).is_err());
    let names: Vec<String> = (0..100_001).map(|i| format!("f{i}")).collect();
    let row: Vec<i64> = vec![0; 100_002];
    assert!(handle_op("mean_abs", &json!({"feature_names":names,"tensor":[row]})).is_err());
}
#[test]
fn padded_blank_names_rejected() {
    for names in [json!([" "]), json!([" a"]), json!(["a", "a "])] {
        let width = names.as_array().unwrap().len() + 1;
        assert!(handle_op(
            "mean_abs",
            &json!({"feature_names":names,"tensor":[vec![0;width]]})
        )
        .is_err());
    }
}
#[test]
fn negzero_normalized() {
    let o = handle_op(
        "exact_shapley",
        &json!({"values":[0,-0.0],"feature_index":0,"feature_count":1}),
    )
    .unwrap();
    assert!(o["shapley_value"].as_f64().unwrap().is_sign_positive());
    let o = handle_op(
        "mean_abs",
        &json!({"feature_names":["a"],"tensor":[[-0.0,0]]}),
    )
    .unwrap();
    assert!(o["ranked"][0]["mean_abs_shap"]
        .as_f64()
        .unwrap()
        .is_sign_positive());
}
#[test]
fn exact_values_preserved() {
    let o = handle_op(
        "exact_shapley",
        &json!({"values":[0,2,4,10],"feature_index":0,"feature_count":2}),
    )
    .unwrap();
    assert!((o["shapley_value"].as_f64().unwrap() - 4.0).abs() < 1e-12);
    let o = handle_op(
        "mean_abs",
        &json!({"feature_names":["a","b"],"tensor":[[2,-2,0]]}),
    )
    .unwrap();
    assert_eq!(o["ranked"][0]["feature"], json!("a")); // tie: stable order
    let o = handle_op("kernel_weight", &json!({"subset_size":1,"feature_count":3})).unwrap();
    assert!((o["weight"].as_f64().unwrap() - 1.0 / 6.0).abs() < 1e-12);
}
