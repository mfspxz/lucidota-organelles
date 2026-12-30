use ref_kan::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved79() {
    // Absent k=3, grid_size=5, grid_range=[-1,1] defaults.
    let v = handle_op("init_layer", &json!({"n_in":1,"n_out":1})).unwrap();
    assert_eq!(v["grid"], json!([-1.0, -0.5, 0.0, 0.5, 1.0]));
    assert_eq!(v["k"], json!(3));
    assert!(handle_op("basis", &json!({"x":[0],"grid":[-1,0,1]})).is_ok());
    // Genuine rejection preserved: non-increasing grid.
    assert!(handle_op("basis", &json!({"x":[0],"grid":[1,-1]})).is_err());
}
#[test]
fn manifest_schemas_closed79() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "basis" => &["x", "grid", "k"],
            "layer" => &["x", "spline_weights", "grid", "k"],
            "forward" => &["x", "layers"],
            "init_layer" => &["n_in", "n_out", "grid_size", "grid_range", "k"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo79() {
    let big = 9007199254740993u64;
    assert!(handle_op("basis", &json!({"x":[big],"grid":[-1,1]})).is_err());
    assert!(handle_op("basis", &json!({"x":[0],"grid":[-1,big]})).is_err());
    assert!(handle_op(
        "init_layer",
        &json!({"n_in":1,"n_out":1,"grid_range":[-1,big]})
    )
    .is_err());
    let mut i = json!({"x":[0],"grid":[-1,1]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("basis", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order79() {
    // Mistyped grid_size masked by malformed n_in (required first).
    let e = handle_op(
        "init_layer",
        &json!({"n_in":"bad","n_out":1,"grid_size":"bad"}),
    )
    .unwrap_err();
    assert!(e.message.contains("grid_size"), "{}", e.message);
    // Mistyped layer k masked by malformed grid in forward.
    let e = handle_op(
        "forward",
        &json!({"x":[[0]],"layers":[{"spline_weights":[[[0,0,0]]],"grid":"bad","k":"bad"}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("k must"), "{}", e.message);
    // spline_weights element cap masked by a mistyped element:
    // 400x400 = 160000 elements, first mistyped.
    let mut inner = vec![vec![json!(0); 400]; 400];
    inner[0][0] = json!("bad");
    let e = handle_op(
        "layer",
        &json!({"x":[[0]],"spline_weights":[inner],"grid":[-1,1]}),
    )
    .unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
}
#[test]
fn overflow_fallback79() {
    // Grid span overflowed although basis at the midpoint is finite:
    // linear (k=2) basis over [-1e308, 1e308] at 0 is [0.5, 0.5].
    let v = handle_op("basis", &json!({"x":[0],"grid":[-1e308,1e308],"k":2})).unwrap();
    assert_eq!(v["basis"], json!([[0.5, 0.5]]));
    // grid_range span overflowed although grid points are finite.
    let v = handle_op(
        "init_layer",
        &json!({"n_in":1,"n_out":1,"grid_size":3,"grid_range":[-1e308,1e308]}),
    )
    .unwrap();
    assert_eq!(v["grid"], json!([-1e308, 0.0, 1e308]));
}
#[test]
fn guard_property79() {
    // Partition of unity inside the grid for several k.
    for k in [1, 2, 3, 4] {
        let v = handle_op(
            "basis",
            &json!({"x":[-0.7,-0.1,0.3,0.9],"grid":[-1,0,1],"k":k}),
        )
        .unwrap();
        for row in v["basis"].as_array().unwrap() {
            let s: f64 = row
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .sum();
            assert!((s - 1.0).abs() < 1e-9, "k={k} sum={s}");
        }
    }
}
