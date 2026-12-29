// Wave4 thin-coverage: ref-bocpd had 1 manifest test / 462 src LOC.
use ref_bocpd::{bocpd, handle_op, median, predicate_name, robust_sigma, BocpdConfig};
use serde_json::json;

#[test]
fn median_odd_even_empty() {
    assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
    assert_eq!(median(vec![1.0, 2.0, 3.0, 4.0]), 2.5);
    assert_eq!(median(vec![]), 0.0);
}
#[test]
fn robust_sigma_degenerate_and_noisy() {
    assert_eq!(robust_sigma(&[1.0]), 1.0);
    assert!(robust_sigma(&[0.0, 1.0, 0.0, 2.0, 1.0, 3.0, 2.0]) > 0.0);
    assert!(robust_sigma(&[5.0; 10]) > 0.0); // fallback chain, never 0/NaN
}
#[test]
fn predicate_names() {
    assert_eq!(predicate_name(0), "defines");
    assert_eq!(predicate_name(5), "contains");
    assert_eq!(predicate_name(99), "?");
}
#[test]
fn bocpd_constant_series_no_crash_finite() {
    let cfg = BocpdConfig::default();
    let (cands, probs) = bocpd(&[1.0; 20], &cfg);
    assert!(probs.iter().all(|p| p.is_finite()));
    let _ = cands;
}
#[test]
fn bocpd_level_shift_series_finite() {
    let mut y = vec![0.0; 15];
    y.extend(vec![10.0; 15]);
    let cfg = BocpdConfig::default();
    let (_c, probs) = bocpd(&y, &cfg);
    assert!(!probs.is_empty());
    assert!(probs.iter().all(|p| p.is_finite() && *p >= 0.0));
}
#[test]
fn handle_op_rejects_bad_series_and_unknown_op() {
    assert!(handle_op("bocpd", &json!({"series":"nope"})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
