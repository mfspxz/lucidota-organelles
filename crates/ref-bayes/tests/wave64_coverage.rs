//! Wave64: closed schema + posterior marginal-underflow defects.
//! Composition: 1 valid + 2 defect + 3 guard/property.
use ref_bayes::{bayes_marginal, bayes_update, handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "posterior",
        &json!({"prior":0.2,"likelihood":0.9,"false_positive":0.1}),
    )
    .unwrap();
    assert!((o["marginal"].as_f64().unwrap() - 0.26).abs() < 1e-15);
    assert!((o["posterior"].as_f64().unwrap() - 0.18 / 0.26).abs() < 1e-15);
}
#[test]
fn schema_closed_with_properties() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
        for f in c.input_schema["required"].as_array().unwrap() {
            assert!(
                c.input_schema["properties"]
                    .get(f.as_str().unwrap())
                    .is_some(),
                "{} {f}",
                c.op
            );
        }
    }
}
#[test]
fn posterior_marginal_underflow_not_rejected() {
    // True marginal 1e-400 underflows f64 to 0, but with fp=0 the true
    // posterior is exactly 1; the composition rejected it as P(E)=0.
    let o = handle_op(
        "posterior",
        &json!({"prior":1e-200,"likelihood":1e-200,"false_positive":0}),
    )
    .unwrap();
    assert_eq!(o["posterior"].as_f64().unwrap(), 1.0);
    // Subnormal marginal (1e-320) loses relative precision; posterior
    // must still be 1, not off-by-subnormal-spacing or rejected.
    let o = handle_op(
        "posterior",
        &json!({"prior":1e-160,"likelihood":1e-160,"false_positive":0}),
    )
    .unwrap();
    assert!(
        (o["posterior"].as_f64().unwrap() - 1.0).abs() < 1e-12,
        "{}",
        o
    );
    // Both terms underflow with fp>0: ratio is what matters.
    // a=l*p=1e-400, b=fp*(1-p)~1e-200 => posterior ~1e-200.
    let o = handle_op(
        "posterior",
        &json!({"prior":1e-200,"likelihood":1e-200,"false_positive":1e-200}),
    )
    .unwrap();
    let p = o["posterior"].as_f64().unwrap();
    assert!(p > 0.0 && (p / 1e-200 - 1.0).abs() < 1e-9, "{p}");
}
#[test]
fn guard_cross_op_fields_and_unknown_op() {
    assert!(handle_op(
        "posterior",
        &json!({"prior":0.2,"likelihood":0.9,"marginal":0.26})
    )
    .is_err());
    assert!(handle_op(
        "update",
        &json!({"prior":0.2,"likelihood":0.9,"false_positive":0.1})
    )
    .is_err());
    assert_eq!(
        handle_op("posteriors", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn guard_direct_api_nan_inf_and_negative_zero() {
    assert!(bayes_marginal(f64::NAN, 0.5, 0.5).is_err());
    assert!(bayes_marginal(0.5, f64::INFINITY, 0.5).is_err());
    assert!(bayes_update(0.5, 0.5, f64::NAN).is_err());
    let m = bayes_marginal(-0.0, 0.0, -0.0).unwrap();
    assert_eq!(m.signum(), 1.0);
}
#[test]
fn property_posterior_monotone_in_prior() {
    let mut prev = -1.0;
    for i in 0..=20 {
        let prior = i as f64 / 20.0;
        let o = handle_op(
            "posterior",
            &json!({"prior":prior,"likelihood":0.9,"false_positive":0.1}),
        )
        .unwrap();
        let p = o["posterior"].as_f64().unwrap();
        assert!(p >= prev && (0.0..=1.0).contains(&p), "{prior} {p}");
        prev = p;
    }
}
