//! org-024 — Reference organelle: file-cas (codon `fc`).
//!
//! Content-addressed file store: `put` stores bytes under their sha256 id,
//! `get` retrieves by id. `put` is Write (`cas.write`); `get` is ReadOnly.
//! Ids containing `..` or `/` are refused. The store directory itself is
//! approved by the host against its write roots (P1 lane 3): `put` fails
//! closed when the dir escapes the approved roots.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "file-cas".to_string(),
        codon: "fc".to_string(),
        version: "1.0.0".to_string(),
        description: "reference content-addressed file store; strict invisible/missing-null-mistyped handling".to_string(),
        contracts: vec![
            Contract {
                op: "put".to_string(),
                description: "store text content under its sha256 id; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["content"],
                    "additionalProperties": false,
                    "properties": {"content": {"type": "string", "maxLength": 1000000}}
                }),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("cas.write".to_string()),
            },
            Contract {
                op: "get".to_string(),
                description: "retrieve content by id; strict invisible/missing-null-mistyped handling".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "required": ["id"],
                    "additionalProperties": false,
                    "properties": {"id": {"type": "string", "minLength": 64, "maxLength": 64, "pattern": "^[0-9a-f]{64}$"}}
                }),
                // Wave126: get is ReadOnly (module doc); null drifted.
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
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

/// Wave91/126: error echoes of caller-controlled op/field names are
/// bounded, masked (extended invisible set) and truncation-marked.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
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

pub struct FileCas {
    manifest: OrganelleManifest,
    dir: String,
}

pub fn organelle() -> Arc<dyn Organelle> {
    organelle_with_dir(default_dir())
}

pub fn organelle_with_dir(dir: String) -> Arc<dyn Organelle> {
    Arc::new(FileCas {
        manifest: manifest(),
        dir,
    })
}

pub fn default_dir() -> String {
    // Wave126: empty/blank FILE_CAS_DIR is unset, not the cwd.
    std::env::var("FILE_CAS_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            let mut p = std::env::temp_dir();
            p.push("organelle-file-cas");
            p.to_string_lossy().into_owned()
        })
}

