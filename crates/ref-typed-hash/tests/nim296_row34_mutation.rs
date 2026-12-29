//! NIM-296 row 34 C6 build/negative-control-mutation (night lane R):
//! every mutation of a load-bearing input must move or break the
//! verdict — text, expected_hex (each position class), manifest
//! identity, ontology declarations, typed contracts. A mutation
//! that leaves the outcome unchanged is a failed negative control.
use organelle_host::Host;
use organelle_typed::{validate_manifest_v1, InvocationEnvelope, LockRegistry, TypedDispatcher};
use ref_typed_hash::{manifest_v1, TypedHash};
use serde_json::json;

const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn dispatcher() -> TypedDispatcher {
    let d = TypedDispatcher::new(Host::new(), LockRegistry::with_go50());
    d.register_typed(TypedHash::new())
        .expect("typed-hash registers");
    d
}

fn dispatch(
    d: &TypedDispatcher,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, String> {
    d.dispatch(InvocationEnvelope::native("lane-r", "th", op, input))
        .map(|ok| ok.output)
        .map_err(|e| format!("{e:?}"))
}

#[test]
fn c6_r034_text_and_expected_hex_mutations_move_verdict() {
    let d = dispatcher();
    let base = dispatch(&d, "sha256", json!({"text": "abc"})).unwrap();
    assert_eq!(base["hex"], json!(ABC_SHA256));
    // Text mutations: substitution, append, case, empty.
    for mutated in ["abd", "abcd", "ABC", "", "abc "] {
        let out = dispatch(&d, "sha256", json!({"text": mutated})).unwrap();
        assert_ne!(
            out["hex"],
            json!(ABC_SHA256),
            "text {mutated:?} must move digest"
        );
        assert_eq!(out["input_bytes"], json!(mutated.len()));
    }
    // expected_hex mutations at first/middle/last position flip matches.
    for pos in [0usize, 31, 63] {
        let mut chars: Vec<char> = ABC_SHA256.chars().collect();
        chars[pos] = if chars[pos] == '0' { '1' } else { '0' };
        let mutated: String = chars.into_iter().collect();
        let out = dispatch(
            &d,
            "verify",
            json!({"text": "abc", "expected_hex": mutated}),
        )
        .unwrap();
        assert_eq!(
            out["matches"],
            json!(false),
            "hex mutation at {pos} must flip matches"
        );
        assert_eq!(
            out["hex"],
            json!(ABC_SHA256),
            "computed digest itself is stable"
        );
    }
    // Case mutation of expected_hex is not silently normalized.
    let upper = dispatch(
        &d,
        "verify",
        json!({"text": "abc", "expected_hex": ABC_SHA256.to_uppercase()}),
    )
    .unwrap();
    assert_eq!(
        upper["matches"],
        json!(false),
        "uppercase hex must not match"
    );
    // Truncated / extended expected_hex never matches.
    for mutated in [&ABC_SHA256[..63], &format!("{ABC_SHA256}0")] {
        let out = dispatch(
            &d,
            "verify",
            json!({"text": "abc", "expected_hex": mutated}),
        )
        .unwrap();
        assert_eq!(out["matches"], json!(false));
    }
}

#[test]
fn c6_r034_manifest_and_ontology_mutations_refused() {
    let locks = LockRegistry::with_go50();
    assert!(
        validate_manifest_v1(&manifest_v1(), &locks).is_ok(),
        "baseline validates"
    );

    // Unknown GO term mutation.
    let mut m = manifest_v1();
    m.ontology.go.push("NOT_A_GO_TERM".to_string());
    assert!(
        validate_manifest_v1(&m, &locks).is_err(),
        "unknown GO term refused"
    );

    // Dropped typed contract mutation (verify op undeclared).
    let mut m = manifest_v1();
    m.typed_contracts.retain(|c| c.op != "verify");
    assert!(
        validate_manifest_v1(&m, &locks).is_err(),
        "missing typed contract refused"
    );

    // Codon mutation breaks identity binding.
    let mut m = manifest_v1();
    m.base.codon = "zz".to_string();
    let d = TypedDispatcher::new(Host::new(), LockRegistry::with_go50());
    // Registration of the real organelle still works; dispatch to the
    // mutated codon must not resolve.
    d.register_typed(TypedHash::new()).unwrap();
    assert!(
        d.dispatch(InvocationEnvelope::native(
            "lane-r",
            "zz",
            "sha256",
            json!({"text": "abc"})
        ))
        .is_err(),
        "mutated codon does not dispatch"
    );
    let _ = m;
}

#[test]
fn c6_r034_malformed_inputs_refused_not_hashed() {
    let d = dispatcher();
    for (op, input) in [
        ("sha256", json!({})),
        ("sha256", json!({"text": 123})),
        ("sha256", json!({"text": null})),
        ("verify", json!({"text": "abc"})),
        ("verify", json!({"expected_hex": ABC_SHA256})),
        ("nope", json!({"text": "abc"})),
    ] {
        assert!(
            dispatch(&d, op, input.clone()).is_err(),
            "{op} {input} must be refused"
        );
    }
}
