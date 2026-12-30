use ref_rectified_flow::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved76() {
    // absent steps defaults 10, absent c/d default zero velocity terms
    let o = handle_op("euler", &json!({"x0":[1],"A":[[0]]})).unwrap();
    assert_eq!(o["trajectory"].as_array().unwrap().len(), 11);
    assert_eq!(o["trajectory"][10], json!([1.0]));
    let o = handle_op("interpolant", &json!({"x0":[[0]],"x1":[[2]],"t":[0]})).unwrap();
    assert_eq!(o["x_t"], json!([[0.0]]));
    let o = handle_op("interpolant", &json!({"x0":[[0]],"x1":[[2]],"t":[1]})).unwrap();
    assert_eq!(o["x_t"], json!([[2.0]]));
}
#[test]
fn manifest_schemas_closed76() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("interpolant", vec!["x0", "x1", "t"]),
        ("target", vec!["x0", "x1"]),
        ("loss", vec!["v_pred", "x0", "x1"]),
        ("euler", vec!["x0", "A", "c", "d", "steps"]),
        ("midpoint", vec!["x0", "A", "c", "d", "steps"]),
        ("straightness", vec!["trajectory"]),
        ("sample_t", vec![]),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo76() {
    assert!(handle_op("target", &json!({"x0":[[9007199254740993u64]],"x1":[[0]]})).is_err());
    assert!(handle_op(
        "euler",
        &json!({"x0":[1],"A":[[9007199254740993u64]],"steps":1})
    )
    .is_err());
    let mut i = json!({"x0":[[0]],"x1":[[1]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("target", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn shape_first_and_optional_first76() {
    // matrix converted every element before the total-element cap:
    // a mistyped element masked the cap error
    let mut rows: Vec<serde_json::Value> = vec![json!(["x"])];
    rows.extend((0..399).map(|_| json!(vec![0; 300])));
    let e = handle_op("target", &json!({"x0":rows,"x1":[[0]]})).unwrap_err();
    assert!(
        e.message.contains("exceeds 100000 elements"),
        "{}",
        e.message
    );
    let e = handle_op("euler", &json!({"x0":"x","c":"y"})).unwrap_err();
    assert!(e.message.contains("c"), "{}", e.message);
    let e = handle_op("euler", &json!({"x0":"x","d":["y"]})).unwrap_err();
    assert!(e.message.contains("d"), "{}", e.message);
}
#[test]
fn intermediate_overflow_finite76() {
    // t*x1 + (1-t)*x0 overflowed although x0 == x1 makes x_t exact
    let o = handle_op(
        "interpolant",
        &json!({"x0":[[1e308]],"x1":[[1e308]],"t":[2]}),
    )
    .unwrap();
    assert_eq!(o["x_t"][0][0].as_f64().unwrap(), 1e308);
    // one huge squared diff among many: mean is finite, raw sum overflowed
    let mut vp = vec![0.0; 10_000];
    vp[0] = 3e154;
    let zeros = vec![0.0; 10_000];
    let o = handle_op(
        "loss",
        &json!({"v_pred":[vp],"x0":[zeros.clone()],"x1":[zeros]}),
    )
    .unwrap();
    let loss = o["loss"].as_f64().unwrap();
    assert!((loss / 9e304 - 1.0).abs() < 1e-9, "{loss}");
    // midpoint k1+k2 overflowed although dt*(k1+k2)/2 is finite
    let o = handle_op(
        "midpoint",
        &json!({"x0":[0],"A":[[0]],"d":[1e308],"steps":100000}),
    )
    .unwrap();
    let traj = o["trajectory"].as_array().unwrap();
    let last = traj[traj.len() - 1][0].as_f64().unwrap();
    assert!((last / 1e308 - 1.0).abs() < 1e-9, "{last}");
}
#[test]
fn guard_property76() {
    let o = handle_op("straightness", &json!({"trajectory":[[0,0],[1,1],[2,0]]})).unwrap();
    let v = o["straightness"].as_f64().unwrap();
    assert!((0.0..=1.0).contains(&v));
    let o = handle_op(
        "loss",
        &json!({"v_pred":[[0,0]],"x0":[[0,0]],"x1":[[1,-1]]}),
    )
    .unwrap();
    assert!(o["loss"].as_f64().unwrap() >= 0.0);
}
