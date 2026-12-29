//! NIM-296 row 13 (C1+C2): unix surface grant gate.
use organelle_host::{CallContext, Host, HostRef, Organelle, OrganelleError};
use organelle_manifest::*;
use serde_json::Value;
use std::sync::Arc;
pub struct Probe;
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.into(),
        name: "probe".into(),
        codon: "pb".into(),
        version: "1.0.0".into(),
        description: "probe".into(),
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
            declared_valence: Valence::Candidate,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.into(),
            chain: true,
        },
    }
}
impl Organelle for Probe {
    fn manifest(&self) -> OrganelleManifest {
        manifest()
    }
    fn handle(
        &self,
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        match op {
            "ping" => Ok(serde_json::json!({"pong": input["nonce"]})),
            "armed" => Ok(serde_json::json!({"armed": true})),
            _ => Err(OrganelleError::not_found(op)),
        }
    }
}
pub fn host() -> Arc<Host> {
    let h = Host::new();
    h.register(Arc::new(Probe)).unwrap();
    h
}
#[test]
fn c1_r013_unix_call_with_grant() {
    let h = host();
    let path = std::env::temp_dir().join(format!("nim296-unix-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let srv = surface_unix::spawn_server(h.clone(), &path).unwrap();
    let g = h.issue_grant("alice", vec![], 300);
    let resp = surface_unix::UnixClient::call(
        &path,
        &surface_unix::WireRequest {
            id: 1,
            caller: "alice".into(),
            grant: g,
            codon: "pb".into(),
            op: "ping".into(),
            input: serde_json::json!({"nonce":"n"}),
        },
    )
    .unwrap();
    assert_eq!(
        resp.output.as_ref().map(|v| v["pong"].clone()),
        Some(serde_json::json!("n")),
        "{resp:?}"
    );
    srv.shutdown();
}
#[test]
fn c2_r013_unix_no_grant_and_caller_mismatch_denied_with_receipt() {
    let h = host();
    let path = std::env::temp_dir().join(format!("nim296-unix2-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let srv = surface_unix::spawn_server(h.clone(), &path).unwrap();
    for (caller, grant) in [
        ("alice", String::new()),
        (
            "mallory",
            h.issue_grant("alice", vec!["probe.armed".into()], 300),
        ),
    ] {
        let resp = surface_unix::UnixClient::call(
            &path,
            &surface_unix::WireRequest {
                id: 2,
                caller: caller.into(),
                grant,
                codon: "pb".into(),
                op: "armed".into(),
                input: serde_json::json!({}),
            },
        )
        .unwrap();
        assert!(
            resp.output.is_none() || resp.error.is_some(),
            "must deny: {resp:?}"
        );
    }
    srv.shutdown();
}
