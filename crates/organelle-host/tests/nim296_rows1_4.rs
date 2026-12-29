//! NIM-296 integration lane A: rows 1-4 (C1 reverify + C2 adversarial).
//! Row 1 authority/replay, row 2 host dispatch, rows 3-4 receipt chain.
//! Operator gate (row 1): stable-key custody is Zack's decision; these
//! tests use synthetic keys only and decide nothing about custody.

use organelle_host::{
    CallContext, CallVerdict, FileReplayStore, GrantAuthority, GrantErrorKind, Host, HostRef,
    Organelle, OrganelleError, ReplayStore,
};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

fn tmp(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "nim296-{tag}-{}-{}.log",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

// ---- Row 1 C1: verified grant is sole source; replay key = payload jti ----
#[test]
fn c1_r001_single_use_replay_denied_despite_tag_case_malleability() {
    let mut a = GrantAuthority::with_key([11u8; 32]);
    let g = a.issue_single_use("alice", vec!["kv.write".into()], 300);
    let v = a.verify(&g).unwrap();
    assert_eq!(v.caller, "alice");
    assert_eq!(v.capabilities, vec!["kv.write".to_string()]);
    // Wire malleability: uppercase hex tag decodes to same MAC bytes, so
    // signature still verifies — but replay key is the verified payload
    // jti, not transport bytes, so second presentation is still Replayed.
    let (payload, tag) = g.split_once('.').unwrap();
    let mangled = format!("{payload}.{}", tag.to_uppercase());
    assert_eq!(
        a.verify(&mangled).unwrap_err().kind,
        GrantErrorKind::Replayed
    );
    // Payload-case malleability breaks the MAC (signed over payload hex).
    let mangled2 = format!("{}.{tag}", payload.to_uppercase());
    assert_eq!(
        a.verify(&mangled2).unwrap_err().kind,
        GrantErrorKind::InvalidSignature
    );
    // Foreign key cannot verify.
    let b = GrantAuthority::with_key([12u8; 32]);
    let g2 = b.issue("alice", vec![], 300);
    assert_eq!(
        a.verify(&g2).unwrap_err().kind,
        GrantErrorKind::InvalidSignature
    );
}

// ---- Row 1 C2: torn tail + jti poisoning fail closed, store unpoisoned ----
#[test]
fn c2_r001_torn_tail_and_poison_jti_fail_closed() {
    let path = tmp("r001");
    let mut store = FileReplayStore::open(&path).unwrap();
    assert!(store.retire("abc123", 9_999_999_999, 100).unwrap());
    assert!(
        !store.retire("abc123", 9_999_999_999, 100).unwrap(),
        "replay"
    );
    // Poison attempts refused before any write.
    for bad in ["a b", "a\nb 9999999999", "", "a/b", "a\tb"] {
        assert!(
            store.retire(bad, 9_999_999_999, 100).is_err(),
            "jti {bad:?}"
        );
    }
    // Store still usable and unpoisoned after refused writes.
    assert!(store.retire("def456", 9_999_999_999, 100).unwrap());
    // Torn tail: unterminated final record fails closed, never skipped.
    std::fs::write(&path, "abc123 9999999999\npartial-jti 9999").unwrap();
    let mut store2 = FileReplayStore::open(&path).unwrap();
    assert!(store2.retire("newjti", 9_999_999_999, 100).is_err());
    let _ = std::fs::remove_file(&path);
}

// ---- Rows 2-4: host dispatch + receipt chain ----
struct Probe {
    manifest: OrganelleManifest,
}
fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "nim296-probe".into(),
        codon: "np".into(),
        version: "1.0.0".into(),
        description: "nim296 rows2-4 probe".into(),
        contracts: vec![
            Contract {
                op: "ping".into(),
                description: "ping".into(),
                input_schema: serde_json::json!({"type":"object","required":["nonce"],"properties":{"nonce":{"type":"string"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "armed".into(),
                description: "gated".into(),
                input_schema: serde_json::json!({"type":"object"}),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("probe.armed".into()),
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: organelle_manifest::Valence::Candidate,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: vec![Transport::Native],
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}
impl Organelle for Probe {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        ctx: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        match op {
            "ping" => Ok(serde_json::json!({"pong": input["nonce"], "caller": ctx.caller})),
            "armed" => Ok(serde_json::json!({"armed": true})),
            _ => Err(OrganelleError::not_found(op)),
        }
    }
}
fn host() -> Arc<Host> {
    let h = Host::new();
    h.register(Arc::new(Probe {
        manifest: manifest(),
    }))
    .unwrap();
    h
}

#[test]
fn c1_r002_grant_caps_only_from_verified_grant() {
    let h = host();
    // Grant without probe.armed: peer claiming caller/caps cannot arm.
    let g = h.issue_grant("alice", vec![], 300);
    let e = h
        .call_with_grant(
            &g,
            Some("alice"),
            Transport::Native,
            "np",
            "armed",
            serde_json::json!({"capabilities":["probe.armed"],"caller":"alice"}),
        )
        .unwrap_err();
    assert_eq!(e.verdict, CallVerdict::Denied);
    // Caller-claim mismatch denied even with a valid grant.
    let g2 = h.issue_grant("alice", vec!["probe.armed".into()], 300);
    let e2 = h
        .call_with_grant(
            &g2,
            Some("mallory"),
            Transport::Native,
            "np",
            "armed",
            serde_json::json!({}),
        )
        .unwrap_err();
    assert_eq!(e2.verdict, CallVerdict::Denied);
    // Correct grant + claim succeeds; identity in output is grant subject.
    let ok = h
        .call_with_grant(
            &g2,
            Some("alice"),
            Transport::Native,
            "np",
            "ping",
            serde_json::json!({"nonce":"n1"}),
        )
        .unwrap();
    assert_eq!(ok.output["caller"], "alice");
}

#[test]
fn c2_r002_unknown_and_malformed_never_silent() {
    let h = host();
    let ctx = CallContext::new("t", vec![]);
    let before = h.receipts().len();
    assert!(h
        .call(&ctx, "zz", "ping", serde_json::json!({"nonce":"x"}))
        .is_err());
    assert!(h.call(&ctx, "np", "nope", serde_json::json!({})).is_err());
    assert!(h
        .call(&ctx, "np", "ping", serde_json::json!({"nonce": 42}))
        .is_err());
    assert_eq!(h.receipts().len(), before + 3, "every refusal receipted");
}

#[test]
fn c1_r003_receipt_ids_recompute_and_chain() {
    let h = host();
    let ctx = CallContext::new("t", vec![]);
    h.call(&ctx, "np", "ping", serde_json::json!({"nonce":"a"}))
        .unwrap();
    h.call(&ctx, "np", "ping", serde_json::json!({"nonce":"b"}))
        .unwrap();
    let rs = h.receipts();
    assert!(rs.len() >= 2);
    for r in &rs {
        assert_eq!(r.compute_id(), r.id, "receipt id must recompute from body");
    }
    // Distinct inputs -> distinct ids; seq strictly increasing.
    let last2 = &rs[rs.len() - 2..];
    assert_ne!(last2[0].id, last2[1].id);
    assert!(last2[1].seq > last2[0].seq);
}

#[test]
fn c2_r003_tampered_receipt_body_breaks_id() {
    let h = host();
    let ctx = CallContext::new("t", vec![]);
    h.call(&ctx, "np", "ping", serde_json::json!({"nonce":"a"}))
        .unwrap();
    let mut r = h.receipts().last().unwrap().clone();
    let orig = r.id.clone();
    r.caller = "mallory".into();
    assert_ne!(r.compute_id(), orig, "caller tamper must break receipt id");
    let mut r2 = h.receipts().last().unwrap().clone();
    r2.verdict = CallVerdict::Denied;
    assert_ne!(
        r2.compute_id(),
        orig,
        "verdict tamper must break receipt id"
    );
}

// Row 4 shares receipt_log destination with row 3 in adjudication; its
// distinct angle is recovery/prev-link (C2 shard: prev-link + compute_id
// recomputation refute counterexample). External surface: anchor + ids.
#[test]
fn c1_r004_receipt_by_id_roundtrip_and_missing_is_none() {
    let h = host();
    let ctx = CallContext::new("t", vec![]);
    let ok = h
        .call(&ctx, "np", "ping", serde_json::json!({"nonce":"z"}))
        .unwrap();
    let r = h
        .receipt_by_id(&ok.receipt_id)
        .expect("receipt retrievable by id");
    assert_eq!(r.id, ok.receipt_id);
    assert_eq!(r.compute_id(), r.id);
    assert!(h.receipt_by_id("0".repeat(64).as_str()).is_none());
    assert!(h.receipt_by_id("").is_none());
}

#[test]
fn c2_r004_prev_link_fields_covered_by_id() {
    let h = host();
    let ctx = CallContext::new("t", vec![]);
    h.call(&ctx, "np", "ping", serde_json::json!({"nonce":"a"}))
        .unwrap();
    h.call(&ctx, "np", "ping", serde_json::json!({"nonce":"b"}))
        .unwrap();
    let rs = h.receipts();
    let mut r = rs.last().unwrap().clone();
    // Mutating seq (chain position) must break the id: reordering or
    // splicing receipts is detectable by recomputation.
    r.seq += 100;
    assert_ne!(r.compute_id(), rs.last().unwrap().id);
    let mut r2 = rs.last().unwrap().clone();
    r2.output_hash = "0".repeat(64);
    assert_ne!(r2.compute_id(), rs.last().unwrap().id);
}
