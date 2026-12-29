//! Wave30 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_dempster_shafer::handle_op;
use serde_json::json;

fn run(s: serde_json::Value) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    handle_op("combine", &s)
}

#[test]
fn three_source_exact() {
    // K1=3/10 -> A=5/7,B=2/7; K2=5/28 -> A=15/23, B=8/23
    let o = run(json!({"frame":["A","B"],"sources":[
        {"A":0.6,"theta":0.4},{"A":0.5,"B":0.5},{"B":0.25,"theta":0.75}]}))
    .unwrap();
    assert!((o["conflict"][0].as_f64().unwrap() - 0.3).abs() < 1e-12);
    assert!((o["conflict"][1].as_f64().unwrap() - 5.0 / 28.0).abs() < 1e-12);
    assert!((o["masses"]["A"].as_f64().unwrap() - 15.0 / 23.0).abs() < 1e-12);
    assert!((o["masses"]["B"].as_f64().unwrap() - 8.0 / 23.0).abs() < 1e-12);
    assert_eq!(o["sources"], 3);
}

#[test]
fn frame_shape_bounded() {
    let frame65: Vec<String> = (0..65).map(|i| format!("h{i}")).collect();
    assert!(run(json!({"frame":frame65,"sources":[{"theta":1.0}]})).is_err());
    let long = "x".repeat(65);
    assert!(run(json!({"frame":[long,"B"],"sources":[{"theta":1.0}]})).is_err());
    // comma in a hypothesis name is ambiguous with subset keys
    assert!(run(json!({"frame":["A,B","C"],"sources":[{"theta":1.0}]})).is_err());
    // "theta" collides with the whole-frame alias
    assert!(run(json!({"frame":["theta","B"],"sources":[{"theta":1.0}]})).is_err());
    assert!(run(json!({"frame":["A","B"],"sources":[{"theta":1.0}]})).is_ok());
}

#[test]
fn sources_and_focal_bounded() {
    let many: Vec<serde_json::Value> = (0..65).map(|_| json!({"theta":1.0})).collect();
    assert!(run(json!({"frame":["A","B"],"sources":many})).is_err());
    // 513 distinct focal elements over a 10-hypothesis frame
    let frame: Vec<String> = (0..10).map(|i| format!("h{i}")).collect();
    let mut src = serde_json::Map::new();
    let mut n = 0;
    'outer: for mask in 1u32..1024 {
        let key: Vec<String> = (0..10)
            .filter(|i| mask >> i & 1 == 1)
            .map(|i| format!("h{i}"))
            .collect();
        src.insert(key.join(","), json!(1.0 / 513.0));
        n += 1;
        if n == 513 {
            break 'outer;
        }
    }
    assert!(run(json!({"frame":frame,"sources":[src]})).is_err());
}

#[test]
fn duplicate_subset_names_rejected() {
    // "A,A" silently deduped to {A} before wave30
    assert!(run(json!({"frame":["A","B"],"sources":[{"A,A":1.0}]})).is_err());
    assert!(run(json!({"frame":["A","B"],"sources":[{"A,B,A":1.0}]})).is_err());
    assert!(run(json!({"frame":["A","B"],"sources":[{"A,B":1.0}]})).is_ok());
}

#[test]
fn mistyped_rejected() {
    assert!(handle_op("combine", &json!([1, 2])).is_err());
    assert!(run(json!({"frame":["A","B"],"sources":[{"A":true,"B":0.5}]})).is_err());
    assert!(run(json!({"frame":["A","B"],"sources":[{"A":"0.5","B":0.5}]})).is_err());
    assert!(run(json!({"frame":["A","B"],"sources":[42]})).is_err());
    assert!(run(json!({"frame":["A",42],"sources":[{"theta":1.0}]})).is_err());
    assert!(run(json!({"frame":["A","B"],"sources":[{"A":1.5,"B":-0.5}]})).is_err());
}

#[test]
fn subset_bel_pl_pig_exact() {
    let o = run(json!({"frame":["A","B","C"],"sources":[
        {"A,B":0.5,"B,C":1.0/3.0,"C":1.0/6.0}]}))
    .unwrap();
    assert_eq!(o["belief"]["B"], 0.0);
    assert!((o["plausibility"]["B"].as_f64().unwrap() - 5.0 / 6.0).abs() < 1e-12);
    assert!((o["pignistic"]["B"].as_f64().unwrap() - 5.0 / 12.0).abs() < 1e-12);
    assert!((o["pignistic"]["A"].as_f64().unwrap() - 0.25).abs() < 1e-12);
    assert!((o["pignistic"]["C"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-12);
    assert_eq!(o["conflict"].as_array().unwrap().len(), 0);
}
