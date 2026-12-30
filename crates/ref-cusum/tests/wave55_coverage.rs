use ref_cusum::{cusum, handle_op, CusumConfig};
use serde_json::json;
fn fixture() -> Vec<f64> {
    let mut y = vec![0.0; 60];
    y.extend(vec![5.0; 60]);
    y.extend(vec![0.0; 60]);
    for (i, v) in y.iter_mut().enumerate() {
        *v += ((i * 13) % 5) as f64 * 0.05;
    }
    y
}
#[test]
fn valid_semantics_preserved() {
    let out = handle_op("cusum", &json!({"series":fixture()})).unwrap();
    assert!(!out["alarms"].as_array().unwrap().is_empty());
    assert_eq!(
        handle_op("cusum", &json!({"series":[]})).unwrap()["alarms"],
        json!([])
    );
    // boundary config: k=0, min_gap=0, rebaseline_window=0 (disabled) all valid
    assert!(handle_op(
        "cusum",
        &json!({"series":fixture(),"k_sigma":0,"h_sigma":5,"min_gap":0,"rebaseline_window":0})
    )
    .is_ok());
    assert!(handle_op("cusum", &json!({"series":fixture(),"rebaseline_window":3})).is_ok());
}
#[test]
fn unknown_and_typo_fields_rejected() {
    for bad in [
        json!({"series":fixture(),"k-sigma":0.5}),
        json!({"series":fixture(),"h":5}),
        json!({"series":fixture(),"window":10}),
        json!({"series":fixture(),"config":{"k_sigma":0.5}}),
        json!({"series":fixture(),"K_SIGMA":0.5}),
    ] {
        assert!(handle_op("cusum", &bad).is_err(), "{bad}");
    }
}
#[test]
fn ineffective_rebaseline_window_rejected() {
    // window 1..=2 can never rebaseline (needs >=3 samples) yet is silently accepted
    for w in [1, 2] {
        assert!(
            handle_op("cusum", &json!({"series":fixture(),"rebaseline_window":w})).is_err(),
            "w={w}"
        );
    }
}
#[test]
fn negative_zero_k_sigma_rejected() {
    let mut v = json!({"series":fixture()});
    v["k_sigma"] = serde_json::from_str("-0.0").unwrap();
    assert!(handle_op("cusum", &v).is_err());
}
#[test]
fn direct_invalid_config_sanitized() {
    // direct API: negative/NaN h or k must not alarm-everywhere / never-alarm silently;
    // fall back to documented defaults like sibling direct guards
    let base: Vec<(usize, i8)> = cusum(&fixture(), &CusumConfig::default())
        .iter()
        .map(|a| (a.index, a.direction))
        .collect();
    for cfg in [
        CusumConfig {
            h_sigma: -5.0,
            ..CusumConfig::default()
        },
        CusumConfig {
            h_sigma: f64::NAN,
            ..CusumConfig::default()
        },
        CusumConfig {
            h_sigma: 0.0,
            ..CusumConfig::default()
        },
        CusumConfig {
            k_sigma: f64::NAN,
            ..CusumConfig::default()
        },
        CusumConfig {
            k_sigma: -1.0,
            ..CusumConfig::default()
        },
    ] {
        let got: Vec<(usize, i8)> = cusum(&fixture(), &cfg)
            .iter()
            .map(|a| (a.index, a.direction))
            .collect();
        assert_eq!(got, base, "{cfg:?}");
    }
}
#[test]
fn direct_nonfinite_series_no_nan_alarms() {
    let mut y = fixture();
    y[70] = f64::NAN;
    let a = cusum(&y, &CusumConfig::default());
    assert!(a.iter().all(|x| x.stat_sigma.is_finite()), "{a:?}");
    // a NaN must not silently swallow the step: either alarms still fire or none claim stat
    let mut y2 = fixture();
    y2[10] = f64::INFINITY;
    let a2 = cusum(&y2, &CusumConfig::default());
    assert!(a2.iter().all(|x| x.stat_sigma.is_finite()), "{a2:?}");
    assert!(!a2.is_empty(), "inf sample swallowed all alarms");
}
