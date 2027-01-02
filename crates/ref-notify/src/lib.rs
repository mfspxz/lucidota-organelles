//! org-021 — Reference organelle: notify (codon `nt`).
//!
//! Queues a notification into a local outbox directory (one JSON file per
//! notification, content-addressed filename). ExternalEffect, requires
//! `notify.send`. Honest contract: the output says `queued`, never `sent` —
//! delivery is a separate system this reference build does not claim.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

/// Wave161: full extended invisible set (U+17B4/B5, U+2028/2029,
/// U+2060-206F, U+2800, U+E0100-E01EF completed).
fn is_invisible_format(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible_format(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}

/// Prose fields (title): bidi/tag/filler refused, but legitimate emoji
/// joiners (ZWJ/ZWNJ) and variation selector are content, not spoofing.
fn is_title_format(c: char) -> bool {
    is_invisible_format(c) && !matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}')
}

/// Wave161: JSON shape name for missing/null/mistyped distinction.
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

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "notify".to_string(),
        codon: "nt".to_string(),
        version: "1.0.0".to_string(),
        description: "reference notification-outbox organelle; strict invisible/missing-null-mistyped handling".to_string(),
        contracts: vec![Contract {
            op: "send".to_string(),
            description: "queue a notification into the local outbox; strict invisible/missing-null-mistyped handling".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["channel", "title", "body"],
                "additionalProperties": false,
                "properties": {
                    "channel": {"type": "string", "minLength": 1, "maxLength": 256, "description": "canonical: non-blank, unpadded, no control/invisible chars"},
                    "title": {"type": "string", "minLength": 1, "maxLength": 4096, "description": "canonical: non-blank, unpadded, no control/invisible chars"},
                    "body": {"type": "string", "maxLength": 100000}
                }
            }),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("notify.send".to_string()),
        }],
        authority: Authority {
            mutation_class: MutationClass::ExternalEffect,
            declared_valence: Valence::Candidate,
            required_capability: Some("notify.send".to_string()),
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

pub struct Notify {
    manifest: OrganelleManifest,
    outbox: String,
}

pub fn organelle() -> Arc<dyn Organelle> {
    organelle_with_outbox(default_outbox())
}

/// Outbox override (tests / harness point all transports at one dir).
pub fn organelle_with_outbox(outbox: String) -> Arc<dyn Organelle> {
    Arc::new(Notify {
        manifest: manifest(),
        outbox,
    })
}

pub fn default_outbox() -> String {
    // Wave125: an empty/blank NOTIFY_OUTBOX was taken literally.
    std::env::var("NOTIFY_OUTBOX")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            let mut p = std::env::temp_dir();
            p.push("organelle-notify-outbox");
            p.to_string_lossy().into_owned()
        })
}

