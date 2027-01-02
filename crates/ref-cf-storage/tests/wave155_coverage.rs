//! Wave155 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
//! Credential-bearing, client-injected crate: no CLI surface invented;
//! shared checklist adapted to the organelle trait surface.
#![cfg(feature = "organelle")]
use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_cf_storage::{organelle_with_client, validate_read_only_sql, CfRestClient, KvStore};
use ref_https_transport::{HttpsRequest, HttpsResponse, HttpsTransport, TransportError};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
struct DummyHost;
impl HostRef for DummyHost {
    fn call_organelle(
        &self,
        _c: &str,
        _t: &str,
        _codon: &str,
        _op: &str,
        _i: Value,
    ) -> Result<Value, OrganelleError> {
        Err(OrganelleError::failed("dummy host"))
    }
    fn approve_write_path(&self, _r: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
    fn approve_egress(&self, _u: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
}
#[derive(Clone)]
struct Rule {
    method: &'static str,
    path_part: &'static str,
    status: u16,
    body: Vec<u8>,
    truncated: bool,
}
struct Fake {
    rules: Vec<Rule>,
    seen: Mutex<Vec<String>>,
}
impl Fake {
    fn new(rules: Vec<Rule>) -> Arc<Self> {
        Arc::new(Fake {
            rules,
            seen: Mutex::new(vec![]),
        })
    }
    fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}
impl HttpsTransport for Fake {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        self.seen.lock().unwrap().push(req.url.clone());
        for r in &self.rules {
            if r.method == req.method.as_str() && req.url.contains(r.path_part) {
                return Ok(HttpsResponse {
                    status: r.status,
                    headers: vec![],
                    body: r.body.clone(),
                    truncated: r.truncated,
                });
            }
        }
        Err(TransportError::Network(format!(
            "fake: no rule for {}",
            req.url
        )))
    }
}
fn envelope_ok(result: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"success":true,"errors":[],"messages":[],"result":result})).unwrap()
}
fn client(fake: Arc<Fake>) -> CfRestClient {
    CfRestClient::with_transport("acct-test", "test-token", fake)
}
fn call(fake: Arc<Fake>, op: &str, input: Value) -> Result<Value, OrganelleError> {
    let org = organelle_with_client(Arc::new(client(fake)));
    org.handle(&CallContext::new("wave155", vec![]), &DummyHost, op, input)
}
fn msg(fake: Arc<Fake>, op: &str, input: Value) -> String {
    call(fake, op, input).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn kv_rule(truncated: bool) -> Rule {
    Rule {
        method: "GET",
        path_part: "/values/k1",
        status: 200,
        body: b"v".to_vec(),
        truncated,
    }
}
#[test]
fn valid_semantics_preserved_wave155() {
    let fake = Fake::new(vec![
        kv_rule(false),
        Rule {
            method: "POST",
            path_part: "/messages",
            status: 200,
            body: envelope_ok(Value::Null),
            truncated: false,
        },
    ]);
    let v = call(fake.clone(), "kv_get", json!({"binding":"ns1","key":"k1"})).unwrap();
    assert_eq!(v["found"], json!(true));
    assert_eq!(v["value_text"], json!("v"));
    // Explicit null queue body is a real body (pinned wave120).
    assert!(call(
        fake.clone(),
        "queue_send",
        json!({"binding":"q1","body":null})
    )
    .is_ok());
    assert!(validate_read_only_sql("SELECT 1").is_ok());
    assert_eq!(fake.count(), 2);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let fake = Fake::new(vec![]);
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let m = msg(fake.clone(), &bad, json!({}));
    assert!(
        !m.contains('\u{e0100}') && !m.contains('\u{3164}') && !m.contains('\u{2800}'),
        "leaked {m:?}"
    );
    assert!(m.contains('\u{2026}') && m.contains("unknown op"), "{m}");
    let m = msg(
        fake.clone(),
        "kv_get",
        json!({"binding":"ns1","key":"k1","bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    // Binding is an identity: extended invisibles / padding rejected
    // before any request leaves.
    for b in ["ns\u{e0100}", "ns\u{3164}", " ns1", "ns1 "] {
        has(
            &msg(fake.clone(), "kv_get", json!({"binding":b,"key":"k1"})),
            "binding",
            "invisible",
        );
    }
    has(
        &msg(
            fake.clone(),
            "r2_put",
            json!({"binding":"b1","key":"k1","value_text":"v","content_type":"text/\u{2800}"}),
        ),
        "content_type",
        "invisible",
    );
    assert_eq!(fake.count(), 0);
}
#[test]
fn missing_null_mistyped_distinct() {
    let fake = Fake::new(vec![]);
    has(
        &msg(fake.clone(), "kv_get", json!({"key":"k1"})),
        "binding",
        "missing",
    );
    has(
        &msg(fake.clone(), "kv_get", json!({"binding":null,"key":"k1"})),
        "binding",
        "null",
    );
    has(
        &msg(fake.clone(), "kv_get", json!({"binding":7,"key":"k1"})),
        "binding",
        "number",
    );
    has(
        &msg(fake.clone(), "kv_get", json!({"binding":"ns1"})),
        "key",
        "missing",
    );
    has(
        &msg(fake.clone(), "kv_get", json!({"binding":"ns1","key":null})),
        "key",
        "null",
    );
    has(
        &msg(fake.clone(), "kv_put", json!({"binding":"ns1","key":"k1"})),
        "value_text",
        "missing",
    );
    has(
        &msg(
            fake.clone(),
            "kv_put",
            json!({"binding":"ns1","key":"k1","value_text":null}),
        ),
        "value_text",
        "null",
    );
    has(
        &msg(
            fake.clone(),
            "d1_query",
            json!({"binding":"db1","sql":"SELECT 1","params":"x"}),
        ),
        "params",
        "string",
    );
    has(
        &msg(
            fake.clone(),
            "kv_list",
            json!({"binding":"ns1","limit":"10"}),
        ),
        "limit",
        "string",
    );
    has(
        &msg(
            fake.clone(),
            "kv_list",
            json!({"binding":"ns1","prefix":null}),
        ),
        "prefix",
        "null",
    );
    has(
        &msg(fake.clone(), "queue_send", json!({"binding":"q1"})),
        "body",
        "missing",
    );
    assert_eq!(fake.count(), 0);
}
#[test]
fn non_object_and_core_truncated_response_refused() {
    let fake = Fake::new(vec![]);
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = msg(fake.clone(), "kv_get", v);
        assert!(m.contains("object") && m.contains(word), "{word}: {m}");
    }
    // A body cut at max_bytes was presented as the complete KV/R2 value:
    // round_trip discarded the transport's truncated flag.
    let fake = Fake::new(vec![kv_rule(true)]);
    let e = client(fake).kv_get("ns1", "k1").unwrap_err();
    assert!(e.to_string().contains("truncated"), "{e}");
    let fake = Fake::new(vec![Rule {
        method: "GET",
        path_part: "/objects/k1",
        status: 200,
        body: b"partial".to_vec(),
        truncated: true,
    }]);
    let e = call(fake, "r2_get", json!({"binding":"b1","key":"k1"})).unwrap_err();
    assert!(e.message.contains("truncated"), "{}", e.message);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let org = organelle_with_client(Arc::new(client(Fake::new(vec![]))));
    let m = serde_json::to_value(org.manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let want =
            if ["kv_get", "kv_list", "d1_query", "r2_get"].contains(&c["op"].as_str().unwrap()) {
                "read_only"
            } else {
                "write"
            };
        assert_eq!(c["mutation_class"], json!(want), "{c}");
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{c}"
        );
    }
    let s = m.to_string();
    for needle in ["truncated", "invisible", "missing"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn config_identity_declared() {
    // Padded / whitespace / extended-invisible account identity was
    // percent-encoded and sent; it is refused before any request now.
    for acct in [" acct", "acct ", "ac ct", "acct\u{e0100}", "acct\u{3164}"] {
        let fake = Fake::new(vec![kv_rule(false)]);
        let c = CfRestClient::with_transport(acct, "tok", fake.clone());
        let e = c.kv_get("ns1", "k1").unwrap_err();
        assert!(e.to_string().contains("account_id"), "{acct:?}: {e}");
        assert!(e.to_string().contains("invisible"), "{acct:?}: {e}");
        assert_eq!(fake.count(), 0);
    }
    let fake = Fake::new(vec![kv_rule(false)]);
    let c = CfRestClient::with_transport("acct", "tok\u{2800}", fake.clone());
    assert!(c.kv_get("ns1", "k1").is_err());
    assert_eq!(fake.count(), 0);
}
