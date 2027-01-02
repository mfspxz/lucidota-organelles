//! canon as an organelle (Tier A native migration).
//!
//! One organelle (`ca`), six ops over the Canonical Engineering Authority:
//!   verify    — open all four stores, verify every hash chain (fail-closed)
//!   get       — find a record by id across all kinds
//!   search    — BM25 over SEARCH_FIELDS (mirrors main.rs cmd_search doc-building;
//!               the ranker is the shared `bm25` module, moved into the lib)
//!   active    — id-sorted active records of one kind
//!   add       — fail-closed append (validate_new + dup-id guard + chain + lock)
//!   snapshot  — full verified snapshot
//!
//! Execution personality: fs read-write on the canon store dir
//! ($CANON_DIR else default) — `add` takes the file lock via store::append.
//! No network, no secrets. Stateless: suspend = no-op, kill = drop.
//! Envelope: 1 cpu / 256 MB / 30 s.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MANIFEST_SCHEMA_VERSION, MutationClass, OrganelleManifest,
    RECEIPT_ALGORITHM, ReceiptPolicy, Transport, Valence,
};
use serde_json::{Map, Value};
use std::sync::Arc;

use crate::store::StoreError;
use crate::{api::Canon, bm25, context, deploy, store};

/// Mirrors main.rs SEARCH_FIELDS (the fields `canon search` matches).
const SEARCH_FIELDS: &[&str] = &[
    "id",
    "text",
    "statement",
    "title",
    "subject",
    "decision",
    "from",
    "to",
    "reason",
];

