use ref_subsequence_mining::{handle_op, manifest, mine};
use serde_json::json;

fn seqs() -> serde_json::Value {
    json!([["a", "b"], ["a", "b", "c"]])
}

#[test]
fn valid_semantics_preserved() {
    // Absent max_len defaults to 4; internal-space token is one token.
    let o = handle_op(
        "mine",
        &json!({"sequences":[["a b","c"],["a b","c"]],"min_support":2}),
    )
    .unwrap();
    assert!(o["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["pattern"] == json!(["a b", "c"])));
    // Single-token sequences contribute no patterns but are not errors
    // when other sequences carry the support.
    let o = mine(
        &[
            vec!["solo".into()],
            vec!["a".into(), "b".into()],
            vec!["a".into(), "b".into()],
        ],
        2,
        2,
    )
    .unwrap();
    assert_eq!(o["sequences"], json!(3));
    assert_eq!(o["patterns"][0]["pattern"], json!(["a", "b"]));
}

#[test]
fn unknown_fields_rejected_and_schema_closed() {
    for input in [
        json!({"sequences":seqs(),"min_support":1,"closed":true}),
        json!({"sequences":seqs(),"min_support":1,"max_length":3}),
        json!({"sequences":seqs(),"min_support":1,"max_len":3,"gap":1}),
    ] {
        assert!(handle_op("mine", &input).is_err(), "{input}");
    }
    let m = serde_json::to_value(manifest()).unwrap();
    let s = &m["contracts"][0]["input_schema"];
    assert_eq!(s["additionalProperties"], json!(false));
    assert_eq!(s["required"], json!(["sequences", "min_support"]));
    assert_eq!(s["properties"]["max_len"]["minimum"], json!(2));
    assert_eq!(s["properties"]["max_len"]["maximum"], json!(16));
    assert_eq!(s["properties"]["min_support"]["minimum"], json!(1));
}

#[test]
fn integral_float_bounds_accepted() {
    // JSON Schema integer accepts 2.0; the host gate passes it, so the
    // handler must not reject what the schema admitted.
    let o = handle_op(
        "mine",
        &json!({"sequences":seqs(),"min_support":2.0,"max_len":3.0}),
    )
    .unwrap();
    assert!(o["patterns"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["pattern"] == json!(["a", "b"])));
    for bad in [json!(2.5), json!(-1.0), json!(true), json!("2")] {
        assert!(
            handle_op("mine", &json!({"sequences":seqs(),"min_support":bad})).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn canonical_tokens_and_char_length() {
    for tok in [" a", "a ", "   ", "a\nb", "a\tb"] {
        assert!(
            mine(&[vec![tok.into(), "b".into()]], 1, 2).is_err(),
            "token {tok:?}"
        );
        assert!(
            handle_op("mine", &json!({"sequences":[[tok,"b"]],"min_support":1})).is_err(),
            "token {tok:?}"
        );
    }
    // Token bound is documented as 256 chars: 200 two-byte chars is
    // within it, 257 chars is not.
    assert!(mine(&[vec!["é".repeat(200), "b".into()]], 1, 2).is_ok());
    assert!(mine(&[vec!["é".repeat(257), "b".into()]], 1, 2).is_err());
    assert!(mine(&[vec!["x".repeat(256), "b".into()]], 1, 2).is_ok());
}

#[test]
fn empty_sequence_rejected() {
    // An empty sequence silently inflated the sequence count that
    // min_support is measured against.
    assert!(mine(&[vec![]], 1, 2).is_err());
    assert!(mine(&[vec![], vec!["a".into(), "b".into()]], 1, 2).is_err());
    assert!(handle_op("mine", &json!({"sequences":[[],["a","b"]],"min_support":1})).is_err());
}

#[test]
fn distinct_pattern_budget_bounded() {
    // One long sequence of distinct tokens with min_support 2: no
    // pattern is frequent, but the counting map grows to every
    // distinct window (~120k entries) before the frequent-pattern
    // cap ever applies. Fail closed on distinct patterns instead.
    let big: Vec<String> = (0..40_000).map(|i| format!("t{i}")).collect();
    let seqs = vec![big, vec!["a".into(), "b".into()]];
    assert!(mine(&seqs, 2, 4).is_err());
    // A smaller distinct set under the budget still mines exactly.
    let small: Vec<String> = (0..1_000).map(|i| format!("t{i}")).collect();
    let o = mine(&[small], 1, 2).unwrap();
    assert_eq!(o["patterns"].as_array().unwrap().len(), 999);
}
