// Wave86: ref-rank-fusion 14 -> 20. Composition: 1 valid + 5 defect, no guard.
use ref_rank_fusion::{handle_op, manifest};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let out = handle_op("rrf", &json!({"lists": [["x", "y"], ["y", "z"]], "k": 60})).unwrap();
    assert_eq!(out["fused"][0]["id"], json!("y"));
    // Fractional k and k=0 remain valid; absent k defaults.
    assert!(handle_op("rrf", &json!({"lists": [["a"]], "k": 0.5})).is_ok());
    assert!(handle_op("rrf", &json!({"lists": [["a"]]})).is_ok());
    let d = handle_op(
        "dedup",
        &json!({"ranking": ["a1", "b1"], "groups": {"a1": "a"}}),
    )
    .unwrap();
    assert_eq!(d["ranking"], json!(["a1", "b1"]));
}

#[test]
fn defect_manifest_schemas_closed_and_typed() {
    let m = serde_json::to_value(manifest()).unwrap();
    let contracts = m["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 2);
    for c in contracts {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{s}");
        assert!(s["properties"].is_object(), "{s}");
    }
    // rrf: k is optional in the handler, so declared but not required.
    assert_eq!(contracts[0]["input_schema"]["required"], json!(["lists"]));
    assert!(contracts[0]["input_schema"]["properties"]
        .get("k")
        .is_some());
    assert_eq!(
        contracts[1]["input_schema"]["required"],
        json!(["ranking", "groups"])
    );
}

#[test]
fn defect_error_echo_bounded() {
    let mut obj = serde_json::Map::new();
    obj.insert("lists".into(), json!([["a"]]));
    obj.insert("x".repeat(100_000), json!(1));
    let e = handle_op("rrf", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(
        e.message.len() < 300,
        "field echo {} chars",
        e.message.len()
    );
    let e = handle_op(&"x".repeat(100_000), &json!({})).unwrap_err();
    assert!(e.message.len() < 300, "op echo {} chars", e.message.len());
}

#[test]
fn defect_control_char_identities_rejected() {
    for bad in [
        json!({"lists": [["a\nb", "c"]]}),
        json!({"lists": [["a\tb"]]}),
        json!({"lists": [["a\u{7}b"]]}),
    ] {
        assert!(handle_op("rrf", &bad).is_err(), "{bad}");
    }
    assert!(handle_op(
        "dedup",
        &json!({"ranking": ["a1"], "groups": {"a1": "g\n1"}})
    )
    .is_err());
    assert!(handle_op("dedup", &json!({"ranking": ["a\n1"], "groups": {}})).is_err());
    let mut groups = serde_json::Map::new();
    groups.insert("a\n1".into(), json!("g"));
    assert!(handle_op("dedup", &json!({"ranking": ["a1"], "groups": groups})).is_err());
}

#[test]
fn defect_total_identity_char_budgets() {
    // 300 ids x 4096 chars = 1.2M chars in one list (per-id cap alone passes).
    let big: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "x".repeat(4092)))
        .collect();
    assert!(handle_op("rrf", &json!({"lists": [big]})).is_err());
    // Same total across ranking.
    let big: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "x".repeat(4092)))
        .collect();
    assert!(handle_op("dedup", &json!({"ranking": big, "groups": {}})).is_err());
    // Groups keys+values total.
    let mut groups = serde_json::Map::new();
    for i in 0..150 {
        groups.insert(
            format!("{i:04}{}", "k".repeat(4092)),
            json!(format!("{i:04}{}", "v".repeat(4092))),
        );
    }
    assert!(handle_op("dedup", &json!({"ranking": ["a"], "groups": groups})).is_err());
}

#[test]
fn defect_k_exact_integer_and_validated_first() {
    // Integer k beyond 2^53 was silently rounded through as_f64.
    let v: serde_json::Value =
        serde_json::from_str(r#"{"lists":[["a"]],"k":9007199254740993}"#).unwrap();
    assert!(handle_op("rrf", &v).is_err());
    let v: serde_json::Value =
        serde_json::from_str(r#"{"lists":[["a"]],"k":9007199254740992}"#).unwrap();
    assert!(handle_op("rrf", &v).is_ok());
    // Mistyped k was masked by (and only checked after cloning) bad lists.
    let e = handle_op("rrf", &json!({"lists": [["a", "a"]], "k": "sixty"})).unwrap_err();
    assert!(e.message.contains('k'), "{}", e.message);
}