impl Organelle for Notify {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        if op != "send" {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            )));
        }
        // Wave28: direct handle() must enforce the contract itself —
        // missing/mistyped fields previously queued as nulls, unbounded.
        // Validate before approving/creating the outbox dir.
        // Wave125: non-object input and missing vs mistyped fields distinct.
        if !input.is_object() {
            return Err(OrganelleError::new(
                "rejected",
                format!("input must be an object, got {}", shape(&input)),
            ));
        }
        let field = |k: &str, min: usize, max: usize| -> Result<String, OrganelleError> {
            let v = input
                .get(k)
                .ok_or_else(|| OrganelleError::new("rejected", format!("missing field \"{k}\"")))?;
            let s = v.as_str().ok_or_else(|| {
                OrganelleError::new(
                    "rejected",
                    format!("{k} must be a string, got {}", shape(v)),
                )
            })?;
            // Wave90: schema maxLength counts characters, not bytes.
            let n = s.chars().count();
            if n < min || n > max {
                return Err(OrganelleError::new(
                    "rejected",
                    format!("{k} length must be {min}..={max} chars"),
                ));
            }
            Ok(s.to_string())
        };
        // Wave58: unknown fields (recipient/priority) were silently
        // dropped; padded/blank/control channel or title queued verbatim.
        if let Some(obj) = input.as_object() {
            for (k, v) in obj {
                if !["channel", "title", "body"].contains(&k.as_str()) {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("unknown field \"{}\" (value: {})", bounded(k), shape(v)),
                    ));
                }
            }
        }
        let channel = field("channel", 1, 256)?;
        let title = field("title", 1, 4096)?;
        let body = field("body", 0, 100_000)?;
        for (k, v, bad) in [
            ("channel", &channel, is_invisible_format as fn(char) -> bool),
            ("title", &title, is_title_format as fn(char) -> bool),
        ] {
            if v.trim() != v || v.trim().is_empty() || v.chars().any(bad) {
                return Err(OrganelleError::new(
                    "rejected",
                    format!(
                        "{k} must be canonical: non-blank, unpadded, no control/invisible chars"
                    ),
                ));
            }
        }
        // Wave125: blank outbox is a misconfiguration, named as such
        // before the write-root gate turns it into a misleading denial.
        if self.outbox.trim().is_empty() {
            return Err(OrganelleError::failed(
                "outbox not configured (blank outbox path)",
            ));
        }
        // P1 lane 3: the outbox dir must sit under an approved write root.
        // The filename is a content hash, so joining it onto the approved
        // dir cannot escape.
        let outbox = host.approve_write_path(&self.outbox)?;
        // Wave125: a created outbox dir was world-readable (file inside
        // was 0600); create it 0700. Pre-existing dirs are left alone.
        {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder
                .create(&outbox)
                .map_err(|e| OrganelleError::failed(format!("outbox: {e}")))?;
        }
        let envelope = serde_json::json!({
            "channel": channel,
            "title": title,
            "body": body,
            "queued_at": organelle_manifest::utc_now_iso(),
        });
        let id = organelle_manifest::hash_value_checked(&envelope)
            .map_err(|e| OrganelleError::failed(format!("send refused: {e}")))?;
        let path = outbox.join(format!("{id}.json"));
        let body = organelle_manifest::canonical_json_checked(&envelope)
            .map_err(|e| OrganelleError::failed(format!("send refused: {e}")))?;
        // Wave90: write a private temp file and rename over the
        // target — no world-readable window, no partial file at the
        // final name, and a pre-planted symlink at the final name is
        // replaced rather than followed out of the outbox.
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        // Wave125: retry on a stale temp-name collision (pid reuse after
        // restart resets SEQ); fsync the directory after rename so a
        // `queued: true` reply survives a crash.
        let mut last_err: Option<std::io::Error> = None;
        let mut queued = false;
        for _ in 0..16 {
            let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let tmp = outbox.join(format!(".{id}.tmp-{}-{seq}", std::process::id()));
            let write_tmp = || -> std::io::Result<()> {
                let mut opts = std::fs::OpenOptions::new();
                opts.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    opts.mode(0o600);
                }
                let mut f = opts.open(&tmp)?;
                use std::io::Write;
                f.write_all(body.as_bytes())?;
                f.sync_all()
            };
            match write_tmp().and_then(|()| std::fs::rename(&tmp, &path)) {
                Ok(()) => {
                    #[cfg(unix)]
                    std::fs::File::open(&outbox)
                        .and_then(|d| d.sync_all())
                        .map_err(|e| OrganelleError::failed(format!("write: {e}")))?;
                    queued = true;
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    last_err = Some(e);
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(OrganelleError::failed(format!("write: {e}")));
                }
            }
        }
        if !queued {
            return Err(OrganelleError::failed(format!(
                "write: {}",
                last_err.map(|e| e.to_string()).unwrap_or_default()
            )));
        }
        Ok(serde_json::json!({
            "queued": true,
            "id": id,
            "outbox_path": path.to_string_lossy(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn tmp_outbox(tag: &str) -> String {
        let mut p = std::env::temp_dir();
        p.push(format!("organelle-nt-test-{tag}-{}", std::process::id()));
        p.to_string_lossy().into_owned()
    }

    /// Host with write roots covering the process temp dir (P1 lane 3).
    fn rooted_host() -> std::sync::Arc<Host> {
        let h = Host::new();
        h.set_write_roots(vec![std::env::temp_dir()])
            .expect("temp dir must canonicalize");
        h
    }

    #[test]
    fn queues_to_outbox() {
        let outbox = tmp_outbox("ok");
        let _ = std::fs::remove_dir_all(&outbox);
        let h = rooted_host();
        h.register(organelle_with_outbox(outbox.clone())).unwrap();
        let ctx = CallContext::new("test", vec!["notify.send".to_string()]);
        let out = h
            .call(
                &ctx,
                "nt",
                "send",
                serde_json::json!({"channel": "test", "title": "T", "body": "B"}),
            )
            .unwrap()
            .output;
        assert_eq!(out["queued"], serde_json::json!(true));
        assert!(out["outbox_path"].as_str().unwrap().starts_with(&outbox));
        assert!(std::path::Path::new(out["outbox_path"].as_str().unwrap()).exists());
        let _ = std::fs::remove_dir_all(&outbox);
    }

    #[test]
    fn outbox_outside_write_roots_denied() {
        // Outbox dir outside the approved roots: send fails closed and
        // queues nothing.
        let mut root = std::env::temp_dir();
        root.push(format!("organelle-nt-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let h = Host::new();
        h.set_write_roots(vec![root.clone()]).unwrap();
        let evil_outbox = tmp_outbox("outside");
        h.register(organelle_with_outbox(evil_outbox.clone()))
            .unwrap();
        let ctx = CallContext::new("test", vec!["notify.send".to_string()]);
        let e = h
            .call(
                &ctx,
                "nt",
                "send",
                serde_json::json!({"channel": "c", "title": "t", "body": "b"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("denied"), "{}", e.reason);
        assert!(!std::path::Path::new(&evil_outbox).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn without_capability_denied() {
        let h = rooted_host();
        h.register(organelle_with_outbox(tmp_outbox("denied")))
            .unwrap();
        let ctx = CallContext::new("test", vec![]);
        let e = h
            .call(
                &ctx,
                "nt",
                "send",
                serde_json::json!({"channel": "c", "title": "t", "body": "b"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Denied);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
