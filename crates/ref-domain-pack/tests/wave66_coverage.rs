//! Wave66: closed schemas (max_tokens declared), optional parsed before
//! prompt validation. Composition: 1 valid + 2 defect + 3 guard/property.
use ref_domain_pack::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("payload", &json!({"prompt":"hi","max_tokens":100})).unwrap();
    assert_eq!(o["max_tokens"], json!(100));
    assert_eq!(o["messages"][0]["content"], json!("hi"));
    let w = handle_op("workorders", &json!({})).unwrap();
    assert_eq!(w["workorders"].as_array().unwrap().len(), 9);
}
#[test]
fn schema_closed_optional_declared() {
    let want: [(&str, &[&str]); 3] = [
        ("workorders", &[]),
        ("payload", &["prompt", "max_tokens"]),
        ("strip_fences", &["content"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        if c.op == "payload" {
            assert_eq!(
                c.input_schema["properties"]["max_tokens"]["maximum"],
                1000000
            );
            assert_eq!(c.input_schema["properties"]["prompt"]["maxLength"], 100000);
        }
    }
}
#[test]
fn mistyped_optional_not_masked_by_prompt() {
    let e = handle_op("payload", &json!({"prompt":"  ","max_tokens":"x"})).unwrap_err();
    assert!(e.message.contains("max_tokens"), "{}", e.message);
    let e = handle_op("payload", &json!({"max_tokens":0})).unwrap_err();
    assert!(e.message.contains("max_tokens"), "{}", e.message);
}
#[test]
fn guard_max_tokens_boundaries() {
    for n in [1u64, 1_000_000] {
        let o = handle_op("payload", &json!({"prompt":"hi","max_tokens":n})).unwrap();
        assert_eq!(o["max_tokens"], json!(n));
    }
    assert!(handle_op("payload", &json!({"prompt":"hi","max_tokens":1000001})).is_err());
}
#[test]
fn guard_workorder_prompt_chars_exact() {
    let w = handle_op("workorders", &json!({})).unwrap();
    for row in w["workorders"].as_array().unwrap() {
        assert_eq!(
            row["prompt_chars"].as_u64().unwrap() as usize,
            row["prompt"].as_str().unwrap().chars().count()
        );
        assert!(!row["name"].as_str().unwrap().is_empty());
    }
}
#[test]
fn guard_strip_fences_unfenced_and_blank() {
    let o = handle_op("strip_fences", &json!({"content":"  plain code  "})).unwrap();
    assert_eq!(o["code"], json!("plain code"));
    assert!(handle_op("strip_fences", &json!({"content":"   "})).is_err());
}
