use ref_bocpd::{handle_op, median, robust_sigma};
use serde_json::json;
fn series() -> serde_json::Value {
    let mut y = vec![0.0; 15];
    y.extend(vec![10.0; 15]);
    json!(y)
}

#[test]
fn valid_semantics_preserved() {
    let r = handle_op("bocpd", &json!({"series": series()})).unwrap();
    assert_eq!(r["n"], json!(30));
    assert_eq!(r["cp_probs"].as_array().unwrap().len(), 30);
    assert!(r["cp_probs"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| (0.0..=1.0).contains(&p.as_f64().unwrap())));
    // Explicit config accepted.
    let r = handle_op(
        "bocpd",
        &json!({"series": series(), "lambda": 25.0, "cp_threshold": 0.5,
                "min_gap": 3, "max_run": 100}),
    )
    .unwrap();
    assert_eq!(r["n"], json!(30));
    assert_eq!(median(vec![1.0, 2.0, 3.0, 4.0]), 2.5);
}

#[test]
fn unknown_fields_and_op_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    assert!(handle_op("bocpd", &json!({"series": series(), "lambd": 25.0})).is_err());
    assert!(handle_op("bocpd", &json!([1.0, 2.0])).is_err());
}

#[test]
fn mistyped_config_not_silently_defaulted() {
    for patch in [
        json!({"lambda": "25"}),
        json!({"cp_threshold": "0.5"}),
        json!({"min_gap": "3"}),
        json!({"min_gap": 1.5}),
        json!({"min_gap": -1}),
        json!({"max_run": "100"}),
        json!({"max_run": 2.5}),
        json!({"max_run": -5}),
    ] {
        let mut input = json!({"series": series()});
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        assert!(handle_op("bocpd", &input).is_err(), "{patch}");
    }
}

#[test]
fn config_ranges_rejected() {
    for patch in [
        json!({"cp_threshold": 1.5}),
        json!({"cp_threshold": -0.1}),
        json!({"max_run": 0}),
        json!({"max_run": 10001}),
        json!({"lambda": 1.0}),
        json!({"lambda": 0.5}),
    ] {
        let mut input = json!({"series": series()});
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        assert!(handle_op("bocpd", &input).is_err(), "{patch}");
    }
}

#[test]
fn degenerate_series_and_extreme_values() {
    // Empty/single series returned cp_probs shorter than n (vacuous mismatch).
    assert!(handle_op("bocpd", &json!({"series": []})).is_err());
    assert!(handle_op("bocpd", &json!({"series": [1.0]})).is_err());
    // Extreme alternating values produced NaN cp_probs serialized as null.
    // Wave83: probabilities are scale-invariant, so scaled computation
    // returns finite probabilities instead of rejecting (the old assertion
    // encoded the intermediate-overflow defect).
    let y: Vec<_> = (0..20)
        .map(|i| {
            if i % 2 == 0 {
                json!(1e308)
            } else {
                json!(-1e308)
            }
        })
        .collect();
    let out = handle_op("bocpd", &json!({"series": y})).unwrap();
    assert!(out["cp_probs"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p.as_f64().is_some_and(|x| x.is_finite())));
    // Median of two huge values overflowed to inf.
    assert_eq!(median(vec![1e308, 1e308]), 1e308);
    assert!(robust_sigma(&[1e308, -1e308, 1e308, -1e308]).is_finite());
}

#[test]
fn unbounded_work_capped() {
    // n=5000 with max_run=5000 is O(n^2) run-length work.
    let y: Vec<_> = (0..5000).map(|i| json!((i % 7) as f64)).collect();
    assert!(handle_op("bocpd", &json!({"series": y, "max_run": 5000})).is_err());
}
