//! org-025 — Reference organelle: entropy-source (codon `es`).
//!
//! Host entropy for Workers and native hosts.
//!
//! This crate has two deliberately separate jobs:
//!
//! 1. Its `fill` operation calls the host CSPRNG directly.  On
//!    `wasm32-unknown-unknown` that is the Workers/WebCrypto host binding
//!    `globalThis.crypto.getRandomValues`, requested in chunks no larger
//!    than WebCrypto's 65,536-byte per-call limit.  On Unix it reads
//!    `/dev/urandom`.
//! 2. Its Cargo features activate the matching upstream `getrandom`
//!    backend in a consumer's dependency graph.  Cargo feature
//!    unification is the mechanism: selecting `getrandom-0_2`,
//!    `getrandom-0_3`, or `getrandom-0_4` makes this crate depend on that
//!    getrandom line with `js` (0.2) or `wasm_js` (0.3/0.4) enabled for
//!    `wasm32-unknown-unknown`, so existing transitive users compile.
//!
//! getrandom 0.3 has one extra requirement that no library crate can set
//! for a consumer: the final build must pass
//! `--cfg getrandom_backend="wasm_js"`.  See `APPLICATION.md` for the
//! exact `.cargo/config.toml` stanza.  Declared valence is Candidate:
//! the bytes are only as trustworthy as the host CSPRNG, which this
//! organelle cannot attest from inside the sandbox.

#[cfg(feature = "organelle")]
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
#[cfg(feature = "organelle")]
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
#[cfg(feature = "organelle")]
use serde_json::Value;
use std::fmt;
use std::sync::Arc;

/// Wave125: extended invisible/bidi set masked; truncation marked.
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                    | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                    | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}

pub const MAX_FILL_BYTES: usize = 65_536;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
const WEB_CRYPTO_MAX_PER_CALL: usize = 65_536;

#[derive(Clone, PartialEq, Eq)]
pub struct EntropyError(pub String);

impl fmt::Debug for EntropyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Wave125: derived Debug echoed the pub field whole/unbounded.
        write!(f, "EntropyError({:?})", bounded(&self.0))
    }
}

impl fmt::Display for EntropyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Wave91: the pub field let callers mint unbounded,
        // control-laden errors; Display echoes bounded/masked.
        write!(f, "entropy-source: {}", bounded(&self.0))
    }
}

impl std::error::Error for EntropyError {}

#[cfg(feature = "organelle")]
fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "entropy-source".to_string(),
        codon: "es".to_string(),
        version: "1.0.0".to_string(),
        description: "reference host-entropy organelle (WebCrypto on WASM; /dev/urandom on Unix); strict invisible/missing-null-mistyped handling"
            .to_string(),
        contracts: vec![Contract {
            op: "fill".to_string(),
            description: "fill a caller-sized buffer from the host CSPRNG; returns hex; strict invisible/missing-null-mistyped handling".to_string(),
            input_schema: serde_json::json!({
                "type": "object",
                "required": ["len"],
                "additionalProperties": false,
                "properties": {
                    "len": {"type": "integer", "minimum": 0, "maximum": MAX_FILL_BYTES, "description": "bytes to fill, 0..=65536"}
                }
            }),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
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

#[cfg(feature = "organelle")]
pub struct EntropySource {
    manifest: OrganelleManifest,
}

#[cfg(feature = "organelle")]
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(EntropySource {
        manifest: manifest(),
    })
}

/// Name of the host source used by this build, for receipts/diagnostics.
pub fn source_name() -> &'static str {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        "crypto.getRandomValues"
    }
    #[cfg(all(unix, not(all(target_arch = "wasm32", target_os = "unknown"))))]
    {
        "/dev/urandom"
    }
    #[cfg(not(any(all(target_arch = "wasm32", target_os = "unknown"), unix)))]
    {
        "unsupported"
    }
}

/// Fill `dest` completely from the host CSPRNG, or return an error.
pub fn fill_bytes(dest: &mut [u8]) -> Result<(), EntropyError> {
    if dest.is_empty() {
        return Ok(());
    }
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        return fill_wasm(dest);
    }
    #[cfg(all(unix, not(all(target_arch = "wasm32", target_os = "unknown"))))]
    {
        return fill_unix(dest);
    }
    #[allow(unreachable_code)]
    Err(EntropyError(format!(
        "no entropy backend for this target (buffer length {})",
        dest.len()
    )))
}

