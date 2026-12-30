//! ref-temporal-motifs (codon `tm`) — exact port of
//! remote-migrations/diogenes/ALGOS/temporal_motifs.py
//! (batch5 lane R). ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

#[allow(dead_code)]
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}
#[allow(dead_code)]
fn f64_list(v: &Value) -> Result<Vec<f64>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("number array required"))?
        .iter()
        .map(|x| {
            x.as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| err("finite numbers required"))
        })
        .collect()
}
#[allow(dead_code)]
fn num(input: &Value, key: &str) -> Result<f64, OrganelleError> {
    if input[key].as_u64().is_some_and(|u| u > (1u64 << 53))
        || input[key]
            .as_i64()
            .is_some_and(|i| i.unsigned_abs() > (1u64 << 53))
    {
        return Err(err("integer beyond exact f64 range"));
    }
    input[key]
        .as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number)")))
}
#[allow(dead_code)]
fn num_or(input: &Value, key: &str, default: f64) -> Result<f64, OrganelleError> {
    if input.get(key).is_none() {
        Ok(default)
    } else {
        num(input, key)
    }
}
#[allow(dead_code)]
fn point(v: &Value) -> Result<(f64, f64), OrganelleError> {
    let a = f64_list(v)?;
    if a.len() != 2 {
        return Err(err("point must be [x, y]"));
    }
    Ok((a[0], a[1]))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("object input required"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {k}")));
        }
    }
    Ok(())
}
fn cap_len(len: usize, what: &str) -> Result<(), OrganelleError> {
    if len > 100_000 {
        return Err(err(format!("{what} exceeds 100000 cap")));
    }
    Ok(())
}
fn key_name(input: &Value) -> Result<String, OrganelleError> {
    match input.get("key") {
        None => Ok("type".to_string()),
        Some(Value::String(s)) if !s.trim().is_empty() && s.trim() == s && s.len() <= 4096 => {
            Ok(s.clone())
        }
        Some(_) => Err(err("key must be a non-empty unpadded string")),
    }
}
fn key_of(e: &Value, key: &str) -> Result<String, OrganelleError> {
    if !e.is_object() {
        return Err(err("event objects required"));
    }
    e[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.trim() == *s && s.len() <= 4096)
        .map(String::from)
        .ok_or_else(|| err(format!("event {key} required (non-blank unpadded string)")))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "sessionize" => {
            check_fields(input, &["events", "gap_seconds"])?;
            let gap = num_or(input, "gap_seconds", 1800.0)?;
            if gap < 0.0 {
                return Err(err("gap_seconds must be non-negative"));
            }
            let mut events: Vec<(f64, Value)> = Vec::new();
            let raw_events = input["events"]
                .as_array()
                .ok_or_else(|| err("events array required"))?;
            cap_len(raw_events.len(), "events")?;
            for e in raw_events {
                if !e.is_object() {
                    return Err(err("event objects required"));
                }
                events.push((num(e, "t")?, e.clone()));
            }
            events.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let (mut sessions, mut cur, mut last): (Vec<Vec<Value>>, Vec<Value>, Option<f64>) =
                (vec![], vec![], None);
            for (t, e) in events {
                if !cur.is_empty() && last.map(|l| t - l > gap).unwrap_or(false) {
                    sessions.push(std::mem::take(&mut cur));
                }
                cur.push(e);
                last = Some(t);
            }
            if !cur.is_empty() {
                sessions.push(cur);
            }
            Ok(serde_json::json!({"sessions": sessions,
                "n_sessions": sessions.len(),
                "sizes": sessions.iter().map(|s| s.len()).collect::<Vec<_>>()}))
        }
        "bursts" => {
            check_fields(input, &["events", "key"])?;
            let key = key_name(input)?;
            let events = input["events"]
                .as_array()
                .ok_or_else(|| err("events array required"))?;
            cap_len(events.len(), "events")?;
            let mut counts: Vec<(String, i64)> = Vec::new();
            let mut index: std::collections::HashMap<String, usize> = Default::default();
            for e in events {
                let k = key_of(e, &key)?;
                if let Some(&i) = index.get(&k) {
                    counts[i].1 += 1;
                } else {
                    index.insert(k.clone(), counts.len());
                    counts.push((k, 1));
                }
            }
            if counts.is_empty() {
                return Ok(serde_json::json!({"bursts": []}));
            }
            let mean = counts.iter().map(|c| c.1 as f64).sum::<f64>() / counts.len() as f64;
            let sd_raw = (counts
                .iter()
                .map(|c| (c.1 as f64 - mean).powi(2))
                .sum::<f64>()
                / counts.len() as f64)
                .sqrt();
            let sd = if sd_raw == 0.0 { 1.0 } else { sd_raw };
            Ok(serde_json::json!({"bursts": counts.iter()
                .filter(|c| c.1 as f64 >= mean)
                .map(|c| serde_json::json!({"key": c.0, "count": c.1,
                    "z_score": (c.1 as f64 - mean) / sd}))
                .collect::<Vec<_>>()}))
        }
        "motifs" => {
            check_fields(input, &["sessions", "key", "min_support"])?;
            let key = key_name(input)?;
            let min_support = match input.get("min_support") {
                None => 2,
                Some(v) => v
                    .as_i64()
                    .filter(|m| *m >= 1)
                    .ok_or_else(|| err("min_support must be an integer >= 1"))?,
            };
            let raw_sessions = input["sessions"]
                .as_array()
                .ok_or_else(|| err("sessions array required"))?;
            cap_len(raw_sessions.len(), "sessions")?;
            let mut counts: Vec<(Vec<String>, i64)> = Vec::new();
            let mut index: std::collections::HashMap<Vec<String>, usize> = Default::default();
            let mut total_events = 0usize;
            for s in raw_sessions {
                let session = s.as_array().ok_or_else(|| err("session arrays required"))?;
                total_events += session.len();
                cap_len(total_events, "session events")?;
                if session.is_empty() {
                    return Err(err("sessions must be non-empty"));
                }
                let pattern: Vec<String> = session
                    .iter()
                    .map(|e| key_of(e, &key))
                    .collect::<Result<_, _>>()?;
                if let Some(&i) = index.get(&pattern) {
                    counts[i].1 += 1;
                } else {
                    index.insert(pattern.clone(), counts.len());
                    counts.push((pattern, 1));
                }
            }
            Ok(serde_json::json!({"motifs": counts.iter()
                .filter(|c| c.1 >= min_support)
                .map(|c| serde_json::json!({"pattern": c.0, "support": c.1}))
                .collect::<Vec<_>>()}))
        }
        _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "temporal-motifs".to_string(),
        codon: "tm".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference temporal motifs organelle (ALGOS temporal_motifs.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "sessionize".to_string(),
                description: "Split events into sessions by time gap".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["events"],"properties":{"events":{"type":"array","items":{"type":"object"},"maxItems":100000},"gap_seconds":{"type":"number","minimum":0}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "bursts".to_string(),
                description: "Burst z-scores per key value".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["events"],"properties":{"events":{"type":"array","items":{"type":"object"},"maxItems":100000},"key":{"type":"string","maxLength":4096}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "motifs".to_string(),
                description: "Session pattern support mining".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["sessions"],"properties":{"sessions":{"type":"array","items":{"type":"array","items":{"type":"object"}},"maxItems":100000},"key":{"type":"string","maxLength":4096},"min_support":{"type":"integer","minimum":1}}}),
                mutation_class: None,
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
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
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
