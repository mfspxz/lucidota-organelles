//! Membrane adapter (codon `fv`) over vendored fabric-verify
//! (registry row 54): DSSE/in-toto parse (signatures recorded
//! present/absent, NOT verified — same honesty as the library),
//! requirement coverage, test-output normalization, credential
//! redaction. The bounded-exec module (subprocess) and artifact
//! file store are deliberately NOT exposed.
use crate::{
    attest::{parse_dsse_envelope, parse_statement, statement_digest},
    coverage::{CoverageReport, PredicateOutcome},
    normalize::normalize,
    redact::Redactor,
};
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
fn capped_text(input: &Value, k: &str) -> Result<String, OrganelleError> {
    let s = input[k]
        .as_str()
        .ok_or_else(|| err(format!("{k} required")))?;
    if s.len() > 262_144 {
        return Err(err(format!("{k} capped at 256KiB")));
    }
    Ok(s.to_string())
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "parse_statement" => {
            let text = capped_text(input, "json")?;
            let stmt = parse_statement(text.as_bytes()).map_err(|e| err(e.to_string()))?;
            Ok(
                json!({"statement_type": stmt.statement_type, "predicate_type": stmt.predicate_type,
                "subjects": stmt.subjects.iter().map(|s| json!({"name": s.name, "digest": s.digest})).collect::<Vec<_>>(),
                "statement_digest": statement_digest(&stmt), "signatures_verified": false}),
            )
        }
        "parse_dsse" => {
            let text = capped_text(input, "json")?;
            let env = parse_dsse_envelope(text.as_bytes()).map_err(|e| err(e.to_string()))?;
            let stmt = parse_statement(&env.payload).map_err(|e| err(e.to_string()))?;
            Ok(
                json!({"payload_type": env.payload_type, "key_ids": env.key_ids,
                "payload_bytes": env.payload.len(), "predicate_type": stmt.predicate_type,
                "subjects": stmt.subjects.len(), "signatures_verified": false}),
            )
        }
        "coverage" => {
            let reqs: Vec<String> = serde_json::from_value(input["requirement_ids"].clone())
                .map_err(|e| err(format!("requirement_ids: {e}")))?;
            let outcomes: Vec<PredicateOutcome> = serde_json::from_value(input["outcomes"].clone())
                .map_err(|e| err(format!("outcomes: {e}")))?;
            if reqs.len() > 512 || outcomes.len() > 4096 {
                return Err(err("coverage input capped"));
            }
            let report =
                CoverageReport::compute(&reqs, &outcomes).map_err(|e| err(e.to_string()))?;
            Ok(serde_json::to_value(&report).map_err(|e| err(e.to_string()))?)
        }
        "normalize" => {
            let text = capped_text(input, "text")?;
            Ok(serde_json::to_value(normalize(&text)).map_err(|e| err(e.to_string()))?)
        }
        "redact" => {
            let text = capped_text(input, "text")?;
            let out = Redactor::with_credential_defaults()
                .map_err(|e| err(e.to_string()))?
                .redact(&text);
            Ok(
                json!({"redacted": out.redacted, "log": serde_json::to_value(&out.log).map_err(|e| err(e.to_string()))?}),
            )
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}
fn contract(op: &str, d: &str) -> Contract {
    Contract {
        op: op.into(),
        description: d.into(),
        input_schema: json!({"type":"object"}),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest { schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "fabric-verify".to_string(), codon: "fv".to_string(), version: "0.1.0".to_string(),
        description: "fabric-verify DSSE/in-toto parse (signatures NOT verified), coverage, normalize, redact (registry row 54); subprocess exec not exposed".to_string(),
        contracts: vec![contract("parse_statement","parse in-toto statement JSON + digest"),
            contract("parse_dsse","parse DSSE envelope, decode payload statement, key ids recorded not verified"),
            contract("coverage","requirement coverage from predicate outcomes (pass needs evidence digest)"),
            contract("normalize","normalize test output to pass/fail/skip counts"),
            contract("redact","redact credential patterns, log counts only")],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Candidate, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true } }
}
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const STMT: &str = r#"{"_type":"https://in-toto.io/Statement/v1","subject":[{"name":"a.bin","digest":{"sha256":"abc"}}],"predicateType":"https://slsa.dev/provenance/v1","predicate":{}}"#;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn statement_coverage_redact() {
        let s = handle_op("parse_statement", &json!({"json": STMT})).unwrap();
        assert_eq!(s["subjects"][0]["name"], "a.bin");
        assert_eq!(s["signatures_verified"], false);
        assert!(handle_op("parse_statement", &json!({"json": "{}"})).is_err());
        let c = handle_op("coverage", &json!({"requirement_ids":["r1","r2"],"outcomes":[
            {"predicate_id":"p1","requirement_id":"r1","verdict":"PASS","evidence_digest":"sha256:x"},
            {"predicate_id":"p2","requirement_id":"r2","verdict":"PASS","evidence_digest":null}]})).unwrap();
        assert_eq!(c["proven"], 1);
        assert_eq!(c["unverified"], 1);
        let r = handle_op("redact", &json!({"text": "token=supersecretvalue ok"})).unwrap();
        assert!(!r["redacted"].as_str().unwrap().contains("supersecretvalue"));
    }
}
