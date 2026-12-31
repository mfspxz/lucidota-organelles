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
fn str_list(v: &Value) -> Result<Vec<String>, OrganelleError> {
    let a = v.as_array().ok_or_else(|| err("string array required"))?;
    if a.len() > 100_000 {
        return Err(err("string array capped at 100000"));
    }
    a.iter()
        .map(|x| {
            x.as_str()
                .map(String::from)
                .ok_or_else(|| err("string array required"))
        })
        .collect()
}
fn ident_ok(s: &str) -> bool {
    // Wave105: invisible/bidi lookalikes evaded the skip filter.
    canonical(s)
}

#[allow(dead_code)]
fn text_of(input: &Value, key: &str) -> Result<String, OrganelleError> {
    input[key]
        .as_str()
        .map(String::from)
        .ok_or_else(|| err(format!("{key} required (string)")))
}
#[allow(dead_code)]
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

/// Wave105: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
#[allow(dead_code)]
/// Wave105: canonical identity (<=4096 chars, no control/invisible/bidi).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty() && s.trim() == s && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}'))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let o = input
        .as_object()
        .ok_or_else(|| err("input object required"))?;
    for k in o.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn pos_int(input: &Value, key: &str) -> Result<u64, OrganelleError> {
    input[key]
        .as_u64()
        .filter(|&v| v > 0 && v <= i64::MAX as u64)
        .ok_or_else(|| err(format!("{key} required (positive integer)")))
}
fn nonneg_int(v: &Value, what: &str) -> Result<u64, OrganelleError> {
    v.as_u64()
        .filter(|&x| x <= i64::MAX as u64)
        .ok_or_else(|| err(format!("{what} required (non-negative integer)")))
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
            let pos = nonneg_int(&input["char_pos"], "char_pos")?;
            let geo = input["geometry"]
                .as_array()
                .ok_or_else(|| err("geometry array"))?;
            // Validate the sorted, non-overlapping, end-exclusive spans the
            // binary search assumes; malformed geometry used to silently
            // resolve to the wrong file or "unknown".
            if geo.len() > 100_000 {
                return Err(err("geometry: capped at 100000 entries"));
            }
            let mut spans: Vec<(u64, u64, String, u64)> = Vec::new();
            for g in geo {
                check_fields(g, &["file", "char_start", "char_end", "line_count"])?;
                let file = g["file"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty() && s.trim() == *s && ident_ok(s))
                    .ok_or_else(|| err("geometry file required (string)"))?;
                let start = nonneg_int(&g["char_start"], "char_start")?;
                let end = nonneg_int(&g["char_end"], "char_end")?;
                let lines = pos_int(g, "line_count")?;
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
            let paths = str_list(&input["paths"])?;
            if paths.len() > 100_000
                || paths.iter().any(|p| {
                    p.trim().is_empty()
                        || p.trim() != p
                        || !ident_ok(p)
                        || p.split(['/', '\\']).any(|c| c.trim() != c)
                })
            {
                return Err(err("paths must be <=100000 non-blank unpadded strings"));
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
                description: "Sliding window chunks with whitespace-normalized dedup".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["text","window","step"],"additionalProperties":false,"properties":{"text":{"type":"string","maxLength":1000000},"window":{"type":"integer","minimum":1},"step":{"type":"integer","minimum":1}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "char_to_file_line".to_string(),
                description: "Binary-search geometry to file approx line".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["char_pos","geometry"],"additionalProperties":false,"properties":{"char_pos":{"type":"integer","minimum":0},"geometry":{"type":"array","maxItems":100000,"items":{"type":"object","additionalProperties":false,"required":["file","char_start","char_end","line_count"],"properties":{"file":{"type":"string","minLength":1,"maxLength":4096},"char_start":{"type":"integer","minimum":0},"char_end":{"type":"integer","minimum":0},"line_count":{"type":"integer","minimum":1}}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "skip_filter".to_string(),
                description: "Skip extension/dir filter".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["paths"],"additionalProperties":false,"properties":{"paths":{"type":"array","maxItems":100000,"items":{"type":"string","minLength":1,"maxLength":4096}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "defaults".to_string(),
                description: "Scanner defaults".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[],"additionalProperties":false,"properties":{}}),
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
