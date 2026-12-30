use ref_tri_conduit::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved77() {
    let v = handle_op("signal_scores", &json!({})).unwrap();
    assert_eq!(v["size"], json!(0));
    let v = handle_op("decide", &json!({"observations":100})).unwrap();
    assert!(v["epsilon"].as_f64().unwrap() > 0.0);
    let v = handle_op("recovery", &json!({"data_len":100,"max_bytes":100})).unwrap();
    assert!(v["recovery_priority"].as_f64().unwrap() > 0.0);
}
#[test]
fn manifest_schemas_closed77() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        (
            "signal_scores",
            vec![
                "data_text",
                "data_bytes",
                "data_len",
                "status_code",
                "mime",
                "keyword_hits",
                "structural_links",
            ],
        ),
        (
            "recovery",
            vec![
                "data_text",
                "data_bytes",
                "data_len",
                "max_bytes",
                "parse_error",
            ],
        ),
        (
            "decide",
            vec![
                "data_text",
                "data_bytes",
                "data_len",
                "status_code",
                "mime",
                "keyword_hits",
                "structural_links",
                "max_bytes",
                "parse_error",
                "observations",
                "range_r",
                "delta",
                "tie_threshold",
                "standby_temperature",
            ],
        ),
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
    assert!(handle_op("decide", &json!({"observations":100,"range_r":big})).is_err());
    assert!(handle_op("decide", &json!({"observations":big})).is_err());
    assert!(handle_op("decide", &json!({"observations":100,"tie_threshold":big})).is_err());
    assert!(handle_op(
        "decide",
        &json!({"observations":100,"standby_temperature":big})
    )
    .is_err());
    assert!(handle_op("recovery", &json!({"data_len":1,"max_bytes":big})).is_err());
    let mut i = json!({});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("signal_scores", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn mime_identity77() {
    assert!(handle_op("signal_scores", &json!({"mime":"x".repeat(4097)})).is_err());
    assert!(handle_op("signal_scores", &json!({"mime":"text/html\nforged"})).is_err());
    assert!(handle_op("signal_scores", &json!({"mime":"text/html\t"})).is_err());
}
#[test]
fn optional_first77() {
    let e = handle_op("decide", &json!({"range_r":"x"})).unwrap_err();
    assert!(e.message.contains("range_r"), "{}", e.message);
    let e = handle_op(
        "decide",
        &json!({"observations":100,"delta":"x","data_text":42}),
    )
    .unwrap_err();
    assert!(e.message.contains("delta"), "{}", e.message);
    let e = handle_op("decide", &json!({"tie_threshold":"x"})).unwrap_err();
    assert!(e.message.contains("tie_threshold"), "{}", e.message);
}
#[test]
fn guard_property77() {
    let v = handle_op(
        "signal_scores",
        &json!({"data_text":"ab","status_code":200,"mime":"application/json"}),
    )
    .unwrap();
    for k in ["signal", "noise", "byte_entropy"] {
        let x = v[k].as_f64().unwrap();
        assert!((0.0..=1.0).contains(&x), "{k} {x}");
    }
    let e1 = handle_op("decide", &json!({"observations":100})).unwrap()["epsilon"]
        .as_f64()
        .unwrap();
    let e2 = handle_op("decide", &json!({"observations":10000})).unwrap()["epsilon"]
        .as_f64()
        .unwrap();
    assert!(e2 < e1);
}
