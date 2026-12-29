//! M40-E2 — effect reserve/confirm wiring in the host call path.
//!
//! Proves, against real files:
//! - an authorized invocation reserves intent durably before
//!   `handle()` and confirms against its receipt id after, ending
//!   PROVEN with no UNKNOWN outstanding;
//! - a crash (panic) inside `handle()` leaves a durable UNKNOWN
//!   marker naming codon/op — the reconcilable record whose absence
//!   M40-FG-TRACE finding 2 measured — and no invocation receipt;
//! - if the reservation cannot be made durable, the handler does NOT
//!   run (fail-closed), and the refusal is receipted Failed.

use organelle_host::{
    CallContext, CallVerdict, EffectStateLog, Host, HostRef, Organelle, OrganelleError,
};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

struct Echo {
    manifest: OrganelleManifest,
    calls: Arc<AtomicUsize>,
}

impl Organelle for Echo {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match op {
            "echo" => Ok(serde_json::json!({ "echo": input })),
            _ => Err(OrganelleError::not_found(format!("no such op {op}"))),
        }
    }
}

/// Handler that crashes mid-invocation, after authorization.
struct Boom {
    manifest: OrganelleManifest,
}

impl Organelle for Boom {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        _op: &str,
        _input: Value,
    ) -> Result<Value, OrganelleError> {
        panic!("simulated crash inside handle()");
    }
}

fn manifest(codon: &str, op: &str) -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: format!("effect-{codon}"),
        codon: codon.to_string(),
        version: "1.0.0".to_string(),
        description: "effect reserve probe".to_string(),
        contracts: vec![Contract {
            op: op.to_string(),
            description: op.to_string(),
            input_schema: serde_json::json!({ "type": "object" }),
            mutation_class: None,
            required_capability: None,
        }],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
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

static CTR: AtomicU64 = AtomicU64::new(0);

fn tmpdir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "org-effect-{}-{}-{}",
        std::process::id(),
        CTR.fetch_add(1, Ordering::SeqCst),
        tag
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn cleanup(p: &Path) {
    let _ = std::fs::remove_dir_all(p);
}

/// Host with write root blessed, receipt log and effect log attached.
fn wired_host(dir: &Path) -> (Arc<Host>, PathBuf) {
    let h = Host::new();
    h.set_write_roots(vec![dir.to_path_buf()]).unwrap();
    h.enable_receipt_log(dir.join("receipts.log").to_str().unwrap())
        .unwrap();
    let effects = dir.join("effects.jsonl");
    let unknown = h.enable_effect_log(effects.to_str().unwrap()).unwrap();
    assert!(unknown.is_empty(), "fresh log recovers no UNKNOWN keys");
    (h, effects)
}

fn ctx() -> CallContext {
    CallContext::new("etest", vec![])
}

#[test]
fn reserve_confirm_roundtrip_ends_proven() {
    let dir = tmpdir("roundtrip");
    let effects;
    {
        let (h, log) = wired_host(&dir);
        effects = log;
        let calls = Arc::new(AtomicUsize::new(0));
        h.register(Arc::new(Echo {
            manifest: manifest("pe", "echo"),
            calls: calls.clone(),
        }))
        .unwrap();
        let ok = h
            .call(&ctx(), "pe", "echo", serde_json::json!({ "i": 1 }))
            .unwrap();
        assert!(!ok.receipt_id.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(h.unknown_effect_keys().is_empty());
    }
    let log = EffectStateLog::open(&effects).unwrap();
    assert!(log.unknown_keys().is_empty());
    assert_eq!(log.proven_keys().len(), 1);
    assert!(log.proven_keys()[0].contains(":pe:echo:"));
    cleanup(&dir);
}

#[test]
fn crash_in_handle_leaves_unknown_marker_and_no_invocation_receipt() {
    let dir = tmpdir("crash");
    let effects;
    {
        let (h, log) = wired_host(&dir);
        effects = log;
        h.register(Arc::new(Boom {
            manifest: manifest("bm", "boom"),
        }))
        .unwrap();
        let receipts_before = h.receipts().len();
        let host = h.clone();
        let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = host.call(&ctx(), "bm", "boom", serde_json::json!({}));
        }));
        assert!(crashed.is_err(), "handler panic propagates");
        // No invocation receipt was emitted for the crashed call.
        assert_eq!(h.receipts().len(), receipts_before);
        // But the UNKNOWN marker is durable and visible.
        let unknown = h.unknown_effect_keys();
        assert_eq!(unknown.len(), 1);
        assert!(
            unknown[0].contains(":bm:boom:"),
            "key names the effect: {}",
            unknown[0]
        );
    }
    // After restart, the marker is recovered as the reconciliation
    // queue — not silently dropped, not re-executed.
    let log = EffectStateLog::open(&effects).unwrap();
    assert_eq!(log.unknown_keys().len(), 1);
    drop(log); // patch 0009 flock: second writer refused while held
    let h2 = Host::new();
    h2.set_write_roots(vec![dir.clone()]).unwrap();
    let recovered = h2.enable_effect_log(effects.to_str().unwrap()).unwrap();
    assert_eq!(recovered.len(), 1);
    cleanup(&dir);
}

