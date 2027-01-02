//! Production composition root for row 192 (night lane V): one
//! dispatch, argv `call` + stdin-JSONL `serve` transports, beside
//! the `fg` organelle wrapper — same recommend/preset/bundle code,
//! no second implementation. Deterministic: same input, same
//! receipt hash on both transports and across restarts.

use crate::model::{FleetSpec, NodeHardware};
use crate::recommend::{generate_fleet_bundle, preset_just_works, recommend_node_profile};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub fn bounded_echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c,
                    // Wave128: extended invisible set.
                    '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                    | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}' | '\u{2029}'
                    | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{2800}' | '\u{3164}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
                    | '\u{202f}' | '\u{205f}' | '\u{3000}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
                    | '\u{e0100}'..='\u{e01ef}')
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

/// Wave165: field errors name the actual JSON shape; missing,
/// null and mistyped are distinct.
pub fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// Wave165: duplicate object keys were silently last-wins in
/// serde_json::Value parsing; reject them at any depth.
struct StrictValue(Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k.clone(), v).is_some() {
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON object key {}",
                            bounded_echo(&k)
                        )));
                    }
                }
                Ok(StrictValue(Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}

pub fn parse_strict_json(s: &str) -> Result<Value, String> {
    serde_json::from_str::<StrictValue>(s)
        .map(|StrictValue(v)| v)
        .map_err(|e| bounded_echo(&e.to_string()))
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
    let obj = input
        .as_object()
        .ok_or_else(|| format!("input must be object, got {}", type_name(input)))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!(
            "unknown field {} ({}) for op {}",
            bounded_echo(k),
            type_name(&obj[k]),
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
                Some(Value::Null) => {
                    return Err("input.cloud_peer_present: null not allowed".to_string())
                }
                Some(v) => v.as_bool().ok_or_else(|| {
                    format!(
                        "input.cloud_peer_present must be boolean, got {}",
                        type_name(v)
                    )
                })?,
            };
            let hw_value = match input.get("hardware") {
                None => return Err("input.hardware: missing (required)".to_string()),
                Some(Value::Null) => return Err("input.hardware: null not allowed".to_string()),
                Some(v) => v.clone(),
            };
            let hw: NodeHardware = serde_json::from_value(hw_value)
                .map_err(|e| format!("input.hardware: {}", bounded_echo(&e.to_string())))?;
            // Wave93: recommend returned bundle-invalid specs for
            // unsafe names and zero ram/disk (schema allowed 0).
            let name_ok = crate::recommend::node_name_ok(&hw.name);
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
                Some(Value::Null) => return Err("input.full: null not allowed".to_string()),
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| format!("input.full must be boolean, got {}", type_name(v)))?,
            };
            let fleet: FleetSpec = match input.get("fleet") {
                Some(Value::Null) => return Err("input.fleet: null not allowed".to_string()),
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
    let req: Value = match parse_strict_json(line) {
        Ok(v) => v,
        Err(e) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": format!("malformed JSON line: {e}")})
        }
    };
    // Wave165: envelope defects name the actual shape; missing,
    // null, mistyped and empty op are distinct.
    let Some(obj) = req.as_object() else {
        return json!({"ok": false, "verdict": "Rejected",
                      "error": format!("request envelope must be object, got {}", type_name(&req))});
    };
    if let Some(k) = obj.keys().find(|k| !matches!(k.as_str(), "op" | "input")) {
        return json!({"ok": false, "verdict": "Rejected",
                      "error": format!("unknown envelope field {} ({})", bounded_echo(k), type_name(&obj[k]))});
    }
    let op = match req.get("op") {
        None => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": "request op: missing (required)"})
        }
        Some(Value::Null) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": "request op: null not allowed"})
        }
        Some(Value::String(s)) if s.is_empty() => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": "request op: empty string not allowed"})
        }
        Some(Value::String(s)) => s.as_str(),
        Some(v) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": format!("request op must be string, got {}", type_name(v))})
        }
    };
    // Wave29: non-object input was silently treated as empty input.
    let input = match req.get("input") {
        None => json!({}),
        Some(v @ Value::Object(_)) => v.clone(),
        Some(Value::Null) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": "request input: null not allowed"})
        }
        Some(v) => {
            return json!({"ok": false, "verdict": "Rejected",
                          "error": format!("request input must be object, got {}", type_name(v))})
        }
    };
    dispatch(op, &input)
}
