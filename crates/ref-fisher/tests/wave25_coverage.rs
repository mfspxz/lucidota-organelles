use ref_fisher::{fisher_score, gaussian_beam, handle_op};
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} vs {b}");
}
#[test]
fn exact_values() {
    approx(gaussian_beam(1.0, 0.0, 1.0).unwrap(), 0.6065306597126334);
    approx(gaussian_beam(0.0, 0.0, 2.0).unwrap(), 1.0);
    approx(
        fisher_score(1.0, 0.0, 1.0, 1e-12).unwrap(),
        0.6065306597126334,
    );
    approx(
        fisher_score(2.0, 0.0, 1.0, 1e-12).unwrap(),
        0.5413411329464508,
    );
    approx(fisher_score(0.0, 0.0, 1.0, 1e-12).unwrap(), 0.0);
}
#[test]
fn best_angle_and_defaults() {
    let v = handle_op(
        "best_angle",
        &json!({"candidates":[0,1,2],"center":0,"width":1}),
    )
    .unwrap();
    assert_eq!(v["theta"], json!(1.0));
    approx(v["score"].as_f64().unwrap(), 0.6065306597126334);
    let v = handle_op("score", &json!({"theta":1,"center":0,"width":1})).unwrap();
    approx(v["score"].as_f64().unwrap(), 0.6065306597126334);
    assert!(handle_op("best_angle", &json!({"candidates":[],"center":0,"width":1})).is_err());
}
#[test]
fn eps_must_be_positive_bounded() {
    for eps in [0.0, -1.0, 2.0, 1e308] {
        assert!(fisher_score(100.0, 0.0, 1.0, eps).is_err(), "eps={eps}");
    }
    assert!(handle_op("score", &json!({"theta":100,"center":0,"width":1,"eps":0})).is_err());
    assert!(handle_op("score", &json!({"theta":1,"center":0,"width":1,"eps":"x"})).is_err());
}
#[test]
fn width_and_finite_inputs() {
    for w in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(gaussian_beam(0.0, 0.0, w).is_err(), "w={w}");
    }
    assert!(gaussian_beam(f64::NAN, 0.0, 1.0).is_err());
    assert!(gaussian_beam(0.0, f64::INFINITY, 1.0).is_err());
    assert!(fisher_score(0.0, 0.0, 1.0, f64::NAN).is_err());
}
#[test]
fn extreme_scales_no_null() {
    // width^2 over/underflow must not produce NaN/null for centred or wide cases
    approx(gaussian_beam(0.0, 0.0, 1e308).unwrap(), 1.0);
    approx(fisher_score(0.0, 0.0, 1e308, 1e-12).unwrap(), 0.0);
    approx(fisher_score(0.0, 0.0, 5e-324, 1e-12).unwrap(), 0.0);
    let v = handle_op("beam", &json!({"theta":1e308,"center":-1e308,"width":1})).unwrap();
    assert_eq!(v["intensity"], json!(0.0));
    assert!(handle_op("score", &json!({"theta":1e308,"center":-1e308,"width":1})).is_err());
}
#[test]
fn mistyped_unknown_unbounded() {
    assert!(handle_op("beam", &json!({"theta":"1","center":0,"width":1})).is_err());
    assert!(handle_op("beam", &json!({"theta":1,"center":0})).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    let big = json!({"candidates": vec![0.0; 100_001], "center":0, "width":1});
    assert!(handle_op("best_angle", &big).is_err());
}
