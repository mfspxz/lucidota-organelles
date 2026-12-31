use organelle_host::{CallContext, Host};
use ref_credential_broker::{
    organelle_with_broker, Broker, CredentialRef, MemoryBackend, Placement,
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
fn call(
    b: &Arc<Broker<MemoryBackend, Recording>>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    h.set_egress_policy(organelle_host::EgressPolicy::allowlist(&["api.example.com"]).unwrap());
    organelle_with_broker(b.clone()).handle(
        &CallContext::new(
            "t",
            vec![
                "cred.broker".into(),
                "cred.grant".into(),
                "cred.verify".into(),
            ],
        ),
        &*h,
        op,
        input,
    )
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
    let (resp, _) = b
        .redeem_http(
            "caller",
            &handle.id,
            HttpsRequest::get("https://api.example.com/v1"),
        )
        .unwrap();
    assert_eq!(resp.status, 200);
    assert!(
        b.verify_presentation("caller", &r, b"sk-test-value")
            .unwrap()
            .0
    );
    assert!(!b.verify_presentation("caller", &r, b"wrong").unwrap().0);
}
#[test]
fn organelle_input_strict() {
    let (b, _r) = broker();
    let grant = json!({"ref":{"name":"fixture","scope":"provider-api"},"scope_hosts":["api.example.com"],"ttl_secs":60});
    for patch in [
        json!({"admin":true}),
        json!({"max_uses":"1"}),
        json!({"max_uses":0}),
        json!({"max_uses":4294967297u64}),
        json!({"ttl_secs":"60"}),
        json!({"ttl_secs":86401}),
        json!({"scope_hosts":["api.example.com",42]}),
        json!({"scope_hosts":"api.example.com"}),
        json!({"ref":{"name":"fixture","scope":"provider-api","extra":1}}),
        json!({"ref":{"name":42}}),
    ] {
        let mut input = grant.clone();
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        assert!(call(&b, "grant", input.clone()).is_err(), "{input}");
    }
    for input in [
        json!({"ref":{"name":"fixture"},"presented":42}),
        json!({"ref":{"name":"fixture"}}),
        json!({"limit":"10"}),
        json!({"limit":0}),
        json!({"limit":1001}),
        json!({"limit":10,"admin":true}),
    ] {
        let op = if input.get("limit").is_some()
            || input.get("admin").is_some() && input.get("ref").is_none()
        {
            "receipts"
        } else {
            "verify"
        };
        assert!(call(&b, op, input.clone()).is_err(), "{op} {input}");
    }
    for patch in [
        json!({"headers":{"x-a":42}}),
        json!({"body_text":42}),
        json!({"timeout_ms":"1000"}),
        json!({"timeout_ms":0}),
        json!({"timeout_ms":300001}),
        json!({"max_bytes":0}),
        json!({"allow_http":"yes"}),
        json!({"method":"FETCH"}),
        json!({"admin":true}),
    ] {
        let mut input = json!({"ref":{"name":"fixture","scope":"provider-api"},"url":"https://api.example.com/v1"});
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        assert!(call(&b, "execute", input.clone()).is_err(), "{input}");
    }
    let op = format!("{}\nINJECT", "x".repeat(5000));
    let e = call(&b, &op, json!({})).unwrap_err();
    assert!(e.message.len() < 200 && !e.message.contains('\n'));
}
#[test]
fn grant_scope_hosts_and_ttl_validated() {
    let (b, r) = broker();
    for hosts in [
        vec!["https://api.example.com".to_string()],
        vec!["api.example.com:443".to_string()],
        vec![" api.example.com ".to_string()],
        vec!["api.example.com.".to_string()],
        vec!["".to_string()],
        vec!["api.example.com".to_string(), "API.EXAMPLE.COM".to_string()],
        vec!["a".repeat(254)],
        (0..65).map(|i| format!("h{i}.example.com")).collect(),
    ] {
        assert!(
            b.grant("caller", &r, hosts.clone(), 60_000, None).is_err(),
            "{hosts:?}"
        );
    }
    assert!(b
        .grant(
            "caller",
            &r,
            vec!["api.example.com".into()],
            86_400_001,
            None
        )
        .is_err());
    assert!(b
        .grant("caller", &r, vec!["api.example.com".into()], u64::MAX, None)
        .is_err());
    // Wildcard remains a deliberate, explicit scope.
    assert!(b
        .grant("caller", &r, vec!["*".into()], 60_000, None)
        .is_ok());
}
#[test]
fn header_injection_and_empty_secret_refused_before_transport() {
    // Empty stored secret must never match an empty presentation.
    let backend = MemoryBackend::new();
    let r = CredentialRef::new("empty", "default").unwrap();
    backend.insert(r.clone(), "", Placement::BearerHeader);
    let b = Broker::new(backend, Recording::default());
    assert!(b.verify_presentation("caller", &r, b"").is_err());
    // CRLF in the secret value is header injection, not a credential.
    let backend = MemoryBackend::new();
    let r = CredentialRef::new("crlf", "default").unwrap();
    backend.insert(r.clone(), "value\r\nInjected: x", Placement::BearerHeader);
    let b = Broker::new(backend, Recording::default());
    assert!(b
        .execute_http("caller", &r, HttpsRequest::get("https://api.example.com/"))
        .is_err());
    assert_eq!(b.receipts().len(), 1);
    // CRLF / smuggling header names in the placement.
    for name in [
        "x-api\r\nInjected: y",
        "Content-Length",
        "Host",
        "bad header",
        "",
    ] {
        let backend = MemoryBackend::new();
        let r = CredentialRef::new("hdr", "default").unwrap();
        backend.insert(
            r.clone(),
            "value",
            Placement::CustomHeader(name.to_string()),
        );
        let b = Broker::new(backend, Recording::default());
        assert!(
            b.execute_http("caller", &r, HttpsRequest::get("https://api.example.com/"))
                .is_err(),
            "{name:?}"
        );
    }
}
#[test]
fn credential_ref_and_caller_canonical() {
    for (name, scope) in [
        ("a|b", "default"),
        ("a@b", "default"),
        ("\u{feff}fixture", "default"),
        ("fixture\u{200b}", "default"),
        ("fixture", "sco|pe"),
    ] {
        assert!(
            CredentialRef::new(name, scope).is_err(),
            "{name:?} {scope:?}"
        );
    }
    assert!(CredentialRef::new("n".repeat(257), "default").is_err());
    // Struct-literal bypass is refused at the broker boundary.
    let (b, _r) = broker();
    let forged = CredentialRef {
        name: " fixture ".into(),
        scope: "provider-api".into(),
    };
    assert!(b
        .execute_http(
            "caller",
            &forged,
            HttpsRequest::get("https://api.example.com/")
        )
        .is_err());
    // Caller identity lands in receipts: bounded, no controls.
    let (_b2, r2) = broker();
    let (b2, _) = broker();
    assert!(b2
        .verify_presentation(&"c".repeat(5000), &r2, b"x")
        .is_err());
    assert!(b2.verify_presentation("bad\ncaller", &r2, b"x").is_err());
}
#[test]
fn receipts_bounded_latest_retained() {
    let (b, r) = broker();
    for _ in 0..10_050 {
        let _ = b.verify_presentation("caller", &r, b"wrong");
    }
    let receipts = b.receipts();
    assert!(receipts.len() <= 10_000, "{}", receipts.len());
    assert_eq!(receipts.last().unwrap().outcome, "no_match");
}
