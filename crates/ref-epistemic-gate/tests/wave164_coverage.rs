// Wave164: ref-epistemic-gate 29 -> 35. Composition: 1 guard + 5 defect.
#![cfg(feature = "organelle")]

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use ref_epistemic_gate::{
    lint_building_manifest, organelle, Building, BuildingManifest, Oracle, RuleEngine, Valence,
    VerificationGate, VerificationResult,
};
use serde_json::json;
use std::sync::Arc;

struct DummyHost;
impl HostRef for DummyHost {
    fn call_organelle(
        &self,
        _caller: &str,
        _trace: &str,
        _codon: &str,
        _op: &str,
        _input: serde_json::Value,
    ) -> Result<serde_json::Value, OrganelleError> {
        Err(OrganelleError::failed("dummy host"))
    }
    fn approve_write_path(&self, _raw: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
    fn approve_egress(&self, _url: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
}

fn call(
    org: &Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, OrganelleError> {
    let ctx = CallContext::new("test", vec!["shield.mint".to_string()]);
    org.handle(&ctx, &DummyHost, op, input)
}

#[test]
fn guard_valid_semantics_preserved() {
    let mut o = Oracle::new();
    let receipts: Vec<_> = ["agent-a", "agent-b"]
        .iter()
        .map(|a| o.verify(&[9; 32], a, b"claim", &[]).unwrap())
        .collect();
    assert!(receipts.iter().all(|r| r.verdict == Valence::Proven));
    assert_eq!(o.promote(&[9; 32], &receipts, 2).unwrap(), Valence::Proven);
    assert_eq!(
        o.verify(&[9; 32], "agent-a", b"", &[]).unwrap().verdict,
        Valence::Tainted
    );
}

#[test]
fn extended_invisible_agents_and_echoes_rejected() {
    // Variation selectors supplement (U+E0100..U+E01EF) minted
    // lookalike quorum witnesses and leaked through error echoes.
    let mut o = Oracle::new();
    for agent in ["a\u{e0100}", "a\u{e01ef}", "\u{e0100}a"] {
        assert!(
            o.verify(&[9; 32], agent, b"claim", &[]).is_err(),
            "agent {agent:?} accepted"
        );
    }
    let org = organelle();
    let err = call(&org, "x\u{e0100}", json!({})).unwrap_err();
    assert!(
        !err.message.contains('\u{e0100}'),
        "echo leaked invisible: {}",
        err.message
    );
    let m = org.manifest();
    assert!(
        m.description.contains("strict")
            || m.contracts.iter().any(|c| c.description.contains("strict")),
        "manifest does not declare strict handling: {}",
        m.description
    );
}

#[test]
fn field_shapes_named_missing_null_mistyped() {
    let org = organelle();
    let hash = "ab".repeat(32);
    for (input, needle) in [
        (json!(null), "null"),
        (json!([1]), "array"),
        (json!("x"), "string"),
    ] {
        let e = call(&org, "verify", input).unwrap_err();
        assert!(
            e.message.contains(needle),
            "error does not name shape: {}",
            e.message
        );
    }
    let missing = call(
        &org,
        "verify",
        json!({"artifact_hash_hex": hash, "agent": "a"}),
    )
    .unwrap_err();
    let null = call(
        &org,
        "verify",
        json!({"artifact_hash_hex": hash, "agent": "a", "claim": null}),
    )
    .unwrap_err();
    let mistyped = call(
        &org,
        "verify",
        json!({"artifact_hash_hex": hash, "agent": "a", "claim": 42}),
    )
    .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    assert_ne!(missing.message, null.message);
    assert_ne!(null.message, mistyped.message);
    // Unknown-field errors name field + value shape.
    let e = call(
        &org,
        "verify",
        json!({"artifact_hash_hex": hash, "agent": "a", "claim": "x", "note": [1]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("note") && e.message.contains("array"),
        "{}",
        e.message
    );
    // Null quorum / receipts are not defaults.
    let e = call(
        &org,
        "promote",
        json!({"artifact_hash_hex": hash, "receipts": [], "quorum": null}),
    )
    .unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
}

#[test]
fn rule_engine_canonical_names_and_bounded_findings() {
    // Blank/padded/invisible rule names registered, canonical
    // duplicates coexisted, and a rule could report under another
    // rule's name with unbounded control-bearing detail that flowed
    // verbatim into signed receipt findings.
    let mut engine = RuleEngine::new();
    for bad in ["", " rule", "rule ", "rule\u{e0100}", "rule\u{202e}"] {
        engine.register(bad, |_, _| VerificationResult {
            rule_name: "spoofed".into(),
            passed: true,
            confidence: 1.0,
            detail: "bad".into(),
        });
    }
    engine.register("good-rule", |_, _| VerificationResult {
        rule_name: "spoofed".into(),
        passed: true,
        confidence: 1.0,
        detail: format!("x\u{e0100}{}", "y".repeat(10_000)),
    });
    engine.register(" good-rule\u{fe0f}", |_, _| VerificationResult {
        rule_name: "dup".into(),
        passed: false,
        confidence: 1.0,
        detail: "duplicate".into(),
    });
    let (verdict, results) = engine.evaluate(b"claim", &[]);
    assert_eq!(verdict, Valence::Proven);
    assert_eq!(results.len(), 1, "non-canonical/duplicate rules registered");
    assert_eq!(results[0].rule_name, "good-rule");
    assert!(
        results[0].detail.chars().count() <= 385,
        "detail unbounded: {} chars",
        results[0].detail.chars().count()
    );
    assert!(!results[0].detail.contains('\u{e0100}'));
}

#[test]
fn promote_and_verify_input_bounds() {
    // Direct-API promote accepted unbounded receipt slices and
    // quorum; verify accepted unbounded evidence slices whose
    // hashes were copied into every signed receipt.
    let mut o = Oracle::new();
    let receipt = o.verify(&[9; 32], "agent-a", b"claim", &[]).unwrap();
    assert!(o
        .promote(&[9; 32], &vec![receipt.clone(); 10_001], 1)
        .is_err());
    assert!(o
        .promote(&[9; 32], std::slice::from_ref(&receipt), 10_001)
        .is_err());
    assert!(o
        .verify(&[9; 32], "agent-a", b"claim", &vec![receipt; 10_001])
        .is_err());
}

#[test]
fn building_manifest_lint_canonical_fields() {
    // Repo owner/name parts with controls/invisibles/traversal,
    // padded owners and padded privacy docs linted clean.
    let good = Building {
        building_id: "lucidota-gate".into(),
        repo: "owner/name".into(),
        signer_epoch: Some(1),
        data_region: "CA-BC".into(),
        owner: "owner".into(),
        receipt_schema: "cutecity.receipt.v1".into(),
        signer_alg: "ed25519".into(),
        zero_custody_user_keys: true,
        pii_in_receipts: false,
        privacy_boundary_doc: "docs/privacy.md".into(),
    };
    let manifest = |b: Building| BuildingManifest {
        schema_version: "cutecity.building-manifest.v1".into(),
        status: "REGISTRY".into(),
        buildings: vec![b],
    };
    assert!(lint_building_manifest(&manifest(good.clone())).is_empty());
    for (tag, mutate) in [
        ("repo-invisible", 0),
        ("repo-traversal", 1),
        ("owner-padded", 2),
        ("doc-padded", 3),
        ("epoch-zero", 4),
    ] {
        let mut b = good.clone();
        match mutate {
            0 => b.repo = "owner/na\u{e0100}me".into(),
            1 => b.repo = "../name".into(),
            2 => b.owner = " owner ".into(),
            3 => b.privacy_boundary_doc = " docs/privacy.md ".into(),
            _ => b.signer_epoch = Some(0),
        }
        assert!(
            !lint_building_manifest(&manifest(b)).is_empty(),
            "{tag} linted clean"
        );
    }
}
