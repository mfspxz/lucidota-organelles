use ref_pelt::{handle_op, manifest, median, pelt, robust_sigma, total_cost, PeltConfig};
use serde_json::json;
#[test]
fn valid_semantics_preserved81() {
    let mut y = vec![0.0; 20];
    y.extend(vec![10.0; 20]);
    let v = handle_op("pelt", &json!({"series": y, "penalty": 10.0})).unwrap();
    assert_eq!(v["changepoints"], json!([20]));
    assert_eq!(v["min_seg"], 2);
    let v = handle_op("pelt", &json!({"series": [1.0], "penalty": 10.0})).unwrap();
    assert_eq!(v["changepoints"], json!([]));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded81() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        for k in ["series", "penalty", "min_seg"] {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
    let mut i = json!({"series": [1.0, 2.0]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("pelt", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_optionals_first81() {
    let e = handle_op("pelt", &json!({"series": [1.0, "x"], "penalty": -1.0})).unwrap_err();
    assert!(e.message.contains("penalty"), "{}", e.message);
    let e = handle_op("pelt", &json!({"series": [1.0, "x"], "min_seg": 0})).unwrap_err();
    assert!(e.message.contains("min_seg"), "{}", e.message);
}
#[test]
fn overflow_fallback_and_exact_integer81() {
    // Constant huge series: cost 0 is finite; prefix squares overflowed.
    let v = handle_op("pelt", &json!({"series": vec![1e308; 20], "penalty": 10.0})).unwrap();
    assert_eq!(v["changepoints"], json!([]));
    assert_eq!(v["total_cost"], 0.0);
    // Even median overflowed although the median is finite.
    assert_eq!(median(vec![1e308, 1e308]), 1e308);
    // Robust sigma overflowed on huge alternating series.
    let s = robust_sigma(&[0.0, 1e308, 0.0, 1e308, 0.0, 1e308]);
    assert!(s.is_finite() && s > 1e307, "{s}");
    // Integer series beyond 2^53 rounded silently.
    assert!(handle_op(
        "pelt",
        &json!({"series": [9007199254740993u64, 1], "penalty": 10.0})
    )
    .is_err());
    // Genuine overflow still rejected: BIC penalty for the alternating
    // huge series exceeds f64 range.
    assert!(handle_op(
        "pelt",
        &json!({"series": [0.0, 1e308, 0.0, 1e308, 0.0, 1e308]})
    )
    .is_err());
}
#[test]
fn work_budget_and_direct_api_guards81() {
    // PELT candidate evaluations are quadratic worst-case and were
    // unbudgeted at the op level (bruteforce already capped).
    let y: Vec<f64> = (0..10_000)
        .map(|i| if i % 2 == 0 { 0.0 } else { 10.0 })
        .collect();
    assert!(handle_op("pelt", &json!({"series": y, "penalty": 10.0})).is_err());
    // Direct API: unsorted/duplicate/out-of-range changepoints panicked
    // (usize underflow in cost) instead of being normalized.
    let tc = total_cost(&[0.0, 0.0, 10.0, 10.0], &[3, 1, 1, 99, 0], 1.0);
    assert!(tc.is_finite(), "{tc}");
    // Direct API: NaN/negative penalty yields no changepoints, no panic.
    assert!(pelt(
        &[0.0, 10.0, 0.0, 10.0],
        &PeltConfig {
            penalty: f64::NAN,
            min_seg: 2
        }
    )
    .is_empty());
    assert!(pelt(
        &[0.0, 10.0, 0.0, 10.0],
        &PeltConfig {
            penalty: -1.0,
            min_seg: 2
        }
    )
    .is_empty());
}
#[test]
fn guard_defaults_and_empty81() {
    assert_eq!(median(vec![]), 0.0);
    assert_eq!(robust_sigma(&[5.0]), 1.0);
    let v = handle_op("pelt", &json!({"series": vec![3.0; 30]})).unwrap();
    assert_eq!(v["changepoints"], json!([]));
    assert!(v["penalty"].as_f64().unwrap().is_finite());
}
