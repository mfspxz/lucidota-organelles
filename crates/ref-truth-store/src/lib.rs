//! ref-truth-store — candidate organelle (INX-012).
//!
//! Harvested from the recovery chat's description of the pt-db
//! truth-store fix (full-estate-recovery master work order,
//! 2026-11-23): pt-db is PALANTOUR's truth layer — a `TruthStore`
//! trait with content-hash IDs so federation dedup falls out by
//! construction. The shipped pt-db never ran its upsert/read
//! round-trip test; this candidate crate runs exactly that test.
//!
//! Semantics of the fix: `upsert` is idempotent on content — the
//! record ID is sha256 of the canonical (entity, payload) pair,
//! so re-upserting identical content returns the same ID and
//! stores exactly one record; changed payload for the same
//! entity supersedes by content, never by wall-clock.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TruthRecord {
    pub id: String,
    pub entity: String,
    pub payload: serde_json::Value,
}

/// Wave93: derived Deserialize accepted records whose id lied
/// about their content and non-canonical entities — a forged
/// record deserialized as if store-issued. Validate on the way
/// in (the file replay already re-checked; direct consumers
/// did not).
impl<'de> Deserialize<'de> for TruthRecord {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            id: String,
            entity: String,
            payload: serde_json::Value,
        }
        let raw = Raw::deserialize(deserializer)?;
        validate_record(&raw.entity, &raw.payload).map_err(serde::de::Error::custom)?;
        if raw.id != content_id(&raw.entity, &raw.payload) {
            return Err(serde::de::Error::custom(
                "truth record id does not match content hash",
            ));
        }
        Ok(TruthRecord {
            id: raw.id,
            entity: raw.entity,
            payload: raw.payload,
        })
    }
}

