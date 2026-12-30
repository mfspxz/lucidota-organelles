use ref_state_space::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved79() {
    // Absent h0 (zero state) and absent tol (1e-9) defaults.
    let o = handle_op(
        "sequential",
        &json!({"x_seq":[[1],[1]],"A":[[0.5]],"B":[[1]],"C":[[1]]}),
    )
    .unwrap();
    assert_eq!(o["Y"], json!([[1.0], [1.5]]));
    let o = handle_op(
        "verify_duality",
        &json!({"x_seq":[[1],[1]],"A":[[0.5]],"B":[[1]],"C":[[1]]}),
    )
    .unwrap();
    assert_eq!(o["passed"], json!(true));
    // Genuine overflow still rejected.
    assert!(handle_op(
        "step",
        &json!({"h":[2],"x":[0],"A":[[1e308]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
}
#[test]
fn manifest_schemas_closed79() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "step" => &["h", "x", "A", "B", "C"],
            "sequential" => &["x_seq", "A", "B", "C", "h0"],
            "semiseparable" => &["A_seq", "B_seq", "C_seq"],
            "parallel" => &["x_seq", "A_seq", "B_seq", "C_seq"],
            "verify_duality" => &["x_seq", "A", "B", "C", "tol", "h0"],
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
    assert!(handle_op(
        "step",
        &json!({"h":[big],"x":[1],"A":[[1]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op(
        "step",
        &json!({"h":[1],"x":[1],"A":[[big]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op(
        "verify_duality",
        &json!({"x_seq":[[1]],"A":[[1]],"B":[[1]],"C":[[1]],"tol":big})
    )
    .is_err());
    let mut i = json!({"h":[1],"x":[1],"A":[[1]],"B":[[1]],"C":[[1]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("step", &i).unwrap_err().message.len() < 200);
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
    // Mistyped h0 masked by malformed x_seq (required parsed first).
    let e = handle_op(
        "sequential",
        &json!({"x_seq":"bad","A":[[1]],"B":[[1]],"C":[[1]],"h0":"bad"}),
    )
    .unwrap_err();
    assert!(e.message.contains("h0"), "{}", e.message);
    // Mistyped x_seq masked by malformed A_seq in parallel (work first).
    let e = handle_op(
        "parallel",
        &json!({"x_seq":"bad","A_seq":"bad","B_seq":[[[1]]],"C_seq":[[[1]]]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("matrix") || e.message.contains("x_seq"),
        "{}",
        e.message
    );
    assert!(!e.message.contains("array of matrices"), "{}", e.message);
    // Matrix element cap masked by a mistyped element (conversion first):
    // 400x400 = 160000 elements, first element mistyped.
    let mut rows = vec![vec![json!(0); 400]; 400];
    rows[0][0] = json!("bad");
    let e = handle_op(
        "step",
        &json!({"h":[1],"x":[1],"A":rows,"B":[[1]],"C":[[1]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
}
#[test]
fn overflow_fallback79() {
    // Dot [1e308,1e308].[2,-2] = 0, but terms are inf + -inf = NaN.
    let o = handle_op(
        "step",
        &json!({"h":[2,-2],"x":[0],"A":[[1e308,1e308],[0,1]],"B":[[1],[0]],"C":[[1,0]]}),
    )
    .unwrap();
    assert_eq!(o["h_new"], json!([0.0, -2.0]));
    assert_eq!(o["y"], json!([0.0]));
}
#[test]
fn guard_property79() {
    // Semiseparable M is lower-triangular; duality agrees on a 2-state SSM.
    let o = handle_op(
        "semiseparable",
        &json!({"A_seq":[[[2]],[[3]],[[5]]],"B_seq":[[[1]],[[1]],[[1]]],"C_seq":[[[1]],[[1]],[[1]]]}),
    )
    .unwrap();
    assert_eq!(o["M"][0][1], json!(0.0));
    assert_eq!(o["M"][0][2], json!(0.0));
    assert_eq!(o["M"][1][2], json!(0.0));
    let o = handle_op(
        "verify_duality",
        &json!({"x_seq":[[1],[2],[3]],"A":[[0.5,0.25],[0,0.5]],"B":[[1],[1]],"C":[[1,1]]}),
    )
    .unwrap();
    assert_eq!(o["passed"], json!(true));
    assert!(o["max_err"].as_f64().unwrap() < 1e-9);
}
