use ref_percyphon_comms::{handle_op, manifest};
use serde_json::json;
fn row(patch: serde_json::Value) -> serde_json::Value {
    let mut r = json!({"vuuid":"v1","name":"N","persona":"p","alias":null,
        "ternary_state":"candidate","relevance_confidence_bps":42,"seed":7,
        "authority":"auth","slots":[1,2]});
    r.as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    r
}
#[test]
fn valid_semantics_preserved82() {
    let v = handle_op("classify", &json!({"text":"wireguard kill switch"})).unwrap();
    assert_eq!(v["pattern_class"], json!("vpn"));
    let v = handle_op("batch", &json!({"texts":["wireguard","hello"]})).unwrap();
    assert_eq!(v["results"].as_array().unwrap().len(), 2);
    let v = handle_op("enrich", &json!({"row":row(json!({})),"text":"wireguard"})).unwrap();
    assert_eq!(v["vuuid"], json!("v1"));
    assert_eq!(v["slot_count"], json!(2));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded82() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let enr = &m["contracts"][2]["input_schema"];
    for k in ["row", "text"] {
        assert!(enr["properties"].get(k).is_some(), "{k}");
    }
    let mut i = json!({"text":"x"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("classify", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn identity_bounds82() {
    // Row identities were unbounded with control characters, passed through.
    for p in [
        json!({"vuuid":"a".repeat(5000)}),
        json!({"name":"a\u{1}b"}),
        json!({"persona":"a".repeat(5000)}),
        json!({"alias":"a\u{2}b"}),
        json!({"ternary_state":"a".repeat(5000)}),
        json!({"authority":"a\u{3}b"}),
        json!({"seed":"a".repeat(5000)}),
    ] {
        assert!(
            handle_op("enrich", &json!({"row":row(p.clone()),"text":"x"})).is_err(),
            "{p}"
        );
    }
}
#[test]
fn row_passthrough_budget82() {
    // Extra row fields are pinned passthrough-ignored and slots only counted,
    // but their total size was unbudgeted.
    assert!(handle_op(
        "enrich",
        &json!({"row":row(json!({"extra":"x".repeat(1_000_001)})),"text":"x"})
    )
    .is_err());
    assert!(handle_op(
        "enrich",
        &json!({"row":row(json!({"slots":["x".repeat(1_000_001)]})),"text":"x"})
    )
    .is_err());
    assert!(handle_op(
        "enrich",
        &json!({"row":row(json!({"extra":{"a":["x".repeat(1_000_001)]}})),"text":"x"})
    )
    .is_err());
}
#[test]
fn shape_caps_before_clone_and_order82() {
    // Batch cloned every text before the count cap; shape cap must win
    // over a mistyped element.
    let mut texts: Vec<_> = (0..100_001).map(|_| json!("x")).collect();
    texts[0] = json!(42);
    let e = handle_op("batch", &json!({"texts":texts})).unwrap_err();
    assert!(e.message.contains("exceeds 100000"), "{}", e.message);
    // Enrich text shape cap before malformed row.
    let e = handle_op(
        "enrich",
        &json!({"row":{"vuuid":42},"text":"x".repeat(1_000_001)}),
    )
    .unwrap_err();
    assert!(e.message.contains("text"), "{}", e.message);
}
#[test]
fn pinned_semantics_guard82() {
    // Pinned: empty text/batch valid, small extra row fields ignored,
    // substring matching, seed string form, alias null.
    assert_eq!(
        handle_op("classify", &json!({"text":""})).unwrap()["pattern_class"],
        json!("none")
    );
    assert_eq!(
        handle_op("batch", &json!({"texts":[]})).unwrap(),
        json!({"results":[]})
    );
    let v = handle_op(
        "enrich",
        &json!({"row":row(json!({"extra":1,"seed":"s7"})),"text":"legendary"}),
    )
    .unwrap();
    assert_eq!(
        v["comms_classification"]["pattern_class"],
        json!("identity_change")
    );
    assert_eq!(v["alias"], json!(null));
}
