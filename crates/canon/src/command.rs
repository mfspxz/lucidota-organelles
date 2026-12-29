//! Production composition root for canon rows 72-75 (hash-chained
//! normative store, context receipt, signed deployment identity,
//! canon organelle; nim296 wire/production-E2E, night lanes K+L).
//!
//! One dispatch, two transports: `canon call --op OP --input JSON`
//! (argv) and `canon serve` (stdin JSONL) both land here. Store
//! location follows `store::canon_dir()` (`$CANON_DIR`), so the
//! command surface and the existing CLI read/write the same state
//! through the same append path — no second validation copy.
//!
//! `receipt_hash` covers op + input + outcome. For `store.append`
//! the outcome in the preimage is the stable projection
//! (kind/id/prev_hash/count): the record hash itself covers the
//! append timestamp, so including it would make two transports
//! disagree on an identical command by construction. The full hash
//! is still returned in the output.

use crate::api::Canon;
use crate::cjson;
use crate::store;
use crate::{context, deploy, organelle};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

fn receipt_hash(op: &str, input: &Value, ok: bool, body: &Value) -> String {
    let preimage = json!({"op": op, "input": input, "ok": ok, "body": body});
    let canonical = cjson::canonical(&preimage).unwrap_or_else(|_| preimage.to_string());
    Sha256::digest(canonical.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn str_field<'a>(input: &'a Value, key: &str) -> Result<&'a str, String> {
    input
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("input.{key} must be a string"))
}

