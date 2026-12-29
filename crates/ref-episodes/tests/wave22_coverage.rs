use ref_episodes::handle_op;
use serde_json::json;

fn mine(events: serde_json::Value, extra: serde_json::Value) -> serde_json::Value {
    let mut v = json!({"events": events, "type_names": ["A", "B"],
                       "window_days": 2, "min_support": 2, "max_len": 2});
    v.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    handle_op("mine", &v).unwrap()
}

#[test]
fn mine_exact() {
    // A,B on day 0 and day 1; W=2 windows: w0=[A,B,A,B], w1=[A,B].
    // Support A=2, B=2, AB=2; BA/AA/BB only in w0 (support 1 < 2).
    let out = mine(json!([[0, 0], [1, 1], [86400, 0], [86401, 1]]), json!({}));
    assert_eq!(out["total_windows"], json!(2));
    assert_eq!(out["n_events"], json!(4));
    let eps = out["episodes"].as_array().unwrap();
    assert_eq!(eps.len(), 3);
    assert_eq!(eps[0]["types"], json!(["A"]));
    assert_eq!(eps[0]["support"], json!(2));
    assert_eq!(eps[0]["support_frac"], json!(1.0));
    assert_eq!(eps[1]["types"], json!(["B"]));
    assert_eq!(eps[2]["types"], json!(["A", "B"]));
    assert_eq!(eps[2]["len"], json!(2));
}

#[test]
fn subsequence_order_and_sorting() {
    // Single window [A,B]: AB occurs, BA does not. Input order shuffled;
    // mining sorts by epoch first, same result.
    let out = mine(
        json!([[1, 1], [0, 0]]),
        json!({"window_days": 1, "min_support": 1}),
    );
    let types: Vec<_> = out["episodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["types"].clone())
        .collect();
    assert_eq!(types, vec![json!(["A"]), json!(["B"]), json!(["A", "B"])]);
    // Repeated type: [A,A] supports AA.
    let aa = mine(
        json!([[0, 0], [1, 0]]),
        json!({"window_days": 1, "min_support": 1}),
    );
    let types: Vec<_> = aa["episodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["types"].clone())
        .collect();
    assert_eq!(types, vec![json!(["A"]), json!(["A", "A"])]);
}

#[test]
fn window_support_exact() {
    // A on day 0 and day 2. W=2: windows start day0..2, A belongs to
    // w0 (day0), w1+w2 (day2) -> support 3/3. W=1: support 2/3.
    let wide = mine(
        json!([[0, 0], [172800, 0]]),
        json!({"window_days": 2, "min_support": 1, "max_len": 1}),
    );
    assert_eq!(wide["total_windows"], json!(3));
    assert_eq!(wide["episodes"][0]["support"], json!(3));
    assert_eq!(wide["episodes"][0]["support_frac"], json!(1.0));
    let narrow = mine(
        json!([[0, 0], [172800, 0]]),
        json!({"window_days": 1, "min_support": 1, "max_len": 1}),
    );
    assert_eq!(narrow["episodes"][0]["support"], json!(2));
    let frac = narrow["episodes"][0]["support_frac"].as_f64().unwrap();
    assert!((frac - 2.0 / 3.0).abs() < 1e-12);
}

#[test]
fn empty_and_defaults() {
    let empty = mine(json!([]), json!({}));
    assert_eq!(empty["episodes"], json!([]));
    assert_eq!(empty["total_windows"], json!(0));
    assert_eq!(empty["n_events"], json!(0));
    // Defaults (window 7, min_support 20, max_len 3): one event mines none.
    let defaulted = handle_op(
        "mine",
        &json!({"events": [[0, 0]], "type_names": ["A", "B"]}),
    )
    .unwrap();
    assert_eq!(defaulted["episodes"], json!([]));
    assert_eq!(defaulted["total_windows"], json!(1));
    // max_len=1 suppresses pairs.
    let singles = mine(
        json!([[0, 0], [1, 1]]),
        json!({"window_days": 1, "min_support": 1, "max_len": 1}),
    );
    assert_eq!(singles["episodes"].as_array().unwrap().len(), 2);
}

#[test]
fn malformed_types_and_events_rejected() {
    for bad in [
        json!({"events": [[0, 0]], "type_names": [7, "B"]}),
        json!({"events": [[0, 0]], "type_names": ["A", "A"]}),
        json!({"events": [[0, 0]], "type_names": ["", "B"]}),
        json!({"events": [[0, 0]], "type_names": []}),
        json!({"events": [[0]], "type_names": ["A"]}),
        json!({"events": [[0, "0"]], "type_names": ["A"]}),
        json!({"events": [[0, 5]], "type_names": ["A"]}),
        json!({"events": "x", "type_names": ["A"]}),
    ] {
        assert!(handle_op("mine", &bad).is_err(), "{bad}");
    }
    // 33 types overflow the u32 presence bitmask (1<<32).
    let names: Vec<String> = (0..33).map(|i| format!("T{i}")).collect();
    assert!(handle_op(
        "mine",
        &json!({"events": [[0, 32]], "type_names": names,
                "window_days": 1, "min_support": 1, "max_len": 1})
    )
    .is_err());
}

#[test]
fn malformed_config_rejected() {
    let events = json!([[0, 0], [1, 1]]);
    for extra in [
        json!({"window_days": 0}),
        json!({"window_days": -1}),
        json!({"window_days": "7"}),
        json!({"window_days": 100000}),
        json!({"min_support": 0}),
        json!({"min_support": "1"}),
        json!({"max_len": 0}),
        json!({"max_len": "3"}),
        json!({"max_len": 11}),
    ] {
        let mut v = json!({"events": events, "type_names": ["A", "B"],
                           "window_days": 1, "min_support": 1, "max_len": 2});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(handle_op("mine", &v).is_err(), "{v}");
    }
    // Absurd day span would allocate a window per day.
    assert!(handle_op(
        "mine",
        &json!({"events": [[0, 0], [3456000000i64, 0]], "type_names": ["A"],
                "window_days": 7, "min_support": 1, "max_len": 1})
    )
    .is_err());
}