fn strf(e: &Map<String, Value>, k: &str) -> String {
    e.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn is_invisible_format(c: char) -> bool {
    // Wave160: full extended set masked in echoes, refused in identities.
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible_format(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
fn shape(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn rejected(m: String) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
/// Wave160: unknown fields refused per op; non-object input names its
/// shape; validation runs before any store is opened.
fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input.as_object().ok_or_else(|| {
        rejected(format!(
            "{what} input must be an object, got {}",
            shape(input)
        ))
    })?;
    for (k, v) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(rejected(format!(
                "unknown field {:?} in {what} input (value: {})",
                bounded(k),
                shape(v)
            )));
        }
    }
    Ok(())
}
fn str_in(v: &Value, key: &str) -> Result<String, OrganelleError> {
    // Wave160: missing/null/mistyped distinct; identities canonical.
    match v.get(key) {
        None => Err(rejected(format!("{key} missing (required)"))),
        Some(Value::Null) => Err(rejected(format!("{key} must not be null"))),
        Some(x) => {
            let s = x
                .as_str()
                .ok_or_else(|| rejected(format!("{key} must be a string, got {}", shape(x))))?;
            if s.trim().is_empty()
                || s.trim() != s
                || s.chars().count() > 100_000
                || s.chars().any(|c| c.is_control() || is_invisible_format(c))
            {
                return Err(rejected(format!(
                    "{key} must be canonical, non-blank, no invisible/control"
                )));
            }
            Ok(s.to_string())
        }
    }
}

fn store_err(e: StoreError) -> OrganelleError {
    OrganelleError::failed(format!("canon store: {e:?}"))
}

fn open_canon() -> Result<Canon, OrganelleError> {
    Canon::open().map_err(store_err)
}

fn contract(op: &str, description: &str, schema: Value) -> Contract {
    Contract {
        op: op.to_string(),
        description: format!("{description}; strict invisible/missing-null-mistyped handling"),
        input_schema: schema,
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

fn contract_gated(op: &str, description: &str, schema: Value, cap: &str) -> Contract {
    Contract {
        op: op.to_string(),
        description: format!("{description}; strict invisible/missing-null-mistyped handling"),
        input_schema: schema,
        mutation_class: Some(MutationClass::Write),
        required_capability: Some(cap.to_string()),
    }
}

fn obj_schema(props: Value, required: &[&str]) -> Value {
    serde_json::json!({ "type": "object", "additionalProperties": false, "properties": props, "required": required })
}

fn kind_schema() -> Value {
    serde_json::json!({"type": "string", "enum": ["constitution", "contracts", "decisions", "supersessions"]})
}

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "canon".to_string(),
        codon: "cn".to_string(),
        version: "0.1.0".to_string(),
        description: "Canonical Engineering Authority: four hash-chained stores, chain-verified reads, BM25 search, fail-closed writes".to_string(),
        contracts: vec![
            contract("verify", "open all four stores, verify every hash chain, return heads + counts",
                obj_schema(serde_json::json!({}), &[])),
            contract("get", "find a record by id across all four stores",
                obj_schema(serde_json::json!({"id": {"type": "string"}}), &["id"])),
            contract("search", "BM25 search across all stores",
                obj_schema(serde_json::json!({"query": {"type": "string"}, "top_n": {"type": "integer", "minimum": 1, "maximum": 1000}}), &["query"])),
            contract("active", "id-sorted active (non-superseded) records of one kind",
                obj_schema(serde_json::json!({"kind": kind_schema()}), &["kind"])),
            contract_gated("add", "fail-closed append: validate_new + dup-id guard + chain + file lock",
                obj_schema(serde_json::json!({"kind": kind_schema(), "entry": {"type": "object"}}), &["kind", "entry"]),
                "cn.write"),
            contract("snapshot", "full verified snapshot of all four stores",
                obj_schema(serde_json::json!({}), &[])),
            contract("context_receipt", "deterministic engineering context receipt (context::build; reads stores, git HEAD and PL state if present, degrades honestly)",
                obj_schema(serde_json::json!({"project": {"type": "string"}}), &["project"])),
            contract_gated("deploy_issue", "issue signed deployment identity manifest (deploy::issue_manifest; TEST-KEY stamp preserved, key read from caller-supplied key_path file, production custody remains operator-gated)",
                obj_schema(serde_json::json!({"operator_name": {"type": "string"}, "key_path": {"type": "string"}}), &["operator_name", "key_path"]),
                "cn.deploy"),
            contract("deploy_verify", "verify deployment identity manifest against local canon state (deploy::verify_manifest; MATCH/MISMATCH/UNKNOWN)",
                obj_schema(serde_json::json!({"manifest": {"type": "string"}}), &["manifest"])),
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
    }
}

pub struct CanonOrganelle {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    deploy::prewarm_binary_hash();
    Arc::new(CanonOrganelle {
        manifest: manifest(),
    })
}

impl Organelle for CanonOrganelle {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        match op {
            "verify" => {
                check_fields(&input, &[], "verify")?;
                let c = open_canon()?;
                let mut counts = serde_json::Map::new();
                for (kind, _) in store::KINDS {
                    let n = store::read_strict(kind).map_err(store_err)?.len();
                    counts.insert(kind.to_string(), Value::from(n as u64));
                }
                Ok(serde_json::json!({"verified": true, "heads": c.heads(), "counts": counts}))
            }
            "get" => {
                check_fields(&input, &["id"], "get")?;
                let id = str_in(&input, "id")?;
                let c = open_canon()?;
                match c.by_id(&id) {
                    Some((kind, rec)) => {
                        Ok(serde_json::json!({"found": true, "kind": kind, "record": rec}))
                    }
                    None => Ok(serde_json::json!({"found": false, "id": id})),
                }
            }
            "search" => {
                check_fields(&input, &["query", "top_n"], "search")?;
                let query = str_in(&input, "query")?;
                // Wave160: mistyped/out-of-range top_n refused, not 10.
                let top_n = match input.get("top_n") {
                    None => 10usize,
                    Some(Value::Null) => return Err(rejected("top_n must not be null".into())),
                    Some(v) => {
                        let n = v
                            .as_u64()
                            .or_else(|| {
                                v.as_f64()
                                    .filter(|f| f.is_finite() && f.fract() == 0.0 && *f >= 0.0)
                                    .map(|f| f as u64)
                            })
                            .ok_or_else(|| {
                                rejected(format!("top_n must be an integer, got {}", shape(v)))
                            })?;
                        if !(1..=1000).contains(&n) {
                            return Err(rejected("top_n must be 1..=1000".into()));
                        }
                        n as usize
                    }
                };
                let mut docs: Vec<(String, Map<String, Value>, Vec<String>)> = Vec::new();
                for (kind, _) in store::KINDS {
                    for e in store::read_strict(kind).map_err(store_err)? {
                        let text = SEARCH_FIELDS
                            .iter()
                            .map(|k| strf(&e, k))
                            .collect::<Vec<_>>()
                            .join(" ");
                        docs.push((kind.to_string(), e, bm25::tokenize(&text)));
                    }
                }
                let token_docs: Vec<Vec<String>> = docs.iter().map(|(_, _, t)| t.clone()).collect();
                let ranked = bm25::rank(&query, &token_docs);
                let hits: Vec<Value> = ranked.into_iter().take(top_n).map(|(idx, score)| {
                    let (kind, e, _) = &docs[idx];
                    serde_json::json!({"kind": kind, "id": strf(e, "id"), "score": score, "record": e})
                }).collect();
                Ok(serde_json::json!({"query": query, "hits": hits}))
            }
            "active" => {
                check_fields(&input, &["kind"], "active")?;
                let kind = str_in(&input, "kind")?;
                if !store::KINDS.iter().any(|(k, _)| *k == kind) {
                    return Err(rejected(format!("unknown kind {:?}", bounded(&kind))));
                }
                let c = open_canon()?;
                let recs: Vec<&Map<String, Value>> = c.active(&kind);
                Ok(
                    serde_json::to_value(recs)
                        .map_err(|e| OrganelleError::failed(e.to_string()))?,
                )
            }
            "add" => {
                check_fields(&input, &["kind", "entry"], "add")?;
                let kind = str_in(&input, "kind")?;
                let entry = match input.get("entry") {
                    None => return Err(rejected("entry missing (required)".into())),
                    Some(Value::Null) => return Err(rejected("entry must not be null".into())),
                    Some(v) => v.as_object().cloned().ok_or_else(|| {
                        rejected(format!("entry must be an object, got {}", shape(v)))
                    })?,
                };
                store::append(&kind, entry).map_err(store_err)?;
                Ok(serde_json::json!({"appended": true, "kind": kind}))
            }
            "snapshot" => {
                check_fields(&input, &[], "snapshot")?;
                let c = open_canon()?;
                c.snapshot().map_err(store_err)
            }
            "context_receipt" => {
                check_fields(&input, &["project"], "context_receipt")?;
                let project = str_in(&input, "project")?;
                let r = context::build(&project).map_err(store_err)?;
                Ok(serde_json::json!({"project": project, "context_hash": r.hash, "body": r.body}))
            }
            "deploy_issue" => {
                check_fields(&input, &["operator_name", "key_path"], "deploy_issue")?;
                let operator_name = str_in(&input, "operator_name")?;
                let key_path = str_in(&input, "key_path")?;
                let key = deploy::load_signing_key(&key_path)
                    .map_err(|e| OrganelleError::failed(format!("deploy key: {e}")))?;
                let manifest = deploy::issue_manifest(&operator_name, &key)
                    .map_err(|e| OrganelleError::failed(format!("deploy issue: {e}")))?;
                Ok(serde_json::json!({"manifest": manifest, "key_class": deploy::KEY_CLASS_TEST}))
            }
            "deploy_verify" => {
                check_fields(&input, &["manifest"], "deploy_verify")?;
                // Manifest text is data: only missing/null/mistyped gate.
                let manifest = match input.get("manifest") {
                    None => return Err(rejected("manifest missing (required)".into())),
                    Some(Value::Null) => return Err(rejected("manifest must not be null".into())),
                    Some(v) => v
                        .as_str()
                        .ok_or_else(|| {
                            rejected(format!("manifest must be a string, got {}", shape(v)))
                        })?
                        .to_string(),
                };
                let report = deploy::verify_manifest(&manifest);
                let verdict = match report.verdict {
                    deploy::Verdict::Match => "MATCH",
                    deploy::Verdict::Mismatch => "MISMATCH",
                    deploy::Verdict::Unknown => "UNKNOWN",
                };
                Ok(serde_json::json!({"verdict": verdict, "detail": report.detail}))
            }
            _ => Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;
    use organelle_manifest::validate_manifest_json;
    use std::sync::OnceLock;

    static TEST_DIR: OnceLock<tempfile::TempDir> = OnceLock::new();

    fn use_test_store() {
        let dir = TEST_DIR.get_or_init(|| tempfile::tempdir().expect("tempdir"));
        // SAFETY: tests in this module run in one thread context for env setup;
        // the dir is initialized once before any canon call.
        unsafe { std::env::set_var("CANON_DIR", dir.path()) };
    }

    fn manifest_json() -> Value {
        let txt = include_str!("../organelles/canon.manifest.json");
        serde_json::from_str(txt).expect("manifest JSON parses")
    }

    #[test]
    fn static_manifest_validates() {
        let m = validate_manifest_json(&manifest_json()).expect("static manifest must validate");
        assert_eq!(m.name, "canon");
        assert_eq!(m.codon, "cn");
    }

    #[test]
    fn rust_manifest_matches_static_json() {
        let from_rust = serde_json::to_value(manifest()).unwrap();
        assert_eq!(
            from_rust,
            manifest_json(),
            "Rust manifest() and organelles/*.json must agree"
        );
    }

    #[test]
    fn registers_and_serves_through_host_with_receipts() {
        use_test_store();
        let host = Host::new();
        host.register(organelle())
            .expect("registration must succeed");
        let ctx = CallContext::new("cn-test", vec!["cn.write".to_string()]);

        // verify against an empty store: chains trivially hold
        let v = host
            .call(&ctx, "cn", "verify", serde_json::json!({}))
            .expect("verify");
        assert_eq!(v.output["verified"], true);

        // fail-closed write then read-back (real store::append path, schema-2 valid)
        let entry = serde_json::json!({
            "kind": "decision", "id": "TEST-1",
            "question": "does the organelle serve", "decision": "yes",
            "alternatives": ["no"], "reason": "tests green",
            "evidence": ["cargo test"], "status": "active",
        });
        // If validation rejects, the test surfaces the real schema demand.
        let add_res = host.call(
            &ctx,
            "cn",
            "add",
            serde_json::json!({"kind": "decisions", "entry": entry}),
        );
        match add_res {
            Ok(r) => {
                assert_eq!(r.output["appended"], true);
                let g = host
                    .call(&ctx, "cn", "get", serde_json::json!({"id": "TEST-1"}))
                    .expect("get");
                assert_eq!(g.output["found"], true);
                assert_eq!(g.output["kind"], "decisions");
                let s = host
                    .call(&ctx, "cn", "search", serde_json::json!({"query": "green"}))
                    .expect("search");
                assert!(s.output["hits"].as_array().unwrap().len() >= 1);
            }
            Err(e) => {
                // schema-2 validation is strict; record the real demand, don't fake it
                panic!("add rejected by real validation: {e}");
            }
        }

        // unknown id -> clean miss, still receipted
        let miss = host
            .call(&ctx, "cn", "get", serde_json::json!({"id": "NOPE"}))
            .expect("miss");
        assert_eq!(miss.output["found"], false);

        // context_receipt: deterministic body+hash over the test store
        let cr = host
            .call(
                &ctx,
                "cn",
                "context_receipt",
                serde_json::json!({"project": "wave5-test"}),
            )
            .expect("context_receipt");
        assert_eq!(cr.output["context_hash"].as_str().unwrap().len(), 64);
        assert!(cr.output["body"].as_str().unwrap().contains("wave5-test"));

        // deploy_issue/verify roundtrip with an ephemeral TEST key file
        let key_path = TEST_DIR.get().unwrap().path().join("deploy-test.key");
        std::fs::write(&key_path, "11".repeat(32)).unwrap();
        let ctx2 = CallContext::new(
            "cn-test",
            vec!["cn.write".to_string(), "cn.deploy".to_string()],
        );
        let issued = host.call(&ctx2, "cn", "deploy_issue",
            serde_json::json!({"operator_name": "wave5-test", "key_path": key_path.to_str().unwrap()}))
            .expect("deploy_issue");
        let manifest = issued.output["manifest"].as_str().unwrap().to_string();
        assert!(manifest.contains("TEST-KEY"), "TEST-KEY stamp preserved");
        let verified = host
            .call(
                &ctx,
                "cn",
                "deploy_verify",
                serde_json::json!({"manifest": manifest}),
            )
            .expect("deploy_verify");
        assert_eq!(
            verified.output["verdict"], "MATCH",
            "{:?}",
            verified.output["detail"]
        );
        // tampered manifest must not MATCH
        let bad = host
            .call(
                &ctx,
                "cn",
                "deploy_verify",
                serde_json::json!({"manifest": "{\"signature\":\"00\",\"public_key\":\"00\"}"}),
            )
            .expect("deploy_verify bad");
        assert_eq!(bad.output["verdict"], "UNKNOWN");

        let n = host.verify_chain().expect("receipt chain must verify");
        assert!(n >= 5, "expected >=5 receipts, got {n}");
    }
}
