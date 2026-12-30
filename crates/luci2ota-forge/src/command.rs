//! Production composition root for row 192 (night lane V): one
//! dispatch, argv `call` + stdin-JSONL `serve` transports, beside
//! the `fg` organelle wrapper — same recommend/preset/bundle code,
//! no second implementation. Deterministic: same input, same
//! receipt hash on both transports and across restarts.

use crate::model::{FleetSpec, NodeHardware};
use crate::recommend::{generate_fleet_bundle, preset_just_works, recommend_node_profile};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn canonical(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canonical(&m[*k])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(a) => {
            let parts: Vec<String> = a.iter().map(canonical).collect();
            format!("[{}]", parts.join(","))
        }
        _ => serde_json::to_string(v).unwrap(),
    }
}

fn receipt_hash(op: &str, input: &Value, ok: bool, body: &Value) -> String {
    let preimage = json!({"op": op, "input": input, "ok": ok, "body": body});
    Sha256::digest(canonical(&preimage).as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The forge ops, transport-neutral. Also the `fg` organelle's
/// handler body (organelle.rs), so wire and membrane agree.
pub fn run_op(op: &str, input: &Value) -> Result<Value, String> {
    // Wave60: unknown/typo'd fields were silently ignored per op
    // (preset ignored its input entirely).
    let allowed: &[&str] = match op {
        "preset" => &[],
        "recommend" => &["hardware", "cloud_peer_present"],
        "bundle" => &["fleet", "full"],
        other => return Err(format!("unknown op {other:?}")),
    };
    let obj = input.as_object().ok_or("input must be object")?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!("unknown field {k} for op {op}"));
    }
    match op {
        "preset" => serde_json::to_value(preset_just_works()).map_err(|e| e.to_string()),
        "recommend" => {
            let hw: NodeHardware = serde_json::from_value(
                input
                    .get("hardware")
                    .cloned()
                    .ok_or("input.hardware is required")?,
            )
            .map_err(|e| format!("input.hardware: {e}"))?;
            // Wave29: present-but-mistyped flags silently defaulted.
            let cloud = match input.get("cloud_peer_present") {
                None => false,
                Some(v) => v.as_bool().ok_or("input.cloud_peer_present must be bool")?,
            };
            serde_json::to_value(recommend_node_profile(&hw, cloud)).map_err(|e| e.to_string())
        }
        "bundle" => {
            let fleet: FleetSpec = match input.get("fleet") {
                Some(f) => {
                    serde_json::from_value(f.clone()).map_err(|e| format!("input.fleet: {e}"))?
                }
                None => preset_just_works(),
            };
            let bundle = generate_fleet_bundle(&fleet).map_err(|e| e.to_string())?;
            // Summary by default (bundle files are large); full
            // bundle only when explicitly requested.
            let full = match input.get("full") {
                None => false,
                Some(v) => v.as_bool().ok_or("input.full must be bool")?,
            };
            if full {
                serde_json::to_value(&bundle).map_err(|e| e.to_string())
            } else {
                Ok(json!({
                    "fleet_name": bundle.fleet_name,
                    "bundle_digest": serde_json::to_value(&bundle.bundle_digest).unwrap(),
                    "files": bundle.files.keys().collect::<Vec<_>>(),
                    "mesh_sync_peers": bundle.mesh_sync_peers,
                }))
            }
        }
        _ => unreachable!("op checked against allowlist above"),
    }
}

pub fn dispatch(op: &str, input: &Value) -> Value {
    match run_op(op, input) {
        Ok(output) => json!({
            "ok": true, "op": op,
            "receipt_hash": receipt_hash(op, input, true, &output),
            "output": output,
        }),
        Err(error) => json!({
            "ok": false, "op": op,
            "receipt_hash": receipt_hash(op, input, false, &json!(error)),
            "error": error,
        }),
    }
}

pub fn dispatch_line(line: &str) -> Value {
    let req: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": format!("malformed JSON line: {e}")})
        }
    };
    // Wave60: unknown envelope fields were silently ignored.
    if let Some(obj) = req.as_object() {
        if let Some(k) = obj.keys().find(|k| !matches!(k.as_str(), "op" | "input")) {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": format!("unknown envelope field {k}")});
        }
    }
    let Some(op) = req
        .get("op")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return json!({"ok": false, "verdict": "Rejected",
                      "error": "request requires non-empty string op"});
    };
    // Wave29: non-object input was silently treated as empty input.
    let input = match req.get("input") {
        None => json!({}),
        Some(v @ Value::Object(_)) => v.clone(),
        Some(_) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": "request input must be object"})
        }
    };
    dispatch(op, &input)
}
