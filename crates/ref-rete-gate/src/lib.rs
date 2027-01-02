//! ref-rete-gate (codon `rt`) — exact port of
//! remote-migrations/diogenes/ALGOS/rete_bandit_gate.py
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
    let v = field(input, key)?;
    v.as_f64()
        .filter(|f| f.is_finite())
        .ok_or_else(|| err(format!("{key} must be a finite number, got {}", shape(v))))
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
        .ok_or_else(|| err(format!("must be an array, got {}", shape(v))))?
        .iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err(format!("[{i}] must be a string, got {}", shape(x))))
        })
        .collect()
}
#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} must be a string, got {}", shape(v))))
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

fn brief(s: &str) -> String {
    echo(s)
}
/// Wave154: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave154: name the actual JSON shape; missing vs null vs mistyped
/// were masked behind a generic "required".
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
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{key}: missing required field")))
}

fn clean_identity(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.len() <= 4096 && !s.chars().any(is_invisible)
}
/// Borrowed size/depth scan: total string+key chars and nesting depth,
/// counted before any clone/serialize of caller data.
fn value_budget(v: &Value, depth: usize, total: &mut usize) -> Result<(), OrganelleError> {
    if depth > 64 {
        return Err(err("value nested too deeply"));
    }
    match v {
        Value::String(s) => *total += s.len(),
        Value::Array(a) => {
            if a.len() > 100_000 {
                return Err(err("array too long"));
            }
            for item in a {
                value_budget(item, depth + 1, total)?;
            }
        }
        Value::Object(o) => {
            if o.len() > 100_000 {
                return Err(err("object too large"));
            }
            for (k, item) in o {
                *total += k.len();
                value_budget(item, depth + 1, total)?;
            }
        }
        _ => {}
    }
    if *total > 1_000_000 {
        return Err(err("value exceeds 1000000 total chars"));
    }
    Ok(())
}
/// Sorted-key canonical JSON: plain serialization is insertion-ordered
/// when any crate in the build enables serde_json preserve_order
/// (feature unification), which silently changed stable_hash digests
/// in composed builds. Depth is budget-checked by callers.
fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner: Vec<String> = keys
                .iter()
                .map(|k| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(k).expect("string key serializes"),
                        canonical_json(&map[*k])
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(canonical_json).collect();
            format!("[{}]", inner.join(","))
        }
        other => other.to_string(),
    }
}
fn sha256_hex(data: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(data.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
const B2_IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];
const B2_SIGMA: [[usize; 16]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
];
fn blake2b(outlen: usize, data: &[u8]) -> Vec<u8> {
    let mut h = B2_IV;
    h[0] ^= 0x0101_0000 ^ (outlen as u64); // keylen 0, fanout 1, depth 1
    let compress = |h: &mut [u64; 8], block: &[u8], t: u128, last: bool| {
        let mut m = [0u64; 16];
        for i in 0..16 {
            m[i] = u64::from_le_bytes(block[i * 8..i * 8 + 8].try_into().unwrap());
        }
        let mut v = [0u64; 16];
        v[..8].copy_from_slice(h);
        v[8..].copy_from_slice(&B2_IV);
        v[12] ^= t as u64;
        v[13] ^= (t >> 64) as u64;
        if last {
            v[14] = !v[14];
        }
        fn g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
            v[d] = (v[d] ^ v[a]).rotate_right(32);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(24);
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
            v[d] = (v[d] ^ v[a]).rotate_right(16);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(63);
        }
        for s in B2_SIGMA.iter().take(12) {
            g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
            g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
            g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
            g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
            g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
            g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
            g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
            g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
        }
        for i in 0..8 {
            h[i] ^= v[i] ^ v[i + 8];
        }
    };
    let mut offset = 0usize;
    while data.len() - offset > 128 {
        compress(
            &mut h,
            &data[offset..offset + 128],
            (offset + 128) as u128,
            false,
        );
        offset += 128;
    }
    let mut block = [0u8; 128];
    let rem = &data[offset..];
    block[..rem.len()].copy_from_slice(rem);
    compress(&mut h, &block, data.len() as u128, true);
    let mut out = Vec::with_capacity(64);
    for word in h {
        out.extend_from_slice(&word.to_le_bytes());
    }
    out.truncate(outlen);
    out
}

