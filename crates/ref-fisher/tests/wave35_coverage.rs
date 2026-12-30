use ref_fisher::{fisher_score, gaussian_beam, handle_op};
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn unknown_stray_nonobject_rejected() {
    assert!(handle_op("beam", &json!({"theta":1,"center":0,"width":1,"eps":0.5})).is_err());
    assert!(handle_op(
        "best_angle",
        &json!({"candidates":[0,1],"center":0,"width":1,"eps":0.5})
    )
    .is_err());
    assert!(handle_op(
        "score",
        &json!({"theta":1,"center":0,"width":1,"candidates":[1]})
    )
    .is_err());
    assert!(handle_op("beam", &json!([1, 0, 1])).is_err());
}
#[test]
fn diff_overflow_scaled_finite() {
    approx(
        gaussian_beam(1e308, -1e308, 1e308).unwrap(),
        0.1353352832366127,
    );
    approx(fisher_score(1e308, -1e308, 1e308, 1e-12).unwrap(), 0.0);
    let out = handle_op(
        "best_angle",
        &json!({"candidates":[1e308,-1e308],"center":-1e308,"width":1e308}),
    )
    .unwrap();
    assert_eq!(out["theta"], json!(-1e308));
    approx(out["score"].as_f64().unwrap(), 0.0);
}
#[test]
fn exact_ties_first_wins() {
    let out = handle_op(
        "best_angle",
        &json!({"candidates":[1,-1],"center":0,"width":1}),
    )
    .unwrap();
    assert_eq!(out["theta"], json!(1.0));
    let out = handle_op(
        "best_angle",
        &json!({"candidates":[-1,1],"center":0,"width":1}),
    )
    .unwrap();
    assert_eq!(out["theta"], json!(-1.0));
    approx(
        gaussian_beam(2.0, 0.0, 1.0).unwrap(),
        gaussian_beam(-2.0, 0.0, 1.0).unwrap(),
    );
}
#[test]
fn negative_zero_theta_normalized() {
    let out = handle_op(
        "best_angle",
        &json!({"candidates":[-0.0],"center":0,"width":1}),
    )
    .unwrap();
    assert!(out["theta"].as_f64().unwrap().is_sign_positive());
    approx(fisher_score(0.0, 0.0, 5e-324, 1e-12).unwrap(), 0.0);
}
#[test]
fn eps_floor_exact() {
    approx(fisher_score(10.0, 0.0, 1.0, 1.0).unwrap(), 100.0);
    let v = fisher_score(1e308, 0.0, 1.0, 5e-324).unwrap();
    assert!((v / 4.940656458412466e292 - 1.0).abs() < 1e-12, "{v}");
    approx(
        gaussian_beam(5e-324, 0.0, 5e-324).unwrap(),
        0.6065306597126334,
    );
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("bogus", &json!({"theta":"x"})).unwrap_err().code,
        "not_found"
    );
}
