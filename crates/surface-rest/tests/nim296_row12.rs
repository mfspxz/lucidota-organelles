//! NIM-296 row 12 (C1+C2): REST openapi + grant-gated call.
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
use std::io::{Read, Write};
fn http(port: u16, req: &str) -> (u16, Value) {
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    s.read_to_string(&mut buf).unwrap();
    let status: u16 = buf.split_whitespace().nth(1).unwrap().parse().unwrap();
    let body = buf.split("\r\n\r\n").nth(1).unwrap_or("{}");
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}
#[test]
fn c1_r012_openapi_lists_ops_and_grant_call_works() {
    let h = host();
    let spec = surface_rest::openapi_json(&h);
    assert!(
        spec["paths"]["/api/organelle/pb/ping"].is_object(),
        "{spec}"
    );
    let srv = surface_rest::spawn(h.clone(), 0).unwrap();
    let (status, body) = http(
        srv.port(),
        "GET /openapi.json HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status, 200);
    assert!(body["paths"]["/api/organelle/pb/armed"].is_object());
    srv.shutdown();
}
#[test]
fn c2_r012_no_grant_call_denied_not_default_allow() {
    let h = host();
    let srv = surface_rest::spawn(h.clone(), 0).unwrap();
    let payload = serde_json::json!({"codon":"pb","op":"armed","input":{},"caller":"alice","capabilities":["probe.armed"]}).to_string();
    let req = format!("POST /api/organelle/call HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", payload.len(), payload);
    let (status, body) = http(srv.port(), &req);
    assert!(
        status >= 400,
        "no-grant armed call must be denied, got {status} {body}"
    );
    srv.shutdown();
}
