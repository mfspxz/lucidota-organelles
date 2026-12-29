use ref_hoeffding::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
#[test]
fn bound_exact() {
    // delta=e^-2 => ln(1/delta)=2; sqrt(0.25*2/50)=0.1
    let v = handle_op("bound", &json!({"r":0.5,"delta":0.1353352832366127,"n":25})).unwrap();
    close(v["epsilon"].as_f64().unwrap(), 0.1);
    let v = handle_op("bound", &json!({"r":0.5,"n":100})).unwrap();
    close(v["epsilon"].as_f64().unwrap(), 0.14194231068887775);
}
#[test]
fn should_split_exact() {
    let v = handle_op(
        "should_split",
        &json!({
        "best_gain":0.4,"second_best_gain":0.1,"r":0.5,
        "delta":0.1353352832366127,"n":25,"tie_threshold":0.05}),
    )
    .unwrap();
    assert_eq!(v["should_split"], json!(true));
    assert_eq!(v["reason"], json!("gap_exceeds_bound"));
    close(v["gain_gap"].as_f64().unwrap(), 0.3);
    let v = handle_op(
        "should_split",
        &json!({
        "best_gain":0.12,"second_best_gain":0.1,"r":0.5,
        "delta":0.1353352832366127,"n":25,"tie_threshold":0.05}),
    )
    .unwrap();
    assert_eq!(v["should_split"], json!(false));
    assert_eq!(v["reason"], json!("wait"));
}
#[test]
fn gini_exact() {
    let v = handle_op("gini_coefficient", &json!({"values":[1,2,3,4]})).unwrap();
    close(v["gini_coefficient"].as_f64().unwrap(), 0.25);
    let v = handle_op("gini_coefficient", &json!({"values":[0,0,10,10]})).unwrap();
    close(v["gini_coefficient"].as_f64().unwrap(), 0.5);
    let v = handle_op("gini_impurity", &json!({"labels":[0,0,1,1]})).unwrap();
    close(v["gini_impurity"].as_f64().unwrap(), 0.5);
    let v = handle_op("gini_impurity", &json!({"labels":[0,1,2]})).unwrap();
    close(v["gini_impurity"].as_f64().unwrap(), 2.0 / 3.0);
    let v = handle_op(
        "gini_gain",
        &json!({"parent":[0,0,1,1],"left":[0,0],"right":[1,1]}),
    )
    .unwrap();
    close(v["gini_gain"].as_f64().unwrap(), 0.5);
}
#[test]
fn hybrid_exact() {
    let v = handle_op("hybrid", &json!({"gains":[],"n":100})).unwrap();
    assert_eq!(v["reason"], json!("no_candidates"));
    let v = handle_op(
        "hybrid",
        &json!({
        "gains":[0.1,0.4],"delta":0.1353352832366127,"n":25,"tie_threshold":0.05}),
    )
    .unwrap();
    assert_eq!(v["should_split"], json!(true));
    close(v["gain_gap"].as_f64().unwrap(), 0.3);
}
#[test]
fn streaming_exact() {
    // feature f perfectly separates labels; gain = parent impurity 0.5
    let ex: Vec<_> = (0..4)
        .map(|i| json!({"label": i % 2, "features": {"f": i % 2}}))
        .collect();
    let v = handle_op(
        "streaming",
        &json!({"examples": ex, "delta": 0.1353352832366127}),
    )
    .unwrap();
    assert_eq!(v["n_examples"], json!(4));
    close(v["gains"][0]["gain"].as_f64().unwrap(), 0.5);
    let v = handle_op(
        "streaming",
        &json!({"examples":[{"label":1,"features":{}}]}),
    )
    .unwrap();
    assert_eq!(v["reason"], json!("insufficient_examples"));
}
#[test]
fn defect_malformed_rejected_not_silent_default() {
    // gini coefficient: [-1,1] total 0 returned 0.0 before negative check
    assert!(handle_op("gini_coefficient", &json!({"values":[-1,1]})).is_err());
    // malformed delta/tie/second/r silently defaulted
    assert!(handle_op("bound", &json!({"r":0.5,"delta":"x","n":25})).is_err());
    assert!(handle_op(
        "should_split",
        &json!({"best_gain":0.4,"n":25,"tie_threshold":-1})
    )
    .is_err());
    assert!(handle_op(
        "should_split",
        &json!({"best_gain":0.4,"second_best_gain":"x","n":25})
    )
    .is_err());
    assert!(handle_op("should_split", &json!({"best_gain":0.4,"r":"x","n":25})).is_err());
    // gini_gain: children not a partition of parent
    assert!(handle_op(
        "gini_gain",
        &json!({"parent":[0,1],"left":[0,0],"right":[1,1]})
    )
    .is_err());
    assert!(handle_op("gini_gain", &json!({"parent":[0,1],"left":[0],"right":[0]})).is_err());
    // hybrid: empty gains with n=0 bypassed bound validation
    assert!(handle_op("hybrid", &json!({"gains":[],"n":0})).is_err());
    // streaming: non-object features / non-binary feature values silently folded
    assert!(handle_op(
        "streaming",
        &json!({"examples":[
        {"label":0,"features":[1]},{"label":1,"features":{"f":1}}]})
    )
    .is_err());
    assert!(handle_op(
        "streaming",
        &json!({"examples":[
        {"label":0,"features":{"f":2}},{"label":1,"features":{"f":1}}]})
    )
    .is_err());
    assert!(handle_op(
        "streaming",
        &json!({"examples":[
        {"label":0,"features":{"f":0.5}},{"label":1,"features":{"f":1}}]})
    )
    .is_err());
}
