//! ref-ternary-router (codon `tu`) — exact port of
//! remote-migrations/diogenes/ALGOS/ternary_router.py
//! (batch8 lane Z). ReadOnly, Proven.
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

#[allow(dead_code)]
fn matrix(v: &Value) -> Result<Vec<Vec<f64>>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("matrix (array of number arrays) required"))?
        .iter()
        .map(f64_list)
        .collect()
}
#[allow(dead_code)]
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    v.as_array()
        .ok_or_else(|| err("string array required"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
}
#[allow(dead_code)]
fn matvec(w: &[Vec<f64>], x: &[f64]) -> Vec<f64> {
    w.iter()
        .map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
        .collect()
}
#[allow(dead_code)]
fn matmul(a: &[Vec<f64>], b: &[Vec<f64>]) -> Vec<Vec<f64>> {
    a.iter()
        .map(|row| {
            (0..b.first().map_or(0, |r| r.len()))
                .map(|j| row.iter().zip(b).map(|(x, brow)| x * brow[j]).sum())
                .collect()
        })
        .collect()
}
#[allow(dead_code)]
fn transpose(a: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..a.first().map_or(0, |r| r.len()))
        .map(|j| a.iter().map(|row| row[j]).collect())
        .collect()
}
#[allow(dead_code)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn packet_fields(packet: &Value) -> (String, String, Value) {
    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| packet[*k].as_str().filter(|s| !s.is_empty()))
            .unwrap_or("")
            .to_string()
    };
    let text = pick(&["text_surface", "raw_command", "text"]);
    let intent = {
        let i = pick(&["normalized_intent", "intent"]);
        if i.is_empty() {
            "bytewax_rete_bandit".to_string()
        } else {
            i
        }
    };
    let context = serde_json::json!({
        "source": packet.get("source").cloned().unwrap_or(Value::Null),
        "source_ref": packet.get("source_ref").cloned().unwrap_or(Value::Null),
        "ontology_terms": if packet["ontology_terms"].is_null()
            { serde_json::json!([]) } else { packet["ontology_terms"].clone() },
        "epistemic_flag": packet.get("epistemic_flag").cloned().unwrap_or(Value::Null),
        "payload": if packet["payload"].is_null()
            { serde_json::json!({}) } else { packet["payload"].clone() },
    });
    (text, intent, context)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "parse_context" => match input["text"].as_str() {
            None | Some("") => Ok(serde_json::json!({"context": {}})),
            Some(t) => {
                let v: Value = serde_json::from_str(t)
                    .map_err(|e| err(format!("context must be valid JSON: {e}")))?;
                if !v.is_object() {
                    return Err(err("context must be a JSON object"));
                }
                Ok(serde_json::json!({"context": v}))
            }
        },
        "route_packet" => {
            // FairyFuse backend route_command supplied as `route` dict;
            // packet normalization + channel stamps exact. The backend
            // receives text[:4096], intent, context (echoed for parity).
            let (text, intent, context) = packet_fields(&input["packet"]);
            let mut route = input["route"]
                .as_object()
                .ok_or_else(|| err("route object required"))?
                .clone();
            route.insert(
                "engine_channel".into(),
                serde_json::json!("cpu_fairyfuse_ternary"),
            );
            route.insert("outbound_state".into(), serde_json::json!("draft_only"));
            let truncated: String = text.chars().take(4096).collect();
            Ok(serde_json::json!({"route": Value::Object(route),
                "backend_text": truncated, "backend_intent": intent,
                "backend_context": context}))
        }
        "heartbeat" => Ok(serde_json::json!({
            "schema": "lucidota.fairyfuse.ternary_router_heartbeat.v1",
            "created_at": text_of(input, "created_at")?,
            "cycle": input["cycle"], "pid": input["pid"],
            "always_on": true, "engine_channel": "cpu_fairyfuse_ternary",
            "status": input["status"]})),
        _ => Err(err(format!("unknown op {op}"))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ternary-router".to_string(),
        codon: "tu".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference FairyFuse ternary router organelle (ALGOS ternary_router.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "parse_context".to_string(),
                description: "Parse context JSON object string".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "route_packet".to_string(),
                description: "Normalize packet + merge supplied backend route".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["packet", "route"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "heartbeat".to_string(),
                description: "Daemon heartbeat receipt shape".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["created_at", "cycle", "pid", "status"]}),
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
