use ref_dense_assoc::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved76() {
    // absent beta defaults 1.0; absent steps/tol defaults retrieve
    let o = handle_op("update", &json!({"xi":[1,0],"M":[[1,0],[0,1]]})).unwrap();
    assert!(o["xi"][0].as_f64().unwrap() > o["xi"][1].as_f64().unwrap());
    // default 10 steps at tol 1e-6 does not converge for identity M
    let o = handle_op("retrieve", &json!({"xi":[1,0],"M":[[1,0],[0,1]]})).unwrap();
    assert_eq!(o["converged"], json!(false));
    assert_eq!(o["steps"], json!(10));
    // absent attention beta defaults 1/sqrt(d)
    let o = handle_op(
        "attention",
        &json!({"Q":[[1,0]],"K":[[1,0],[0,1]],"V":[[3,0],[0,5]]}),
    )
    .unwrap();
    assert!(o["output"][0][0].as_f64().unwrap() > 1.5);
    let o = handle_op("capacity", &json!({"d":2})).unwrap();
    assert!((o["capacity"].as_f64().unwrap() - std::f64::consts::E).abs() < 1e-12);
}
#[test]
fn manifest_schemas_closed76() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("energy", vec!["xi", "M", "beta"]),
        ("update", vec!["xi", "M", "beta"]),
        ("retrieve", vec!["xi", "M", "beta", "steps", "tol"]),
        ("capacity", vec!["d"]),
        ("attention", vec!["Q", "K", "V", "beta"]),
        ("store_patterns", vec!["patterns", "noise"]),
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
    // integers beyond 2^53 rounded through as_f64 instead of rejected
    assert!(handle_op("update", &json!({"xi":[9007199254740993u64],"M":[[1]]})).is_err());
    assert!(handle_op("update", &json!({"xi":[1],"M":[[9007199254740993u64]]})).is_err());
    assert!(handle_op(
        "attention",
        &json!({"Q":[[9007199254740993u64]],"K":[[1]],"V":[[1]]})
    )
    .is_err());
    let mut i = json!({"d":2});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("capacity", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn optional_first_and_shape_first76() {
    let e = handle_op("retrieve", &json!({"xi":"x","steps":"y"})).unwrap_err();
    assert!(e.message.contains("steps"), "{}", e.message);
    let e = handle_op("retrieve", &json!({"xi":"x","tol":"y"})).unwrap_err();
    assert!(e.message.contains("tol"), "{}", e.message);
    // matrix converted element-by-element before row/element caps:
    // a mistyped element masked the cap error
    let mut rows: Vec<serde_json::Value> = vec![json!(["x"])];
    rows.extend((0..4096).map(|_| json!([0])));
    let e = handle_op("update", &json!({"xi":[1],"M":rows})).unwrap_err();
    assert!(e.message.contains("rows"), "{}", e.message);
    let mut big: Vec<serde_json::Value> = vec![json!(["x"])];
    big.extend((0..399).map(|_| json!(vec![0; 300])));
    big[1] = json!(vec![0; 300]);
    let e = handle_op("update", &json!({"xi":vec![0;300],"M":big})).unwrap_err();
    assert!(e.message.contains("elements"), "{}", e.message);
}
#[test]
fn softmax_overflow_finite76() {
    // beta*dot overflowed to inf, softmax inf-inf = NaN, finite result lost
    let o = handle_op("update", &json!({"xi":[1e200],"M":[[1e200],[0]]})).unwrap();
    let v = o["xi"][0].as_f64().unwrap();
    assert!((v / 1e200 - 1.0).abs() < 1e-12, "{v}");
    let o = handle_op(
        "attention",
        &json!({"Q":[[1e200]],"K":[[1e200],[0]],"V":[[3],[5]]}),
    )
    .unwrap();
    assert!((o["output"][0][0].as_f64().unwrap() - 3.0).abs() < 1e-9);
    // energy: -lse/beta + 0.5|xi|^2 cancels exactly at 1e200 scale
    let o = handle_op("energy", &json!({"xi":[1e200],"M":[[5e199]]})).unwrap();
    assert!(
        o["energy"].as_f64().unwrap().abs() < 1e180,
        "{}",
        o["energy"]
    );
}
#[test]
fn guard_property76() {
    // update is a convex combination of M rows
    let o = handle_op(
        "update",
        &json!({"xi":[0.3,-0.2],"M":[[1,2],[-1,0],[0.5,0.5]]}),
    )
    .unwrap();
    let (x, y) = (o["xi"][0].as_f64().unwrap(), o["xi"][1].as_f64().unwrap());
    assert!((-1.0..=1.0).contains(&x) && (0.0..=2.0).contains(&y));
    let c2 = handle_op("capacity", &json!({"d":2})).unwrap()["capacity"]
        .as_f64()
        .unwrap();
    let c4 = handle_op("capacity", &json!({"d":4})).unwrap()["capacity"]
        .as_f64()
        .unwrap();
    assert!(c4 > c2);
}
