// Wave164: ref-subsequence-mining 29 -> 35. Composition: 1 guard + 5 defect.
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
fn guard_valid_semantics_preserved() {
    let out = mine(&seqs(), 2, 3).unwrap();
    let patterns = out["patterns"].as_array().unwrap();
    let ab = patterns
        .iter()
        .find(|r| r["pattern"] == json!(["a", "b"]))
        .unwrap();
    assert_eq!(ab["support"], 3);
    assert_eq!(ab["occurrences"], 4);
    // Absent max_len keeps the documented default; integral floats pass.
    let out = handle_op(
        "mine",
        &json!({"sequences": [["a", "b"], ["a", "b"]], "min_support": 2.0}),
    )
    .unwrap();
    assert_eq!(out["sequences"], 2);
}

#[test]
fn extended_invisible_tokens_and_echoes_rejected() {
    // Variation selectors supplement (U+E0100..U+E01EF) minted
    // lookalike tokens and leaked verbatim through error echoes.
    for tok in ["a\u{e0100}", "a\u{e01ef}", "\u{e0100}a"] {
        let s = vec![vec![tok.to_string(), "b".to_string()]];
        assert!(mine(&s, 1, 2).is_err(), "token {tok:?} accepted");
    }
    let e = handle_op("x\u{e0100}", &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "echo leaked: {}",
        e.message
    );
    let e = handle_op(
        "mine",
        &json!({"sequences": [["a", "b"]], "min_support": 1, "x\u{e0100}": 1}),
    )
    .unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "echo leaked: {}",
        e.message
    );
    // Manifest declares the strict handling.
    let m = manifest();
    assert!(
        m.description.contains("strict") || m.contracts[0].description.contains("strict"),
        "manifest does not declare strict handling: {} / {}",
        m.description,
        m.contracts[0].description
    );
}

#[test]
fn field_shapes_named_missing_null_mistyped() {
    // Missing, null and mistyped collapsed into one message that
    // never named the actual JSON shape; non-object input likewise.
    for (input, needle) in [
        (json!(null), "null"),
        (json!([1, 2]), "array"),
        (json!("mine"), "string"),
        (json!(42), "number"),
    ] {
        let e = handle_op("mine", &input).unwrap_err();
        assert!(
            e.message.contains(needle),
            "input {input} error does not name shape: {}",
            e.message
        );
    }
    let missing = handle_op("mine", &json!({"min_support": 1})).unwrap_err();
    let null = handle_op("mine", &json!({"sequences": null, "min_support": 1})).unwrap_err();
    let mistyped = handle_op("mine", &json!({"sequences": "ab", "min_support": 1})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    assert_ne!(missing.message, null.message);
    assert_ne!(null.message, mistyped.message);
    // Null numeric fields are not the absent-field default.
    for field in ["min_support", "max_len"] {
        let mut input = json!({"sequences": [["a", "b"]], "min_support": 1});
        input[field] = json!(null);
        let e = handle_op("mine", &input).unwrap_err();
        assert!(
            e.message.contains("null"),
            "{field} null not named: {}",
            e.message
        );
    }
    // Unknown-field errors name the field and its value shape.
    let e = handle_op(
        "mine",
        &json!({"sequences": [["a", "b"]], "min_support": 1, "note": [1]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("note") && e.message.contains("array"),
        "{}",
        e.message
    );
    // Nested shapes: sequence element and token.
    let e = handle_op("mine", &json!({"sequences": ["ab"], "min_support": 1})).unwrap_err();
    assert!(e.message.contains("string"), "{}", e.message);
    let e = handle_op(
        "mine",
        &json!({"sequences": [[null, "b"]], "min_support": 1}),
    )
    .unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
}

#[test]
fn cli_envelope_strict() {
    // The stdin envelope defaulted a missing/mistyped op to "" and
    // a missing input to null, and ignored unknown top-level fields.
    let bin = env!("CARGO_BIN_EXE_ref-subsequence-mining");
    let run = |input: &str| {
        use std::io::Write;
        let mut child = std::process::Command::new(bin)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let ok = run(r#"{"op":"mine","input":{"sequences":[["a","b"]],"min_support":1}}"#);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    for bad in [
        r#"{"input":{"sequences":[["a","b"]],"min_support":1}}"#,
        r#"{"op":42,"input":{"sequences":[["a","b"]],"min_support":1}}"#,
        r#"{"op":"mine"}"#,
        r#"{"op":"mine","input":null}"#,
        r#"{"op":"mine","input":{"sequences":[["a","b"]],"min_support":1},"note":1}"#,
        r#"[1,2]"#,
    ] {
        let out = run(bad);
        assert!(!out.status.success(), "envelope {bad} accepted");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("missing")
                || stderr.contains("mistyped")
                || stderr.contains("unknown")
                || stderr.contains("null")
                || stderr.contains("array"),
            "envelope {bad} error unnamed: {stderr}"
        );
    }
}

#[test]
fn numeric_bounds_exact_and_named() {
    // Integral floats beyond exact-integer range were cast through
    // f64 (rounding/saturating) instead of rejected as mistyped;
    // negative zero read as a present 0 with a range error only.
    for (field, value) in [
        ("min_support", json!(9007199254740993.0)),
        ("max_len", json!(1e19)),
        ("min_support", json!(-0.0)),
        ("max_len", json!(-0.0)),
        ("min_support", json!(true)),
    ] {
        let mut input = json!({"sequences": [["a", "b"]], "min_support": 1});
        input[field] = value.clone();
        let e = handle_op("mine", &input).unwrap_err();
        assert!(
            e.message.contains("mistyped") || e.message.contains("exact"),
            "{field}={value} not rejected as mistyped/exact: {}",
            e.message
        );
    }
}

#[test]
fn empty_and_oversize_inputs_named() {
    // Empty sequences array / empty sequence / oversize counts
    // collapsed into generic mine() errors at the organelle surface.
    let e = handle_op("mine", &json!({"sequences": [], "min_support": 1})).unwrap_err();
    assert!(e.message.contains("empty sequences"), "{}", e.message);
    let e = handle_op("mine", &json!({"sequences": [[]], "min_support": 1})).unwrap_err();
    assert!(e.message.contains("empty sequence"), "{}", e.message);
    let e = handle_op(
        "mine",
        &json!({"sequences": [["a", "b"]], "min_support": 0}),
    )
    .unwrap_err();
    assert!(e.message.contains("min_support"), "{}", e.message);
    let e = handle_op(
        "mine",
        &json!({"sequences": [["a", "b"]], "min_support": 1, "max_len": 17}),
    )
    .unwrap_err();
    assert!(e.message.contains("max_len"), "{}", e.message);
}
