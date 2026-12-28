//! NIM-296 row 11 (C1+C2): MCP scoped discovery + grant-only authority.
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
fn c1_r011_tools_list_scoped_by_grant_caps() {
    let h = host();
    let tools = surface_mcp::generate_tools(&h);
    assert!(tools.iter().any(|t| t.name.ends_with(".ping")));
    let g = h.issue_grant("alice", vec![], 300);
    let msg =
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"grant":g}});
    let out = surface_mcp::dispatch(&h, &tools, &msg).unwrap();
    let names: Vec<&str> = out["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.iter().any(|n| n.ends_with(".ping")), "{names:?}");
    assert!(
        !names.iter().any(|n| n.ends_with(".armed")),
        "armed hidden without cap: {names:?}"
    );
    let g2 = h.issue_grant("alice", vec!["probe.armed".into()], 300);
    let msg =
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{"grant":g2}});
    let out = surface_mcp::dispatch(&h, &tools, &msg).unwrap();
    let names: Vec<&str> = out["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.iter().any(|n| n.ends_with(".armed")), "{names:?}");
}
#[test]
fn c2_r011_no_grant_and_forged_grant_and_claimed_caps_refused() {
    let h = host();
    let tools = surface_mcp::generate_tools(&h);
    for params in [serde_json::json!({}), serde_json::json!({"grant":"forged"})] {
        let msg = serde_json::json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":params});
        let out = surface_mcp::dispatch(&h, &tools, &msg).unwrap();
        assert!(
            out.get("error").is_some(),
            "tools/list without valid grant: {out}"
        );
    }
    // Claimed capabilities in arguments do not arm a cap-less grant.
    let g = h.issue_grant("alice", vec![], 300);
    let armed = tools
        .iter()
        .find(|t| t.name.ends_with(".armed"))
        .unwrap()
        .name
        .clone();
    let msg = serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
        "params":{"name":armed,"arguments":{"grant":g,"caller":"alice","capabilities":["probe.armed"]}}});
    let out = surface_mcp::dispatch(&h, &tools, &msg).unwrap();
    let s = out.to_string();
    assert!(
        !s.contains("\"armed\":true"),
        "claimed caps must not arm: {out}"
    );
}