fn valid_id(id: &str) -> bool {
    // Ids are generated lowercase; uppercase is malformed, not a miss.
    id.len() == 64
        && id
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

// Wave91: schema maxLength counts characters, so the content cap is
// in chars; the byte ceiling is the worst case (4 bytes/char) and
// bounds stored-entry reads.
const MAX_CONTENT_CHARS: usize = 1_000_000;
const MAX_CONTENT_BYTES: usize = 4_000_000;

#[cfg(unix)]
fn libc_nofollow() -> i32 {
    // O_NOFOLLOW on Linux; no libc dependency in this crate.
    0o400000
}

impl Organelle for FileCas {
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
        // Wave58: unknown fields (name/id on put, verify on get) were
        // silently ignored on direct handle.
        let allowed: &[&str] = match op {
            "put" => &["content"],
            "get" => &["id"],
            _ => {
                return Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    bounded(op)
                )))
            }
        };
        // Wave126: a blank store dir silently meant the process cwd.
        if self.dir.trim().is_empty() {
            return Err(OrganelleError::new(
                "rejected",
                "store dir is blank (misconfiguration)",
            ));
        }
        // Wave91: non-object input fell through to field errors.
        let Some(obj) = input.as_object() else {
            return Err(OrganelleError::new(
                "rejected",
                format!("input must be an object, got {}", shape(&input)),
            ));
        };
        for (k, v) in obj {
            if !allowed.contains(&k.as_str()) {
                return Err(OrganelleError::new(
                    "rejected",
                    format!("unknown field \"{}\" (value: {})", bounded(k), shape(v)),
                ));
            }
        }
        match op {
            "put" => {
                // Wave28: validate before touching disk — missing/mistyped
                // content previously stored "" under the empty hash.
                // Wave126: missing vs mistyped kept distinct.
                let content = match input.get("content") {
                    None => {
                        return Err(OrganelleError::new("rejected", "content missing"));
                    }
                    Some(v) => v.as_str().ok_or_else(|| {
                        OrganelleError::new(
                            "rejected",
                            format!("content must be a string, got {}", shape(v)),
                        )
                    })?,
                };
                if content.chars().count() > MAX_CONTENT_CHARS {
                    return Err(OrganelleError::new(
                        "rejected",
                        format!("content exceeds {MAX_CONTENT_CHARS} chars"),
                    ));
                }
                // P1 lane 3: the store dir must sit under an approved write
                // root. The id is a validated 64-hex name, so joining it
                // onto the approved dir cannot escape.
                let dir = host.approve_write_path(&self.dir)?;
                // Wave91: a freshly created store dir is private
                // (0700), not world-traversable.
                if !dir.exists() {
                    let mut builder = std::fs::DirBuilder::new();
                    builder.recursive(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::DirBuilderExt;
                        builder.mode(0o700);
                    }
                    builder
                        .create(&dir)
                        .map_err(|e| OrganelleError::failed(format!("cas dir: {e}")))?;
                }
                let id = organelle_manifest::sha256_hex(content.as_bytes());
                let path = dir.join(&id);
                // Never write through a pre-planted symlink at the id path.
                if let Ok(md) = std::fs::symlink_metadata(&path) {
                    if md.file_type().is_symlink() || !md.is_file() {
                        return Err(OrganelleError::denied("cas entry is not a regular file"));
                    }
                }
                // Wave91: write a private temp file in the store and
                // rename atomically — no world-readable window, no
                // partial entry visible, symlink swap cannot redirect
                // the write (rename replaces the link itself, and a
                // pre-existing link was denied above).
                static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                // Wave126: a stale temp from a crashed process with a
                // recycled pid collided forever; retry fresh names.
                let mut tmp = dir.join(".tmp-unset");
                let mut tmp_file = None;
                for _ in 0..16 {
                    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    tmp = dir.join(format!(".tmp-{}-{seq}", std::process::id()));
                    let mut opts = std::fs::OpenOptions::new();
                    opts.write(true).create_new(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        opts.mode(0o600);
                    }
                    match opts.open(&tmp) {
                        Ok(f) => {
                            tmp_file = Some(f);
                            break;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                        Err(e) => {
                            return Err(OrganelleError::failed(format!("write: {e}")));
                        }
                    }
                }
                let Some(mut tmp_file) = tmp_file else {
                    return Err(OrganelleError::failed("write: temp name collisions"));
                };
                let mut write_tmp = || -> Result<(), OrganelleError> {
                    let f = &mut tmp_file;
                    use std::io::Write;
                    f.write_all(content.as_bytes())
                        .and_then(|()| f.sync_all())
                        .map_err(|e| OrganelleError::failed(format!("write: {e}")))?;
                    // rename while open is fine on unix; tmp_file drops after.
                    std::fs::rename(&tmp, &path)
                        .map_err(|e| OrganelleError::failed(format!("write: {e}")))?;
                    // Wave161: fsync the store dir after rename so an
                    // ok reply survives a crash (notify already did).
                    #[cfg(unix)]
                    std::fs::File::open(&dir)
                        .and_then(|d| d.sync_all())
                        .map_err(|e| OrganelleError::failed(format!("write: {e}")))?;
                    Ok(())
                };
                if let Err(e) = write_tmp() {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                Ok(serde_json::json!({"id": id, "bytes": content.len()}))
            }
            "get" => {
                let id = match input.get("id") {
                    None => return Err(OrganelleError::new("rejected", "id missing")),
                    Some(v) => v.as_str().ok_or_else(|| {
                        OrganelleError::new(
                            "rejected",
                            format!("id must be a string, got {}", shape(v)),
                        )
                    })?,
                };
                if !valid_id(id) {
                    // Wave126: caller validation, not an authority denial.
                    return Err(OrganelleError::new("rejected", "malformed content id"));
                }
                // Wave126: get joined the raw dir while put approves
                // it against write roots — a symlinked store dir read
                // entries from outside the approved roots.
                match std::fs::symlink_metadata(&self.dir) {
                    Ok(md) if md.file_type().is_symlink() || !md.is_dir() => {
                        return Err(OrganelleError::denied(
                            "cas store dir is not a real directory",
                        ));
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(serde_json::json!({"found": false, "id": id}));
                    }
                    Err(e) => {
                        return Err(OrganelleError::failed(format!("cas stat: {e}")));
                    }
                }
                let path = std::path::Path::new(&self.dir).join(id);
                let md = match std::fs::symlink_metadata(&path) {
                    Ok(md) => md,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        return Ok(serde_json::json!({"found": false, "id": id}));
                    }
                    Err(e) => {
                        return Err(OrganelleError::failed(format!("cas stat: {e}")));
                    }
                };
                if md.file_type().is_symlink() || !md.is_file() {
                    return Err(OrganelleError::denied("cas entry is not a regular file"));
                }
                if md.len() > MAX_CONTENT_BYTES as u64 {
                    return Err(OrganelleError::failed("cas entry exceeds size cap"));
                }
                // Wave91: bounded read — an entry growing between the
                // metadata check and the read cannot exceed the cap.
                let bytes = {
                    use std::io::Read;
                    // Wave126: O_NOFOLLOW closes the metadata->open
                    // symlink-swap window on unix.
                    let mut opts = std::fs::OpenOptions::new();
                    opts.read(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        opts.custom_flags(libc_nofollow());
                    }
                    let f = opts
                        .open(&path)
                        .map_err(|e| OrganelleError::failed(format!("cas read: {e}")))?;
                    let mut buf = Vec::new();
                    f.take(MAX_CONTENT_BYTES as u64 + 1)
                        .read_to_end(&mut buf)
                        .map_err(|e| OrganelleError::failed(format!("cas read: {e}")))?;
                    if buf.len() > MAX_CONTENT_BYTES {
                        return Err(OrganelleError::failed("cas entry exceeds size cap"));
                    }
                    buf
                };
                // Content addressing is the integrity contract: bytes that
                // do not hash to the id are corruption, not a hit.
                if organelle_manifest::sha256_hex(&bytes) != id {
                    return Err(OrganelleError::failed(
                        "cas entry hash mismatch (corrupt store)",
                    ));
                }
                let content = String::from_utf8(bytes)
                    .map_err(|_| OrganelleError::failed("cas entry is not utf-8"))?;
                Ok(serde_json::json!({"found": true, "id": id, "content": content}))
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
    use organelle_host::Host;

    fn tmp_dir(tag: &str) -> String {
        let mut p = std::env::temp_dir();
        p.push(format!("organelle-fc-test-{tag}-{}", std::process::id()));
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
    fn put_get_roundtrip() {
        let dir = tmp_dir("ok");
        let _ = std::fs::remove_dir_all(&dir);
        let h = rooted_host();
        h.register(organelle_with_dir(dir.clone())).unwrap();
        let ctx = CallContext::new("test", vec!["cas.write".to_string()]);
        let put = h
            .call(
                &ctx,
                "fc",
                "put",
                serde_json::json!({"content": "hello cas"}),
            )
            .unwrap()
            .output;
        let id = put["id"].as_str().unwrap().to_string();
        assert_eq!(id.len(), 64);
        // Same content -> same id (content addressing).
        let put2 = h
            .call(
                &ctx,
                "fc",
                "put",
                serde_json::json!({"content": "hello cas"}),
            )
            .unwrap()
            .output;
        assert_eq!(put2["id"], serde_json::json!(id));
        // get works without the write capability.
        let reader = CallContext::new("reader", vec![]);
        let got = h
            .call(&reader, "fc", "get", serde_json::json!({"id": id}))
            .unwrap()
            .output;
        assert_eq!(got["found"], serde_json::json!(true));
        assert_eq!(got["content"], serde_json::json!("hello cas"));
        let missing = h
            .call(
                &reader,
                "fc",
                "get",
                serde_json::json!({"id": "0".repeat(64)}),
            )
            .unwrap()
            .output;
        assert_eq!(missing["found"], serde_json::json!(false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn put_outside_write_roots_denied() {
        // Store dir outside the approved roots: put fails closed and
        // writes nothing.
        let mut root = std::env::temp_dir();
        root.push(format!("organelle-fc-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let h = Host::new();
        h.set_write_roots(vec![root.clone()]).unwrap();
        let evil_dir = tmp_dir("outside");
        h.register(organelle_with_dir(evil_dir.clone())).unwrap();
        let ctx = CallContext::new("test", vec!["cas.write".to_string()]);
        let e = h
            .call(&ctx, "fc", "put", serde_json::json!({"content": "nope"}))
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("denied"), "{}", e.reason);
        assert!(!std::path::Path::new(&evil_dir).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_id_denied() {
        let dir = tmp_dir("bad");
        let h = rooted_host();
        h.register(organelle_with_dir(dir)).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let e = h
            .call(&ctx, "fc", "get", serde_json::json!({"id": "../evil"}))
            .unwrap_err();
        // schema rejects (length) before handle; either way it must not read.
        assert!(matches!(
            e.verdict,
            organelle_host::CallVerdict::Rejected
                | organelle_host::CallVerdict::Failed
                | organelle_host::CallVerdict::Denied
        ));
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