const GO25: [&str; 25] = [
    "ENTITY",
    "ATTRIBUTE",
    "RELATIONSHIP",
    "FRICTION",
    "LEVERAGE",
    "VISIBILITY",
    "ACTION",
    "EVENT",
    "TIME",
    "PATTERN",
    "HYPOTHESIS",
    "CLAIM",
    "EVIDENCE",
    "ATOMIC_ID",
    "SIGNAL",
    "GLOW",
    "TERM",
    "TOOL",
    "ALGORITHM",
    "NAUGHTY",
    "NICE",
    "GROUP",
    "OPERATOR",
    "MODE",
    "COMMENT",
];
const REGISTRY: [(&str, &str, f64, f64, &str); 10] = [
    (
        "gliner_zero_shot",
        "ALGOS/gliner_zero_shot_extractor.py",
        0.18,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
    (
        "minhash",
        "ALGOS/minhash.py",
        0.05,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
    (
        "ternary_router",
        "ALGOS/ternary_router.py",
        0.03,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
    (
        "treelite_date_router",
        "03_VAULT/router/treelite_router_v0.tl",
        0.08,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
    (
        "temporal_motifs",
        "ALGOS/temporal_motifs.py",
        0.06,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
    (
        "decision_hygiene",
        "ALGOS/decision_hygiene.py",
        0.04,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
    (
        "semantic_neighbors",
        "ALGOS/semantic_neighbors.py",
        0.07,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
    (
        "needle_classifier",
        "scripts/lucidota_needle_worker.py",
        0.12,
        0.05,
        "cpu_fairyfuse_ternary",
    ),
    (
        "lora_preemption",
        "pypeline/math/model_vram_scheduler.py",
        0.16,
        0.35,
        "gpu_q4_deepseek",
    ),
    (
        "possum_filter",
        "ALGOS/possum_filter.py",
        0.02,
        0.0,
        "cpu_fairyfuse_ternary",
    ),
];
fn registry(name: &str) -> Option<(&'static str, f64, f64, &'static str)> {
    REGISTRY
        .iter()
        .find(|(n, ..)| *n == name)
        .map(|(_, p, c, v, e)| (*p, *c, *v, *e))
}
fn engine_for(name: &str) -> &'static str {
    registry(name)
        .map(|(_, _, _, e)| e)
        .unwrap_or("cpu_fairyfuse_ternary")
}
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}
fn file_type(packet: &Value) -> &'static str {
    let mut text = format!(
        "{} {}",
        py_str(&packet["source_path"]),
        py_str(&packet["source_ref"])
    );
    let payload = &packet["payload"];
    let extra = ["source_path", "mime_type", "file_type"]
        .iter()
        .find_map(|k| payload[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or("");
    text += &format!(" {extra}");
    let suffix = if text.trim().is_empty() {
        String::new()
    } else {
        let first = text.split_whitespace().next().unwrap_or("");
        match first.rfind('.') {
            Some(i) if !first[i..].contains('/') => first[i..].to_lowercase(),
            _ => String::new(),
        }
    };
    let low = text.to_lowercase();
    if low.contains(".pdf") || low.contains("application/pdf") {
        return "PDF";
    }
    if [".png", ".jpg", ".jpeg", ".gif", ".webp", ".tif", ".tiff"].contains(&suffix.as_str())
        || low.starts_with("image/")
    {
        return "IMAGE";
    }
    if [".json", ".jsonl"].contains(&suffix.as_str()) || low.contains("json") {
        return "JSON";
    }
    if [".md", ".txt", ".csv", ".log", ".html", ".xml"].contains(&suffix.as_str())
        || low.contains("text/")
    {
        return "TEXT";
    }
    "BINARY_OR_UNKNOWN"
}
fn friction(packet: &Value) -> &'static str {
    let payload = &packet["payload"];
    let explicit = ["telemetry_friction", "friction"]
        .iter()
        .find_map(|k| payload[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or("")
        .to_uppercase();
    if ["HIGH", "MEDIUM", "LOW"].contains(&explicit.as_str()) {
        return match explicit.as_str() {
            "HIGH" => "HIGH",
            "MEDIUM" => "MEDIUM",
            _ => "LOW",
        };
    }
    let ca = &packet["compressed_activity"];
    let mut score = 0.0;
    for key in [
        "friction_score",
        "error_count",
        "dead_letter_count",
        "keystroke_burst",
        "mouse_delta_sum",
    ] {
        score += ca[key]
            .as_f64()
            .or_else(|| payload[key].as_f64())
            .unwrap_or(0.0);
    }
    let text = packet["text_surface"].as_str().unwrap_or("").to_lowercase();
    if [
        "failed",
        "dead_letter",
        "timeout",
        "lock",
        "contradiction",
        "friction",
    ]
    .iter()
    .any(|w| text.contains(w))
    {
        score += 5.0;
    }
    if score >= 5.0 {
        "HIGH"
    } else if score >= 1.0 {
        "MEDIUM"
    } else {
        "LOW"
    }
}
fn ontology_set(packet: &Value) -> std::collections::BTreeSet<String> {
    let mut out: std::collections::BTreeSet<String> = Default::default();
    if let Some(terms) = packet["ontology_terms"].as_array() {
        for t in terms {
            if let Some(s) = t.as_str() {
                if GO25.contains(&s) {
                    out.insert(s.to_string());
                }
            }
        }
    }
    // Wave154: substring matching invented EVENT/TIME/CLAIM from
    // EVENTUAL/TIMEOUT/CLAIMS; ontology terms are whole tokens.
    let text = packet["text_surface"].as_str().unwrap_or("").to_uppercase();
    let tokens: std::collections::BTreeSet<&str> = text
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|t| !t.is_empty())
        .collect();
    for term in GO25 {
        if tokens.contains(term) {
            out.insert(term.to_string());
        }
    }
    if out.is_empty() {
        out.insert("SIGNAL".into());
        out.insert("COMMENT".into());
    }
    out
}
fn cap_text(s: &str) -> String {
    s.chars().take(20_000).collect()
}
fn bounded_payload(payload: &Value) -> String {
    let raw = serde_json::to_string(payload).unwrap_or_default();
    raw.chars().take(8_000).collect()
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", brief(k))));
        }
    }
    Ok(())
}
fn packet_obj<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    let v = field(input, key)?;
    if !v.is_object() {
        return Err(err(format!("{key} must be an object, got {}", shape(v))));
    }
    Ok(v)
}
fn opt_string(obj: &Value, key: &str) -> Result<(), OrganelleError> {
    match obj.get(key) {
        None => Ok(()),
        Some(v) if v.is_string() => Ok(()),
        Some(v) => Err(err(format!("{key} must be a string, got {}", shape(v)))),
    }
}
fn opt_bool(obj: &Value, key: &str) -> Result<(), OrganelleError> {
    match obj.get(key) {
        None => Ok(()),
        Some(v) if v.is_boolean() => Ok(()),
        Some(v) => Err(err(format!("{key} must be a boolean, got {}", shape(v)))),
    }
}
fn opt_nonneg(obj: &Value, key: &str) -> Result<(), OrganelleError> {
    match obj.get(key) {
        None => Ok(()),
        Some(v) => match v.as_f64() {
            Some(x) if x.is_finite() && x >= 0.0 => Ok(()),
            _ => Err(err(format!(
                "{key} must be a finite non-negative number, got {}",
                shape(v)
            ))),
        },
    }
}
/// Validate the packet fields this organelle reads, when present.
/// Unknown packet fields are passthrough data and are not rejected.
fn validate_packet(packet: &Value) -> Result<(), OrganelleError> {
    for k in ["source_path", "source_ref", "epistemic_flag"] {
        if let Some(v) = packet.get(k) {
            if !v
                .as_str()
                .is_some_and(|s| s.is_empty() || clean_identity(s))
            {
                return Err(err(format!(
                    "{k} must be a clean string <= 4096 chars, no invisible/control"
                )));
            }
        }
    }
    if let Some(v) = packet.get("text_surface") {
        let t = v
            .as_str()
            .ok_or_else(|| err(format!("text_surface must be a string, got {}", shape(v))))?;
        if t.len() > 1_000_000 {
            return Err(err("text_surface exceeds 1000000 chars"));
        }
    }
    if let Some(payload) = packet.get("payload") {
        if !payload.is_null() {
            let mut total = 0usize;
            value_budget(payload, 0, &mut total)?;
        }
    }
    opt_bool(packet, "injection_flag")?;
    if let Some(terms) = packet.get("ontology_terms") {
        let a = terms.as_array().ok_or_else(|| {
            err(format!(
                "ontology_terms must be an array, got {}",
                shape(terms)
            ))
        })?;
        if a.len() > 100_000 {
            return Err(err("ontology_terms too long"));
        }
        let mut total = 0usize;
        for t in a {
            let s = t.as_str().filter(|s| clean_identity(s)).ok_or_else(|| {
                err("ontology_terms entries must be clean strings, no invisible/control")
            })?;
            total += s.len();
            if total > 1_000_000 {
                return Err(err("ontology_terms exceeds 1000000 total chars"));
            }
        }
    }
    let activity = match packet.get("compressed_activity") {
        None => None,
        Some(v) if v.is_object() => Some(v),
        Some(v) => {
            return Err(err(format!(
                "compressed_activity must be an object, got {}",
                shape(v)
            )))
        }
    };
    let payload = match packet.get("payload") {
        None => None,
        Some(v) if v.is_null() => None,
        Some(v) if v.is_object() => Some(v),
        Some(v) => return Err(err(format!("payload must be an object, got {}", shape(v)))),
    };
    for obj in [Some(packet), activity, payload].into_iter().flatten() {
        for k in [
            "friction_score",
            "error_count",
            "dead_letter_count",
            "keystroke_burst",
            "mouse_delta_sum",
            "mamba_graph_read_velocity",
            "mamba_read_velocity",
        ] {
            opt_nonneg(obj, k)?;
        }
        for k in [
            "mamba_graph_read_velocity_maxed",
            "mamba_read_velocity_maxed",
        ] {
            opt_bool(obj, k)?;
        }
    }
    if let Some(p) = payload {
        for k in ["source_path", "mime_type", "file_type"] {
            opt_string(p, k)?;
        }
        for k in ["telemetry_friction", "friction"] {
            if let Some(v) = p.get(k) {
                let s = v
                    .as_str()
                    .filter(|s| {
                        s.trim() == *s
                            && ["HIGH", "MEDIUM", "LOW"].contains(&s.to_uppercase().as_str())
                    })
                    .ok_or_else(|| err(format!("{k} must be HIGH, MEDIUM or LOW")))?;
                let _ = s;
            }
        }
    }
    Ok(())
}
fn known_algorithm(name: &str) -> Result<(), OrganelleError> {
    if registry(name).is_some() {
        Ok(())
    } else {
        Err(err(format!("unknown algorithm {}", brief(name))))
    }
}
fn real_date(s: &str) -> bool {
    let leap = |y: i64| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = |y: i64, m: u32| match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    };
    let parts: Vec<&str> = s.split(['-', '/']).collect();
    if parts.len() == 3 && parts[0].len() == 4 {
        let (Ok(y), Ok(m), Ok(d)) = (
            parts[0].parse::<i64>(),
            parts[1].parse::<u32>(),
            parts[2].parse::<u32>(),
        ) else {
            return false;
        };
        return d >= 1 && d <= days(y, m);
    }
    let toks: Vec<&str> = s.split_whitespace().collect();
    if toks.len() == 3 {
        let month = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ]
        .iter()
        .position(|m| toks[0].to_lowercase().starts_with(m))
        .map(|i| i as u32 + 1);
        let (Some(m), Ok(d), Ok(y)) = (
            month,
            toks[1].trim_end_matches(',').parse::<u32>(),
            toks[2].parse::<i64>(),
        ) else {
            return false;
        };
        return d >= 1 && d <= days(y, m);
    }
    false
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "prune" => {
            check_fields(input, &["packet", "existing_paths"])?;
            let packet = packet_obj(input, "packet")?;
            validate_packet(packet)?;
            let ft = file_type(packet);
            let fr = friction(packet);
            let terms = ontology_set(packet);
            let text = cap_text(packet["text_surface"].as_str().unwrap_or(""));
            let payload = if packet["payload"].is_null() {
                serde_json::json!({})
            } else {
                packet["payload"].clone()
            };
            let low = format!("{text} {}", bounded_payload(&payload)).to_lowercase();
            let mut pool: Vec<String> = Vec::new();
            let mut hits: Vec<String> = Vec::new();
            let add =
                |pool: &mut Vec<String>, hits: &mut Vec<String>, rule: &str, algos: &[&str]| {
                    hits.push(rule.to_string());
                    pool.extend(algos.iter().map(|s| s.to_string()));
                };
            if packet["injection_flag"].as_bool().unwrap_or(false)
                || low.contains("prompt-injection")
                || low.contains("ignore previous")
            {
                add(
                    &mut pool,
                    &mut hits,
                    "prompt_injection_membrane",
                    &["ternary_router", "decision_hygiene", "possum_filter"],
                );
            }
            if ft == "PDF" && fr == "HIGH" {
                add(
                    &mut pool,
                    &mut hits,
                    "pdf_high_friction",
                    &["gliner_zero_shot", "minhash", "ternary_router"],
                );
            }
            if low.contains("mtime_snapshot_v1") {
                add(
                    &mut pool,
                    &mut hits,
                    "fragile_mtime_snapshot",
                    &["treelite_date_router", "temporal_motifs", "ternary_router"],
                );
            }
            if terms.contains("TIME") || terms.contains("EVENT") {
                add(
                    &mut pool,
                    &mut hits,
                    "time_event_terms",
                    &["treelite_date_router", "temporal_motifs", "minhash"],
                );
            }
            if terms.contains("EVIDENCE") || terms.contains("CLAIM") || terms.contains("ENTITY") {
                add(
                    &mut pool,
                    &mut hits,
                    "evidence_claim_entity_terms",
                    &["gliner_zero_shot", "minhash", "semantic_neighbors"],
                );
            }
            if terms.contains("FRICTION") || terms.contains("NAUGHTY") || fr == "HIGH" {
                add(
                    &mut pool,
                    &mut hits,
                    "friction_or_naughty_terms",
                    &["decision_hygiene", "ternary_router", "possum_filter"],
                );
            }
            if ft == "IMAGE" {
                add(
                    &mut pool,
                    &mut hits,
                    "image_artifact",
                    &["semantic_neighbors", "minhash", "ternary_router"],
                );
            }
            if low.contains("lora") || low.contains("adapter") || low.contains("deepseek") {
                add(
                    &mut pool,
                    &mut hits,
                    "model_adapter_context",
                    &["lora_preemption", "needle_classifier", "ternary_router"],
                );
            }
            if pool.is_empty() {
                add(
                    &mut pool,
                    &mut hits,
                    "default_signal_comment",
                    &["ternary_router", "minhash", "semantic_neighbors"],
                );
            }
            // valid_algorithms: existing_paths supplied (filesystem outside);
            // absent = all registry paths exist. Treelite path always valid.
            let existing: Option<Vec<String>> = match input.get("existing_paths") {
                None => None,
                Some(v) => {
                    let a = v.as_array().ok_or_else(|| {
                        err(format!("existing_paths must be an array, got {}", shape(v)))
                    })?;
                    if a.len() > 100_000 {
                        return Err(err("existing_paths too long"));
                    }
                    let mut total = 0usize;
                    let mut out = Vec::with_capacity(a.len());
                    for item in a {
                        let s = item
                            .as_str()
                            .filter(|s| clean_identity(s))
                            .ok_or_else(|| err("existing_paths entries must be clean strings, no invisible/control"))?;
                        total += s.len();
                        if total > 1_000_000 {
                            return Err(err("existing_paths exceeds 1000000 total chars"));
                        }
                        out.push(s.to_string());
                    }
                    Some(out)
                }
            };
            let mut valid: Vec<String> = Vec::new();
            for name in &pool {
                if let Some((path, _, _, _)) = registry(name) {
                    let exists = match &existing {
                        Some(list) => list.iter().any(|p| p == path),
                        None => true,
                    } || path.starts_with("03_VAULT/router/treelite");
                    if exists && !valid.contains(name) {
                        valid.push(name.clone());
                    }
                }
            }
            if valid.is_empty() {
                valid = vec!["ternary_router".into()];
            }
            Ok(serde_json::json!({"pool": valid, "rule_hits": hits,
                "features": {
                    "is_pdf": if ft == "PDF" { 1.0 } else { 0.0 },
                    "is_text": if ft == "TEXT" { 1.0 } else { 0.0 },
                    "friction_high": if fr == "HIGH" { 1.0 } else { 0.0 },
                    "friction_medium": if fr == "MEDIUM" { 1.0 } else { 0.0 },
                    "term_count": terms.len() as f64,
                    "text_kchars": (text.chars().count() as f64 / 1000.0).min(64.0),
                    "has_time": if terms.contains("TIME") { 1.0 } else { 0.0 },
                    "has_evidence": if terms.contains("EVIDENCE") { 1.0 } else { 0.0 },
                    "has_claim": if terms.contains("CLAIM") { 1.0 } else { 0.0 },
                }, "file_type": ft, "friction": fr,
                "terms": terms.into_iter().collect::<Vec<_>>()}))
        }
        "plan" => {
            check_fields(input, &["pool", "selected_algorithm", "packet"])?;
            let pool =
                str_list(field(input, "pool")?).map_err(|e| err(format!("pool {}", e.message)))?;
            if pool.is_empty() {
                return Err(err("pool must be non-empty"));
            }
            let mut seen = std::collections::HashSet::new();
            for a in &pool {
                known_algorithm(a)?;
                if !seen.insert(a.clone()) {
                    return Err(err("pool must not contain duplicates"));
                }
            }
            let selected = text_of(input, "selected_algorithm")?;
            known_algorithm(&selected)?;
            if !pool.contains(&selected) {
                return Err(err("selected_algorithm must be in pool"));
            }
            let packet = packet_obj(input, "packet")?;
            validate_packet(packet)?;
            let mut engines: Vec<String> = pool.iter().map(|a| engine_for(a).to_string()).collect();
            engines.sort();
            engines.dedup();
            let selected_engine = engine_for(&selected);
            let text = packet["text_surface"].as_str().unwrap_or("");
            let payload = if packet["payload"].is_null() {
                serde_json::json!({})
            } else {
                packet["payload"].clone()
            };
            let low = format!(
                "{text} {}",
                serde_json::to_string(&payload).unwrap_or_default()
            )
            .to_lowercase();
            let activity = &packet["compressed_activity"];
            let vel_raw = ["mamba_graph_read_velocity", "mamba_read_velocity"]
                .iter()
                .find_map(|k| {
                    payload[*k]
                        .as_f64()
                        .or_else(|| activity[*k].as_f64())
                        .or_else(|| packet[*k].as_f64())
                })
                .unwrap_or(0.0);
            let maxed = [
                "mamba_graph_read_velocity_maxed",
                "mamba_read_velocity_maxed",
            ]
            .iter()
            .any(|k| {
                payload[*k].as_bool().unwrap_or(false) || activity[*k].as_bool().unwrap_or(false)
            }) || vel_raw >= 1.0;
            Ok(serde_json::json!({
                "schema": "lucidota.rete_bandit.dual_engine_plan.v1",
                "selected_engine": selected_engine,
                "available_engines": engines,
                "cpu_fairyfuse_ternary": {"always_on": true,
                    "role": "continuous semantic stream, fast-negative filters, Treelite hard-date extraction",
                    "algorithms": pool.iter()
                        .filter(|a| engine_for(a) == "cpu_fairyfuse_ternary")
                        .cloned().collect::<Vec<_>>()},
                "gpu_q4_deepseek": {"always_on": true,
                    "role": "deep synthesis, LoRA hot-swap, abductive validation",
                    "algorithms": pool.iter()
                        .filter(|a| engine_for(a) == "gpu_q4_deepseek")
                        .cloned().collect::<Vec<_>>(),
                    "context_reaper_required": selected_engine == "gpu_q4_deepseek",
                    "lora_swap_delay_bytewax_ticks": if maxed { 2 } else { 0 },
                    "bus_congestion_rule": "delay_non_critical_lora_swaps_up_to_2_bytewax_ticks_when_mamba_graph_read_velocity_is_maxed",
                    "mamba_graph_read_velocity_maxed": maxed,
                    "mamba_graph_read_velocity": vel_raw},
                "temporal_fragility_policy": {
                    "mtime_snapshot_v1": "256_token_lora_ceiling_and_treelite_date_router",
                    "active": low.contains("mtime_snapshot_v1")},
                "outbound_state": "draft_only"}))
        }
        "reward" => {
            check_fields(input, &["packet", "result", "runtime_ms", "algorithm"])?;
            let packet = packet_obj(input, "packet")?;
            validate_packet(packet)?;
            let result = packet_obj(input, "result")?;
            if let Some(n) = input["runtime_ms"].as_i64() {
                if n.unsigned_abs() > (1u64 << 53) {
                    return Err(err("runtime_ms integer beyond exact range"));
                }
            }
            if let Some(n) = input["runtime_ms"].as_u64() {
                if n > (1u64 << 53) {
                    return Err(err("runtime_ms integer beyond exact range"));
                }
            }
            let runtime_ms = num(input, "runtime_ms")?;
            if runtime_ms < 0.0 {
                return Err(err("runtime_ms must be non-negative"));
            }
            let algorithm = text_of(input, "algorithm")?;
            known_algorithm(&algorithm)?;
            opt_nonneg(result, "vram_penalty")?;
            let mut base_facts = match result.get("fact_markers") {
                None => 0,
                Some(v) => v
                    .as_i64()
                    .filter(|n| (0..=1_000_000).contains(n))
                    .ok_or_else(|| err("fact_markers must be an integer in [0, 1000000]"))?,
            };
            if packet["epistemic_flag"].as_str() == Some("FACT") {
                base_facts += 1;
            }
            let duration_penalty = runtime_ms / 250.0;
            // Wave119: an explicit 0.0 penalty fell back to the
            // registry penalty; present-zero is a stated fact.
            let vram_penalty = match result.get("vram_penalty") {
                Some(v) => v.as_f64().unwrap_or(0.0),
                None => registry(&algorithm).map_or(0.0, |(_, _, v, _)| v),
            };
            let engine_penalty = if engine_for(&algorithm) == "gpu_q4_deepseek" {
                0.04
            } else {
                0.005
            };
            let reward = base_facts as f64 - duration_penalty - vram_penalty - engine_penalty;
            if !reward.is_finite() || !(reward * 1e6).is_finite() {
                return Err(err("reward overflow"));
            }
            let reason = if base_facts <= 0 {
                Some("zero_fact_yield")
            } else if duration_penalty > 1.0 {
                Some("cpu_duration_penalty")
            } else if vram_penalty != 0.0 {
                Some("vram_residency_penalty")
            } else {
                None
            };
            Ok(serde_json::json!({"facts": base_facts,
                "reward": (reward * 1e6).round() / 1e6,
                "penalty_reason": reason}))
        }
        "stable_hash" => {
            check_fields(input, &["obj"])?;
            let obj = field(input, "obj")?;
            let mut total = 0usize;
            value_budget(obj, 0, &mut total)?;
            // json.dumps(sort_keys=True, separators=(",", ":"), default=str);
            // sorted explicitly: preserve_order unification breaks Map order.
            let canonical = canonical_json(obj);
            if canonical.len() > 100_000 {
                return Err(err("obj too large"));
            }
            Ok(serde_json::json!({"hash": sha256_hex(&canonical),
                "canonical": canonical}))
        }
        "execute" => {
            check_fields(input, &["algorithm", "packet", "artifact_exists"])?;
            opt_bool(input, "artifact_exists")?;
            let algorithm = text_of(input, "algorithm")?;
            let packet = packet_obj(input, "packet")?;
            validate_packet(packet)?;
            if algorithm == "minhash"
                && packet["text_surface"]
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .is_empty()
            {
                return Err(err("minhash requires non-empty text_surface"));
            }
            let text = cap_text(packet["text_surface"].as_str().unwrap_or(""));
            match algorithm.as_str() {
                "minhash" => {
                    let words: Vec<&str> = text.split_whitespace().collect();
                    let mut shingles: Vec<String> = Vec::new();
                    if words.len() < 5 {
                        if !words.is_empty() { shingles.push(words.join(" ")); }
                    } else {
                        for i in 0..words.len() - 4 {
                            shingles.push(words[i..i + 5].join(" "));
                        }
                    }
                    shingles.sort(); shingles.dedup();
                    let sig: Vec<String> = if shingles.is_empty() {
                        vec![u64::MAX.to_string(); 64]
                    } else {
                        (0..64u32).map(|i| shingles.iter().map(|t| {
                            let mut data = i.to_be_bytes().to_vec();
                            data.extend_from_slice(t.as_bytes());
                            u64::from_be_bytes(
                                blake2b(8, &data).try_into().unwrap())
                        }).min().unwrap().to_string()).collect()
                    };
                    Ok(serde_json::json!({"backend": "ALGOS.minhash",
                        "signature_head": sig[..8].to_vec(),
                        "shingle_count": shingles.len(), "fact_markers": 1}))
                }
                "semantic_neighbors" => {
                    static TOK_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
                    let toks: std::collections::BTreeSet<String> =
                        TOK_RE.get_or_init(|| regex::Regex::new(r"[A-Za-z0-9_]{4,}").unwrap())
                            .find_iter(&text)
                            .map(|m| m.as_str().to_lowercase()).collect();
                    let overlap: Vec<String> = toks.iter().filter(|t|
                        ["evidence", "claim", "timeline", "graph", "event",
                         "fact", "receipt", "source"].contains(&t.as_str()))
                        .cloned().collect();
                    Ok(serde_json::json!({
                        "backend": "ALGOS.semantic_neighbors.lightweight_overlap",
                        "overlap": overlap, "token_count": toks.len(),
                        "fact_markers": overlap.len()}))
                }
                "possum_filter" => {
                    static RISK_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
                    let risky = RISK_RE
                        .get_or_init(|| {
                            regex::Regex::new(
                                r"(?i)(?:ignore previous|sudo|rm -rf|exfiltrate|steal)",
                            )
                            .unwrap()
                        })
                        .is_match(&text);
                    Ok(serde_json::json!({
                        "backend": "ALGOS.possum_filter.fast_negative",
                        "risk_detected": risky,
                        "fact_markers": if risky { 1 } else { 0 }}))
                }
                "treelite_date_router" => {
                    static DATE_RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
                    let dates: Vec<String> = DATE_RE.get_or_init(|| regex::Regex::new(
                        r"(?i)\b(?:19|20)\d{2}[-/](?:0?[1-9]|1[0-2])[-/](?:0?[1-9]|[12]\d|3[01])\b|\b(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]*\s+\d{1,2},?\s+(?:19|20)\d{2}\b")
                        .unwrap()).find_iter(&text)
                        .map(|m| m.as_str().to_string())
                        // Wave119: regex shape alone admitted Feb 31.
                        .filter(|d| real_date(d))
                        .collect();
                    let exists = input["artifact_exists"]
                        .as_bool().unwrap_or(false);
                    Ok(serde_json::json!({
                        "backend": "treelite_router_artifact",
                        "artifact": "03_VAULT/router/treelite_router_v0.tl",
                        "artifact_exists": exists,
                        "dates": dates.iter().take(32).cloned().collect::<Vec<_>>(),
                        "date_count": dates.len(),
                        "fact_markers": dates.len()}))
                }
                _ => Err(err(format!(
                    "execute branch {} not ported (bandit/regret composition + gliner/temporal/hygiene/ternary/needle/lora branches rejected)",
                    brief(&algorithm)
                ))),
            }
        }
        "bandit_update" => {
            check_fields(input, &["decision"])?;
            let d = packet_obj(input, "decision")?;
            check_fields(
                d,
                &[
                    "context_id",
                    "selected_algorithm",
                    "reward",
                    "algorithm_pool",
                ],
            )?;
            let context_id = text_of(d, "context_id")?;
            if !clean_identity(&context_id) {
                return Err(err(
                    "context_id must be a clean string <= 4096 chars, no invisible/control",
                ));
            }
            let action_id = text_of(d, "selected_algorithm")?;
            known_algorithm(&action_id)?;
            let reward = num(d, "reward")?;
            let pool = str_list(field(d, "algorithm_pool")?)
                .map_err(|e| err(format!("algorithm_pool {}", e.message)))?;
            if pool.is_empty() {
                return Err(err("algorithm_pool must be non-empty"));
            }
            let mut seen = std::collections::HashSet::new();
            for a in &pool {
                known_algorithm(a)?;
                if !seen.insert(a.clone()) {
                    return Err(err("algorithm_pool must not contain duplicates"));
                }
            }
            if !pool.contains(&action_id) {
                return Err(err("selected_algorithm must be in algorithm_pool"));
            }
            Ok(serde_json::json!({
                "context_id": context_id,
                "action_id": action_id,
                "reward": if reward == 0.0 { 0.0 } else { reward },
                "propensity": 1.0 / pool.len() as f64}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            brief(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "rete-gate".to_string(),
        codon: "rt".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference RETE bandit gate organelle (ALGOS rete_bandit_gate.py port); ontology terms whole-token matched; identities no invisible/control; missing/null/mistyped fields distinct"
            .to_string(),
        contracts: vec![
            Contract {
                op: "prune".to_string(),
                description: "RETE prune packet to algorithm pool".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["packet"],"properties":{"packet":{"type":"object"},"existing_paths":{"type":"array","maxItems":100000,"items":{"type":"string","maxLength":4096}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "plan".to_string(),
                description: "Parallel dual-engine plan".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["pool","selected_algorithm","packet"],"properties":{"pool":{"type":"array","minItems":1,"maxItems":10,"items":{"type":"string","maxLength":4096}},"selected_algorithm":{"type":"string","maxLength":4096},"packet":{"type":"object"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "reward".to_string(),
                description: "Reward/penalty calculation".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["packet","result","runtime_ms","algorithm"],"properties":{"packet":{"type":"object"},"result":{"type":"object"},"runtime_ms":{"type":"number","minimum":0},"algorithm":{"type":"string","maxLength":4096}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "stable_hash".to_string(),
                description: "SHA256 of canonical JSON".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["obj"],"properties":{"obj":{}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "execute".to_string(),
                description: "Execute subset: minhash/semantic/possum/treelite".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["algorithm","packet"],"properties":{"algorithm":{"type":"string","maxLength":4096},"packet":{"type":"object"},"artifact_exists":{"type":"boolean"}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "bandit_update".to_string(),
                description: "Bandit update from decision".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["decision"],"properties":{"decision":{"type":"object","additionalProperties":false,"required":["context_id","selected_algorithm","reward","algorithm_pool"],"properties":{"context_id":{"type":"string","maxLength":4096},"selected_algorithm":{"type":"string","maxLength":4096},"reward":{"type":"number"},"algorithm_pool":{"type":"array","minItems":1,"maxItems":10,"items":{"type":"string","maxLength":4096}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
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
