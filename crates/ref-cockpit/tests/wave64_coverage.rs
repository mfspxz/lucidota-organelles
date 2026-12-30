//! Wave64: closed schema defect; guard/property for fail-closed semantics.
//! Composition: 1 valid + 1 defect + 4 guard/property (no defects invented).
use ref_cockpit::{handle_op, manifest};
use serde_json::json;
fn m(cwe: u64, tce: u64, dok: u64, uok: u64, ema: u64) -> serde_json::Value {
    handle_op("metrics",&json!({"claims_with_evidence":cwe,"total_claims_emitted":tce,"displayed_ok":dok,"unknown_displayed_as_ok":uok,"exports_missing_audit_step":ema})).unwrap()
}
#[test]
fn valid_semantics_preserved() {
    let o = m(3, 4, 9, 1, 2);
    assert_eq!(o["anti_slop_ratio"].as_f64().unwrap(), 0.75);
    assert_eq!(o["cockpit_honesty"].as_f64().unwrap(), 0.9);
    assert_eq!(o["audit_debt"], json!(2));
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
fn guard_integral_float_null_and_bool_counts_rejected() {
    // Pinned pre-existing semantics (wave33): integral floats refused.
    for bad in [json!(1.0), json!(null), json!(true), json!("1")] {
        let v = json!({"claims_with_evidence":bad,"total_claims_emitted":2,"displayed_ok":0,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0});
        assert!(handle_op("metrics", &v).is_err(), "{v}");
    }
}
#[test]
fn property_ratios_in_unit_interval_and_zero_sign() {
    for cwe in 0..=20u64 {
        for tce in cwe..=20u64 {
            let o = m(cwe, tce, cwe, 20 - cwe, 0);
            for k in ["anti_slop_ratio", "cockpit_honesty"] {
                let r = o[k].as_f64().unwrap();
                assert!((0.0..=1.0).contains(&r) && r.is_finite(), "{k} {r}");
                if r == 0.0 {
                    assert_eq!(r.signum(), 1.0);
                }
            }
        }
    }
}
#[test]
fn guard_zero_displayed_with_unknowns_honesty_zero() {
    assert_eq!(m(0, 5, 0, 3, 0)["cockpit_honesty"].as_f64().unwrap(), 0.0);
    assert_eq!(m(0, 5, 0, 0, 0)["cockpit_honesty"].as_f64().unwrap(), 1.0);
    assert_eq!(m(0, 0, 0, 0, 0)["anti_slop_ratio"].as_f64().unwrap(), 1.0);
}
#[test]
fn guard_unknown_op_not_found_and_missing_field() {
    assert_eq!(
        handle_op("metric", &json!({})).unwrap_err().code,
        "not_found"
    );
    assert!(handle_op("metrics", &json!({"claims_with_evidence":1})).is_err());
}
