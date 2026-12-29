//! NIM-296 row 6 (C1 reverify + C2 adversarial): scope refusal at ingest,
//! forged/revoked grant tokens, verify chain.
use claim_reconciler::organelle;
use organelle_host::{CallContext, Host};
use serde_json::json;
use std::sync::Arc;

fn setup(tag: &str) -> (Arc<Host>, CallContext, String, String) {
    let h = Host::new();
    h.register(organelle()).unwrap();
    h.set_write_roots(vec![std::env::temp_dir()]).unwrap();
    let ctx = CallContext::new(
        "nim296",
        vec!["claims.write".into(), "claims.class_close".into()],
    );
    let mut p = std::env::temp_dir();
    p.push(format!("nim296-row6-{tag}-{}.jsonl", std::process::id()));
    let store = p.to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&store);
    let out = h
        .call(&ctx, "cr", "open-store", json!({"store_path": store}))
        .unwrap()
        .output;
    (
        h,
        ctx,
        store,
        out["grant_token"].as_str().unwrap().to_string(),
    )
}
fn ingest(
    h: &Arc<Host>,
    ctx: &CallContext,
    token: &str,
    scope: Option<&str>,
) -> Result<serde_json::Value, organelle_host::CallError> {
    let mut body = json!({"grant_token": token, "fix_evidence": ["ev/1"], "proof_script_path": "proofs/p.py", "commit": "abc123"});
    if let Some(s) = scope {
        body["scope"] = json!(s);
    }
    h.call(ctx, "cr", "ingest-claim", body).map(|o| o.output)
}

#[test]
fn c1_r006_ingest_instance_only_and_verify_ok() {
    let (h, ctx, store, token) = setup("c1");
    let out = ingest(&h, &ctx, &token, None).unwrap();
    assert_eq!(out["scope"], json!("INSTANCE_ONLY"));
    let v = h
        .call(&ctx, "cr", "verify", json!({"store_path": store}))
        .unwrap();
    assert_eq!(v.output["ok"], json!(true));
}

#[test]
fn c2_r006_class_closure_scope_forged_and_revoked_tokens_refused() {
    let (h, ctx, store, token) = setup("c2");
    // Class closure cannot be smuggled at ingest.
    assert!(ingest(&h, &ctx, &token, Some("CLASS_CLOSED")).is_err());
    // Forged token denied.
    assert!(ingest(&h, &ctx, "forged-token-value", None).is_err());
    // Token replayed by another caller denied.
    let other = CallContext::new("mallory", vec!["claims.write".into()]);
    assert!(ingest(&h, &other, &token, None).is_err());
    // Revoked token denied after close-store.
    h.call(&ctx, "cr", "close-store", json!({"grant_token": token}))
        .unwrap();
    assert!(ingest(&h, &ctx, &token, None).is_err());
    // Book still verifies (refusals are audit events, not corruption).
    let v = h
        .call(&ctx, "cr", "verify", json!({"store_path": store}))
        .unwrap();
    assert_eq!(v.output["ok"], json!(true));
}
