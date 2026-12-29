//! Row 2 — receipt-omission sweep.
//!
//! Enumerate every exit path of the host invocation pipeline and assert
//! exactly one invocation receipt per call, whose id is the id the
//! result carried: success, handler error, handler PANIC, unknown
//! codon, unknown op, capability denial, invalid grant, caller-claim
//! mismatch, audience-scoped grant presented to the wrong codon.
//! An exit path with zero receipts (or two) is a finding, not a style
//! issue: the chain is the audit trail.

use organelle_host::{
    CallContext, CallError, CallOk, CallVerdict, Host, HostRef, Organelle, OrganelleError,
    ReceiptKind,
};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

struct Sweep {
    manifest: OrganelleManifest,
}

fn contract(op: &str, cap: Option<&str>) -> Contract {
    Contract {
        op: op.to_string(),
        description: op.to_string(),
        input_schema: serde_json::json!({"type": "object"}),
        mutation_class: cap.map(|_| MutationClass::Write),
        required_capability: cap.map(String::from),
    }
}

impl Organelle for Sweep {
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
        match op {
            "echo" | "gated" => Ok(serde_json::json!({"echo": input})),
            "boom" => Err(OrganelleError::failed("deliberate failure")),
            "panic" => panic!("deliberate handler panic"),
            _ => Err(OrganelleError::not_found(format!("no such op {op}"))),
        }
    }
}

fn host() -> Arc<Host> {
    let h = Host::new();
    h.register(Arc::new(Sweep {
        manifest: OrganelleManifest {
            index: 0,
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "sweep".to_string(),
            codon: "sw".to_string(),
            version: "1.0.0".to_string(),
            description: "receipt-omission sweep probe".to_string(),
            contracts: vec![
                contract("echo", None),
                contract("gated", Some("sw.gated")),
                contract("boom", None),
                contract("panic", None),
            ],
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
        },
    }))
    .unwrap();
    h
}

/// Run one invocation; assert the receipt store grew by exactly one
/// invocation receipt and the result carries that receipt's id.
fn sweep_one(
    h: &Host,
    label: &str,
    call: impl FnOnce() -> Result<CallOk, CallError>,
) -> CallVerdict {
    let before = h.receipts().len();
    let result = call();
    let after = h.receipts();
    assert_eq!(
        after.len(),
        before + 1,
        "{label}: exactly one receipt per exit path ({} -> {})",
        before,
        after.len()
    );
    let stored = after.last().unwrap();
    assert_eq!(stored.kind, ReceiptKind::Invocation, "{label}: kind");
    let (verdict, receipt_id) = match &result {
        Ok(ok) => (CallVerdict::Ok, &ok.receipt_id),
        Err(e) => (e.verdict, &e.receipt_id),
    };
    assert_eq!(
        receipt_id, &stored.id,
        "{label}: result must carry the stored receipt's id"
    );
    assert_eq!(stored.verdict, verdict, "{label}: stored verdict");
    verdict
}

#[test]
fn every_exit_path_emits_exactly_one_receipt() {
    let h = host();
    let ctx = CallContext::new("sweeper", vec![]);
    let gated_ctx = CallContext::new("sweeper", vec!["sw.gated".to_string()]);
    let input = serde_json::json!({"x": 1});

    assert_eq!(
        sweep_one(&h, "ok", || h.call(&ctx, "sw", "echo", input.clone())),
        CallVerdict::Ok
    );
    assert_eq!(
        sweep_one(&h, "gated-ok", || {
            h.call(&gated_ctx, "sw", "gated", input.clone())
        }),
        CallVerdict::Ok
    );
    assert_eq!(
        sweep_one(&h, "handler-error", || {
            h.call(&ctx, "sw", "boom", input.clone())
        }),
        CallVerdict::Failed
    );
    // Panic path (row 2 x M40-E2): panic propagates; with no effect
    // log wired, exactly one Candidate receipt is emitted first.
    {
        let before = h.receipts().len();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            h.call(&ctx, "sw", "panic", input.clone())
        }));
        assert!(r.is_err(), "handler panic must propagate");
        let after = h.receipts();
        assert_eq!(after.len(), before + 1, "handler-panic: one receipt");
        assert_eq!(after.last().unwrap().verdict, CallVerdict::Failed);
    }
    assert_ne!(
        sweep_one(&h, "unknown-codon", || {
            h.call(&ctx, "zz", "echo", input.clone())
        }),
        CallVerdict::Ok
    );
    assert_ne!(
        sweep_one(&h, "unknown-op", || {
            h.call(&ctx, "sw", "nope", input.clone())
        }),
        CallVerdict::Ok
    );
    assert_eq!(
        sweep_one(&h, "capability-denied", || {
            h.call(&ctx, "sw", "gated", input.clone())
        }),
        CallVerdict::Denied
    );
    assert_eq!(
        sweep_one(&h, "invalid-grant", || {
            h.call_with_grant(
                "not-a-grant",
                Some("sweeper"),
                Transport::Native,
                "sw",
                "echo",
                input.clone(),
            )
        }),
        CallVerdict::Denied
    );
    let grant = h.issue_grant("alice", vec![], 600);
    assert_eq!(
        sweep_one(&h, "caller-claim-mismatch", || {
            h.call_with_grant(
                &grant,
                Some("mallory"),
                Transport::Native,
                "sw",
                "echo",
                input.clone(),
            )
        }),
        CallVerdict::Denied
    );
    let scoped = h.issue_scoped_grant("alice", "other", vec![], 600);
    assert_eq!(
        sweep_one(&h, "audience-mismatch", || {
            h.call_with_grant(
                &scoped,
                Some("alice"),
                Transport::Native,
                "sw",
                "echo",
                input.clone(),
            )
        }),
        CallVerdict::Denied
    );
    assert!(
        h.verify_chain().is_ok(),
        "chain must verify after the full sweep"
    );
}
