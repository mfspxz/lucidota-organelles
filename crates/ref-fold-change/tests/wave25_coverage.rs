use ref_fold_change::{handle_op, step, Params};
use serde_json::json;
fn p() -> Params {
    Params {
        dt: 1.0,
        gain: 1.0,
        decay_x: 1.0,
        decay_y: 1.0,
        eps: 1e-12,
    }
}
#[test]
fn exact_step_and_series() {
    assert_eq!(step(2.0, 1.0, 0.0, p()).unwrap(), (2.0, 2.0));
    let v = handle_op("series", &json!({"inputs":[2,2,2]})).unwrap();
    assert_eq!(v["series"], json!([[2.0, 2.0], [2.0, 1.0], [2.0, 1.0]]));
    assert_eq!(v["n"], json!(3));
    let v = handle_op(
        "step",
        &json!({"u":3,"x":2,"y":4,"dt":0.5,"gain":2,"decay_x":0.5,"decay_y":0.25}),
    )
    .unwrap();
    assert_eq!(v, json!({"x":3.0,"y":5.0}));
}
#[test]
fn defaults_and_dt_zero_preserved() {
    let v = handle_op("series", &json!({"inputs":[]})).unwrap();
    assert_eq!(v["series"], json!([]));
    assert_eq!(v["n"], json!(0));
    let v = handle_op("step", &json!({"u":5,"x":2,"y":3,"dt":0})).unwrap();
    assert_eq!(v, json!({"x":2.0,"y":3.0}));
    let v = handle_op("series", &json!({"inputs":[1],"x0":1,"y0":0})).unwrap();
    assert_eq!(v["series"], json!([[1.0, 1.0]]));
}
#[test]
fn eps_must_be_positive_bounded() {
    for eps in [0.0, -1.0, 1e308] {
        let mut q = p();
        q.eps = eps;
        assert!(step(1.0, 0.0, 0.0, q).is_err(), "eps={eps}");
    }
    assert!(handle_op("step", &json!({"u":1,"x":0,"y":0,"eps":0})).is_err());
}
#[test]
fn params_bounded_finite() {
    assert!(handle_op("step", &json!({"u":1,"x":1,"y":0,"dt":-1})).is_err());
    assert!(handle_op("step", &json!({"u":1,"x":1,"y":0,"dt":1e308})).is_err());
    assert!(handle_op("step", &json!({"u":1,"x":1,"y":0,"gain":1e308})).is_err());
    assert!(handle_op("step", &json!({"u":1,"x":1,"y":0,"decay_x":"1"})).is_err());
    assert!(step(f64::NAN, 1.0, 0.0, p()).is_err());
    assert!(step(1.0, f64::INFINITY, 0.0, p()).is_err());
}
#[test]
fn overflow_output_rejected_not_null() {
    assert!(handle_op("step", &json!({"u":1e308,"x":1e-308,"y":0})).is_err());
    assert!(handle_op("series", &json!({"inputs":[1e308,1e308],"x0":1e-308})).is_err());
}
#[test]
fn mistyped_unknown_unbounded() {
    assert!(handle_op("step", &json!({"u":"1","x":1,"y":0})).is_err());
    assert!(handle_op("series", &json!({"inputs":[1,"2"]})).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    let big = json!({"inputs": vec![1.0; 100_001]});
    assert!(handle_op("series", &big).is_err());
}