/// Canonical JSON: object keys sorted recursively, independent of
/// serde_json's `preserve_order` feature. Without this, any dependency
/// enabling `preserve_order` (feature unification) would silently change
/// content IDs and break FileTruthStore replay verification.
pub fn canonical_json(value: &serde_json::Value) -> String {
    // Wave93: iterative — the recursive form stack-overflowed
    // on deeply nested direct-API values. Number semantics are
    // the wave60 pin: -0.0 and 0.0 share "0.0", while integer 1
    // and float 1.0 remain distinct content.
    fn number(n: &serde_json::Number) -> String {
        if n.as_f64() == Some(0.0) && n.is_f64() {
            return "0.0".to_string();
        }
        n.to_string()
    }
    enum Frame<'a> {
        Value(&'a serde_json::Value),
        Key(&'a String),
        Sep(&'static str),
    }
    let mut out = String::new();
    let mut stack = vec![Frame::Value(value)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Sep(sep) => out.push_str(sep),
            Frame::Key(k) => {
                out.push_str(&serde_json::to_string(k).expect("string key serializes"));
                out.push(':');
            }
            Frame::Value(v) => match v {
                serde_json::Value::Object(map) => {
                    let mut keys: Vec<&String> = map.keys().collect();
                    keys.sort();
                    out.push('{');
                    stack.push(Frame::Sep("}"));
                    for (i, k) in keys.iter().enumerate().rev() {
                        stack.push(Frame::Value(&map[*k]));
                        stack.push(Frame::Key(k));
                        if i > 0 {
                            stack.push(Frame::Sep(","));
                        }
                    }
                }
                serde_json::Value::Array(items) => {
                    out.push('[');
                    stack.push(Frame::Sep("]"));
                    for (i, item) in items.iter().enumerate().rev() {
                        stack.push(Frame::Value(item));
                        if i > 0 {
                            stack.push(Frame::Sep(","));
                        }
                    }
                }
                serde_json::Value::Number(n) => out.push_str(&number(n)),
                other => out.push_str(&other.to_string()),
            },
        }
    }
    out
}

/// Content-hash ID: sha256 of canonical JSON of (entity, payload).
pub fn content_id(entity: &str, payload: &serde_json::Value) -> String {
    // Wave93: no whole-payload clone into a wrapper object;
    // keys sort entity < payload, so build the canonical form
    // directly (byte-identical to canonical_json of the pair).
    let canonical = format!(
        "{{\"entity\":{},\"payload\":{}}}",
        serde_json::to_string(entity).expect("string serializes"),
        canonical_json(payload)
    );
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

/// Wave29 bounds: entity/payload were unbounded at every boundary, and
/// canonical_json recurses (deep payloads overflow the stack).
pub const MAX_ENTITY_CHARS: usize = 256;
pub const MAX_PAYLOAD_BYTES: usize = 100_000;
/// Wave93: the file store replayed/appended without any record
/// bound (the organelle surface caps at 10000); align them.
pub const MAX_RECORDS: usize = 10_000;

/// Format/bidi/separator characters that mint lookalike
/// identities without being `char::is_control`.
fn is_invisible(c: char) -> bool {
    // Wave128: extended invisible set (variation selectors, tag
    // chars, Hangul fillers, grapheme joiner, braille blank, ...).
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

pub fn validate_record(entity: &str, payload: &serde_json::Value) -> Result<(), String> {
    // Wave60: padded/blank/control entities are non-canonical
    // identities (" e", "e " and "e" would be three entities).
    if entity.is_empty()
        || entity.chars().count() > MAX_ENTITY_CHARS
        || entity.trim() != entity
        || entity.chars().any(|c| c.is_control() || is_invisible(c))
    {
        return Err("entity must be 1..=256 chars, unpadded, no controls".to_string());
    }
    // Wave60: count canonical escaped bytes, not raw string length:
    // a quote/backslash escapes to 2 bytes, other controls to 6
    // (\u00XX), so raw-length accounting let escape expansion
    // bypass MAX_PAYLOAD_BYTES.
    fn escaped_len(s: &str) -> usize {
        s.chars()
            .map(|c| match c {
                '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
                c if (c as u32) < 0x20 => 6,
                c => c.len_utf8(),
            })
            .sum()
    }
    // Wave93: exact canonical byte accounting. Numbers were
    // counted as 8 bytes regardless of width (6000 u64::MAX
    // values are ~126k canonical bytes and bypassed the cap),
    // while narrow values were over-counted and array
    // punctuation was not counted at all.
    fn number_len(n: &serde_json::Number) -> usize {
        if n.is_f64() && n.as_f64() == Some(0.0) {
            return 3; // canonical "0.0"
        }
        n.to_string().len()
    }
    let mut stack: Vec<(&serde_json::Value, usize)> = vec![(payload, 0)];
    let (mut nodes, mut bytes) = (0usize, 0usize);
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if depth > 64 || nodes > 100_000 || bytes > MAX_PAYLOAD_BYTES {
            return Err("payload exceeds depth/node/byte bounds".to_string());
        }
        match cur {
            serde_json::Value::String(s) => bytes += escaped_len(s) + 2,
            serde_json::Value::Number(n) => bytes += number_len(n),
            serde_json::Value::Bool(b) => bytes += if *b { 4 } else { 5 },
            serde_json::Value::Null => bytes += 4,
            serde_json::Value::Array(a) => {
                if a.len() > 100_000 {
                    return Err("payload exceeds depth/node/byte bounds".to_string());
                }
                bytes += 2 + a.len().saturating_sub(1);
                stack.extend(a.iter().map(|x| (x, depth + 1)));
            }
            serde_json::Value::Object(o) => {
                if o.len() > 100_000 {
                    return Err("payload exceeds depth/node/byte bounds".to_string());
                }
                bytes += 2 + o.len().saturating_sub(1);
                for (k, x) in o {
                    bytes += escaped_len(k) + 3; // quotes + colon
                    stack.push((x, depth + 1));
                }
            }
        }
    }
    if bytes > MAX_PAYLOAD_BYTES {
        return Err("payload exceeds depth/node/byte bounds".to_string());
    }
    Ok(())
}

pub trait TruthStore {
    fn upsert(&mut self, entity: &str, payload: serde_json::Value) -> String;
    fn read(&self, id: &str) -> Option<&TruthRecord>;
    fn read_by_entity(&self, entity: &str) -> Vec<&TruthRecord>;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Debug, Default)]
pub struct MemoryTruthStore {
    by_id: BTreeMap<String, TruthRecord>,
    by_entity: BTreeMap<String, Vec<String>>,
}

impl TruthStore for MemoryTruthStore {
    fn upsert(&mut self, entity: &str, payload: serde_json::Value) -> String {
        let id = content_id(entity, &payload);
        if !self.by_id.contains_key(&id) {
            self.by_id.insert(
                id.clone(),
                TruthRecord {
                    id: id.clone(),
                    entity: entity.to_string(),
                    payload,
                },
            );
            self.by_entity
                .entry(entity.to_string())
                .or_default()
                .push(id.clone());
        }
        id
    }
    fn read(&self, id: &str) -> Option<&TruthRecord> {
        self.by_id.get(id)
    }
    fn read_by_entity(&self, entity: &str) -> Vec<&TruthRecord> {
        self.by_entity
            .get(entity)
            .map(|ids| ids.iter().filter_map(|i| self.by_id.get(i)).collect())
            .unwrap_or_default()
    }
    fn len(&self) -> usize {
        self.by_id.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn truth_store_upsert_read_round_trip() {
        let mut store = MemoryTruthStore::default();
        let payload = json!({"claim": "pt-db is the truth layer", "valence": "proven"});
        let id = store.upsert("pt-db", payload.clone());
        // read back by id: exact round-trip
        let rec = store.read(&id).expect("record must read back");
        assert_eq!(rec.entity, "pt-db");
        assert_eq!(rec.payload, payload);
        assert_eq!(rec.id, id);
        // idempotent upsert: same content, same id, one record (dedup by construction)
        let id2 = store.upsert("pt-db", payload);
        assert_eq!(id2, id);
        assert_eq!(store.len(), 1);
        // changed payload = new content id, both held (no-delete)
        let id3 = store.upsert("pt-db", json!({"claim": "revised", "valence": "claimed"}));
        assert_ne!(id3, id);
        assert_eq!(store.len(), 2);
        assert_eq!(store.read_by_entity("pt-db").len(), 2);
        // unknown id reads as None, never a fabricated record
        assert!(store.read("0".repeat(64).as_str()).is_none());
    }
}

/// Durable JSONL-backed store: append + fsync per upsert, replay on open.
/// Corrupt/torn lines fail closed on open (never silently dropped truth);
/// content-hash dedup makes replay idempotent.
pub struct FileTruthStore {
    path: std::path::PathBuf,
    inner: MemoryTruthStore,
    /// Wave128: the on-disk final line had no trailing newline;
    /// the next append must terminate it first or the two
    /// records merge into one corrupt line.
    needs_newline: bool,
    /// Wave164: (len, inode) of the store file as last seen by
    /// this handle; external deletion/replacement/truncation
    /// before an append must fail instead of silently losing
    /// every prior record on reopen.
    expected_file: Option<(u64, u64)>,
}

impl FileTruthStore {
    pub fn open(path: impl Into<std::path::PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        // Wave29: refuse symlinked/non-regular store files (append would
        // write through the link to a target the caller never named).
        if let Ok(md) = std::fs::symlink_metadata(&path) {
            if md.file_type().is_symlink() || !md.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("truth-store {}: not a regular file", path.display()),
                ));
            }
            if md.len() > 100_000_000 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("truth-store {}: file too large", path.display()),
                ));
            }
        }
        let mut inner = MemoryTruthStore::default();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            if !parent.exists() {
                let mut builder = std::fs::DirBuilder::new();
                builder.recursive(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    builder.mode(0o700);
                }
                builder.create(parent)?;
            }
        }
        // Wave93: bounded read (metadata check above is a
        // snapshot; the file can grow between check and read).
        let read_result = (|| -> std::io::Result<String> {
            use std::io::Read;
            let mut buf = String::new();
            std::fs::File::open(&path)?
                .take(100_000_001)
                .read_to_string(&mut buf)?;
            if buf.len() > 100_000_000 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("truth-store {}: file too large", path.display()),
                ));
            }
            Ok(buf)
        })();
        let mut needs_newline = false;
        let mut expected_file = None;
        match read_result {
            Ok(text) => {
                // Wave128: CRLF bytes were silently normalized
                // on replay (blank/duplicate tolerance is the
                // wave29 pin and stays).
                if text.contains('\r') {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!("truth-store {}: CR in store file", path.display()),
                    ));
                }
                needs_newline = !text.is_empty() && !text.ends_with('\n');
                if let Ok(md) = std::fs::metadata(&path) {
                    #[cfg(unix)]
                    let inode = {
                        use std::os::unix::fs::MetadataExt;
                        md.ino()
                    };
                    #[cfg(not(unix))]
                    let inode = 0u64;
                    expected_file = Some((md.len(), inode));
                }
                // Wave128: tighten a pre-existing loose store on
                // open, not only on the next upsert.
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if let Ok(md) = std::fs::metadata(&path) {
                        if md.permissions().mode() & 0o077 != 0 {
                            std::fs::set_permissions(
                                &path,
                                std::fs::Permissions::from_mode(0o600),
                            )?;
                        }
                    }
                }
                for (n, line) in text.lines().enumerate() {
                    if line.len() > 1_048_576 {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!(
                                "truth-store {} line {}: line too long",
                                path.display(),
                                n + 1
                            ),
                        ));
                    }
                    if line.trim().is_empty() {
                        continue;
                    }
                    let rec: TruthRecord = serde_json::from_str(line).map_err(|e| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("truth-store {} line {}: {e}", path.display(), n + 1),
                        )
                    })?;
                    validate_record(&rec.entity, &rec.payload).map_err(|e| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("truth-store {} line {}: {e}", path.display(), n + 1),
                        )
                    })?;
                    if rec.id != content_id(&rec.entity, &rec.payload) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!(
                                "truth-store {} line {}: id does not match content hash",
                                path.display(),
                                n + 1
                            ),
                        ));
                    }
                    // Wave164: only the exact store-written spelling
                    // replays (padded/reordered/duplicate-key lines
                    // forked the canonical on-disk form).
                    if serde_json::to_string(&rec).map_err(std::io::Error::other)? != line {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!(
                                "truth-store {} line {}: non-canonical record line",
                                path.display(),
                                n + 1
                            ),
                        ));
                    }
                    let is_new = inner.read(&rec.id).is_none();
                    if is_new && inner.len() >= MAX_RECORDS {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("truth-store {}: record cap {MAX_RECORDS}", path.display()),
                        ));
                    }
                    inner.upsert(&rec.entity, rec.payload);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        Ok(Self {
            path,
            inner,
            needs_newline,
            expected_file,
        })
    }

    /// Upsert durably: new content is appended and fsynced before the id
    /// is returned; identical content is a no-op (dedup by construction).
    pub fn upsert_durable(
        &mut self,
        entity: &str,
        payload: serde_json::Value,
    ) -> std::io::Result<String> {
        validate_record(entity, &payload)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        if let Ok(md) = std::fs::symlink_metadata(&self.path) {
            if md.file_type().is_symlink() || !md.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "truth-store path is not a regular file",
                ));
            }
        }
        // Wave164: refuse to append onto a file that was deleted,
        // replaced or truncated behind this handle.
        {
            #[cfg(unix)]
            let current = std::fs::metadata(&self.path).ok().map(|md| {
                use std::os::unix::fs::MetadataExt;
                (md.len(), md.ino())
            });
            #[cfg(not(unix))]
            let current = std::fs::metadata(&self.path)
                .ok()
                .map(|md| (md.len(), 0u64));
            let mismatch = match (self.expected_file, current) {
                (Some(expected), Some(actual)) => expected != actual,
                (Some(_), None) => true,
                (None, Some((len, _))) => len > 0,
                (None, None) => false,
            };
            if mismatch {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "truth-store file changed externally since open",
                ));
            }
        }
        let id = content_id(entity, &payload);
        if self.inner.read(&id).is_some() {
            return Ok(id);
        }
        if self.inner.len() >= MAX_RECORDS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("truth-store record cap {MAX_RECORDS}"),
            ));
        }
        let rec = TruthRecord {
            id: id.clone(),
            entity: entity.to_string(),
            payload: payload.clone(),
        };
        let line = serde_json::to_string(&rec).map_err(std::io::Error::other)?;
        use std::io::Write;
        // Wave93: store files were created world-readable
        // (0644 under a typical umask); truth records are
        // private by default. Tighten an existing loose file too.
        let mut opts = std::fs::OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let f = opts.open(&self.path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = f.metadata()?.permissions().mode();
            if mode & 0o077 != 0 {
                f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            }
        }
        let mut f = f;
        if self.needs_newline {
            writeln!(f)?;
        }
        writeln!(f, "{line}")?;
        f.sync_all()?;
        self.needs_newline = false;
        if let Ok(md) = f.metadata() {
            #[cfg(unix)]
            let inode = {
                use std::os::unix::fs::MetadataExt;
                md.ino()
            };
            #[cfg(not(unix))]
            let inode = 0u64;
            self.expected_file = Some((md.len(), inode));
        }
        self.inner.upsert(entity, payload);
        Ok(id)
    }

    pub fn read(&self, id: &str) -> Option<&TruthRecord> {
        self.inner.read(id)
    }
    pub fn read_by_entity(&self, entity: &str) -> Vec<&TruthRecord> {
        self.inner.read_by_entity(entity)
    }
    pub fn len(&self) -> usize {
        self.inner.len()
    }
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

