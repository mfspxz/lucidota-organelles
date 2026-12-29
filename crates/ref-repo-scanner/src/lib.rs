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
fn sha256_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}

pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "sliding_window" => {
            let text = text_of(input, "text")?;
            let window = input["window"].as_u64().unwrap_or(12000) as usize;
            let step = (input["step"].as_u64().unwrap_or(8000) as usize).max(1);
            if window == 0 {
                return Err(err("window > 0"));
            }
            let chars: Vec<char> = text.chars().collect();
            let total = chars.len();
            let mut seen = std::collections::HashSet::new();
            let mut chunks = Vec::new();
            let (mut pos, mut cid, mut skipped) = (0usize, 0usize, 0usize);
            while pos < total {
                let end = (pos + window).min(total);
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
                    pos += step;
                    continue;
                }
                seen.insert(key);
                chunks.push(serde_json::json!({"chunk_id":cid,"char_start":pos,"text":slice}));
                cid += 1;
                if end == total {
                    break;
                }
                pos += step;
            }
            Ok(serde_json::json!({"chunks":chunks,"skipped_duplicates":skipped}))
        }
        "char_to_file_line" => {
            let pos = input["char_pos"].as_i64().unwrap_or(0);
            let geo = input["geometry"].as_array().cloned().unwrap_or_default();
            let (mut lo, mut hi) = (0isize, geo.len() as isize - 1);
            while lo <= hi {
                let mid = ((lo + hi) / 2) as usize;
                let g = &geo[mid];
                let (s, e) = (
                    g["char_start"].as_i64().unwrap_or(0),
                    g["char_end"].as_i64().unwrap_or(0),
                );
                if pos < s {
                    hi = mid as isize - 1;
                } else if pos > e {
                    lo = mid as isize + 1;
                } else {
                    let line = ((pos - s) as f64 / ((e - s).max(1)) as f64
                        * g["line_count"].as_f64().unwrap_or(0.0))
                        as i64
                        + 1;
                    return Ok(serde_json::json!({"file":g["file"],"line":line}));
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
            let paths = str_list(&input["paths"])?;
            let kept: Vec<String> = paths
                .iter()
                .filter(|p| {
                    !p.split('/').any(|c| DIRS.contains(&c))
                        && !EXT.iter().any(|e| p.to_lowercase().ends_with(e))
                })
                .cloned()
                .collect();
            Ok(serde_json::json!({"kept":kept,"skipped":paths.len()-kept.len()}))
        }
        "defaults" => Ok(
            serde_json::json!({"default_model":"llama-3.3-70b-versatile",
   "default_window":12000,"default_step":8000,"default_concurrent":40,
   "modes":["security","review","algo","custom"]}),
        ),
        _ => Err(err(format!("unknown op {op}"))),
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
                input_schema: serde_json::json!({"type":"object","required":["text", "window", "step"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "char_to_file_line".to_string(),
                description: "Binary-search geometry to file approx line".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["char_pos", "geometry"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "skip_filter".to_string(),
                description: "Skip extension/dir filter".to_string(),
                input_schema: serde_json::json!({"type":"object","required":["paths"]}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "defaults".to_string(),
                description: "Scanner defaults".to_string(),
                input_schema: serde_json::json!({"type":"object","required":[]}),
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
