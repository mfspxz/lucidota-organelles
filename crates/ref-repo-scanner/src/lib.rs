//! ref-repo-scanner (codon `rw`) — port of remote-migrations/diogenes/scripts/groq_repo_scanner.py (A66) (batch10 lane AB). ReadOnly, Proven.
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
fn str_list(v: &Value, what: &str) -> Result<Vec<String>, OrganelleError> {
    let a = v
        .as_array()
        .ok_or_else(|| err(format!("{what}: expected array, got {}", shape(v))))?;
    if a.len() > 100_000 {
        return Err(err("string array capped at 100000"));
    }
    a.iter()
        .enumerate()
        .map(|(i, x)| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err(format!("{what}[{i}]: expected string, got {}", shape(x))))
        })
        .collect()
}
fn ident_ok(s: &str) -> bool {
    // Wave105: invisible/bidi lookalikes evaded the skip filter.
    canonical(s)
}

#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let v = field(input, key)?;
    v.as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key}: expected string, got {}", shape(v))))
}
#[allow(dead_code)]
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// Wave142: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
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
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave142: name the actual JSON shape; missing vs null vs mistyped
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
#[allow(dead_code)]
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let o = input
        .as_object()
        .ok_or_else(|| err(format!("object input required, got {}", shape(input))))?;
    for k in o.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn pos_int(input: &Value, key: &str) -> Result<u64, OrganelleError> {
    pos_int_label(input, key, key)
}
fn pos_int_label(input: &Value, key: &str, label: &str) -> Result<u64, OrganelleError> {
    let v = input
        .get(key)
        .ok_or_else(|| err(format!("{label}: missing required field")))?;
    v.as_u64()
        .filter(|&x| x > 0 && x <= i64::MAX as u64)
        .ok_or_else(|| {
            err(format!(
                "{label}: expected positive integer, got {}",
                shape(v)
            ))
        })
}
fn nonneg_int(v: &Value, what: &str) -> Result<u64, OrganelleError> {
    v.as_u64().filter(|&x| x <= i64::MAX as u64).ok_or_else(|| {
        err(format!(
            "{what}: expected non-negative integer, got {}",
            shape(v)
        ))
    })
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "sliding_window" => {
            check_fields(input, &["text", "window", "step"])?;
            let window = pos_int(input, "window")? as usize;
            let step = pos_int(input, "step")? as usize;
            let text = text_of(input, "text")?;
            let chars: Vec<char> = text.chars().collect();
            let total = chars.len();
            if total > 1_000_000 {
                return Err(err("text: <=1000000 chars required"));
            }
            if total > 0 {
                let windows = (total - 1) / step + 1;
                if windows > 100_000
                    || (windows as u128) * (window.min(total) as u128) > 100_000_000
                {
                    return Err(err("sliding_window: chunk/work cap exceeded"));
                }
            }
            let mut seen = std::collections::HashSet::new();
            let mut chunks = Vec::new();
            let (mut pos, mut cid, mut skipped) = (0usize, 0usize, 0usize);
            while pos < total {
                let end = pos.saturating_add(window).min(total);
                let slice: String = chars[pos..end].iter().collect();
                let key = sha256_hex(
                    slice
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .as_bytes(),
                );
                if seen.contains(&key) {
                    skipped += 1;
                    if end == total {
                        break;
                    }
                    pos = pos.saturating_add(step);
                    continue;
                }
                seen.insert(key);
                chunks.push(serde_json::json!({"chunk_id":cid,"char_start":pos,"text":slice}));
                cid += 1;
                if end == total {
                    break;
                }
                pos = pos.saturating_add(step);
            }
            Ok(serde_json::json!({"chunks":chunks,"skipped_duplicates":skipped}))
        }
        "char_to_file_line" => {
            check_fields(input, &["char_pos", "geometry"])?;
            let pos_v = field(input, "char_pos")?;
            let pos = nonneg_int(pos_v, "char_pos")?;
            let geo_v = field(input, "geometry")?;
            let geo = geo_v
                .as_array()
                .ok_or_else(|| err(format!("geometry: expected array, got {}", shape(geo_v))))?;
            // Validate the sorted, non-overlapping, end-exclusive spans the
            // binary search assumes; malformed geometry used to silently
            // resolve to the wrong file or "unknown".
            if geo.len() > 100_000 {
                return Err(err("geometry: capped at 100000 entries"));
            }
            let mut spans: Vec<(u64, u64, String, u64)> = Vec::new();
            for (gi, g) in geo.iter().enumerate() {
                let go = g.as_object().ok_or_else(|| {
                    err(format!("geometry[{gi}]: expected object, got {}", shape(g)))
                })?;
                for k in go.keys() {
                    if !["file", "char_start", "char_end", "line_count"].contains(&k.as_str()) {
                        return Err(err(format!("geometry[{gi}]: unknown field {}", echo(k))));
                    }
                }
                let file_v = g
                    .get("file")
                    .ok_or_else(|| err(format!("geometry[{gi}].file: missing required field")))?;
                let file = file_v.as_str().ok_or_else(|| {
                    err(format!(
                        "geometry[{gi}].file: expected string, got {}",
                        shape(file_v)
                    ))
                })?;
                if !ident_ok(file) {
                    return Err(err(format!("geometry[{gi}].file: canonical identity required (non-blank unpadded string)")));
                }
                let start_v = g.get("char_start").ok_or_else(|| {
                    err(format!("geometry[{gi}].char_start: missing required field"))
                })?;
                let start = nonneg_int(start_v, &format!("geometry[{gi}].char_start"))?;
                let end_v = g.get("char_end").ok_or_else(|| {
                    err(format!("geometry[{gi}].char_end: missing required field"))
                })?;
                let end = nonneg_int(end_v, &format!("geometry[{gi}].char_end"))?;
                let lines = pos_int_label(g, "line_count", &format!("geometry[{gi}].line_count"))?;
                if start >= end {
                    return Err(err("geometry char_start < char_end required"));
                }
                if let Some(prev) = spans.last() {
                    if start < prev.1 {
                        return Err(err("geometry spans must be sorted and non-overlapping"));
                    }
                }
                spans.push((start, end, file.to_string(), lines));
            }
            let (mut lo, mut hi) = (0isize, spans.len() as isize - 1);
            while lo <= hi {
                let mid = ((lo + hi) / 2) as usize;
                let (s, e, file, lines) = &spans[mid];
                if pos < *s {
                    hi = mid as isize - 1;
                } else if pos >= *e {
                    lo = mid as isize + 1;
                } else {
                    let line = ((pos - s) as u128 * *lines as u128 / (e - s) as u128 + 1) as u64;
                    return Ok(serde_json::json!({"file":file,"line":line}));
                }
            }
            Ok(serde_json::json!({"file":"unknown","line":0}))
        }
        "skip_filter" => {
            const EXT: [&str; 35] = [
                ".pyc",
                ".pyo",
                ".so",
                ".o",
                ".a",
                ".lib",
                ".dll",
                ".exe",
                ".bin",
                ".pkl",
                ".pt",
                ".gguf",
                ".safetensors",
                ".onnx",
                ".jpg",
                ".jpeg",
                ".png",
                ".gif",
                ".ico",
                ".svg",
                ".woff",
                ".ttf",
                ".eot",
                ".mp4",
                ".mp3",
                ".wav",
                ".zip",
                ".tar",
                ".gz",
                ".bz2",
                ".7z",
                ".pdf",
                ".db",
                ".sqlite",
                ".sqlite3",
            ];
            const DIRS: [&str; 10] = [
                ".git",
                "__pycache__",
                "node_modules",
                ".venv",
                "venv",
                ".env",
                "dist",
                "build",
                ".cache",
                ".mypy_cache",
            ];
            check_fields(input, &["paths"])?;
            // Wave105: total path-text budget on borrowed strings
            // before str_list clones / filter lowercases them.
            if let Some(arr) = input["paths"].as_array() {
                let mut budget = 10_000_000usize;
                for p in arr {
                    if let Some(s) = p.as_str() {
                        budget = budget
                            .checked_sub(s.len())
                            .ok_or_else(|| err("paths: total text budget exceeded"))?;
                    }
                }
            }
            let paths_v = field(input, "paths")?;
            let paths = str_list(paths_v, "paths")?;
            for (pi, p) in paths.iter().enumerate() {
                if !ident_ok(p) || p.split(['/', '\\']).any(|c| c.trim() != c) {
                    return Err(err(format!(
                        "paths[{pi}]: canonical identity required (non-blank unpadded string)"
                    )));
                }
            }
            let kept: Vec<String> = paths
                .iter()
                .filter(|p| {
                    let lower = p.to_lowercase();
                    !lower.split(['/', '\\']).any(|c| DIRS.contains(&c))
                        && !EXT.iter().any(|e| lower.ends_with(e))
                })
                .cloned()
                .collect();
            Ok(serde_json::json!({"kept":kept,"skipped":paths.len()-kept.len()}))
        }
        "defaults" => {
            check_fields(input, &[])?;
            Ok(
                serde_json::json!({"default_model":"llama-3.3-70b-versatile",
   "default_window":12000,"default_step":8000,"default_concurrent":40,
   "modes":["security","review","algo","custom"]}),
            )
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "repo-scanner".to_string(),
        codon: "rw".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference Groq repo scanner sliding window kernels (A66 port)".to_string(),
        contracts: vec![
            Contract {
                op: "sliding_window".to_string(),
                description: "Sliding window chunks with whitespace-normalized dedup; chunk/work cap; integers within i64".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text","window","step"],"additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000},"window":{"type":"integer","minimum":1},"step":{"type":"integer","minimum":1}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "char_to_file_line".to_string(),
                description: "Binary-search geometry to file approx line; canonical identity file; sorted non-overlapping spans; char_start < char_end; integers within i64".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["char_pos","geometry"],"additionalProperties":false,"properties":{"char_pos":{"type":"integer","minimum":0},"geometry":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["file","char_start","char_end","line_count"],"properties":{"file":{"type":"string","minLength":1,"maxLength":4096},"char_start":{"type":"integer","minimum":0},"char_end":{"type":"integer","minimum":0},"line_count":{"type":"integer","minimum":1}}}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "skip_filter".to_string(),
                description: "Skip extension/dir filter; canonical identity paths; 10000000 total path text".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["paths"],"additionalProperties":false,"properties":{"paths":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "defaults".to_string(),
                description: "Scanner defaults".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[],"additionalProperties":false,"properties":{}}),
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
