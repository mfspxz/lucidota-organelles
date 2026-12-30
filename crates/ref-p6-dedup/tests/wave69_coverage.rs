//! Wave69: closed schemas, identity bounds, fan-out budget, scalar order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_p6_dedup::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let k = handle_op(
        "canonical_key",
        &json!({"model":" GPT-X ","config":" {\"b\":2,\"a\":1} "}),
    )
    .unwrap();
    assert_eq!(k["model"], json!("gpt-x"));
    assert_eq!(k["config"], json!("{\"a\":1,\"b\":2}"));
    let g = handle_op(
        "group_by_hash",
        &json!({"refs":[{"content_sha256":"h","chunk_id":"b"},{"content_sha256":"h","chunk_id":"a"}]}),
    )
    .unwrap();
    assert_eq!(g["tasks"][0]["rep_chunk_id"], json!("a"));
    let f = handle_op(
        "fan_out",
        &json!({"members":["c1","c2"],"rep_chunk_id":"c1","content_sha256":"h","model":"m","config":"cfg"}),
    )
    .unwrap();
    assert_eq!(f["count"], json!(2));
}
#[test]
fn schema_closed_fields_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert_eq!(
        m.contracts[1].input_schema["properties"]["refs"]["maxItems"],
        100000
    );
    assert_eq!(
        m.contracts[2].input_schema["properties"]["members"]["maxItems"],
        100000
    );
    assert_eq!(
        m.contracts[0].input_schema["properties"]["config"]["maxLength"],
        1000000
    );
}
#[test]
fn identity_lengths_bounded() {
    let long = "x".repeat(4097);
    assert!(handle_op("canonical_key", &json!({"model":long,"config":"{}"})).is_err());
    let long = "x".repeat(4097);
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs":[{"content_sha256":long,"chunk_id":"a"}]})
    )
    .is_err());
    let long = "x".repeat(4097);
    assert!(handle_op(
        "group_by_hash",
        &json!({"refs":[{"content_sha256":"h","chunk_id":long}]})
    )
    .is_err());
    let long = "x".repeat(4097);
    assert!(handle_op(
        "fan_out",
        &json!({"members":[long],"rep_chunk_id":"c1","content_sha256":"h","model":"m","config":"cfg"})
    )
    .is_err());
}
#[test]
fn fan_out_config_capped_and_budgeted() {
    // canonical_key caps config at 1M; fan_out cloned it per row uncapped.
    let big = "x".repeat(1_000_001);
    assert!(handle_op(
        "fan_out",
        &json!({"members":["c1"],"rep_chunk_id":"c1","content_sha256":"h","model":"m","config":big})
    )
    .is_err());
    // Row amplification: 20000 members x 1000-char config = 20M cloned chars.
    let members: Vec<_> = (0..20_000).map(|i| format!("c{i}")).collect();
    assert!(handle_op(
        "fan_out",
        &json!({"members":members,"rep_chunk_id":"c0","content_sha256":"h","model":"m","config":"x".repeat(1000)})
    )
    .is_err());
}
#[test]
fn scalar_fields_not_masked_by_members() {
    let e = handle_op(
        "fan_out",
        &json!({"members":"x","rep_chunk_id":"c1","content_sha256":"h","model":"m","config":123}),
    )
    .unwrap_err();
    assert!(e.message.contains("config"), "{}", e.message);
    let e = handle_op(
        "fan_out",
        &json!({"members":["c1","c1"],"rep_chunk_id":"c1","content_sha256":"h","model":7,"config":"cfg"}),
    )
    .unwrap_err();
    assert!(e.message.contains("model"), "{}", e.message);
    // Members cap is checked before element conversion/cloning.
    let members: Vec<_> = (0..100_001).map(|_| json!(7)).collect();
    let e = handle_op(
        "fan_out",
        &json!({"members":members,"rep_chunk_id":"c1","content_sha256":"h","model":"m","config":"cfg"}),
    )
    .unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
#[test]
fn guard_padded_normalization_and_empty() {
    // Padded ids normalize by trimming (pinned), they are not rejected.
    let g = handle_op(
        "group_by_hash",
        &json!({"refs":[{"content_sha256":" h ","chunk_id":" a "},{"content_sha256":"h","chunk_id":"b"}]}),
    )
    .unwrap();
    assert_eq!(g["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(g["tasks"][0]["members"], json!(["a", "b"]));
    let g = handle_op("group_by_hash", &json!({"refs":[]})).unwrap();
    assert_eq!(g["tasks"], json!([]));
    let c = handle_op("constants", &json!({})).unwrap();
    assert_eq!(c["lease_secs"], json!(600));
}
