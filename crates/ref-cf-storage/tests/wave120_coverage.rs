// Wave120: ref-cf-storage 19 -> 25. Composition: 1 valid + 5 defect, 0 guard.
// Organelle-surface tests need the default `organelle` feature.
#![cfg(feature = "organelle")]

use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_cf_storage::{
    organelle_with_client, validate_read_only_sql, CfRestClient, D1Store, KvListOptions,
    KvPutOptions, KvStore, QueueStore, R2Store,
};
use ref_https_transport::{HttpsRequest, HttpsResponse, HttpsTransport, TransportError};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

struct DummyHost;
impl HostRef for DummyHost {
    fn call_organelle(
        &self,
        _caller: &str,
        _trace: &str,
        _codon: &str,
        _op: &str,
        _input: Value,
    ) -> Result<Value, OrganelleError> {
        Err(OrganelleError::failed("dummy host"))
    }
    fn approve_write_path(&self, _raw: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
    fn approve_egress(&self, _url: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::denied("dummy host"))
    }
}

#[derive(Clone)]
struct Rule {
    method: &'static str,
    path_part: &'static str,
    status: u16,
    body: Vec<u8>,
}

struct Fake {
    rules: Vec<Rule>,
    seen: Mutex<Vec<(String, String, Vec<u8>)>>,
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
    fn urls(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|(_, u, _)| u.clone())
            .collect()
    }
}
impl HttpsTransport for Fake {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        self.seen.lock().unwrap().push((
            req.method.as_str().to_string(),
            req.url.clone(),
            req.body.clone().unwrap_or_default(),
        ));
        for r in &self.rules {
            if r.method == req.method.as_str() && req.url.contains(r.path_part) {
                return Ok(HttpsResponse {
                    status: r.status,
                    headers: vec![],
                    body: r.body.clone(),
                    truncated: false,
                });
            }
        }
        Err(TransportError::Network(format!(
            "fake: no rule for {} {}",
            req.method.as_str(),
            req.url
        )))
    }
}

fn envelope_ok(result: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "success": true, "errors": [], "messages": [], "result": result
    }))
    .unwrap()
}

fn client(fake: Arc<Fake>) -> CfRestClient {
    CfRestClient::with_transport("acct-test", "test-token", fake)
}

fn call(fake: Arc<Fake>, op: &str, input: Value) -> Result<Value, OrganelleError> {
    let org = organelle_with_client(Arc::new(client(fake)));
    let ctx = CallContext::new("wave120", vec![]);
    org.handle(&ctx, &DummyHost, op, input)
}

#[test]
fn valid_semantics_preserved_wave120() {
    let fake = Fake::new(vec![
        Rule {
            method: "PUT",
            path_part: "/values/k1",
            status: 200,
            body: envelope_ok(Value::Null),
        },
        Rule {
            method: "POST",
            path_part: "/messages",
            status: 200,
            body: envelope_ok(Value::Null),
        },
        Rule {
            method: "POST",
            path_part: "/query",
            status: 200,
            body: envelope_ok(json!([{
                "success": true,
                "results": [{"n": 1}],
                "meta": {"rows_read": 1}
            }])),
        },
    ]);
    // Explicit empty value_text is a real write of "" (missing is not).
    let out = call(
        fake.clone(),
        "kv_put",
        json!({"binding": "ns1", "key": "k1", "value_text": ""}),
    )
    .unwrap();
    assert_eq!(out["ok"], json!(true));
    assert_eq!(out["bytes"], json!(0));
    // Explicit null queue body is a real JSON body (missing is not).
    let out = call(
        fake.clone(),
        "queue_send",
        json!({"binding": "q1", "body": null}),
    )
    .unwrap();
    assert_eq!(out["ok"], json!(true));
    let out = call(
        fake.clone(),
        "d1_query",
        json!({"binding": "db1", "sql": "SELECT 1 AS n", "params": []}),
    )
    .unwrap();
    assert_eq!(out["results"], json!([{"n": 1}]));
    assert_eq!(fake.count(), 3);
}