// --- Organelle surface (row 37 uniformity: every ref-* capability crate
// exposes organelle()+codon; ref-common is the shared library exception).
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use std::sync::{Arc, Mutex};

/// Wave93: unknown op/field echoes were unbounded with
/// control/bidi characters verbatim.
fn shape(v: &serde_json::Value) -> &'static str {
    match v {
        serde_json::Value::Null => "null",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::Object(_) => "object",
    }
}

fn bounded_echo(s: &str) -> String {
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
        out.push('…');
    }
    out
}

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "truth-store".to_string(),
        codon: "ts".to_string(),
        version: "0.1.0".to_string(),
        description: "candidate content-hash-ID truth store (upsert/read, dedup by construction); strict field handling: missing/null/mistyped distinct, unknown fields rejected"
            .to_string(),
        contracts: vec![
            Contract {
                op: "upsert".to_string(),
                description: "upsert (entity,payload); returns content-hash id".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "additionalProperties": false,
                    "required": ["entity", "payload"],
                    "properties": {
                        "entity": {"type": "string", "minLength": 1, "maxLength": 256},
                        "payload": {}
                    }
                }),
                mutation_class: Some(MutationClass::Write),
                required_capability: Some("ts.write".to_string()),
            },
            Contract {
                op: "read".to_string(),
                description: "read record by content-hash id".to_string(),
                input_schema: serde_json::json!({
                    "type": "object", "additionalProperties": false,
                    "required": ["id"],
                    "properties": {
                        "id": {"type": "string", "pattern": "^[0-9a-f]{64}$"}
                    }
                }),
                // Wave128: declared explicitly, not inherited.
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
        authority: Authority {
            // Per-contract override: upsert is Write+ts.write; default ReadOnly.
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

pub struct TruthStoreOrganelle {
    manifest: OrganelleManifest,
    store: Mutex<MemoryTruthStore>,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(TruthStoreOrganelle {
        manifest: manifest(),
        store: Mutex::new(MemoryTruthStore::default()),
    })
}

impl Organelle for TruthStoreOrganelle {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, OrganelleError> {
        let mut store = self
            .store
            .lock()
            .map_err(|_| OrganelleError::failed("truth-store lock poisoned"))?;
        // Wave60: unknown/typo'd fields were silently ignored.
        let allowed: &[&str] = match op {
            "upsert" => &["entity", "payload"],
            "read" => &["id"],
            _ => {
                return Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    bounded_echo(op)
                )))
            }
        };
        let obj = input.as_object().ok_or_else(|| {
            OrganelleError::failed(format!("input must be object, got {}", shape(&input)))
        })?;
        if let Some((k, v)) = obj.iter().find(|(k, _)| !allowed.contains(&k.as_str())) {
            return Err(OrganelleError::failed(format!(
                "unknown field {} ({})",
                bounded_echo(k),
                shape(v)
            )));
        }
        match op {
            "upsert" => {
                // Wave128: missing vs mistyped vs empty distinct.
                let entity = match input.get("entity") {
                    None => return Err(OrganelleError::failed("missing field entity")),
                    Some(v) => v.as_str().ok_or_else(|| {
                        OrganelleError::failed(format!(
                            "mistyped field entity: want string, got {}",
                            shape(v)
                        ))
                    })?,
                };
                if input.get("payload").is_none() {
                    return Err(OrganelleError::failed("missing field payload"));
                }
                validate_record(entity, &input["payload"]).map_err(OrganelleError::failed)?;
                // Wave29: in-memory organelle store was unbounded; dedup
                // re-upsert at cap remains a no-op success.
                if store.len() >= MAX_RECORDS
                    && store.read(&content_id(entity, &input["payload"])).is_none()
                {
                    return Err(OrganelleError::failed("truth-store record cap 10000"));
                }
                let id = store.upsert(entity, input["payload"].clone());
                Ok(serde_json::json!({"id": id, "len": store.len()}))
            }
            "read" => {
                let id = match input.get("id") {
                    None => return Err(OrganelleError::failed("missing field id")),
                    Some(v) => v.as_str().ok_or_else(|| {
                        OrganelleError::failed(format!(
                            "mistyped field id: want string, got {}",
                            shape(v)
                        ))
                    })?,
                };
                if id.len() != 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(OrganelleError::failed(
                        "read id must be 64 lowercase hex chars",
                    ));
                }
                match store.read(id) {
                    Some(rec) => Ok(serde_json::json!({
                        "found": true, "id": rec.id,
                        "entity": rec.entity, "payload": rec.payload,
                    })),
                    None => Ok(serde_json::json!({"found": false, "id": id})),
                }
            }
            _ => unreachable!("op checked against allowlist above"),
        }
    }
}

