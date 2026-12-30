use ref_serpentina::handle_op;
use serde_json::json;
fn a(v: serde_json::Value) -> serde_json::Value {
    handle_op("assess", &v).unwrap()
}
#[test]
fn exact_cube_and_defaults() {
    let o = a(json!({"length":2,"width":2,"height":2,"mass":1,"b":0,"k":0}));
    assert_eq!(o["sphericity_index"].as_f64().unwrap(), 1.0);
    assert_eq!(o["flatness_index"].as_f64().unwrap(), 1.0);
    assert_eq!(o["righting_time_index"].as_f64().unwrap(), 1.0);
    assert_eq!(o["recovery_priority"].as_f64().unwrap(), 0.1);
}
#[test]
fn exponent_cancellation_not_rejected() {
    // flatness=(100+100)/(2*1)=100; k*flatness=1e309 and b*ln(mass)=-1e309
    // cancel exactly: righting=exp(0)/lever=1. Direct terms are +/-inf.
    let o = a(
        json!({"length":100,"width":100,"height":1,"mass":3.720075976020836e-44,"b":1e307,"k":1e307,"neck_lever":1}),
    );
    assert!(
        (o["righting_time_index"].as_f64().unwrap() - 1.0).abs() < 1e-9,
        "{}",
        o
    );
    assert_eq!(o["flatness_index"].as_f64().unwrap(), 100.0);
}
#[test]
fn unknown_field_rejected_not_silently_defaulted() {
    // Typo'd optional must not fall back to the default lever.
    assert!(handle_op(
        "assess",
        &json!({"length":1,"width":1,"height":1,"mass":1,"neck_leverr":2})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
    for bad in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("assess", &bad).is_err());
    }
}
#[test]
fn genuine_overflow_still_rejected() {
    assert!(handle_op(
        "assess",
        &json!({"length":100,"width":100,"height":1,"mass":1,"b":0,"k":1e307})
    )
    .is_err());
    assert!(handle_op(
        "assess",
        &json!({"length":1,"width":1,"height":1,"mass":3.720075976020836e-44,"b":1e307,"k":0})
    )
    .is_err());
}
#[test]
fn priority_and_monotonicity() {
    let lo = a(json!({"length":1,"width":1,"height":1,"mass":1,"b":0,"k":0,"max_index":4}));
    let hi = a(
        json!({"length":1,"width":1,"height":1,"mass":1,"b":0,"k":0,"neck_lever":0.25,"max_index":4}),
    );
    assert_eq!(lo["recovery_priority"].as_f64().unwrap(), 0.25);
    assert_eq!(hi["recovery_priority"].as_f64().unwrap(), 1.0);
}
