//! Wave129 coverage: guard + defect fixes (HOLD Jan1).
use ref_simhash::{distance, fingerprint, handle_op, manifest};
use serde_json::json;

#[test]
fn guard_exact_distance_and_fingerprint_shape() {
    let d = distance(0, u64::MAX);
    assert_eq!(d["hamming"], 64);
    assert_eq!(d["similarity"], 0.0);
    assert!((d["cosine_estimate"].as_f64().unwrap() + 1.0).abs() < 1e-12);
    let o = fingerprint(&[("alpha".into(), 2.0), ("beta".into(), 3.0)]).unwrap();
    assert_eq!(o["features"], 2);
    assert_eq!(o["total_weight"], 5.0);
    assert_eq!(o["fingerprint"].as_str().unwrap().len(), 16);
}

#[test]
fn missing_mistyped_null_distinct() {
    let missing = handle_op("fingerprint", &json!({})).unwrap_err();
    let null = handle_op("fingerprint", &json!({"features": null})).unwrap_err();
    let mistyped = handle_op("fingerprint", &json!({"features": "alpha"})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op("distance", &json!({"a": "0123456789abcdef"})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = handle_op("distance", &json!({"a": null, "b": "0123456789abcdef"})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = handle_op("fingerprint", &json!({"features": [{"weight": 1.0}]})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = handle_op("fingerprint", &json!({"features": [{"token": 42}]})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
}

#[test]
fn extended_invisible_echo_and_token_identity() {
    let op = format!(
        "x\u{fe0f}\u{e0041}\u{3164}\u{034f}\u{2800}\u{115f}\u{ffa0}\u{e0100}{}",
        "y".repeat(100)
    );
    let e = handle_op(&op, &json!({})).unwrap_err();
    for c in [
        '\u{fe0f}',
        '\u{e0041}',
        '\u{3164}',
        '\u{034f}',
        '\u{2800}',
        '\u{115f}',
        '\u{ffa0}',
        '\u{e0100}',
    ] {
        assert!(!e.message.contains(c), "echo leaked U+{:04X}", c as u32);
    }
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {}",
        e.message
    );
    // Extended invisibles must not mint lookalike token identities.
    for tok in [
        "a\u{fe0f}b",
        "a\u{e0041}b",
        "a\u{3164}b",
        "a\u{2800}b",
        "a\u{e0100}b",
    ] {
        assert!(
            fingerprint(&[(tok.into(), 1.0)]).is_err(),
            "invisible token accepted: {tok:?}"
        );
    }
}

#[test]
fn manifest_contracts_declare_read_only() {
    for c in &manifest().contracts {
        assert_eq!(
            c.mutation_class,
            Some(organelle_manifest::MutationClass::ReadOnly),
            "contract {} mutation_class undeclared",
            c.op
        );
    }
}

#[test]
fn schema_features_items_typed_and_bounded() {
    let s = &manifest().contracts[0].input_schema;
    let items = &s["properties"]["features"]["items"];
    assert!(!items.is_null(), "features items untyped in schema: {s}");
    // Validator subset refuses anyOf; bounds are declared via
    // maxLength + description the handler enforces.
    assert_eq!(items["maxLength"], 256, "token bound absent: {items}");
    let desc = items["description"].as_str().unwrap_or("");
    assert!(desc.contains("token") && desc.contains("weight"), "{items}");
}

#[test]
fn permutation_order_invariant_duplicates_preserved() {
    // Duplicate tokens are pinned weighted multiplicity (wave61),
    // preserved; permutations of the same multiset must agree.
    let dup = fingerprint(&[("a".into(), 1.0), ("a".into(), 1.0)]).unwrap();
    assert_eq!(dup["features"], 2);
    assert_eq!(dup["total_weight"], 2.0);
    // Vote summation order flipped bits near cancellation: tok4/tok7 have
    // bit0 set, tok0 clear. (1e6 + 5e-11) - 1e6 == 0 in f64, but
    // (1e6 - 1e6) + 5e-11 > 0, so permutations disagreed.
    let a = fingerprint(&[
        ("tok4".into(), 1e6),
        ("tok7".into(), 5e-11),
        ("tok0".into(), 1e6),
    ])
    .unwrap();
    let b = fingerprint(&[
        ("tok4".into(), 1e6),
        ("tok0".into(), 1e6),
        ("tok7".into(), 5e-11),
    ])
    .unwrap();
    assert_eq!(
        a["fingerprint"], b["fingerprint"],
        "permutation changed fingerprint"
    );
    assert_eq!(a["total_weight"], b["total_weight"]);
}
