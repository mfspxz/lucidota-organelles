//! Wave65: closed schema (is_distribution declared), optional parsed
//! before observations validation.
//! Composition: 1 valid + 2 defect + 3 guard/property.
use ref_entropy::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("entropy", &json!({"observations":[1,1,2,3]})).unwrap();
    assert_eq!(o["entropy"].as_f64().unwrap(), 1.5);
    assert_eq!(o["n"], json!(4));
    assert_eq!(o["n_distinct_or_bins"], json!(3));
}
#[test]
fn schema_closed_optional_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in ["observations", "is_distribution"] {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        assert_eq!(
            c.input_schema["properties"]["observations"]["maxItems"],
            1000000
        );
    }
}
#[test]
fn mistyped_optional_not_masked_by_observations() {
    // Over-cap observations must not mask a mistyped is_distribution.
    let e = handle_op(
        "entropy",
        &json!({"observations":vec![json!(null);1_000_001],"is_distribution":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("is_distribution"), "{}", e.message);
    let e = handle_op("entropy", &json!({"observations":"x","is_distribution":1})).unwrap_err();
    assert!(e.message.contains("is_distribution"), "{}", e.message);
}
#[test]
fn guard_permutation_and_count_scaling_invariance() {
    let a = handle_op("entropy", &json!({"observations":[1,1,2,3]})).unwrap();
    let b = handle_op("entropy", &json!({"observations":[3,2,1,1]})).unwrap();
    let c = handle_op("entropy", &json!({"observations":[1,1,1,1,2,2,3,3]})).unwrap();
    assert_eq!(a["entropy"], b["entropy"]);
    assert_eq!(a["entropy"], c["entropy"]);
}
#[test]
fn guard_huge_distinct_integers_counted_distinct() {
    // Counter identity is exact for u64 beyond 2^53 (no f64 rounding).
    let o = handle_op(
        "entropy",
        &json!({"observations":[9007199254740993u64,9007199254740992u64]}),
    )
    .unwrap();
    assert_eq!(o["entropy"].as_f64().unwrap(), 1.0);
    assert_eq!(o["n_distinct_or_bins"], json!(2));
}
#[test]
fn guard_distribution_zeros_and_negative_zero() {
    let o = handle_op(
        "entropy",
        &json!({"observations":[0.5,0.5,0.0,-0.0],"is_distribution":true}),
    )
    .unwrap();
    assert_eq!(o["entropy"].as_f64().unwrap(), 1.0);
    assert!(handle_op(
        "entropy",
        &json!({"observations":[],"is_distribution":true})
    )
    .is_err());
}