#[test]
fn defect_manifest_schemas_closed_and_required_wave120() {
    let org = organelle_with_client(Arc::new(client(Fake::new(vec![]))));
    let m = org.manifest();
    assert_eq!(m.contracts.len(), 10);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{} schema open: {}",
            c.op,
            c.input_schema
        );
    }
    let schema = |op: &str| {
        m.contracts
            .iter()
            .find(|c| c.op == op)
            .unwrap()
            .input_schema
            .clone()
    };
    // key was declared optional for ops that cannot run without it.
    for op in ["kv_get", "kv_delete", "r2_get", "r2_delete"] {
        assert_eq!(schema(op)["required"], json!(["binding", "key"]), "{op}");
    }
    // queue body was required but never declared as a property.
    assert!(schema("queue_send")["properties"].get("body").is_some());
    assert_eq!(
        schema("kv_list")["properties"]["limit"]["maximum"],
        json!(1000)
    );
    assert_eq!(
        schema("kv_put")["properties"]["expiration_ttl"]["minimum"],
        json!(60)
    );
    assert_eq!(
        schema("d1_query")["properties"]["params"]["type"],
        json!("array")
    );
}

#[test]
fn defect_missing_mistyped_fields_not_defaulted_wave120() {
    // Missing/mistyped value_text silently wrote "" (data loss); mistyped
    // params silently became []; missing queue body silently sent null.
    let fake = Fake::new(vec![]);
    for (op, input) in [
        ("kv_put", json!({"binding": "ns1", "key": "k1"})),
        (
            "kv_put",
            json!({"binding": "ns1", "key": "k1", "value_text": 7}),
        ),
        ("r2_put", json!({"binding": "b1", "key": "k1"})),
        (
            "r2_put",
            json!({"binding": "b1", "key": "k1", "value_text": null}),
        ),
        ("queue_send", json!({"binding": "q1"})),
        (
            "d1_query",
            json!({"binding": "db1", "sql": "SELECT 1", "params": "x"}),
        ),
        ("d1_query", json!({"binding": "db1", "params": []})),
        ("kv_get", json!({"binding": "ns1"})),
        ("kv_get", json!({"binding": 7, "key": "k1"})),
        ("kv_list", json!({"binding": "ns1", "prefix": 7})),
        (
            "r2_put",
            json!({"binding": "b1", "key": "k1", "value_text": "v", "content_type": 7}),
        ),
    ] {
        assert!(
            call(fake.clone(), op, input.clone()).is_err(),
            "{op} {input}"
        );
    }
    assert_eq!(fake.count(), 0, "no request may leave on invalid input");
}

#[test]
fn defect_unknown_fields_echo_and_account_encoding_wave120() {
    let fake = Fake::new(vec![Rule {
        method: "GET",
        path_part: "/values/k1",
        status: 200,
        body: b"v".to_vec(),
    }]);
    // Unknown fields were silently ignored; non-object input defaulted.
    assert!(call(
        fake.clone(),
        "kv_get",
        json!({"binding": "ns1", "key": "k1", "typo_field": 1})
    )
    .is_err());
    assert!(call(fake.clone(), "kv_get", json!(["ns1", "k1"])).is_err());
    assert_eq!(fake.count(), 0);
    // Unknown op echo was unbounded and carried bidi lookalikes raw.
    let e = call(
        fake.clone(),
        &format!("x\u{202e}{}", "y".repeat(100_000)),
        json!({}),
    )
    .unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
    assert!(!e.message.contains('\u{202e}'), "{}", e.message);
    // account_id was interpolated into the URL unencoded: a crafted id
    // reshaped the path/query. It must be percent-encoded as one segment.
    let c = CfRestClient::with_transport("a/b?x=1#frag", "tok", fake.clone());
    let _ = c.kv_get("ns1", "k1");
    let urls = fake.urls();
    let url = urls.last().unwrap();
    assert!(url.contains("/accounts/a%2Fb%3Fx%3D1%23frag/"), "{url}");
    // Empty account/token must fail before any request, not send
    // "Bearer " to a malformed URL.
    let before = fake.count();
    let c = CfRestClient::with_transport("", "", fake.clone());
    assert!(c.kv_get("ns1", "k1").is_err());
    assert_eq!(fake.count(), before);
}

