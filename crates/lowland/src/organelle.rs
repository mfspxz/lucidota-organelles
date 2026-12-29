//! Membrane adapter (codon `lw`) over vendored lowland (registry row
//! 188): boundary validators — claim gates (pinned anchor, non-empty
//! evidence), strict record writer/reader symmetry, torn-tail verdict,
//! strict key decode (length only, key bytes never echoed), recovery
//! priority score. Stateless, fail-closed, never mutates input.
//! Signature verification is the caller's (lowland has no crypto):
//! validate_claim checks each evidence signature for membership in the
//! caller-supplied valid set and says so in its output.
use crate::{
    claim::{validate_claim, ClaimArtifact, ClaimReason, Evidence},
    key::{decode_key, KeyError, KeyInput},
    record::{strict_parse_record, validate_record, RecordError},
    recovery::{righting_time_index, score_recovery_priority},
    tail::{validate_tail, TailVerdict},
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
fn text<'a>(input: &'a Value, field: &str) -> Result<&'a str, OrganelleError> {
    let s = input[field]
        .as_str()
        .ok_or_else(|| err(format!("{field} required")))?;
    if s.len() > 1_048_576 {
        return Err(err(format!("{field} capped at 1MiB")));
    }
    Ok(s)
}
fn record_error(e: &RecordError) -> String {
    match e {
        RecordError::NotUtf8 => "NotUtf8".into(),
        RecordError::Parse(d) => format!("Parse: {d}"),
        RecordError::NotAnObject => "NotAnObject".into(),
        RecordError::MissingSchema => "MissingSchema".into(),
        RecordError::UnsupportedSchema { found } => format!("UnsupportedSchema: {found}"),
        RecordError::FormMismatch => "FormMismatch".into(),
    }
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "validate_claim" => {
            let claim = input["claim"].as_str();
            let pinned = text(input, "pinned_anchor")?;
            let embedded = input["embedded_anchor"].as_str();
            let raw = input["evidence"]
                .as_array()
                .ok_or_else(|| err("evidence array required"))?;
            if raw.len() > 256 {
                return Err(err("evidence capped at 256"));
            }
            let mut owned: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
            for ev in raw {
                let p = ev["payload"]
                    .as_str()
                    .ok_or_else(|| err("evidence[].payload required"))?;
                let s = ev["signature"]
                    .as_str()
                    .ok_or_else(|| err("evidence[].signature required"))?;
                owned.push((p.as_bytes().to_vec(), s.as_bytes().to_vec()));
            }
            let evidence: Vec<Evidence> = owned
                .iter()
                .map(|(p, s)| Evidence {
                    payload: p,
                    signature: s,
                })
                .collect();
            let valid: Vec<String> =
                serde_json::from_value(input["valid_signatures"].clone()).unwrap_or_default();
            let artifact = ClaimArtifact {
                claim,
                embedded_anchor: embedded.map(|s| s.as_bytes()),
                evidence: &evidence,
            };
            let report = validate_claim(
                &artifact,
                pinned.as_bytes(),
                &|ev: &Evidence, _anchor: &[u8]| valid.iter().any(|v| v.as_bytes() == ev.signature),
            );
            let reasons: Vec<String> = report
                .reasons
                .iter()
                .map(|r| match r {
                    ClaimReason::ClaimMissing => "ClaimMissing".to_string(),
                    ClaimReason::AnchorMissing => "AnchorMissing".to_string(),
                    ClaimReason::AnchorMismatch => "AnchorMismatch".to_string(),
                    ClaimReason::EmptyEvidence => "EmptyEvidence".to_string(),
                    ClaimReason::EvidenceSignatureInvalid { index } => {
                        format!("EvidenceSignatureInvalid:{index}")
                    }
                })
                .collect();
            Ok(
                json!({"proven": report.proven, "claim_present": report.claim_present,
                "anchor_matches_pin": report.anchor_matches_pin,
                "evidence_non_empty": report.evidence_non_empty,
                "signatures_valid": report.signatures_valid, "reasons": reasons,
                "signature_check": "caller-supplied valid_signatures membership; lowland contains no cryptography"}),
            )
        }
        "validate_record" => {
            let write = text(input, "write_form")?;
            let read = text(input, "read_form")?;
            match validate_record(write.as_bytes(), read.as_bytes()) {
                Ok(()) => Ok(json!({"valid": true})),
                Err(e) => Ok(json!({"valid": false, "error": record_error(&e)})),
            }
        }
        "validate_tail" => {
            let bytes = text(input, "log_text")?;
            // Per-line check composed from lowland's own strict reader:
            // a line is valid iff it is a schema:1 record object.
            let verdict = validate_tail(bytes.as_bytes(), &|line: &[u8]| {
                strict_parse_record(line).is_ok()
            });
            Ok(match verdict {
                TailVerdict::Clean { lines } => json!({"verdict": "Clean", "lines": lines}),
                TailVerdict::TornTail {
                    valid_lines,
                    valid_prefix_len,
                    dropped_tail_bytes,
                } => json!({"verdict": "TornTail", "valid_lines": valid_lines,
                        "valid_prefix_len": valid_prefix_len, "dropped_tail_bytes": dropped_tail_bytes}),
                TailVerdict::Corrupt { line, byte_offset } => {
                    json!({"verdict": "Corrupt", "line": line, "byte_offset": byte_offset})
                }
            })
        }
        "decode_key" => {
            // Strict hex only; decoded bytes are never echoed back.
            let key_text = text(input, "key_hex")?;
            match decode_key(KeyInput::Text(key_text)) {
                Ok(bytes) => Ok(json!({"valid": true, "byte_len": bytes.len()})),
                Err(e) => Ok(json!({"valid": false, "error": match e {
                    KeyError::Empty => "Empty".to_string(),
                    KeyError::TooLong { len } => format!("TooLong:{len}"),
                    KeyError::OddHexLength => "OddHexLength".to_string(),
                    KeyError::NonHexCharacter { index } => format!("NonHexCharacter:{index}"),
                }})),
            }
        }
        "recovery_score" => {
            let mass = input["mass"].as_f64().ok_or_else(|| err("mass required"))?;
            let flatness = input["flatness"]
                .as_f64()
                .ok_or_else(|| err("flatness required"))?;
            let lever = input["neck_lever"]
                .as_f64()
                .ok_or_else(|| err("neck_lever required"))?;
            let index =
                righting_time_index(mass, flatness, lever).map_err(|e| err(format!("{e:?}")))?;
            let score = score_recovery_priority(mass, flatness, lever)
                .map_err(|e| err(format!("{e:?}")))?;
            Ok(json!({"righting_time_index": index, "recovery_priority": score}))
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
    OrganelleManifest { schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "lowland".to_string(), codon: "lw".to_string(), version: "0.1.0".to_string(),
        description: "lowland boundary enforcement: claim gates vs pinned anchor, strict record symmetry, torn-tail verdict, strict hex key decode (length only), recovery score (registry row 188)".to_string(),
        contracts: vec![contract("validate_claim","claim+embedded anchor+evidence vs caller-pinned anchor; empty claim/evidence or anchor mismatch never proven; signature check is caller-supplied set membership (no crypto in lowland)"),
            contract("validate_record","writer/reader symmetry: both forms strict schema:1 record objects, structurally equal"),
            contract("validate_tail","append-only log tail verdict Clean/TornTail/Corrupt with strict-record line check"),
            contract("decode_key","strict hex key decode, fail-closed; returns byte length only, never key bytes"),
            contract("recovery_score","righting-time index + bounded recovery-priority score")],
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
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn claim_gates_fail_closed() {
        let ok = handle_op(
            "validate_claim",
            &json!({"claim":"x","pinned_anchor":"k1","embedded_anchor":"k1",
            "evidence":[{"payload":"p","signature":"s1"}],"valid_signatures":["s1"]}),
        )
        .unwrap();
        assert_eq!(ok["proven"], true);
        let empty = handle_op(
            "validate_claim",
            &json!({"claim":"x","pinned_anchor":"k1","embedded_anchor":"k1",
            "evidence":[],"valid_signatures":[]}),
        )
        .unwrap();
        assert_eq!(empty["proven"], false);
        let swapped = handle_op(
            "validate_claim",
            &json!({"claim":"x","pinned_anchor":"k1","embedded_anchor":"attacker",
            "evidence":[{"payload":"p","signature":"s1"}],"valid_signatures":["s1"]}),
        )
        .unwrap();
        assert_eq!(swapped["proven"], false);
        assert!(swapped["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == "AnchorMismatch"));
    }
    #[test]
    fn record_tail_key_recovery() {
        assert_eq!(
            handle_op(
                "validate_record",
                &json!({"write_form":"{\"schema\":1,\"a\":2}","read_form":"{\"a\":2,\"schema\":1}"})
            )
            .unwrap()["valid"],
            true
        );
        assert_eq!(
            handle_op(
                "validate_record",
                &json!({"write_form":"[1,2]","read_form":"[1,2]"})
            )
            .unwrap()["valid"],
            false
        );
        let torn = handle_op(
            "validate_tail",
            &json!({"log_text":"{\"schema\":1}\n{\"schema\":1"}),
        )
        .unwrap();
        assert_eq!(torn["verdict"], "TornTail");
        let corrupt = handle_op(
            "validate_tail",
            &json!({"log_text":"{\"schema\":2}\n{\"schema\":1}\n"}),
        )
        .unwrap();
        assert_eq!(corrupt["verdict"], "Corrupt");
        assert_eq!(corrupt["line"], 1);
        assert_eq!(
            handle_op("decode_key", &json!({"key_hex":"abcd"})).unwrap()["byte_len"],
            2
        );
        assert_eq!(
            handle_op("decode_key", &json!({"key_hex":"zz"})).unwrap()["valid"],
            false
        );
        assert_eq!(
            handle_op(
                "recovery_score",
                &json!({"mass":1.0,"flatness":0.0,"neck_lever":1.0})
            )
            .unwrap()["recovery_priority"],
            0.5
        );
    }
}
