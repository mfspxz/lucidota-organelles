use organelle_host::{CallContext, Host};
use ref_credential_broker::{
    organelle_with_broker, Broker, CredentialBackend, CredentialRef, FileBackend, MemoryBackend,
    Placement,
};
use ref_https_transport::{HttpsRequest, HttpsResponse, HttpsTransport, TransportError};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
#[derive(Default)]
struct Recording {
    sent: Mutex<Vec<HttpsRequest>>,
}
impl HttpsTransport for Recording {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        self.sent.lock().unwrap().push(req.clone());
        Ok(HttpsResponse {
            status: 200,
            headers: vec![],
            body: b"ok".to_vec(),
            truncated: false,
        })
    }
}
fn broker() -> (Arc<Broker<MemoryBackend, Recording>>, CredentialRef) {
    let backend = MemoryBackend::new();
    let r = CredentialRef::new("fixture", "provider-api").unwrap();
    backend.insert(r.clone(), "sk-test-value", Placement::BearerHeader);
    (Arc::new(Broker::new(backend, Recording::default())), r)
}
#[test]
fn valid_grant_redeem_verify_preserved() {
    let (b, r) = broker();
    let (handle, _) = b
        .grant(
            "caller",
            &r,
            vec!["api.example.com".into()],
            60_000,
            Some(1),
        )
        .unwrap();
    assert_eq!(
        b.redeem_http(
            "caller",
            &handle.id,
            HttpsRequest::get("https://api.example.com/v1")
        )
        .unwrap()
        .0
        .status,
        200
    );
    assert!(
        b.verify_presentation("caller", &r, b"sk-test-value")
            .unwrap()
            .0
    );
}
#[test]
fn defect_ipv6_and_trailing_dot_scope_hosts() {
    let (b, r) = broker();
    let (handle, _) = b
        .grant("caller", &r, vec!["::1".into()], 60_000, None)
        .unwrap();
    assert_eq!(
        b.redeem_http("caller", &handle.id, HttpsRequest::get("http://[::1]/v1"))
            .unwrap()
            .0
            .status,
        200,
        "IPv6 scope host never matches its own URL"
    );
    let (handle, _) = b
        .grant("caller", &r, vec!["api.example.com".into()], 60_000, None)
        .unwrap();
    assert_eq!(
        b.redeem_http(
            "caller",
            &handle.id,
            HttpsRequest::get("https://api.example.com./v1")
        )
        .unwrap()
        .0
        .status,
        200,
        "trailing-dot spelling of the scoped host denied"
    );
    // A different host is still denied.
    assert!(b
        .redeem_http(
            "caller",
            &handle.id,
            HttpsRequest::get("https://other.example.com/v1")
        )
        .is_err());
}
#[test]
fn defect_direct_request_smuggling_refused() {
    let (b, r) = broker();
    for req in [
        HttpsRequest::get("https://api.example.com/").header("Host", "evil.example.com"),
        HttpsRequest::get("https://api.example.com/").header("Content-Length", "999"),
        HttpsRequest::get("https://api.example.com/").header("Transfer-Encoding", "chunked"),
        HttpsRequest::get("https://api.example.com/").header("x-a\r\nInjected", "y"),
        HttpsRequest::get("https://api.example.com/").header("x-a", "y\r\nInjected: z"),
        HttpsRequest::get("https://api.example.com/").header("bad header", "y"),
        HttpsRequest::get("https://user:pass@api.example.com/"),
        HttpsRequest::get("https://api.example.com/\u{202e}"),
        HttpsRequest::get("https://api.example.com/").timeout_ms(0),
        HttpsRequest::get("https://api.example.com/").max_bytes(0),
    ] {
        assert!(b.execute_http("caller", &r, req).is_err());
    }
    assert_eq!(
        b.receipts()
            .iter()
            .filter(|x| x.outcome.starts_with("ok"))
            .count(),
        0
    );
}
#[test]
fn defect_backend_overwrite_and_duplicate_refs() {
    let backend = MemoryBackend::new();
    let r = CredentialRef::new("fixture", "provider-api").unwrap();
    backend.insert(r.clone(), "first-value", Placement::BearerHeader);
    backend.insert(r.clone(), "second-value", Placement::BearerHeader);
    let b = Broker::new(backend, Recording::default());
    assert!(
        b.verify_presentation("caller", &r, b"first-value")
            .unwrap()
            .0
    );
    assert!(
        !b.verify_presentation("caller", &r, b"second-value")
            .unwrap()
            .0
    );
    // Duplicate file-backend refs are ambiguous, not first-wins.
    let dir = std::env::temp_dir().join(format!("cb124-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p1 = dir.join("a.txt");
    let p2 = dir.join("b.txt");
    std::fs::write(&p1, "value-one\n").unwrap();
    std::fs::write(&p2, "value-two\n").unwrap();
    let fb = FileBackend::new(vec![
        (r.clone(), p1, Placement::BearerHeader),
        (r.clone(), p2, Placement::BearerHeader),
    ]);
    assert!(
        fb.resolve(&r).is_err(),
        "duplicate refs resolved first-wins"
    );
    assert_eq!(fb.known_refs().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn defect_grants_bounded() {
    let (b, r) = broker();
    let mut minted = 0usize;
    for _ in 0..10_001 {
        if b.grant("caller", &r, vec!["api.example.com".into()], 60_000, None)
            .is_ok()
        {
            minted += 1;
        }
    }
    assert!(minted <= 10_000, "minted {minted} live grants unbounded");
}
#[test]
fn defect_organelle_schema_handler_parity() {
    let (b, _r) = broker();
    let h = Host::new();
    h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["api.example.com"]).unwrap());
    let org = organelle_with_broker(b.clone());
    let ctx = CallContext::new(
        "t",
        vec![
            "cred.broker".into(),
            "cred.grant".into(),
            "cred.verify".into(),
        ],
    );
    let call = |op: &str, input: Value| org.handle(&ctx, &*h, op, input);
    // Schema says handle minLength 8: a short handle is rejected input,
    // not an unknown-handle failure.
    let e = call("revoke", json!({"handle": "short"})).unwrap_err();
    assert_eq!(e.code, "rejected", "{}", e.message);
    // Integral float ttl is a JSON-schema integer.
    assert!(call(
        "grant",
        json!({"ref":{"name":"fixture","scope":"provider-api"},
               "scope_hosts":["api.example.com"],"ttl_secs":60.0})
    )
    .is_ok());
    // Header names must be tokens at the organelle surface too.
    assert!(call(
        "execute",
        json!({"ref":{"name":"fixture","scope":"provider-api"},
               "url":"https://api.example.com/v1","headers":{"bad@header":"x"}})
    )
    .is_err());
    // Unknown-field echo masked + truncation marked.
    let mut input = json!({"limit": 10});
    input[format!("admin\u{202e}{}", "x".repeat(200))] = json!(true);
    let e = call("receipts", input).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