#[test]
fn defect_numeric_bounds_and_unterminated_sql_wave120() {
    let fake = Fake::new(vec![]);
    // limit truncated through `as u32` (4294967297 -> 1); 0/over-max and
    // mistyped/float limit and ttl<60 silently defaulted.
    for input in [
        json!({"binding": "ns1", "limit": 0}),
        json!({"binding": "ns1", "limit": 1001}),
        json!({"binding": "ns1", "limit": 4294967297u64}),
        json!({"binding": "ns1", "limit": 1.5}),
        json!({"binding": "ns1", "limit": "10"}),
    ] {
        assert!(
            call(fake.clone(), "kv_list", input.clone()).is_err(),
            "{input}"
        );
    }
    for ttl in [json!(59), json!(0), json!(-60), json!(60.5), json!("60")] {
        assert!(
            call(
                fake.clone(),
                "kv_put",
                json!({"binding": "ns1", "key": "k", "value_text": "v", "expiration_ttl": ttl})
            )
            .is_err(),
            "ttl={ttl}"
        );
    }
    assert_eq!(fake.count(), 0);
    // Direct API options were unvalidated too.
    let c = client(fake.clone());
    assert!(c
        .kv_put(
            "ns1",
            "k",
            b"v",
            &KvPutOptions {
                expiration_ttl: Some(59),
                expiration: None
            }
        )
        .is_err());
    assert!(c
        .kv_put(
            "ns1",
            "k",
            b"v",
            &KvPutOptions {
                expiration_ttl: Some(60),
                expiration: Some(1_900_000_000)
            }
        )
        .is_err());
    assert!(c
        .kv_list(
            "ns1",
            &KvListOptions {
                prefix: None,
                limit: Some(0),
                cursor: None
            }
        )
        .is_err());
    assert!(c
        .kv_list(
            "ns1",
            &KvListOptions {
                prefix: None,
                limit: Some(1001),
                cursor: None
            }
        )
        .is_err());
    assert_eq!(fake.count(), 0);
    // Unterminated literal/comment/bracket: the stripper swallowed the
    // rest of the statement and the validator still said read-only.
    for sql in [
        "SELECT 'unterminated",
        "SELECT \"unterminated",
        "SELECT [unterminated",
        "SELECT /* unterminated",
        "SELECT 'a''",
    ] {
        assert!(validate_read_only_sql(sql).is_err(), "{sql}");
    }
    assert!(validate_read_only_sql("SELECT 'a''b' /* ok */").is_ok());
}

#[test]
fn defect_malformed_success_shapes_not_invented_wave120() {
    // kv_list: mistyped keys/cursor silently became an empty complete page.
    let fake = Fake::new(vec![Rule {
        method: "GET",
        path_part: "/keys",
        status: 200,
        body: envelope_ok(json!({"keys": "nope", "list_complete": true})),
    }]);
    assert!(client(fake)
        .kv_list("ns1", &KvListOptions::default())
        .is_err());
    let fake = Fake::new(vec![Rule {
        method: "GET",
        path_part: "/keys",
        status: 200,
        body: envelope_ok(json!({
            "keys": [{"expiration": 1}],
            "list_complete": false,
            "cursor": 7
        })),
    }]);
    assert!(client(fake)
        .kv_list("ns1", &KvListOptions::default())
        .is_err());
    // d1: empty/mistyped statement result silently became zero rows.
    for result in [
        json!([]),
        json!({"results": []}),
        json!([{"results": "nope"}]),
    ] {
        let fake = Fake::new(vec![Rule {
            method: "POST",
            path_part: "/query",
            status: 200,
            body: envelope_ok(result.clone()),
        }]);
        assert!(
            client(fake).d1_query("db1", "SELECT 1", &[]).is_err(),
            "{result}"
        );
    }
    // kv_get/r2_get: an unexpected 2xx success envelope was read as a miss.
    let fake = Fake::new(vec![Rule {
        method: "GET",
        path_part: "/values/k1",
        status: 201,
        body: envelope_ok(Value::Null),
    }]);
    assert!(client(fake).kv_get("ns1", "k1").is_err());
    let fake = Fake::new(vec![Rule {
        method: "GET",
        path_part: "/objects/k1",
        status: 201,
        body: envelope_ok(Value::Null),
    }]);
    assert!(client(fake).r2_get("b1", "k1").is_err());
    // r2_delete ignored an explicit success:false on a 200 (r2_put checked).
    let fake = Fake::new(vec![Rule {
        method: "DELETE",
        path_part: "/objects/k1",
        status: 200,
        body: serde_json::to_vec(&json!({
            "success": false,
            "errors": [{"code": 1, "message": "nope"}],
            "result": null
        }))
        .unwrap(),
    }]);
    assert!(client(fake).r2_delete("b1", "k1").is_err());
    // Server error messages were echoed unbounded with bidi raw.
    let fake = Fake::new(vec![Rule {
        method: "POST",
        path_part: "/messages",
        status: 400,
        body: serde_json::to_vec(&json!({
            "success": false,
            "errors": [{"code": 1, "message": format!("x\u{202e}{}", "y".repeat(100_000))}],
            "result": null
        }))
        .unwrap(),
    }]);
    let e = client(fake).queue_send("q1", &json!({"a": 1})).unwrap_err();
    let msg = e.to_string();
    assert!(msg.len() < 1000, "echoed {} chars", msg.len());
    assert!(!msg.contains('\u{202e}'));
}