/// Returns (output, receipt-body projection).
fn run_op(op: &str, input: &Value) -> Result<(Value, Value), String> {
    match op {
        // Append through the one fail-closed store path (schema-2
        // validation, duplicate-id refusal, lock, chain link, fsync).
        "store.append" => {
            let kind = str_field(input, "kind")?;
            let record = input
                .get("record")
                .and_then(Value::as_object)
                .cloned()
                .ok_or("input.record must be an object")?;
            let id = record
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            store::append(kind, record).map_err(|e| e.to_string())?;
            let entries = store::read_strict(kind).map_err(|e| e.to_string())?;
            let count = store::verify_chain(kind, &entries).map_err(|e| e.to_string())?;
            let head = entries
                .last()
                .and_then(|e| e.get("hash"))
                .cloned()
                .unwrap_or(Value::Null);
            let prev = entries
                .last()
                .and_then(|e| e.get("prev_hash"))
                .cloned()
                .unwrap_or(Value::Null);
            let output = json!({"kind": kind, "id": id, "count": count,
                                "hash": head, "prev_hash": prev});
            let stable = json!({"kind": kind, "id": id, "count": count, "prev_hash": prev});
            Ok((output, stable))
        }
        // Open + verify every hash chain; heads are the stable
        // normative-state identifier.
        "store.verify" => {
            let canon = Canon::open().map_err(|e| e.to_string())?;
            let heads: Map<String, Value> = canon
                .heads()
                .into_iter()
                .map(|(k, v)| (k, json!(v)))
                .collect();
            let mut counts = Map::new();
            for (kind, _) in store::KINDS {
                let entries = store::read_strict(kind).map_err(|e| e.to_string())?;
                counts.insert(kind.to_string(), json!(entries.len()));
            }
            let output = json!({"verified": true, "heads": Value::Object(heads),
                                "counts": Value::Object(counts)});
            Ok((output.clone(), output))
        }
        "store.get" => {
            let id = str_field(input, "id")?;
            let canon = Canon::open().map_err(|e| e.to_string())?;
            let output = match canon.by_id(id) {
                Some((kind, record)) => {
                    json!({"found": true, "kind": kind, "record": Value::Object(record.clone())})
                }
                None => json!({"found": false, "id": id}),
            };
            Ok((output.clone(), output))
        }
        // Row 73: deterministic engineering context receipt over the
        // same store. The receipt hash is the stable identity; the
        // body rides in the output for the caller to file.
        "context.build" => {
            let project = str_field(input, "project")?;
            if project.trim().is_empty() {
                return Err("input.project must not be empty".into());
            }
            let receipt = context::build(project).map_err(|e| e.to_string())?;
            let output = json!({"project": project, "hash": receipt.hash,
                                "body": receipt.body});
            let stable = json!({"project": project, "hash": receipt.hash});
            Ok((output, stable))
        }
        // Row 74: signed deployment identity. Issuance takes an
        // operator-supplied key file (same seam as the
        // `deploy-identity` CLI; no key is generated, stored, or
        // defaulted here, and every manifest keeps the module's
        // TEST-KEY stamp — production custody stays Zack-gated).
        // The stable projection drops the manifest itself: it
        // carries issued_at/binary hash, so two transports issuing
        // the same command legitimately differ there; key_id +
        // heads + snapshot hash are the stable identity.
        "deploy.issue" => {
            let operator_name = str_field(input, "operator_name")?;
            let key_file = str_field(input, "key_file")?;
            let key = deploy::load_signing_key(key_file)?;
            let manifest = deploy::issue_manifest(operator_name, &key)?;
            let parsed: Value = serde_json::from_str(&manifest)
                .map_err(|e| format!("issued manifest not JSON: {e}"))?;
            let stable = json!({
                "operator_name": operator_name,
                "key_id": parsed["key_id"],
                "key_class": parsed["key_class"],
                "canon_heads": parsed["canon_heads"],
                "snapshot_hash": parsed["snapshot_hash"],
            });
            Ok((json!({"manifest": manifest}), stable))
        }
        // Verification verdict is data, not dispatch failure:
        // MATCH / MISMATCH / UNKNOWN (tampered or unattributable).
        "deploy.verify" => {
            let manifest = str_field(input, "manifest")?;
            let report = deploy::verify_manifest(manifest);
            let verdict = match report.verdict {
                deploy::Verdict::Match => "MATCH",
                deploy::Verdict::Mismatch => "MISMATCH",
                deploy::Verdict::Unknown => "UNKNOWN",
            };
            let output = json!({"verdict": verdict, "detail": report.detail});
            Ok((output.clone(), output))
        }
        // Row 75: the canon organelle (`ca`) registered on a real
        // host and invoked through the host pipeline — receipts
        // chain in-process and the count is returned. No
        // capabilities are claimed: the context carries none, so
        // the gated `add` op denies here exactly as it would for
        // any ungranted caller (writes go through store.append's
        // fail-closed path or a grant-holding host composition).
        "organelle.call" => {
            let organelle_op = str_field(input, "op")?;
            let organelle_input = input.get("input").cloned().unwrap_or_else(|| json!({}));
            let host = organelle_host::Host::new();
            host.register(organelle::organelle())
                .map_err(|errs| format!("register canon organelle: {errs:?}"))?;
            let ctx = organelle_host::CallContext::new("canon-command", vec![]);
            let result = host
                .call(&ctx, "cn", organelle_op, organelle_input)
                .map_err(|e| e.to_string())?;
            let chain = host
                .verify_chain()
                .map_err(|e| format!("receipt chain: {e}"))?;
            let mut stable_output = result.output.clone();
            if let Some(obj) = stable_output.as_object_mut() {
                obj.remove("generated_at");
            }
            let output = json!({"codon": "cn", "op": organelle_op,
                                "output": result.output,
                                "receipt_chain": chain});
            let stable = json!({"codon": "cn", "op": organelle_op,
                                "output": stable_output,
                                "receipt_chain": chain});
            Ok((output, stable))
        }
        other => Err(format!("unknown op {other:?}")),
    }
}

/// Dispatch one command and render the transport-neutral envelope.
pub fn dispatch(op: &str, input: &Value) -> Value {
    match run_op(op, input) {
        Ok((output, stable)) => json!({
            "ok": true,
            "op": op,
            "receipt_hash": receipt_hash(op, input, true, &stable),
            "output": output,
        }),
        Err(error) => json!({
            "ok": false,
            "op": op,
            "receipt_hash": receipt_hash(op, input, false, &json!(error)),
            "error": error,
        }),
    }
}

/// Parse one stdin-JSONL request line: `{"op":"store.verify","input":{}}`.
pub fn dispatch_line(line: &str) -> Value {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": format!("malformed JSON line: {e}")});
        }
    };
    let Some(op) = req.get("op").and_then(Value::as_str) else {
        return json!({"ok": false, "verdict": "Rejected",
                      "error": "request requires string op"});
    };
    let input = req.get("input").cloned().unwrap_or_else(|| json!({}));
    dispatch(op, &input)
}
