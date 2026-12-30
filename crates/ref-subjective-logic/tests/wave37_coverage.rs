use ref_subjective_logic::handle_op;
use serde_json::json;

fn opinion(b: f64, d: f64, u: f64, a: f64) -> serde_json::Value {
    json!({"belief": b, "disbelief": d, "uncertainty": u, "base_rate": a})
}

#[test]
fn unknown_fields_rejected() {
    let mut bad = opinion(0.5, 0.0, 0.5, 0.5);
    bad["belieff"] = json!(0.9);
    assert!(handle_op("fuse", &json!({"a": bad, "b": opinion(0.5, 0.0, 0.5, 0.5)})).is_err());
    assert!(handle_op(
        "fuse",
        &json!({"a": opinion(0.5, 0.0, 0.5, 0.5), "b": opinion(0.5, 0.0, 0.5, 0.5),
                "weight": 2})
    )
    .is_err());
    assert!(handle_op(
        "discount",
        &json!({"trust": opinion(1.0, 0.0, 0.0, 0.5),
                "opinion": opinion(0.5, 0.0, 0.5, 0.5), "a": opinion(0.0, 0.0, 1.0, 0.5)})
    )
    .is_err());
    assert!(handle_op("fuse", &json!([1, 2])).is_err());
    assert!(handle_op(
        "fuse",
        &json!({"a": [0.5, 0.0, 0.5, 0.5], "b": opinion(0.5, 0.0, 0.5, 0.5)})
    )
    .is_err());
}

#[test]
fn tolerance_outputs_stay_in_unit_interval() {
    // Sum 1+9e-10 is within the 1e-9 tolerance; outputs must still
    // be opinions: every component and the expectation in [0, 1].
    let out = handle_op(
        "discount",
        &json!({"trust": opinion(0.0, 1.0, 9e-10, 0.5),
                "opinion": opinion(0.0, 0.0, 1.0, 1.0)}),
    )
    .unwrap();
    let u = out["discounted"]["uncertainty"].as_f64().unwrap();
    assert!(u <= 1.0, "uncertainty {u}");
    let out = handle_op(
        "fuse",
        &json!({"a": opinion(1.0, 0.0, 9e-10, 1.0),
                "b": opinion(0.0, 0.0, 1.0, 1.0)}),
    )
    .unwrap();
    let e = out["fused"]["expectation"].as_f64().unwrap();
    assert!(e <= 1.0, "expectation {e}");
    for k in ["belief", "disbelief", "uncertainty", "base_rate"] {
        let v = out["fused"][k].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&v), "{k} {v}");
    }
}

#[test]
fn negative_zero_normalized() {
    let out = handle_op(
        "discount",
        &json!({"trust": opinion(1.0, 0.0, 0.0, 0.5),
                "opinion": opinion(-0.0, 0.5, 0.5, -0.0)}),
    )
    .unwrap();
    for k in ["belief", "base_rate"] {
        let v = out["discounted"][k].as_f64().unwrap();
        assert_eq!(v, 0.0);
        assert!(!v.is_sign_negative(), "{k} is -0.0");
    }
}

#[test]
fn vacuous_fuse_base_rate_exact() {
    // Both vacuous: fused stays vacuous, base rates average.
    let out = handle_op(
        "fuse",
        &json!({"a": opinion(0.0, 0.0, 1.0, 0.2), "b": opinion(0.0, 0.0, 1.0, 0.6)}),
    )
    .unwrap();
    assert_eq!(out["fused"]["uncertainty"], json!(1.0));
    let a = out["fused"]["base_rate"].as_f64().unwrap();
    assert!((a - 0.4).abs() < 1e-12, "{a}");
    assert_eq!(out["conflict"], json!(0.0));
}

#[test]
fn dogmatic_base_rate_difference_preserved() {
    // Identical b/d dogmatic opinions fuse to the first, incl. its
    // base rate (documented identical-opinion path).
    let out = handle_op(
        "fuse",
        &json!({"a": opinion(1.0, 0.0, 0.0, 0.2), "b": opinion(1.0, 0.0, 0.0, 0.8)}),
    )
    .unwrap();
    assert_eq!(out["fused"]["base_rate"], json!(0.2));
    assert_eq!(out["fused"]["expectation"], json!(1.0));
}

#[test]
fn unknown_op_not_found() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
