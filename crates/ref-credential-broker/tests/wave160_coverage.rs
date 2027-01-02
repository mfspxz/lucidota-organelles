//! Wave160: ref-credential-broker 27 -> 33. 1 valid + 5 defect (HOLD Jan1).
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
    let org = organelle_with_broker(b.clone());
    let ctx = CallContext::new(
        "t",
        vec![
            "cred.broker".into(),
            "cred.grant".into(),
            "cred.verify".into(),
        ],
    );
    org.handle(&ctx, &*h, op, input)
}
#[test]
fn valid_semantics_preserved_wave160() {
    let (b, r) = broker();
    assert!(
        b.verify_presentation("caller", &r, b"sk-test-value")
            .unwrap()
            .0
    );
    assert!(call(
        &b,
        "grant",
        json!({"ref":{"name":"fixture","scope":"provider-api"},
               "scope_hosts":["api.example.com"],"ttl_secs":60})
    )
    .is_ok());
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // U+2800/U+2028/U+2065/U+E0001 lookalike identities were distinct.
    for bad in ["fix\u{2800}ture", "fix\u{2028}ture", "fix\u{2065}ture"] {
        assert!(CredentialRef::new(bad, "provider-api").is_err(), "{bad:?}");
    }
    let (b, _r) = broker();
    // Header values carrying invisibles reached the transport.
    assert!(call(
        &b,
        "execute",
        json!({"ref":{"name":"fixture","scope":"provider-api"},
               "url":"https://api.example.com/v1",
               "headers":{"x-a":"v\u{2800}w"}})
    )
    .is_err());
    // Unknown-field echo masked + U+2026, value shape named.
    let mut input = json!({"limit":10});
    input[format!("admin\u{2800}{}", "x".repeat(200))] = json!(true);
    let e = call(&b, "receipts", input).unwrap_err();
    assert!(
        !e.message.contains('\u{2800}')
            && e.message.contains('\u{2026}')
            && e.message.contains("boolean"),
        "{:?}",
        e.message
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    let (b, _r) = broker();
    let m = call(&b, "verify", json!({"presented":"x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("ref") && m.contains("missing"), "{m}");
    let m = call(&b, "verify", json!({"ref":null,"presented":"x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("ref") && m.contains("null"), "{m}");
    let m = call(&b, "verify", json!({"ref":{"scope":"s"},"presented":"x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("name") && m.contains("missing"), "{m}");
    let m = call(&b, "verify", json!({"ref":{"name":null},"presented":"x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("name") && m.contains("null"), "{m}");
    let m = call(&b, "receipts", json!({"limit":null}))
        .unwrap_err()
        .message;
    assert!(m.contains("limit") && m.contains("null"), "{m}");
    let m = call(&b, "revoke", json!({})).unwrap_err().message;
    assert!(m.contains("handle") && m.contains("missing"), "{m}");
    let m = call(&b, "revoke", json!({"handle":null}))
        .unwrap_err()
        .message;
    assert!(m.contains("handle") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_core_char_caps() {
    let (b, _r) = broker();
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let m = call(&b, "receipts", v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    // Schema maxLength counts characters; handler counted bytes:
    // 5000 two-byte chars = 10000 bytes, within presented maxLength 8192.
    let presented = "é".repeat(5000);
    let out = call(
        &b,
        "verify",
        json!({"ref":{"name":"fixture","scope":"provider-api"},"presented":presented}),
    )
    .unwrap();
    assert_eq!(out["match"], json!(false));
    // body_text 600k two-byte chars within maxLength 1000000.
    assert!(call(
        &b,
        "execute",
        json!({"ref":{"name":"fixture","scope":"provider-api"},
               "url":"https://api.example.com/v1","method":"POST",
               "body_text":"é".repeat(600_000)})
    )
    .is_ok());
}
#[test]
fn defect_scope_hosts_and_handle_shapes() {
    let (b, _r) = broker();
    // scope_hosts present-null / mistyped entries named distinctly.
    let m = call(
        &b,
        "grant",
        json!({"ref":{"name":"fixture"},"scope_hosts":null,"ttl_secs":60}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("scope_hosts") && m.contains("null"), "{m}");
    let m = call(
        &b,
        "grant",
        json!({"ref":{"name":"fixture"},"scope_hosts":[42],"ttl_secs":60}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("scope_hosts") && m.contains("number"), "{m}");
    // Invisible scope host lookalike refused at grant.
    assert!(call(
        &b,
        "grant",
        json!({"ref":{"name":"fixture"},"scope_hosts":["api\u{2800}.example.com"],"ttl_secs":60})
    )
    .is_err());
    // ttl present-null named.
    let m = call(
        &b,
        "grant",
        json!({"ref":{"name":"fixture"},"scope_hosts":["api.example.com"],"ttl_secs":null}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("ttl_secs") && m.contains("null"), "{m}");
}
#[test]
fn defect_manifest_mutation_and_descriptions() {
    let (b, _r) = broker();
    let org = organelle_with_broker(b);
    let m = serde_json::to_value(org.manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert!(c.get("mutation_class").is_some_and(|v| !v.is_null()), "{c}");
        assert!(
            c["description"]
                .as_str()
                .unwrap_or("")
                .contains("invisible"),
            "{c}"
        );
    }
}
