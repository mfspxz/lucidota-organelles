use ref_perceptual_rbf::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        handle_op("phash", &json!({"values":[]})).unwrap()["phash"],
        json!("0")
    );
    assert_eq!(
        handle_op("hamming", &json!({"a":"255","b":0})).unwrap()["distance"],
        json!(8)
    );
    let d = handle_op("signal_scores", &json!({"data":"hello","status_code":200})).unwrap();
    assert!(d["signal"].as_f64().unwrap() > 0.0);
    let c = handle_op("cluster_hashes", &json!({"items":["abc","abc"]})).unwrap();
    assert_eq!(c["clusters"], json!([[0, 1]]));
}
#[test]
fn unknown_fields_and_op_status() {
    assert!(handle_op("phash", &json!({"values":[1],"epsilon_e":2.0})).is_err());
    assert!(handle_op("kernel", &json!({"xs":[[0.0]],"hs":[0],"epslion_e":2.0})).is_err());
    assert!(handle_op("signal_scores", &json!({"size":10,"keyword_hit":3})).is_err());
    assert!(handle_op("phash", &json!([1, 2])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn signal_field_strictness() {
    for bad in [
        json!({"size":-1}),
        json!({"size":-100}),
        json!({"size":10,"status_code":"200"}),
        json!({"size":10,"status_code":200.5}),
        json!({"size":10,"mime":7}),
        json!({"size":10,"keyword_hits":-5}),
        json!({"size":10,"keyword_hits":"5"}),
        json!({"size":10,"structural_links":-1}),
        json!({"size":10,"structural_links":1.5}),
        json!({"data":"x","size":"big"}),
        json!({"data":7,"size":10}),
    ] {
        assert!(handle_op("signal_scores", &bad).is_err(), "{bad}");
    }
    // Negative size used to yield NaN signal serialized as null.
    assert!(handle_op("decide", &json!({"size":-100})).is_err());
}
#[test]
fn numeric_overflow_scaled() {
    // phash avg overflow: tie at 1e308 must hash as all-ones.
    assert_eq!(
        handle_op("phash", &json!({"values":[1e308,1e308]})).unwrap()["phash"],
        json!("3")
    );
    // euclidean overflow must not serialize inf as null.
    let d = handle_op("euclidean", &json!({"a":[8e307],"b":[-8e307]})).unwrap();
    assert!(d["distance"].is_number(), "{d}");
    // Empty vectors are vacuous, not distance 0.
    assert!(handle_op("euclidean", &json!({"a":[],"b":[]})).is_err());
    // >64 values: bits silently truncated while avg used all values.
    let vals: Vec<f64> = (0..65).map(|i| i as f64).collect();
    assert!(handle_op("phash", &json!({"values":vals})).is_err());
}
#[test]
fn kernel_solve_shape_and_params() {
    // xs/hs length mismatch used to panic (index).
    assert!(handle_op("kernel", &json!({"xs":[[0.0],[1.0]],"hs":[0]})).is_err());
    assert!(handle_op("kernel", &json!({"xs":[[0.0]],"hs":[0,0]})).is_err());
    assert!(handle_op("kernel", &json!({"xs":[],"hs":[]})).is_err());
    for bad in [
        json!({"xs":[[0.0]],"hs":[0],"bits":0}),
        json!({"xs":[[0.0]],"hs":[0],"bits":-64}),
        json!({"xs":[[0.0]],"hs":[0],"bits":1.5}),
        json!({"xs":[[0.0]],"hs":[0],"epsilon_e":-1.0}),
        json!({"xs":[[0.0]],"hs":[0],"epsilon_h":-1.0}),
    ] {
        assert!(handle_op("kernel", &bad).is_err(), "{bad}");
    }
    // Ragged / mismatched solve used to panic or truncate via zip.
    assert!(handle_op("solve_linear", &json!({"A":[[1,0],[0]],"b":[1,2]})).is_err());
    assert!(handle_op("solve_linear", &json!({"A":[[1,0]],"b":[1,2]})).is_err());
    assert!(handle_op("solve_linear", &json!({"A":[],"b":[]})).is_err());
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0.0]],"values":[1.0],
        "x":[0.0],"ridge":-1.0})
    )
    .is_err());
    // Overflow solution must be rejected, not nulls.
    assert!(handle_op("solve_linear", &json!({"A":[[1e-308]],"b":[1e308]})).is_err());
}
#[test]
fn cluster_and_caps() {
    for bad in [
        json!({"items":[[0,10]],"max_distance":-1}),
        json!({"items":[[0,10]],"max_distance":"4"}),
        json!({"items":[[0,10]],"max_distance":1.5}),
        json!({"items":[[0,10]],"max_distance":129}),
    ] {
        assert!(handle_op("cluster_hashes", &bad).is_err(), "{bad}");
    }
    let items: Vec<_> = (0..100_001).map(|_| json!([1.0])).collect();
    assert!(handle_op("cluster_hashes", &json!({"items":items})).is_err());
    // fit work cap: kernel+solve is cubic in points.
    let pts: Vec<_> = (0..513).map(|i| json!([i as f64])).collect();
    let vals: Vec<_> = (0..513).map(|_| json!(1.0)).collect();
    assert!(handle_op(
        "fit_predict",
        &json!({"points":pts,"values":vals,"x":[0.0]})
    )
    .is_err());
    assert!(handle_op("hamming", &json!({"a":" 5","b":0})).is_err());
    assert!(handle_op("hamming", &json!({"a":"+5","b":0})).is_err());
}
