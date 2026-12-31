use ref_ga_ttt::{handle_op, manifest};
use serde_json::json;
fn mv(n: i64, c: serde_json::Value) -> serde_json::Value {
    json!({"n":n,"components":c})
}
#[test]
fn valid_semantics_preserved83() {
    let v = handle_op(
        "product",
        &json!({"a":mv(1,json!([[[],2.0]])),"b":mv(1,json!([[[],3.0]]))}),
    )
    .unwrap();
    assert_eq!(v["scalar_a"], json!(2.0));
    let v = handle_op("residency", &json!({})).unwrap();
    assert_eq!(v["decision"], json!("allow"));
    assert_eq!(v["headroom"], json!(1134));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded83() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let get = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert!(get("forward")["properties"].get("eta_w").is_some());
    assert!(get("hybrid")["properties"].get("gpu_total_mb").is_some());
    assert!(get("residency")["properties"].get("include_gpu").is_some());
    assert_eq!(get("residency")["required"], json!([]));
    let mut i = json!({"gpu_total_mb":4096});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("residency", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_optionals_first83() {
    let e = handle_op(
        "forward",
        &json!({"W":"x","R":mv(1,json!([[[],1.0]])),"x":[1.0],"eta_w":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("eta_w"), "{}", e.message);
    let e = handle_op(
        "forward",
        &json!({"W":"x","R":mv(1,json!([[[],1.0]])),"x":[1.0],"eta_r":-1.0}),
    )
    .unwrap_err();
    assert!(e.message.contains("eta"), "{}", e.message);
    let e = handle_op(
        "hybrid",
        &json!({"x_seq":"x","W0":[[1.0]],"R0":mv(1,json!([[[],1.0]])),"gpu_total_mb":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("gpu_total_mb"), "{}", e.message);
    let e = handle_op(
        "hybrid",
        &json!({"x_seq":"x","W0":[[1.0]],"R0":mv(1,json!([[[],1.0]])),"eta_r":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("eta_r"), "{}", e.message);
}
#[test]
fn exact_integer_and_shape_caps_before_clone83() {
    // 2^53+1 rounded silently through as_f64 in coef / W / eta.
    assert!(handle_op(
        "product",
        &json!({"a":mv(1,json!([[[],9007199254740993i64]])),"b":mv(1,json!([[[],1.0]]))})
    )
    .is_err());
    assert!(handle_op(
        "forward",
        &json!({"W":[[9007199254740993i64]],"R":mv(1,json!([[[],1.0]])),"x":[1.0]})
    )
    .is_err());
    assert!(handle_op(
        "forward",
        &json!({"W":[[1.0]],"R":mv(1,json!([[[],1.0]])),"x":[1.0],"eta_w":9007199254740993i64})
    )
    .is_err());
    // Shape caps were checked only after full matrix conversion/clone.
    let w: Vec<_> = (0..513).map(|_| json!(["x"])).collect();
    let e = handle_op(
        "forward",
        &json!({"W":w,"R":mv(1,json!([[[],1.0]])),"x":[1.0]}),
    )
    .unwrap_err();
    assert!(e.message.contains("512"), "{}", e.message);
    let xs: Vec<_> = (0..10001).map(|_| json!(["x"])).collect();
    let e = handle_op(
        "hybrid",
        &json!({"x_seq":xs,"W0":[[1.0]],"R0":mv(1,json!([[[],1.0]]))}),
    )
    .unwrap_err();
    assert!(e.message.contains("10000"), "{}", e.message);
    let blade: Vec<i64> = (0..100).collect();
    let e = handle_op(
        "product",
        &json!({"a":mv(64,json!([[blade,1.0]])),"b":mv(64,json!([[[],1.0]]))}),
    )
    .unwrap_err();
    assert!(e.message.contains("blade exceeds 64"), "{}", e.message);
}
#[test]
fn intermediate_overflow_cancellation83() {
    // Duplicate scalar components cancel to a finite 1e308.
    let v = handle_op(
        "product",
        &json!({"a":mv(1,json!([[[],1e308],[[],1e308],[[],-1e308]])),"b":mv(1,json!([[[],1.0]]))}),
    )
    .unwrap();
    assert_eq!(v["scalar_a"], json!(1e308));
    // Geometric terms overflow individually, true product is zero.
    let v=handle_op("product",&json!({"a":mv(1,json!([[[],1e200],[[0],1e200]])),"b":mv(1,json!([[[],1e200],[[0],-1e200]]))})).unwrap();
    assert_eq!(v["geometric"]["components"], json!([]));
    // Outer product of parallel huge vectors is zero (forward rotor update).
    let v=handle_op("forward",&json!({"W":[[2.0,0.0],[0.0,2.0]],"R":mv(2,json!([[[],1.0]])),"x":[1e200,1e200],"eta_w":0.0})).unwrap();
    assert_eq!(v["R_new"]["components"], json!([[[], 1.0]]));
    // Genuine overflow still rejected.
    assert!(handle_op(
        "product",
        &json!({"a":mv(2,json!([[[0],1e308]])),"b":mv(2,json!([[[0],1e308]]))})
    )
    .is_err());
}
#[test]
fn pinned_semantics_guard83() {
    // Duplicate components sum, tiny coefficients dropped, gpu 0 means 4096.
    let v = handle_op(
        "product",
        &json!({"a":mv(0,json!([[[],1.0],[[],2.0],[[],1e-16]])),"b":mv(0,json!([[[],1.0]]))}),
    )
    .unwrap();
    assert_eq!(v["scalar_a"], json!(3.0));
    let v = handle_op("residency", &json!({"gpu_total_mb":0})).unwrap();
    assert_eq!(v["decision"], json!("allow"));
    let v = handle_op(
        "forward",
        &json!({"W":[[1.0]],"R":mv(1,json!([[[],1.0]])),"x":[1.0]}),
    )
    .unwrap();
    assert_eq!(v["W_new"], json!([[1.0]]));
}
