//! Production composition root for row 192 (night lane V): one
//! dispatch, argv `call` + stdin-JSONL `serve` transports, beside
//! the `fg` organelle wrapper — same recommend/preset/bundle code,
//! no second implementation. Deterministic: same input, same
//! receipt hash on both transports and across restarts.

use crate::model::{FleetSpec, NodeHardware};
use crate::recommend::{generate_fleet_bundle, preset_just_works, recommend_node_profile};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn bounded_echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c,
                    '\u{00ad}' | '\u{061c}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}' | '\u{2029}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{2064}'
                    | '\u{2066}'..='\u{206f}'
                    | '\u{feff}')
            {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('…');
    }
    out
}

/// Wave93: iterative (recursive canonical stack-overflowed on
/// deep direct-API input), numbers by value (1 and 1.0 hash the
/// same receipt), no whole-input clone into a preimage object.
fn canonical(v: &Value) -> String {
    enum Frame<'a> {
        Value(&'a Value),
        Key(&'a String),
        Sep(&'static str),
    }
    let mut out = String::new();
    let mut stack = vec![Frame::Value(v)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Sep(sep) => out.push_str(sep),
            Frame::Key(k) => {
                out.push_str(&serde_json::to_string(k).unwrap());
                out.push(':');
            }
            Frame::Value(v) => match v {
                Value::Object(m) => {
                    let mut keys: Vec<&String> = m.keys().collect();
                    keys.sort();
                    out.push('{');
                    stack.push(Frame::Sep("}"));
                    for (i, k) in keys.iter().enumerate().rev() {
                        stack.push(Frame::Value(&m[*k]));
                        stack.push(Frame::Key(k));
                        if i > 0 {
                            stack.push(Frame::Sep(","));
                        }
                    }
                }
                Value::Array(a) => {
                    out.push('[');
                    stack.push(Frame::Sep("]"));
                    for (i, item) in a.iter().enumerate().rev() {
                        stack.push(Frame::Value(item));
                        if i > 0 {
                            stack.push(Frame::Sep(","));
                        }
                    }
                }
                Value::Number(n) => {
                    if let Some(f) = n.as_f64().filter(|_| n.is_f64()) {
                        if f == 0.0 {
                            out.push('0');
                        } else if f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_992.0 {
                            out.push_str(&(f as i64).to_string());
                        } else {
                            out.push_str(&n.to_string());
                        }
                    } else {
                        out.push_str(&n.to_string());
                    }
                }
                _ => out.push_str(&serde_json::to_string(v).unwrap()),
            },
        }
    }
    out
}

fn receipt_hash(op: &str, input: &Value, ok: bool, body: &Value) -> String {
    // Sorted keys body < input < ok < op; byte-identical to
    // canonical({"op":..,"input":..,"ok":..,"body":..}) without
    // cloning input/body into a wrapper.
    let preimage = format!(
        "{{\"body\":{},\"input\":{},\"ok\":{},\"op\":{}}}",
        canonical(body),
        canonical(input),
        ok,
        serde_json::to_string(op).unwrap()
    );
    Sha256::digest(preimage.as_bytes())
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
        other => return Err(format!("unknown op {}", bounded_echo(other))),
    };
    let obj = input.as_object().ok_or("input must be object")?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!(
            "unknown field {} for op {}",
            bounded_echo(k),
            bounded_echo(op)
        ));
    }
    match op {
        "preset" => serde_json::to_value(preset_just_works()).map_err(|e| e.to_string()),
        "recommend" => {
            // Wave29: present-but-mistyped flags silently defaulted.
            // Wave93: scalar checked before the nested object.
            let cloud = match input.get("cloud_peer_present") {
                None => false,
                Some(v) => v.as_bool().ok_or("input.cloud_peer_present must be bool")?,
            };
            let hw: NodeHardware = serde_json::from_value(
                input
                    .get("hardware")
                    .cloned()
                    .ok_or("input.hardware is required")?,
            )
            .map_err(|e| format!("input.hardware: {}", bounded_echo(&e.to_string())))?;
            // Wave93: recommend returned bundle-invalid specs for
            // unsafe names and zero ram/disk (schema allowed 0).
            let name_ok = !hw.name.is_empty()
                && hw.name.chars().count() <= 64
                && hw
                    .name
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric())
                && hw
                    .name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
            if !name_ok {
                return Err(format!("unsafe node name {}", bounded_echo(&hw.name)));
            }
            if hw.kind != crate::model::NodeKind::CloudflareWorkersPaid
                && (hw.ram_mb == 0 || hw.disk_gb == 0)
            {
                return Err("hardware ram_mb/disk_gb must be >= 1".to_string());
            }
            serde_json::to_value(recommend_node_profile(&hw, cloud)).map_err(|e| e.to_string())
        }
        "bundle" => {
            // Wave93: mistyped `full` was checked only after the
            // fleet was parsed and the bundle generated, so an
            // invalid fleet masked the scalar error (and valid
            // fleets paid full generation before rejection).
            let full = match input.get("full") {
                None => false,
                Some(v) => v.as_bool().ok_or("input.full must be bool")?,
            };
            let fleet: FleetSpec = match input.get("fleet") {
                Some(f) => serde_json::from_value(f.clone())
                    .map_err(|e| format!("input.fleet: {}", bounded_echo(&e.to_string())))?,
                None => preset_just_works(),
            };
            let bundle = generate_fleet_bundle(&fleet).map_err(|e| e.to_string())?;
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
    if line.len() > 16 * 1024 * 1024 {
        return json!({"ok": false, "verdict": "Rejected",
                      "error": "request line too large"});
    }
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
                          "error": format!("unknown envelope field {}", bounded_echo(k))});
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
