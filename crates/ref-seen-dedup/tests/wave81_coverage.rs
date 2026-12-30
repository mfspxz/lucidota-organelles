use ref_seen_dedup::{handle_op, manifest};
use serde_json::json;
const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
#[test]
fn valid_semantics_preserved81() {
    let v = handle_op("load", &json!({"text": format!("{ID}\n")})).unwrap();
    assert_eq!(v["len"], 1);
    let v = handle_op("check", &json!({"ids": [ID]})).unwrap();
    assert_eq!(v["results"][0]["new"], true);
    let v = handle_op(
        "normalize_url",
        &json!({"url": "HTTP://EXAMPLE.com:80/a?utm_source=x&b=1#frag"}),
    )
    .unwrap();
    assert_eq!(v["url"], "http://example.com/a?b=1");
}
#[test]
fn manifest_schemas_closed_and_echo_bounded81() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (keys, required): (&[&str], &[&str]) = match c["op"].as_str().unwrap() {
            "item_id" => (&["title", "url", "summary"], &["title", "url", "summary"]),
            "normalize_url" => (&["url"], &["url"]),
            "triple_id" => (
                &["subject", "verb", "object", "valid_from", "valid_to"],
                &["subject", "verb", "object"],
            ),
            // mode defaults to krx; seen defaults to empty: neither required.
            "load" => (&["text", "mode"], &["text"]),
            "check" => (&["seen", "ids"], &["ids"]),
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
        assert_eq!(s["required"], json!(required), "{}", c["op"]);
    }
    let mut i = json!({"url": "http://e.com"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("normalize_url", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order_optionals_first81() {
    let e = handle_op(
        "triple_id",
        &json!({"subject": " ", "verb": "v", "object": "o", "valid_from": "5"}),
    )
    .unwrap_err();
    assert!(e.message.contains("valid_from"), "{}", e.message);
    let e = handle_op(
        "triple_id",
        &json!({"subject": "s", "verb": "v", "object": "o", "valid_to": 1.5, "valid_from": "5"}),
    )
    .unwrap_err();
    assert!(e.message.contains("valid_from"), "{}", e.message);
    // Malformed seen contents masked a mistyped ids field.
    let e = handle_op("check", &json!({"seen": [7], "ids": "oops"})).unwrap_err();
    assert!(e.message.contains("ids"), "{}", e.message);
    let e = handle_op("check", &json!({"seen": [7]})).unwrap_err();
    assert!(e.message.contains("ids"), "{}", e.message);
}
#[test]
fn identity_and_text_budgets81() {
    assert!(handle_op("check", &json!({"ids": ["a".repeat(4097)]})).is_err());
    assert!(handle_op("check", &json!({"ids": ["a\u{1}b"]})).is_err());
    let many: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "a".repeat(3996)))
        .collect();
    assert!(handle_op("check", &json!({"seen": many, "ids": []})).is_err());
    assert!(handle_op(
        "triple_id",
        &json!({"subject": "s".repeat(4097), "verb": "v", "object": "o"})
    )
    .is_err());
    assert!(handle_op(
        "triple_id",
        &json!({"subject": "s\u{1}", "verb": "v", "object": "o"})
    )
    .is_err());
    // Load text had a line cap but no total-size cap.
    let text = format!("{}\n", "a".repeat(4000)).repeat(3000);
    assert!(handle_op("load", &json!({"text": text})).is_err());
}
#[test]
fn normalize_url_canonical_gaps81() {
    let v = handle_op(
        "normalize_url",
        &json!({"url": "http://example.com:080/a?UTM_SOURCE=x&b=1"}),
    )
    .unwrap();
    assert_eq!(v["url"], "http://example.com/a?b=1");
    let v = handle_op(
        "normalize_url",
        &json!({"url": "https://example.com:0443/a?Fbclid=x"}),
    )
    .unwrap();
    assert_eq!(v["url"], "https://example.com/a");
    assert!(handle_op(
        "normalize_url",
        &json!({"url": "http://example.com/a\u{1}b"})
    )
    .is_err());
    assert!(handle_op("normalize_url", &json!({"url": "http://example.com/a b"})).is_err());
}
#[test]
fn guard_defaults_and_empty81() {
    let v = handle_op("load", &json!({"text": ""})).unwrap();
    assert_eq!(v["len"], 0);
    assert_eq!(v["rejected"], 0);
    let v = handle_op("check", &json!({"ids": []})).unwrap();
    assert_eq!(v["len"], 0);
    let v = handle_op(
        "triple_id",
        &json!({"subject": "s", "verb": "v", "object": "o"}),
    )
    .unwrap();
    assert!(v["canonical"]
        .as_str()
        .unwrap()
        .contains("\"valid_from\":0"));
}