#[cfg(all(unix, not(all(target_arch = "wasm32", target_os = "unknown"))))]
fn fill_unix(dest: &mut [u8]) -> Result<(), EntropyError> {
    use std::io::Read;
    let mut file = std::fs::File::open("/dev/urandom")
        .map_err(|e| EntropyError(format!("open /dev/urandom: {e}")))?;
    file.read_exact(dest)
        .map_err(|e| EntropyError(format!("read /dev/urandom: {e}")))
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn fill_wasm(dest: &mut [u8]) -> Result<(), EntropyError> {
    use wasm_bindgen::JsCast;

    let global = js_sys::global();
    let crypto_value = js_sys::Reflect::get(&global, &wasm_bindgen::JsValue::from_str("crypto"))
        .map_err(|e| EntropyError(format!("read globalThis.crypto: {e:?}")))?;
    let crypto: web_sys::Crypto = crypto_value
        .dyn_into()
        .map_err(|v| EntropyError(format!("globalThis.crypto has unexpected type: {v:?}")))?;

    // WebCrypto rejects views longer than 65,536 bytes.  wasm-bindgen's
    // mutable-slice binding lets the host fill each permitted chunk in
    // place, with no intermediate typed-array copy.
    for chunk in dest.chunks_mut(WEB_CRYPTO_MAX_PER_CALL) {
        crypto
            .get_random_values_with_u8_array(chunk)
            .map_err(|e| EntropyError(format!("crypto.getRandomValues: {e:?}")))?;
    }
    Ok(())
}

#[cfg(feature = "organelle")]
impl Organelle for EntropySource {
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
        match op {
            "fill" => {
                // Wave58: unknown fields (seed/deterministic) were silently
                // ignored; integral-float len (valid JSON Schema integer)
                // was rejected on direct handle.
                // Wave91: non-object input fell through to a misleading
                // len error; missing/mistyped/out-of-range len all
                // collapsed into one message.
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
                let Some(obj) = input.as_object() else {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("input must be an object, got {}", shape(&input)),
                    ));
                };
                for (k, v) in obj {
                    if k != "len" {
                        return Err(OrganelleError::new(
                            "rejected",
                            format!("unknown field \"{}\" (value: {})", bounded(k), shape(v)),
                        ));
                    }
                }
                let Some(len_value) = obj.get("len") else {
                    return Err(OrganelleError::new("rejected", "len missing (required)"));
                };
                if len_value.is_null() {
                    return Err(OrganelleError::new("rejected", "len must not be null"));
                }
                let len = match len_value {
                    v if v.as_u64().is_some() => v.as_u64().unwrap(),
                    v => match v.as_f64() {
                        Some(f) if f.fract() == 0.0 && f > MAX_FILL_BYTES as f64 => {
                            return Err(OrganelleError::new(
                                "rejected",
                                format!("len exceeds max {MAX_FILL_BYTES}"),
                            ));
                        }
                        Some(f)
                            if f.fract() == 0.0 && (0.0..=MAX_FILL_BYTES as f64).contains(&f) =>
                        {
                            f as u64
                        }
                        Some(_) => {
                            return Err(OrganelleError::new(
                                "rejected",
                                format!("len must be an integer in 0..={MAX_FILL_BYTES}"),
                            ));
                        }
                        None => {
                            return Err(OrganelleError::new(
                                "rejected",
                                format!("len must be an integer, got {}", shape(len_value)),
                            ));
                        }
                    },
                };
                // Compare in u64: `len as usize` truncates on 32-bit.
                if len > MAX_FILL_BYTES as u64 {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("len {len} exceeds max {MAX_FILL_BYTES}"),
                    ));
                }
                let mut bytes = vec![0u8; len as usize];
                fill_bytes(&mut bytes).map_err(|e| OrganelleError::failed(e.to_string()))?;
                Ok(serde_json::json!({
                    "bytes_hex": hex::encode(bytes),
                    "len": len,
                    "source": source_name(),
                }))
            }
            _ => Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_bytes_direct() {
        let mut bytes = [0u8; 64];
        fill_bytes(&mut bytes).unwrap();
        assert!(bytes.iter().any(|b| *b != 0));
    }
}

#[cfg(all(test, feature = "organelle"))]
mod organelle_tests {
    use super::*;
    use organelle_host::Host;

    #[test]
    fn fill_shape() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let out = h
            .call(&ctx, "es", "fill", serde_json::json!({"len": 32}))
            .unwrap()
            .output;
        assert_eq!(out["len"], serde_json::json!(32));
        assert_eq!(out["bytes_hex"].as_str().unwrap().len(), 64);
        assert_eq!(out["source"], serde_json::json!(source_name()));
    }

    #[test]
    fn fill_rejects_oversize() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let err = h
            .call(
                &ctx,
                "es",
                "fill",
                serde_json::json!({"len": MAX_FILL_BYTES + 1}),
            )
            .unwrap_err();
        assert_eq!(err.verdict, organelle_host::CallVerdict::Rejected);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