#[test]
fn reserve_failure_refuses_before_handle() {
    let dir = tmpdir("reserve-fail");
    let (h, _effects) = wired_host(&dir);
    let calls = Arc::new(AtomicUsize::new(0));
    h.register(Arc::new(Echo {
        manifest: manifest("pe", "echo"),
        calls: calls.clone(),
    }))
    .unwrap();
    h.__test_break_effect_log();
    let err = match h.call(&ctx(), "pe", "echo", serde_json::json!({ "i": 1 })) {
        Ok(_) => panic!("unreservable invocation must be refused"),
        Err(e) => e,
    };
    assert_eq!(err.verdict, CallVerdict::Failed);
    assert_eq!(
        calls.load(Ordering::SeqCst),
        0,
        "handler must not run unreserved"
    );
    // The refusal is receipted.
    let last = h.last_receipt().expect("refusal receipt");
    assert_eq!(last.verdict, CallVerdict::Failed);
    assert_eq!(last.codon, "pe");
    cleanup(&dir);
}

/// Patch 0009 regression (lane5 PROVEN #1): first same codon/op
/// call after restart must NOT regenerate the pre-restart effect
/// key. Pre-fix, trace counter and effect_seq both restarted, so
/// host2's first pe:echo call collided with host1's PROVEN key and
/// was refused as already-PROVEN.
#[test]
fn restart_first_call_does_not_collide_with_proven_key() {
    let dir = tmpdir("restart-key");
    let effects;
    let key1;
    {
        let (h, log) = wired_host(&dir);
        effects = log;
        let calls = Arc::new(AtomicUsize::new(0));
        h.register(Arc::new(Echo {
            manifest: manifest("pe", "echo"),
            calls,
        }))
        .unwrap();
        h.call(&ctx(), "pe", "echo", serde_json::json!({ "i": 1 }))
            .unwrap();
        assert!(h.unknown_effect_keys().is_empty());
    }
    {
        let log = EffectStateLog::open(&effects).unwrap();
        assert_eq!(log.proven_keys().len(), 1);
        key1 = log.proven_keys()[0].clone();
    }
    // Restart: fresh Host (fresh counters), same logs, same first call.
    let (h2, _) = wired_host(&dir);
    let calls2 = Arc::new(AtomicUsize::new(0));
    h2.register(Arc::new(Echo {
        manifest: manifest("pe", "echo"),
        calls: calls2.clone(),
    }))
    .unwrap();
    h2.call(&ctx(), "pe", "echo", serde_json::json!({ "i": 1 }))
        .expect("restart first call must not collide with proven key");
    assert_eq!(calls2.load(Ordering::SeqCst), 1);
    assert!(h2.unknown_effect_keys().is_empty());
    drop(h2);
    let log = EffectStateLog::open(&effects).unwrap();
    let keys = log.proven_keys();
    assert_eq!(keys.len(), 2, "two distinct proven effects: {keys:?}");
    assert!(keys.contains(&key1));
    cleanup(&dir);
}
