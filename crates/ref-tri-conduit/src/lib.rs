//! ref-tri-conduit (codon `td`) — exact port of
//! remote-migrations/diogenes/ALGOS/tri_algo_conduit.py
//! (batch6 lane S). ReadOnly, Proven.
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
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err("input must be an object"))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            let _ = k;
            return Err(err("unknown field"));
        }
    }
    Ok(())
}
fn exact(v: &Value) -> Option<f64> {
    if let Some(u) = v.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
        return Some(u as f64);
    }
    if let Some(i) = v.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
        return Some(i as f64);
    }
    v.as_f64()
}
fn nz(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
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
    exact(&input[key])
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} required (finite number, integers <=2^53)")))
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

// Wave110: data_of cloned/allocated up to 10M bytes although only the
// length and byte entropy are consumed, and entropy covered only the
// first 8192 bytes. Return (len, full-payload byte counts) instead.
fn data_of(input: &Value) -> Result<(usize, [usize; 256]), OrganelleError> {
    let sources = ["data_text", "data_bytes", "data_len"]
        .iter()
        .filter(|k| input.get(k).is_some())
        .count();
    if sources > 1 {
        return Err(err("exactly one data source allowed"));
    }
    let mut counts = [0usize; 256];
    if let Some(t) = input.get("data_text") {
        let t = t
            .as_str()
            .ok_or_else(|| err("data_text must be a string"))?;
        if t.len() > 10_000_000 {
            return Err(err("data_text exceeds 10000000 bytes"));
        }
        for b in t.bytes() {
            counts[b as usize] += 1;
        }
        return Ok((t.len(), counts));
    }
    if let Some(a) = input.get("data_bytes") {
        let a = a
            .as_array()
            .ok_or_else(|| err("data_bytes must be an array"))?;
        if a.len() > 10_000_000 {
            return Err(err("data_bytes exceeds 10000000 entries"));
        }
        for v in a {
            let b = v
                .as_i64()
                .filter(|b| (0..=255).contains(b))
                .ok_or_else(|| err("data_bytes entries must be integers 0..=255"))?;
            counts[b as usize] += 1;
        }
        return Ok((a.len(), counts));
    }
    if let Some(n) = input.get("data_len") {
        let n = n
            .as_i64()
            .filter(|n| (0..=10_000_000).contains(n))
            .ok_or_else(|| err("data_len must be an integer 0..=10000000"))?;
        counts[b'x' as usize] = n as usize;
        return Ok((n as usize, counts));
    }
    Ok((0, counts))
}
fn validate_signal_params(input: &Value) -> Result<(), OrganelleError> {
    if let Some(v) = input.get("status_code") {
        // Wave110: any integer (99999, -1) scored as an HTTP status.
        if v.as_i64().filter(|n| (100..=599).contains(n)).is_none() {
            return Err(err("status_code must be an integer in 100..=599"));
        }
    }
    if let Some(v) = input.get("mime") {
        let ok = v
            .as_str()
            .map(|s| {
                // Wave110: blank/padded/C1/bidi mime identities accepted.
                !s.trim().is_empty()
                    && s.trim() == s
                    && s.chars().count() <= 4096
                    && !s.chars().any(|c| {
                        c.is_control()
                            || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}')
                    })
            })
            .unwrap_or(false);
        if !ok {
            return Err(err(
                "mime must be a string <=4096 chars, no control characters",
            ));
        }
    }
    if let Some(v) = input.get("standby_temperature") {
        // Wave110: negative temperature accepted on paths that never
        // read it (only finiteness was validated).
        if exact(v).filter(|f| f.is_finite() && *f >= 0.0).is_none() {
            return Err(err(
                "standby_temperature must be a finite number (integers <=2^53)",
            ));
        }
    }
    for key in ["keyword_hits", "structural_links"] {
        if let Some(v) = input.get(key) {
            if v.as_i64()
                .filter(|n| *n >= 0 && *n <= 9_007_199_254_740_992)
                .is_none()
            {
                return Err(err(format!("{key} must be an integer >= 0")));
            }
        }
    }
    if let Some(v) = input.get("parse_error") {
        if !v.is_boolean() {
            return Err(err("parse_error must be a boolean"));
        }
    }
    if let Some(v) = input.get("max_bytes") {
        if v.as_i64()
            .filter(|n| *n > 0 && *n <= 9_007_199_254_740_992)
            .is_none()
        {
            return Err(err("max_bytes must be an integer > 0"));
        }
    }
    Ok(())
}
fn byte_entropy(len: usize, counts: &[usize; 256]) -> f64 {
    if len == 0 {
        return 0.0;
    }
    let total = len as f64;
    let mut h = 0.0;
    for &c in counts {
        if c > 0 {
            let p = c as f64 / total;
            h -= p * p.log2();
        }
    }
    h / 8.0
}
fn signal_scores(input: &Value, size: usize, counts: &[usize; 256]) -> (f64, f64) {
    let entropy = byte_entropy(size, counts);
    let status = input["status_code"].as_i64();
    let status_bonus = if status.map(|s| (200..300).contains(&s)).unwrap_or(false) {
        0.18
    } else {
        -0.10
    };
    let mime = input["mime"].as_str().unwrap_or("").to_lowercase();
    let mime_bonus = if ["html", "json", "text", "xml"]
        .iter()
        .any(|x| mime.contains(x))
    {
        0.12
    } else {
        0.02
    };
    let size_bonus = ((size as f64).ln_1p() / 60.0).min(0.22);
    let keyword_bonus = (input["keyword_hits"].as_i64().unwrap_or(0) as f64 * 0.05).min(0.20);
    let structure_bonus = (input["structural_links"].as_i64().unwrap_or(0) as f64 * 0.01).min(0.16);
    let signal = (0.20
        + status_bonus
        + mime_bonus
        + size_bonus
        + keyword_bonus
        + structure_bonus
        + 0.12 * entropy)
        .clamp(0.0, 1.0);
    let noise = (0.58 - 0.22 * entropy - keyword_bonus - structure_bonus
        + if size < 64 { 0.12 } else { 0.0 })
    .clamp(0.0, 1.0);
    (signal, noise)
}
fn recovery(data_len: usize, max_bytes: i64, parse_error: bool) -> f64 {
    let size_ratio = (data_len as f64 / max_bytes.max(1) as f64).min(4.0);
    let length = 1.0 + size_ratio * 8.0;
    let width = 2.0 + if parse_error { 2.0 } else { 0.5 };
    let height = (3.0 - size_ratio).max(0.5);
    let mass = 1.0 + size_ratio * 6.0 + if parse_error { 3.0 } else { 0.0 };
    // serpentina righting_time_index / max_index=12, clamped 0..1
    let fi = (length + width) / (2.0 * height);
    let index = mass.powf(1.0 / 3.0) * (0.35 * fi).exp();
    (index / 12.0).clamp(0.0, 1.0)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    let allowed: &[&str] = match op {
        "signal_scores" => &[
            "data_text",
            "data_bytes",
            "data_len",
            "status_code",
            "mime",
            "keyword_hits",
            "structural_links",
        ],
        "recovery" => &[
            "data_text",
            "data_bytes",
            "data_len",
            "max_bytes",
            "parse_error",
        ],
        "decide" => &[
            "data_text",
            "data_bytes",
            "data_len",
            "status_code",
            "mime",
            "keyword_hits",
            "structural_links",
            "max_bytes",
            "parse_error",
            "observations",
            "range_r",
            "delta",
            "tie_threshold",
            "standby_temperature",
        ],
        _ => return Err(OrganelleError::not_found("unknown op")),
    };
    check_fields(input, allowed)?;
    validate_signal_params(input)?;
    if op == "decide" {
        // Optionals first: mistyped range_r/delta/tie_threshold must not
        // be masked by malformed data or missing observations.
        for key in ["range_r", "delta", "tie_threshold"] {
            if input.get(key).is_some() {
                num(input, key)?;
            }
        }
    }
    let (data_len, counts) = data_of(input)?;
    match op {
        "signal_scores" => {
            let (signal, noise) = signal_scores(input, data_len, &counts);
            Ok(serde_json::json!({"signal": signal, "noise": noise,
                "byte_entropy": byte_entropy(data_len, &counts), "size": data_len }))
        }
        "recovery" => Ok(serde_json::json!({"recovery_priority": recovery(
            data_len, input["max_bytes"].as_i64()
                .ok_or_else(|| err("max_bytes required"))?,
            input["parse_error"].as_bool().unwrap_or(false))})),
        "decide" => {
            let n = input["observations"]
                .as_i64()
                .filter(|n| *n >= 1 && *n <= 9_007_199_254_740_992)
                .ok_or_else(|| err("observations must be an integer >= 1"))?;
            let (signal, noise) = signal_scores(input, data_len, &counts);
            let range_r = num_or(input, "range_r", 1.0)?;
            let delta = num_or(input, "delta", 1e-5)?;
            let tie = num_or(input, "tie_threshold", 0.03)?;
            // Wave110: tie_threshold > 1 split unconditionally.
            if range_r <= 0.0 || !(0.0 < delta && delta < 1.0) || !(0.0..=1.0).contains(&tie) {
                return Err(err("r > 0, 0 < delta < 1, n > 0 required"));
            }
            // Scaled: range_r^2 and 1/delta both overflowed to inf/null.
            let epsilon = range_r * ((-delta.ln()) / (2.0 * n as f64)).sqrt();
            if !epsilon.is_finite() {
                return Err(err("epsilon not finite"));
            }
            let gap = signal - noise;
            let should_split = gap > epsilon || epsilon < tie;
            let split_reason = if gap > epsilon {
                "gap_exceeds_bound"
            } else if epsilon < tie {
                "tie_threshold"
            } else {
                "wait"
            };
            let max_bytes = input["max_bytes"].as_i64().unwrap_or(1_500_000);
            let parse_error = input["parse_error"].as_bool().unwrap_or(false);
            let rec = recovery(data_len, max_bytes, parse_error);
            let (action, dormancy, reason) = if parse_error || rec >= 0.82 {
                ("recover", 0.0, "serpentina_recovery")
            } else if should_split && signal >= noise {
                ("burst", 0.0, split_reason)
            } else {
                let temp = num_or(input, "standby_temperature", 0.35)?;
                let delta_e = (noise - signal).max(0.0);
                let acceptance = if delta_e < 0.0 {
                    1.0
                } else if temp <= 0.0 {
                    0.0
                } else {
                    (-delta_e / temp).exp()
                };
                ("standby", 1.0 - acceptance, "hoeffding_wait")
            };
            Ok(
                serde_json::json!({"action": action, "confidence_gap": nz(gap),
                "epsilon": nz(epsilon), "signal_score": nz(signal),
                "noise_score": nz(noise), "dormancy_probability": nz(dormancy),
                "recovery_priority": rec, "reason": reason }),
            )
        }
        _ => Err(OrganelleError::not_found("unknown op")),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "tri-conduit".to_string(),
        codon: "td".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference tri-algo conduit organelle (ALGOS tri_algo_conduit.py port)"
            .to_string(),
        contracts: vec![
            Contract {
                op: "signal_scores".to_string(),
                description: "Signal/noise scores for payload".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":[],"properties":{"data_text":{"type":"string","maxLength":10000000},"data_bytes":{"type":"array","maxItems":10000000,"items":{"type":"integer","minimum":0,"maximum":255}},"data_len":{"type":"integer","minimum":0,"maximum":10000000},"status_code":{"type":"integer","minimum":100,"maximum":599},"mime":{"type":"string","minLength":1,"maxLength":4096},"keyword_hits":{"type":"integer","minimum":0,"maximum":9007199254740992i64},"structural_links":{"type":"integer","minimum":0,"maximum":9007199254740992i64}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "recovery".to_string(),
                description: "Serpentina recovery priority from payload shape".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["max_bytes"],"properties":{"data_text":{"type":"string","maxLength":10000000},"data_bytes":{"type":"array","maxItems":10000000,"items":{"type":"integer","minimum":0,"maximum":255}},"data_len":{"type":"integer","minimum":0,"maximum":10000000},"max_bytes":{"type":"integer","minimum":1},"parse_error":{"type":"boolean"}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "decide".to_string(),
                description: "Standby/burst/recover decision".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["observations"],"properties":{"data_text":{"type":"string","maxLength":10000000},"data_bytes":{"type":"array","maxItems":10000000,"items":{"type":"integer","minimum":0,"maximum":255}},"data_len":{"type":"integer","minimum":0,"maximum":10000000},"status_code":{"type":"integer","minimum":100,"maximum":599},"mime":{"type":"string","minLength":1,"maxLength":4096},"keyword_hits":{"type":"integer","minimum":0,"maximum":9007199254740992i64},"structural_links":{"type":"integer","minimum":0,"maximum":9007199254740992i64},"max_bytes":{"type":"integer","minimum":1,"default":1500000},"parse_error":{"type":"boolean","default":false},"observations":{"type":"integer","minimum":1},"range_r":{"type":"number","minimum":0,"default":1.0},"delta":{"type":"number","minimum":0,"maximum":1,"default":0.00001},"tie_threshold":{"type":"number","minimum":0,"maximum":1,"default":0.03},"standby_temperature":{"type":"number","minimum":0,"default":0.35}}}),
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