#[cfg(test)]
mod organelle_tests {
    use super::*;
    use organelle_host::Host;
    use serde_json::json;

    #[test]
    fn content_id_is_key_order_independent() {
        // Adversarial (variant B): permuted object keys, nested included,
        // must yield the identical content id. With the dev-dependency
        // preserve_order feature on, Value preserves insertion order, so
        // this fails if canonical_json ever stops sorting.
        let a: serde_json::Value =
            serde_json::from_str(r#"{"b":1,"a":{"y":[1,2],"x":true}}"#).unwrap();
        let b: serde_json::Value =
            serde_json::from_str(r#"{"a":{"x":true,"y":[1,2]},"b":1}"#).unwrap();
        assert_eq!(canonical_json(&a), r#"{"a":{"x":true,"y":[1,2]},"b":1}"#);
        assert_eq!(content_id("e", &a), content_id("e", &b));
        // Array order is content, not formatting: permutation must differ.
        let c: serde_json::Value =
            serde_json::from_str(r#"{"a":{"x":true,"y":[2,1]},"b":1}"#).unwrap();
        assert_ne!(content_id("e", &a), content_id("e", &c));
    }

    #[test]
    fn organelle_upsert_read_round_trip_through_host() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let bare = CallContext::new("test", vec![]);
        // Write without ts.write capability is denied by the host.
        assert!(h
            .call(&bare, "ts", "upsert", json!({"entity": "e", "payload": {}}))
            .is_err());
        let ctx = CallContext::new("test", vec!["ts.write".to_string()]);
        let out = h
            .call(
                &ctx,
                "ts",
                "upsert",
                json!({"entity": "pt-db", "payload": {"valence": "proven", "claim": "x"}}),
            )
            .unwrap()
            .output;
        let id = out["id"].as_str().unwrap().to_string();
        assert_eq!(id.len(), 64);
        // idempotent re-upsert with permuted payload keys: same id, one record
        let out2 = h
            .call(
                &ctx,
                "ts",
                "upsert",
                json!({"entity": "pt-db", "payload": {"claim": "x", "valence": "proven"}}),
            )
            .unwrap()
            .output;
        assert_eq!(out2["id"].as_str().unwrap(), id);
        assert_eq!(out2["len"], json!(1));
        let rec = h
            .call(&ctx, "ts", "read", json!({"id": id}))
            .unwrap()
            .output;
        assert_eq!(rec["found"], json!(true));
        assert_eq!(rec["entity"], json!("pt-db"));
        let miss = h
            .call(&ctx, "ts", "read", json!({"id": "0".repeat(64)}))
            .unwrap()
            .output;
        assert_eq!(miss["found"], json!(false));
    }
}
