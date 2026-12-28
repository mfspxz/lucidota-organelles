//! NIM-296 row 21 (C1+C2), operator-gated key custody: synthetic secret
//! only; no real credential, no network (fake transport).
use ref_credential_broker::*;
use ref_https_transport::{HttpsRequest, HttpsResponse, HttpsTransport, TransportError};
use std::sync::{Arc, Mutex};

type SeenRequests = Arc<Mutex<Vec<(String, Vec<(String, String)>)>>>;
#[derive(Clone, Default)]
struct FakeTransport {
    seen: SeenRequests,
}
impl HttpsTransport for FakeTransport {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        self.seen
            .lock()
            .unwrap()
            .push((req.url.clone(), req.headers.clone()));
        Ok(HttpsResponse {
            status: 200,
            headers: vec![],
            body: b"ok".to_vec(),
            truncated: false,
        })
    }
}
fn broker() -> (
    Broker<MemoryBackend, FakeTransport>,
    FakeTransport,
    CredentialRef,
) {
    let backend = MemoryBackend::new();
    let r = CredentialRef::new("demo", "gateway").unwrap();
    backend.insert(r.clone(), "SYNTHETIC-SECRET-XYZ", Placement::BearerHeader);
    let t = FakeTransport::default();
    (Broker::new(backend, t.clone()), t, r)
}

#[test]
fn c1_r021_grant_redeem_scoped_host_secret_only_in_header() {
    let (b, t, r) = broker();
    let (handle, _) = b
        .grant(
            "caller",
            &r,
            vec!["api.example.test".into()],
            60_000,
            Some(1),
        )
        .unwrap();
    let (resp, receipt) = b
        .redeem_http(
            "caller",
            &handle.id,
            HttpsRequest::get("https://api.example.test/v1"),
        )
        .unwrap();
    assert_eq!(resp.status, 200);
    let seen = t.seen.lock().unwrap();
    assert!(seen[0]
        .1
        .iter()
        .any(|(k, v)| k == "Authorization" && v == "Bearer SYNTHETIC-SECRET-XYZ"));
    // Receipts/debug never carry the value.
    let dump = format!("{:?} {:?} {:?}", handle, receipt, b.receipts());
    assert!(!dump.contains("SYNTHETIC-SECRET-XYZ"));
    // Single use exhausted.
    assert!(matches!(
        b.redeem_http(
            "caller",
            &handle.id,
            HttpsRequest::get("https://api.example.test/v1")
        ),
        Err(BrokerError::GrantExhausted)
    ));
}

#[test]
fn c2_r021_out_of_scope_unknown_revoked_and_invalid_grants_denied() {
    let (b, t, r) = broker();
    let (handle, _) = b
        .grant(
            "caller",
            &r,
            vec!["api.example.test".into()],
            60_000,
            Some(5),
        )
        .unwrap();
    // Out-of-scope host (incl. userinfo trick) denied; secret never sent.
    for url in [
        "https://evil.test/",
        "https://api.example.test@evil.test/",
        "https://api.example.test.evil.test/",
    ] {
        assert!(
            matches!(
                b.redeem_http("caller", &handle.id, HttpsRequest::get(url)),
                Err(BrokerError::ScopeDenied(_))
            ),
            "{url}"
        );
    }
    assert!(
        t.seen.lock().unwrap().is_empty(),
        "no request sent on scope denial"
    );
    assert!(matches!(
        b.redeem_http(
            "caller",
            "grant_nope",
            HttpsRequest::get("https://api.example.test/")
        ),
        Err(BrokerError::UnknownHandle)
    ));
    b.revoke_grant("caller", &handle.id).unwrap();
    assert!(matches!(
        b.redeem_http(
            "caller",
            &handle.id,
            HttpsRequest::get("https://api.example.test/")
        ),
        Err(BrokerError::UnknownHandle)
    ));
    // Invalid grant parameters and unknown refs fail closed at mint.
    assert!(b.grant("c", &r, vec![], 1000, None).is_err());
    assert!(b.grant("c", &r, vec!["h".into()], 0, None).is_err());
    assert!(b.grant("c", &r, vec!["h".into()], 1000, Some(0)).is_err());
    let unknown = CredentialRef::new("nope", "gateway").unwrap();
    assert!(b
        .grant("c", &unknown, vec!["h".into()], 1000, None)
        .is_err());
    assert!(CredentialRef::new("bad name", "s").is_err());
    // Presentation check: exact only.
    assert!(
        b.verify_presentation("c", &r, b"SYNTHETIC-SECRET-XYZ")
            .unwrap()
            .0
    );
    assert!(
        !b.verify_presentation("c", &r, b"SYNTHETIC-SECRET-XY")
            .unwrap()
            .0
    );
    assert!(
        !b.verify_presentation("c", &r, b"synthetic-secret-xyz")
            .unwrap()
            .0
    );
}
