// Wave121: ref-typed-commit 20 -> 26. Composition: 1 valid + 4 defect + 1 guard.
use organelle_host::Host;
use organelle_typed::{InvocationEnvelope, LockRegistry, TypedDispatcher};
use serde_json::{json, Value};

fn dispatcher() -> TypedDispatcher {
    let d = TypedDispatcher::new(Host::new(), LockRegistry::with_go50());
    d.register_typed(ref_typed_commit::TypedCommit::new())
        .unwrap();
    d
}
fn env(op: &str, input: Value) -> InvocationEnvelope {
    let mut e = InvocationEnvelope::native("w121", "tc", op, input);
    e.capabilities = vec![ref_typed_commit::COMMIT_CAPABILITY.to_string()];
    e
}

#[test]
fn valid_semantics_preserved_wave121() {
    let d = dispatcher();
    let ok = d
        .dispatch(env("commit", json!({"key": "greeting", "value": "hello"})))
        .unwrap();
    let id = ok.output["commit_id"].as_str().unwrap().to_string();
    let got = d.dispatch(env("get", json!({"commit_id": id}))).unwrap();
    assert_eq!(got.output["value"], json!("hello"));
    // Explicit genesis parent is the same commit (idempotent triple).
    let again = d
        .dispatch(env(
            "commit",
            json!({"key": "greeting", "value": "hello", "parent": ""}),
        ))
        .unwrap();
    assert_eq!(again.output["seq"], json!(1));
}

#[test]
fn defect_bidi_key_and_echo_wave121() {
    let d = dispatcher();
    for key in ["a\u{202e}b", "a\u{200b}b", "\u{feff}ab"] {
        assert!(
            d.dispatch(env("commit", json!({"key": key, "value": 1})))
                .is_err(),
            "key {key:?} accepted"
        );
    }
    // Unknown-parent echo: bidi sanitized and truncation marked.
    let parent = format!("{}\u{202e}", "p".repeat(100));
    let e = d
        .dispatch(env(
            "commit",
            json!({"key": "a", "value": 1, "parent": parent}),
        ))
        .unwrap_err()
        .to_string();
    assert!(!e.contains('\u{202e}'), "raw bidi echoed: {e:?}");
    assert!(
        !e.contains(&"p".repeat(65)),
        "parent echoed unbounded: {e:?}"
    );
}

#[test]
fn defect_value_budget_escape_underestimate_wave121() {
    // Canonical escaping doubles quote/backslash bytes; the budget
    // estimate counted them once, so a >1M canonical value was stored.
    let d = dispatcher();
    let quotes = "\"".repeat(600_000);
    assert!(
        d.dispatch(env("commit", json!({"key": "q", "value": quotes})))
            .is_err(),
        "escape-heavy oversized value stored"
    );
    let slashes = "\\".repeat(600_000);
    assert!(
        d.dispatch(env("commit", json!({"key": "s", "value": slashes})))
            .is_err(),
        "backslash-heavy oversized value stored"
    );
}

#[test]
fn defect_parent_and_output_schema_patterns_wave121() {
    let m = ref_typed_commit::manifest_v1();
    let commit = &m.base.contracts[0].input_schema;
    assert_eq!(
        commit["properties"]["parent"]["pattern"],
        json!("^([0-9a-f]{64})?$"),
        "{commit}"
    );
    let out = &m.typed_contracts[0].output_schema["properties"];
    assert_eq!(
        out["commit_id"]["pattern"],
        json!("^[0-9a-f]{64}$"),
        "{out}"
    );
    assert_eq!(
        out["value_hash"]["pattern"],
        json!("^[0-9a-f]{64}$"),
        "{out}"
    );
    assert_eq!(out["key"]["maxLength"], json!(4096), "{out}");
    assert_eq!(
        out["parent"]["pattern"],
        json!("^([0-9a-f]{64})?$"),
        "{out}"
    );
}

#[test]
fn defect_value_hash_for_unbounded_wave121() {
    // Public value_hash_for hashed arbitrarily deep/large values through
    // the recursive canonicalizer with no budget.
    let mut deep = json!(1);
    for _ in 0..500 {
        deep = json!([deep]);
    }
    assert!(
        ref_typed_commit::value_hash_for(&deep).is_err(),
        "deep value hashed"
    );
    let big = json!("x".repeat(1_000_001));
    assert!(
        ref_typed_commit::value_hash_for(&big).is_err(),
        "oversized value hashed"
    );
    assert!(ref_typed_commit::value_hash_for(&json!("hello")).is_ok());
}

#[test]
fn guard_unknown_wellformed_id_not_found_wave121() {
    // Pinned: unknown well-formed ids are honest not-found, not errors.
    let d = dispatcher();
    let missing = d
        .dispatch(env("get", json!({"commit_id": "00".repeat(32)})))
        .unwrap();
    assert_eq!(missing.output["found"], json!(false));
    let ver = d
        .dispatch(env("verify", json!({"commit_id": "00".repeat(32)})))
        .unwrap();
    assert_eq!(ver.output["found"], json!(false));
    assert_eq!(ver.output["hash_matches"], json!(false));
}
