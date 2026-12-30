use ref_diffusion::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved77() {
    let v = handle_op("schedule", &json!({"T":1})).unwrap();
    assert_eq!(v["alpha_bars"], json!([1.0, 1e-9]));
    let v = handle_op("sample_t", &json!({"N":2,"T":10,"draws":[3,4]})).unwrap();
    assert_eq!(v["t_seq"], json!([3, 4]));
    let v = handle_op("weighting", &json!({"t":0,"T":10})).unwrap();
    assert!(v["lambda"].as_f64().unwrap() > 0.0);
}
#[test]
fn manifest_schemas_closed77() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("schedule", vec!["T", "schedule"]),
        ("add_noise", vec!["x0", "t_seq", "alpha_bars", "epsilon"]),
        ("weighting", vec!["t", "alpha_bars", "T"]),
        (
            "loss",
            vec!["x0", "eps_pred", "t_seq", "alpha_bars", "epsilon"],
        ),
        ("sample_t", vec!["N", "T", "clean_prefix", "draws"]),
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
fn exact_integer_and_echo77() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "add_noise",
        &json!({"x0":[[big]],"t_seq":[0],"alpha_bars":[1],"epsilon":[[0]]})
    )
    .is_err());
    assert!(handle_op(
        "loss",
        &json!({"x0":[[0]],"eps_pred":[[big]],"t_seq":[0],"alpha_bars":[0.5],"epsilon":[[0]]})
    )
    .is_err());
    let e = handle_op("schedule", &json!({"T":4,"schedule":"z".repeat(5000)})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let mut i = json!({"T":4});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("schedule", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn shape_and_optional_first77() {
    let mut rows: Vec<serde_json::Value> = vec![json!(["x"])];
    rows.extend((0..399).map(|_| json!(vec![0; 300])));
    let e = handle_op(
        "add_noise",
        &json!({"x0":rows,"t_seq":[0],"alpha_bars":[0.5],"epsilon":[[0]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("exceeds 100000"), "{}", e.message);
    let e = handle_op("sample_t", &json!({"clean_prefix":"x"})).unwrap_err();
    assert!(e.message.contains("clean_prefix"), "{}", e.message);
}
#[test]
fn intermediate_overflow_finite77() {
    // lambda clamped to 0.01; diff^2 overflowed although 0.01*diff^2 is finite
    let v = handle_op(
        "loss",
        &json!({"x0":[[0]],"eps_pred":[[0]],"t_seq":[0],"alpha_bars":[0.0],"epsilon":[[3e154]]}),
    )
    .unwrap();
    let loss = v["loss"].as_f64().unwrap();
    assert!((loss / 9e306 - 1.0).abs() < 1e-9, "{loss}");
}
#[test]
fn guard_property77() {
    let v = handle_op("schedule", &json!({"T":10,"schedule":"cosine"})).unwrap();
    let ab = v["alpha_bars"].as_array().unwrap();
    assert!(ab
        .windows(2)
        .all(|w| w[0].as_f64().unwrap() >= w[1].as_f64().unwrap()));
    assert!(ab
        .iter()
        .all(|a| (1e-9..=1.0).contains(&a.as_f64().unwrap())));
    // genuine overflow retained rejected: lambda=1, diff^2 = 9e308 > f64::MAX
    assert!(handle_op(
        "loss",
        &json!({"x0":[[0]],"eps_pred":[[0]],"t_seq":[0],"alpha_bars":[0.5],"epsilon":[[3e154]]})
    )
    .is_err());
}
