use ref_seen_dedup::handle_op;
use serde_json::json;
const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
#[test]
fn valid_semantics_preserved() {
    let v = handle_op(
        "normalize_url",
        &json!({"url":"HTTP://EXAMPLE.com:80/a?utm_source=x&b=1#frag"}),
    )
    .unwrap();
    assert_eq!(v["url"], "http://example.com/a?b=1");
    let v = handle_op(
        "load",
        &json!({"text":format!("{ID}\n{ID}\n"),"mode":"krx"}),
    )
    .unwrap();
    assert_eq!(v["len"], 1);
    let v = handle_op("check", &json!({"seen":[ID],"ids":[ID]})).unwrap();
    assert_eq!(v["results"][0]["new"], false);
    let v = handle_op("triple_id", &json!({"subject":"s","verb":"v","object":"o"})).unwrap();
    assert_eq!(v["id"].as_str().unwrap().len(), 64);
}
#[test]
fn unknown_fields_nonobject_unknown_op() {
    assert!(handle_op("normalize_url", &json!({"url":"http://e.com","bogus":1})).is_err());
    assert!(
        handle_op("load", &json!({"text":"","modee":"triple"})).is_err(),
        "typo mode"
    );
    assert!(handle_op("check", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn load_mode_fail_open_and_check_seen_fail_open() {
    // Typo'd/unknown mode silently fell back to krx tolerate.
    assert!(handle_op("load", &json!({"text":"junk\n","mode":"tripl"})).is_err());
    assert!(handle_op("load", &json!({"text":"junk\n","mode":7})).is_err());
    // Mistyped seen silently became empty: dedup bypass.
    assert!(handle_op("check", &json!({"seen":"oops","ids":[ID]})).is_err());
    assert!(handle_op("check", &json!({"seen":[7],"ids":[ID]})).is_err());
}
#[test]
fn identity_validation() {
    // check accepted blank/padded and case-variant duplicates as new.
    assert!(handle_op("check", &json!({"seen":[],"ids":[""]})).is_err());
    assert!(handle_op("check", &json!({"seen":[],"ids":[format!(" {ID}")]})).is_err());
    let upper = ID.to_uppercase().replace('A', "B");
    let lower = upper.to_lowercase();
    let v = handle_op("check", &json!({"seen":[upper],"ids":[lower]})).unwrap();
    assert_eq!(v["results"][0]["new"], false, "hex case canonical");
    assert!(handle_op(
        "triple_id",
        &json!({"subject":" s","verb":"v","object":"o"})
    )
    .is_err());
    assert!(handle_op("triple_id", &json!({"subject":"","verb":"v","object":"o"})).is_err());
}
#[test]
fn triple_mistyped_validity_window() {
    assert!(handle_op(
        "triple_id",
        &json!({"subject":"s","verb":"v","object":"o","valid_from":"5"})
    )
    .is_err());
    assert!(handle_op(
        "triple_id",
        &json!({"subject":"s","verb":"v","object":"o","valid_to":1.5})
    )
    .is_err());
    assert!(handle_op(
        "triple_id",
        &json!({"subject":"s","verb":"v","object":"o","valid_from":10,"valid_to":5})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let many: Vec<String> = (0..100_001).map(|i| format!("{i:064x}")).collect();
    assert!(handle_op("check", &json!({"seen":[],"ids":many})).is_err());
    let text = format!("{ID}\n").repeat(100_001);
    assert!(handle_op("load", &json!({"text":text,"mode":"krx"})).is_err());
    let big = "a".repeat(1_000_001);
    assert!(handle_op(
        "item_id",
        &json!({"title":big,"url":"http://e.com","summary":"s"})
    )
    .is_err());
    assert!(handle_op("normalize_url", &json!({"url":big})).is_err());
}
