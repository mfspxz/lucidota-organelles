use ref_tropical_maxplus::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved80() {
    // null = -inf preserved; genuine t_mul overflow still rejected.
    let v = handle_op(
        "t_ops",
        &json!({"A":[[null]],"B":[[1]],"coeffs":[0],"x":[1]}),
    )
    .unwrap();
    assert_eq!(v["t_add"], json!([1.0]));
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[1e308]],"B":[[1e308]],"coeffs":[0],"x":[1]})
    )
    .is_err());
}
#[test]
fn manifest_schemas_closed80() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "t_ops" => &["A", "B", "coeffs", "x"],
            "network_eval" => &["x", "layers"],
            "linear_regions" => &["W", "b", "x_range"],
            "verify_bound" => &["layers", "x_min", "x_max", "y_bound"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
        if c["op"] == "t_ops" {
            // coeffs/x are required by the handler but were undeclared.
            let req = s["required"].as_array().unwrap();
            assert!(req.contains(&json!("coeffs")) && req.contains(&json!("x")));
        }
    }
}
#[test]
fn exact_integer_and_echo80() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[big]],"B":[[1]],"coeffs":[0],"x":[1]})
    )
    .is_err());
    assert!(handle_op(
        "network_eval",
        &json!({"x":[big],"layers":[{"W":[[0]],"b":[0]}]})
    )
    .is_err());
    assert!(handle_op(
        "verify_bound",
        &json!({"layers":[{"W":[[0]],"b":[0]}],
        "x_min":big,"x_max":big,"y_bound":1})
    )
    .is_err());
    let mut i = json!({"x":[1],"layers":[{"W":[[0]],"b":[0]}]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("network_eval", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn work_budgets80() {
    // verify_bound ran the O(n^2) breakpoint scan with no pairwise cap
    // (the linear_regions op caps it; verify_bound did not).
    let n = 20_000usize;
    let layers = json!([{"W": vec![json!([0]); n], "b": vec![0; n]}]);
    assert!(handle_op(
        "verify_bound",
        &json!({"layers":layers,
        "x_min":0,"x_max":1,"y_bound":1})
    )
    .is_err());
    // Layers converted in full before any total-work cap: a mistyped
    // entry in an over-budget layer stack masked the cap rejection.
    let mut ls: Vec<serde_json::Value> = (0..101)
        .map(|_| json!({"W": vec![json!(vec![0; 1000]); 100], "b": vec![0; 100]}))
        .collect();
    ls.push(json!({"W":[["x"]],"b":[0]}));
    let e = handle_op("network_eval", &json!({"x":[1],"layers":ls})).unwrap_err();
    assert!(
        e.message.contains("work exceeds") || e.message.contains("exceeds cap"),
        "{}",
        e.message
    );
}
#[test]
fn overflow_fallback80() {
    // dw overflowed: pair breakpoint -0.85 lost (db/inf = -0).
    // (wave80 follow-up: first fixture's breakpoint coincided with
    // zero crossings, so mutant M5 survived; counted honestly.)
    let v = handle_op(
        "linear_regions",
        &json!({"W":[1e308,-1e308],
        "b":[0.0,-1.7e308],"x_range":[-2,2]}),
    )
    .unwrap();
    assert_eq!(v["breakpoints"], json!([-1.7, -0.85, 0.0]));
    // max(w+x)+b overflowed although the result 1e308 is finite.
    let v = handle_op(
        "network_eval",
        &json!({"x":[1e308],
        "layers":[{"W":[[1e308]],"b":[-1e308]}]}),
    )
    .unwrap();
    assert_eq!(v["output"], json!([1e308]));
}
#[test]
fn guard_property80() {
    let v = handle_op(
        "linear_regions",
        &json!({"W":[1,-1,2],"b":[0,1,-1],
        "x_range":[-5,5]}),
    )
    .unwrap();
    let pts: Vec<f64> = serde_json::from_value(v["breakpoints"].clone()).unwrap();
    assert!(pts.windows(2).all(|w| w[0] < w[1]) && pts.iter().all(|p| (-5.0..=5.0).contains(p)));
}
