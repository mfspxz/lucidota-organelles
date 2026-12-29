use ref_cusum::{cusum, handle_op, median, robust_sigma, CusumConfig};
use serde_json::json;
fn fixture(scale: f64) -> Vec<f64> {
    let mut y = vec![0.0; 60];
    y.extend(vec![5.0; 60]);
    y.extend(vec![0.0; 60]);
    for (i, v) in y.iter_mut().enumerate() {
        *v = (*v + ((i * 13) % 5) as f64 * 0.05) * scale;
    }
    y
}
#[test]
fn exact_helpers() {
    assert_eq!(median(vec![]), 0.0);
    assert_eq!(median(vec![3.0, 1.0, 2.0]), 2.0);
    assert_eq!(median(vec![1.0, 2.0, 3.0, 4.0]), 2.5);
    assert_eq!(median(vec![1e308, 1e308]), 1e308);
    assert_eq!(robust_sigma(&[2.0, 2.0, 2.0]), 1.0);
    assert_eq!(robust_sigma(&[0.0, 1.0, 2.0, 3.0]), 1.4826);
    assert_eq!(robust_sigma(&[7.0]), 1.0);
}
#[test]
fn defaults_and_known_step() {
    let y = fixture(1.0);
    let out = handle_op("cusum", &json!({"series": y})).unwrap();
    assert_eq!(out["n"], json!(180));
    let alarms = out["alarms"].as_array().unwrap();
    assert!(
        alarms.iter().any(|a| a["direction"] == json!(1)
            && (55..75).contains(&(a["index"].as_u64().unwrap() as usize))),
        "{alarms:?}"
    );
    assert!(
        alarms.iter().any(|a| a["direction"] == json!(-1)
            && (115..135).contains(&(a["index"].as_u64().unwrap() as usize))),
        "{alarms:?}"
    );
    assert!(alarms
        .iter()
        .all(|a| a["stat_sigma"].as_f64().is_some_and(|s| s.is_finite())));
    assert_eq!(
        handle_op("cusum", &json!({"series": []})).unwrap()["alarms"],
        json!([])
    );
    assert!(cusum(&[1.0], &CusumConfig::default()).is_empty());
}
#[test]
fn mistyped_config_rejected_not_defaulted() {
    let y = fixture(1.0);
    for (k, v) in [
        ("k_sigma", json!("0.5")),
        ("k_sigma", json!(true)),
        ("k_sigma", json!(null)),
        ("h_sigma", json!("5")),
        ("h_sigma", json!(null)),
        ("min_gap", json!(1.5)),
        ("min_gap", json!("7")),
        ("min_gap", json!(-1)),
        ("rebaseline_window", json!("10")),
        ("rebaseline_window", json!(-3)),
    ] {
        let mut input = json!({"series": y});
        input[k] = v.clone();
        assert!(handle_op("cusum", &input).is_err(), "{k}={v}");
    }
}
#[test]
fn invalid_config_rejected() {
    let y = fixture(1.0);
    for (k, v) in [
        ("k_sigma", json!(-0.1)),
        ("k_sigma", json!(1e7)),
        ("h_sigma", json!(0)),
        ("h_sigma", json!(-5)),
        ("h_sigma", json!(1e7)),
        ("min_gap", json!(u64::MAX)),
        ("rebaseline_window", json!(u64::MAX)),
    ] {
        let mut input = json!({"series": y});
        input[k] = v.clone();
        assert!(handle_op("cusum", &input).is_err(), "{k}={v}");
    }
    // boundary-valid config accepted
    let ok = handle_op(
        "cusum",
        &json!({"series": y, "k_sigma": 0, "h_sigma": 5, "min_gap": 0, "rebaseline_window": 0}),
    );
    assert!(ok.is_ok(), "{ok:?}");
}
#[test]
fn scale_invariance_huge_and_tiny() {
    let base: Vec<(usize, i8)> = cusum(&fixture(1.0), &CusumConfig::default())
        .iter()
        .map(|a| (a.index, a.direction))
        .collect();
    assert!(!base.is_empty());
    for scale in [1e200, 1e-200] {
        let a = cusum(&fixture(scale), &CusumConfig::default());
        let got: Vec<(usize, i8)> = a.iter().map(|x| (x.index, x.direction)).collect();
        assert_eq!(got, base, "scale={scale}");
        assert!(
            a.iter().all(|x| x.stat_sigma.is_finite()),
            "scale={scale} {a:?}"
        );
    }
    // alternating extremes: stat_sigma must be a finite number, never JSON null
    let y: Vec<f64> = (0..40)
        .map(|i| if i % 2 == 0 { 1e308 } else { -1e308 })
        .collect();
    let out = handle_op("cusum", &json!({"series": y})).unwrap();
    for a in out["alarms"].as_array().unwrap() {
        assert!(
            a["stat_sigma"].as_f64().is_some_and(|s| s.is_finite()),
            "{a}"
        );
    }
}
#[test]
fn unbounded_series_and_direct_extremes() {
    let big = vec![0.0; 100_001];
    assert!(handle_op("cusum", &json!({"series": big})).is_err());
    // direct config extremes must not overflow-panic
    let cfg = CusumConfig {
        k_sigma: 0.5,
        h_sigma: 5.0,
        min_gap: usize::MAX,
        rebaseline_window: usize::MAX,
    };
    let a = cusum(&fixture(1.0), &cfg);
    assert!(a.len() <= 1, "{a:?}");
    // rebaseline_window=0 disables re-baselining, alarms still fire
    let cfg0 = CusumConfig {
        rebaseline_window: 0,
        ..CusumConfig::default()
    };
    assert!(!cusum(&fixture(1.0), &cfg0).is_empty());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
