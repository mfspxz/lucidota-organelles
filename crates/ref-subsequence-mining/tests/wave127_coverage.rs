use organelle_manifest::MutationClass;
use ref_subsequence_mining::{handle_op, manifest, mine};
use serde_json::json;

fn seqs() -> Vec<Vec<String>> {
    vec![
        vec!["a".into(), "b".into(), "c".into(), "a".into(), "b".into()],
        vec!["x".into(), "a".into(), "b".into(), "c".into()],
        vec!["a".into(), "b".into(), "d".into()],
    ]
}

#[test]
fn valid_semantics_preserved() {
    let o = mine(&seqs(), 2, 3).unwrap();
    let p = o["patterns"].as_array().unwrap();
    let ab = p
        .iter()
        .find(|r| r["pattern"] == json!(["a", "b"]))
        .unwrap();
    assert_eq!(ab["support"], 3);
    assert_eq!(ab["occurrences"], 4);
    // Suffix subpattern: [b,c] is contained in [a,b,c] at same support.
    let bc = p
        .iter()
        .find(|r| r["pattern"] == json!(["b", "c"]))
        .unwrap();
    assert_eq!(bc["maximal"], json!(false));
    let abc = p
        .iter()
        .find(|r| r["pattern"] == json!(["a", "b", "c"]))
        .unwrap();
    assert_eq!(abc["maximal"], json!(true));
}

#[test]
fn guard_overlapping_occurrences_and_integral_floats() {
    let s = vec![vec!["a".to_string(), "a".to_string(), "a".to_string()]];
    let o = mine(&s, 1, 2).unwrap();
    let aa = &o["patterns"].as_array().unwrap()[0];
    assert_eq!(aa["pattern"], json!(["a", "a"]));
    assert_eq!(aa["support"], 1);
    assert_eq!(aa["occurrences"], 2);
    // Integral JSON floats are schema integers.
    let o = handle_op(
        "mine",
        &json!({"sequences": [["a","b"],["a","b"]], "min_support": 2.0, "max_len": 2.0}),
    )
    .unwrap();
    assert_eq!(o["sequences"], 2);
    // Single-token sequences mine to no patterns, not an error.
    let o = mine(&[vec!["a".to_string()]], 1, 4).unwrap();
    assert!(o["patterns"].as_array().unwrap().is_empty());
}

#[test]
fn guard_maximal_marking_and_sort_order() {
    // Period-600 cycle: ~9000 frequent patterns; maximal marking
    // must stay correct (and not quadratic) at that scale.
    let seq: Vec<String> = (0..12_000).map(|i| format!("t{}", i % 600)).collect();
    let o = mine(&[seq], 1, 16).unwrap();
    let p = o["patterns"].as_array().unwrap();
    assert!(p.len() > 8_000, "patterns {}", p.len());
    // Every length-16 pattern is maximal; no shorter one is (same
    // support, contained in a longer frequent pattern).
    for r in p {
        let len = r["pattern"].as_array().unwrap().len();
        assert_eq!(r["maximal"], json!(len == 16), "{r}");
    }
    // Sort: support desc, then length desc.
    let lens: Vec<usize> = p
        .iter()
        .map(|r| r["pattern"].as_array().unwrap().len())
        .collect();
    assert!(lens.windows(2).all(|w| w[0] >= w[1]));
}

#[test]
fn manifest_read_only_default_and_checked_in_file() {
    let m = manifest();
    assert_eq!(m.contracts[0].mutation_class, Some(MutationClass::ReadOnly));
    assert_eq!(
        m.contracts[0].input_schema["properties"]["max_len"]["default"],
        json!(4),
        "schema does not document the handler default"
    );
    let text = include_str!("../manifests/subsequence-mining.v1.json");
    let file: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(
        file["contracts"][0]["mutation_class"],
        json!("read_only"),
        "checked-in manifest contract mutation_class stale"
    );
    assert_eq!(
        file["contracts"][0]["input_schema"], m.contracts[0].input_schema,
        "checked-in manifest schema stale"
    );
}

#[test]
fn extended_invisible_tokens_rejected() {
    for tok in [
        "a\u{fe0f}",
        "a\u{e0041}",
        "a\u{3164}",
        "a\u{2800}",
        "a\u{34f}",
        "\u{115f}a",
    ] {
        let s = vec![vec![tok.to_string(), "b".to_string()]];
        assert!(mine(&s, 1, 2).is_err(), "token {tok:?} accepted");
    }
    let e = handle_op("x\u{fe0f}\u{3164}", &json!({})).unwrap_err();
    assert!(!e.message.contains('\u{fe0f}') && !e.message.contains('\u{3164}'));
}

#[test]
fn missing_mistyped_empty_and_oversize_distinct() {
    let missing = handle_op("mine", &json!({"min_support": 1})).unwrap_err();
    let mistyped = handle_op("mine", &json!({"sequences": "ab", "min_support": 1})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    let missing = handle_op("mine", &json!({"sequences": [["a", "b"]]})).unwrap_err();
    let mistyped = handle_op(
        "mine",
        &json!({"sequences": [["a", "b"]], "min_support": "2"}),
    )
    .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    let empty =
        handle_op("mine", &json!({"sequences": [["", "b"]], "min_support": 1})).unwrap_err();
    let token_mistyped =
        handle_op("mine", &json!({"sequences": [[42, "b"]], "min_support": 1})).unwrap_err();
    assert!(empty.message.contains("empty"), "{}", empty.message);
    assert!(
        token_mistyped.message.contains("mistyped"),
        "{}",
        token_mistyped.message
    );
    let oversize = handle_op(
        "mine",
        &json!({"sequences": [["x".repeat(257), "b"]], "min_support": 1}),
    )
    .unwrap_err();
    assert!(oversize.message.contains("256"), "{}", oversize.message);
    assert_ne!(empty.message, oversize.message);
}
