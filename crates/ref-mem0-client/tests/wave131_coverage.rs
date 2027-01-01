//! Wave131 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_https_transport::{HttpsRequest, HttpsResponse, HttpsTransport, TransportError};
use ref_mem0_client::{
    organelle, organelle_with_client, ApiVersion, ListRequest, Mem0ApiKey, Mem0Client, Mem0Config,
    MemorySink, Scope, SearchRequest,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

struct StubHost;
impl HostRef for StubHost {
    fn call_organelle(
        &self,
        _c: &str,
        _t: &str,
        _codon: &str,
        _op: &str,
        _input: serde_json::Value,
    ) -> Result<serde_json::Value, OrganelleError> {
        Err(OrganelleError::new("rejected", "stub"))
    }
    fn approve_write_path(&self, _raw: &str) -> Result<std::path::PathBuf, OrganelleError> {
        Err(OrganelleError::new("rejected", "stub"))
    }
    fn approve_egress(&self, _url: &str) -> Result<(), OrganelleError> {
        Ok(())
    }
}

#[derive(Clone)]
struct StubTransport {
    sent: Arc<Mutex<Vec<HttpsRequest>>>,
    script: Arc<Mutex<Vec<(u16, String)>>>,
}
impl StubTransport {
    fn new(script: Vec<(u16, &str)>) -> Self {
        StubTransport {
            sent: Arc::new(Mutex::new(Vec::new())),
            script: Arc::new(Mutex::new(
                script
                    .into_iter()
                    .map(|(s, b)| (s, b.to_string()))
                    .collect(),
            )),
        }
    }
    fn sent_count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}
impl HttpsTransport for StubTransport {
    fn send(&self, req: &HttpsRequest) -> Result<HttpsResponse, TransportError> {
        self.sent.lock().unwrap().push(req.clone());
        let mut script = self.script.lock().unwrap();
        let (status, body) = if script.is_empty() {
            (200, "[]".to_string())
        } else {
            script.remove(0)
        };
        Ok(HttpsResponse {
            status,
            headers: vec![],
            body: body.into_bytes(),
            truncated: false,
        })
    }
}

const KEY: &str = "m0-WAVE131-FIXTURE-KEY";
fn client(script: Vec<(u16, &str)>) -> (Arc<Mem0Client<StubTransport, MemorySink>>, StubTransport) {
    let transport = StubTransport::new(script);
    let client = Arc::new(Mem0Client::new(
        Mem0Config::new("https://api.mem0.ai", ApiVersion::V1, 5_000, 1_000_000),
        Mem0ApiKey::new(KEY),
        transport.clone(),
        MemorySink::default(),
    ));
    (client, transport)
}
fn ctx() -> CallContext {
    CallContext::new("test", vec!["mem0.write".to_string()])
}
const RECORD: &str = r#"{"id":"rec-1","memory":"prefers receipts","user_id":"zack"}"#;

#[test]
fn valid_search_add_preserved_wave131() {
    let (client, transport) = client(vec![
        (200, &format!("[{RECORD}]")),
        (200, r#"[{"status":"PENDING","event_id":"ev-1"}]"#),
    ]);
    let org = organelle_with_client(client);
    let out = org
        .handle(
            &ctx(),
            &StubHost,
            "search",
            json!({"query": "receipts", "user_id": "zack"}),
        )
        .unwrap();
    assert_eq!(out["count"], 1);
    assert_eq!(out["results"][0]["id"], "rec-1");
    let out = org
        .handle(
            &ctx(),
            &StubHost,
            "add",
            json!({"messages": [{"role": "user", "content": "hi"}], "user_id": "zack"}),
        )
        .unwrap();
    assert_eq!(out["all_pending"], true);
    assert_eq!(transport.sent_count(), 2);
}

#[test]
fn unknown_and_mistyped_fields_rejected_not_dropped() {
    // Unknown/cross-op fields were ignored and a mistyped scope id
    // was silently dropped when another scope id was valid: the
    // call ran under a different scope than stated.
    let (client, transport) = client(vec![]);
    let org = organelle_with_client(client);
    for (op, input) in [
        (
            "search",
            json!({"query": "x", "user_id": "zack", "evil": 1}),
        ),
        (
            "search",
            json!({"query": "x", "user_id": 7, "agent_id": "a1"}),
        ),
        (
            "search",
            json!({"query": "x", "user_id": null, "agent_id": "a1"}),
        ),
        ("list", json!({"user_id": "zack", "query": "x"})),
        (
            "add",
            json!({"messages": [{"role": "user", "content": "hi", "evil": 1}],
                   "user_id": "zack"}),
        ),
        (
            "add",
            json!({"messages": [{"role": "user", "content": "hi"}],
                   "user_id": "zack", "metadata": ["not", "object"]}),
        ),
        ("get", json!({"memory_id": "rec-1", "user_id": "zack"})),
    ] {
        assert!(
            org.handle(&ctx(), &StubHost, op, input.clone()).is_err(),
            "{op} accepted {input}"
        );
    }
    assert_eq!(transport.sent_count(), 0, "rejected input was sent");
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let (client, transport) = client(vec![]);
    let org = organelle_with_client(client);
    let missing = org
        .handle(&ctx(), &StubHost, "search", json!({"user_id": "zack"}))
        .unwrap_err();
    let null = org
        .handle(
            &ctx(),
            &StubHost,
            "search",
            json!({"query": null, "user_id": "zack"}),
        )
        .unwrap_err();
    let mistyped = org
        .handle(
            &ctx(),
            &StubHost,
            "search",
            json!({"query": 7, "user_id": "zack"}),
        )
        .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    let e = org
        .handle(
            &ctx(),
            &StubHost,
            "add",
            json!({"messages": [{"role": "user", "content": "hi"},
                                {"role": null, "content": "yo"}],
                   "user_id": "zack"}),
        )
        .unwrap_err();
    assert!(
        e.message.contains("messages[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = org
        .handle(
            &ctx(),
            &StubHost,
            "search",
            json!({"query": "x", "user_id": "zack", "threshold": null}),
        )
        .unwrap_err();
    assert!(
        e.message.contains("threshold") && e.message.contains("null"),
        "{}",
        e.message
    );
    assert_eq!(transport.sent_count(), 0);
}

#[test]
fn manifest_schemas_closed_and_bounded() {
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"], false,
            "{} schema open: {}",
            c.op, c.input_schema
        );
        assert!(c.mutation_class.is_some(), "{} mutation undeclared", c.op);
    }
    let add = &m.contracts[0].input_schema;
    assert_eq!(
        add["properties"]["messages"]["items"]["additionalProperties"], false,
        "message items open: {add}"
    );
    assert!(
        add["properties"]["messages"]["maxItems"].is_number(),
        "messages unbounded: {add}"
    );
    let search = &m.contracts[1].input_schema;
    assert!(
        search["properties"]["threshold"]["description"]
            .as_str()
            .unwrap_or("")
            .contains("[0,1]"),
        "threshold range undeclared: {search}"
    );
    let list = &m.contracts[2].input_schema;
    assert!(
        list["properties"]["page"]["maximum"].is_number(),
        "page unbounded: {list}"
    );
}

#[test]
fn page_and_threshold_not_truncated_or_nonfinite() {
    // page was cast u64->u32: 4294967297 silently became page 1.
    // page 0 and out-of-range/non-finite thresholds were sent raw
    // (NaN serialized as JSON null).
    let (client, transport) = client(vec![]);
    let org = organelle_with_client(client.clone());
    for input in [
        json!({"user_id": "zack", "page": 4294967297u64}),
        json!({"user_id": "zack", "page": 0}),
        json!({"user_id": "zack", "page_size": 0}),
        json!({"user_id": "zack", "page": 1.5}),
    ] {
        assert!(
            org.handle(&ctx(), &StubHost, "list", input.clone())
                .is_err(),
            "list accepted {input}"
        );
    }
    for input in [
        json!({"query": "x", "user_id": "zack", "threshold": -0.5}),
        json!({"query": "x", "user_id": "zack", "threshold": 1.5}),
    ] {
        assert!(
            org.handle(&ctx(), &StubHost, "search", input.clone())
                .is_err(),
            "search accepted {input}"
        );
    }
    // Direct API: non-finite threshold / zero page refused pre-send.
    let req = SearchRequest::new("x", Scope::user("zack")).threshold(f64::NAN);
    assert!(client.search(&req).is_err(), "NaN threshold sent");
    let req = ListRequest::new(Scope::user("zack")).page(0);
    assert!(client.list(&req).is_err(), "page 0 sent");
    assert_eq!(transport.sent_count(), 0);
}

#[test]
fn server_echoed_key_redacted_from_error_and_receipt() {
    // The Http error body excerpt (and the receipt error derived
    // from it) carried the server body verbatim: a server echoing
    // the Authorization key leaked it into errors and receipts,
    // despite the header-only discipline.
    let body = format!("bad key {KEY} rejected");
    let (client, _transport) = client(vec![(401, &body)]);
    let req = SearchRequest::new("x", Scope::user("zack"));
    let e = client.search(&req).unwrap_err();
    assert!(!e.to_string().contains(KEY), "key in error: {e}");
    let receipts = client.sink().receipts();
    assert_eq!(receipts.len(), 1);
    let receipt_json = serde_json::to_string(&receipts[0]).unwrap();
    assert!(
        !receipt_json.contains(KEY),
        "key in receipt: {receipt_json}"
    );
}
