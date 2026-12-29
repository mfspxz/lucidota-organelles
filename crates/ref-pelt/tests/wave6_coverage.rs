// Wave6 thin-coverage: ref-pelt had 1 manifest test / 365 src LOC.
use ref_pelt::{
    bic_penalty, handle_op, median, pelt, pelt_bruteforce, robust_sigma, total_cost, PeltConfig,
};
use serde_json::json;

#[test]
fn median_odd_even_empty() {
    assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
    assert_eq!(median(vec![1.0, 2.0, 3.0, 4.0]), 2.5);
    assert_eq!(median(vec![]), 0.0);
    assert_eq!(median(vec![7.0]), 7.0);
}

#[test]
fn robust_sigma_fallbacks_and_mean_deviation_path() {
    assert_eq!(robust_sigma(&[5.0, 5.0, 5.0, 5.0]), 1.0);
    assert_eq!(robust_sigma(&[5.0]), 1.0);
    // Diffs [1,-1,1,-1,1]: MAD path is 0, mean-deviation path gives
    // sqrt(pi/2) * 0.8 / sqrt(2) = 0.7089815403...
    let s = robust_sigma(&[0.0, 1.0, 0.0, 1.0, 0.0, 1.0]);
    assert!((s - 0.7089815403629842).abs() < 1e-12, "{s}");
}

#[test]
fn step_series_changepoint_exact() {
    let mut y = vec![0.0; 10];
    y.extend(vec![10.0; 10]);
    let cfg = PeltConfig {
        penalty: 10.0,
        min_seg: 2,
    };
    assert_eq!(pelt(&y, &cfg), vec![10]);
    assert_eq!(pelt_bruteforce(&y, &cfg), vec![10]);
    assert_eq!(total_cost(&y, &[10], 10.0), 10.0);
    // No changepoint: segment cost 20 * 25 = 500, no penalty.
    assert_eq!(total_cost(&y, &[], 10.0), 500.0);

    let r = handle_op(
        "pelt",
        &json!({"series": y, "penalty": 10.0, "min_seg": 2}),
    )
    .unwrap();
    assert_eq!(r["changepoints"], json!([10]));
    assert_eq!(r["n"], 20);
    assert_eq!(r["total_cost"], 10.0);
}

#[test]
fn constant_and_huge_penalty_no_changepoint() {
    let cfg = PeltConfig {
        penalty: 10.0,
        min_seg: 2,
    };
    assert_eq!(pelt(&[3.0; 12], &cfg), Vec::<usize>::new());
    let mut y = vec![0.0; 10];
    y.extend(vec![10.0; 10]);
    let huge = PeltConfig {
        penalty: 1e9,
        min_seg: 2,
    };
    assert_eq!(pelt(&y, &huge), Vec::<usize>::new());
    // Too short for two minimum segments.
    assert_eq!(pelt(&[0.0, 9.0, 0.0], &cfg), Vec::<usize>::new());
}

#[test]
fn pelt_matches_bruteforce_oracle_on_noisy_shifts() {
    let y: Vec<f64> = (0..30)
        .map(|i| {
            let level = if (10..20).contains(&i) { 5.0 } else { 0.0 };
            level + ((i * 7) % 3) as f64 * 0.1
        })
        .collect();
    let cfg = PeltConfig {
        penalty: 5.0,
        min_seg: 2,
    };
    let fast = pelt(&y, &cfg);
    assert_eq!(fast, pelt_bruteforce(&y, &cfg));
    assert!(!fast.is_empty());
    assert!(
        (total_cost(&y, &fast, 5.0) - total_cost(&y, &pelt_bruteforce(&y, &cfg), 5.0)).abs()
            < 1e-9
    );
}

#[test]
fn bic_penalty_formula_and_errors() {
    assert!(bic_penalty(&[1.0]).is_infinite());
    let y = [0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let expected = 2.0 * robust_sigma(&y).powi(2) * 6.0f64.ln();
    assert!((bic_penalty(&y) - expected).abs() < 1e-12);
    assert!(handle_op("pelt", &json!({"series": [0.0, null]})).is_err());
    assert!(handle_op("nope", &json!({"series": [0.0, 1.0]})).is_err());
}
