//! org-020 — Reference organelle: ledger-append (codon `la`).
//!
//! Appends a canonical-JSON line to a JSONL ledger file. Write, requires
//! `ledger.write`. The write path is approved by the host against its
//! declared write roots (P1 lane 3): no roots configured = deny, `..`
//! traversal and symlink escapes denied, and the organelle writes to the
//! canonical path the host returns (never re-derived from raw input).
//!
//! E2E consumer spec F1/F3/F7: the line is `sync_all`'d (parent dir
//! synced on create) BEFORE Ok returns, so the durable receipt never
//! claims an append the ledger lost. An entry carrying a non-empty
//! string `idempotency_key` dedups against the existing ledger: a
//! retry of the SAME entry returns the original `entry_hash` with
//! `duplicate: true` and appends no second line; the same key with
//! a DIFFERENT entry is a squatting conflict and is refused, never
//! silently dropped. Dedup lookup fails closed: an unreadable or
//! corrupt (unparseable / torn) ledger refuses the append instead
//! of appending blind. Lookup is indexed in-process (key -> entry
//! hash, tail-scan only past the indexed offset), so steady-state
//! appends are O(1) amortized, not a full O(n) rescan per append.
//! Scan-and-append is atomic under a per-path in-process lock AND a
//! cross-process flock on the `<ledger>.lock` sidecar (wave7): two
//! host processes sharing one write root get exactly one line per
//! idempotency key, and the in-process index tail-scans whatever the
//! other process appended while holding the flock. Lock acquisition
//! failure refuses the append — never append unlocked.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Wave156: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
fn invisible(c: char) -> bool {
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
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave156: name the actual JSON shape; missing vs null vs mistyped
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
        .ok_or_else(|| OrganelleError::new("rejected", format!("{key}: missing required field")))
}

/// Wave87 entry budget, checked iteratively before canonical
/// serialization: nodes/depth caps plus an estimated canonical-byte
/// budget (escape-weighted string/key bytes), so one huge or deeply
/// nested entry cannot force an unbounded line.
fn check_entry(entry: &Value) -> Result<(), OrganelleError> {
    let mut stack: Vec<(&Value, usize)> = vec![(entry, 0)];
    let (mut nodes, mut bytes) = (0usize, 0usize);
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if nodes > 100_000 {
            return Err(OrganelleError::failed("entry exceeds 100000 nodes"));
        }
        if depth > 128 {
            return Err(OrganelleError::failed("entry exceeds depth 128"));
        }
        let esc = |s: &str| {
            s.bytes()
                .map(|b| {
                    if b < 0x20 || b == b'"' || b == b'\\' {
                        6
                    } else {
                        1
                    }
                })
                .sum::<usize>()
        };
        match cur {
            Value::Array(a) => {
                bytes += 2 + a.len();
                stack.extend(a.iter().map(|e| (e, depth + 1)));
            }
            Value::Object(o) => {
                bytes += 2 + o.len() * 2;
                for (k, v) in o {
                    bytes += esc(k) + 2;
                    stack.push((v, depth + 1));
                }
            }
            Value::String(s) => bytes += esc(s) + 2,
            _ => bytes += 24,
        }
        if bytes > 1_000_000 {
            return Err(OrganelleError::failed(
                "entry exceeds 1000000 canonical bytes",
            ));
        }
    }
    Ok(())
}
fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "ledger-append".to_string(),
        codon: "la".to_string(),
        version: "1.0.0".to_string(),
        description: "reference JSONL ledger-append organelle; duplicate JSON keys in existing ledger lines fail closed; identities no invisible/control; missing/null/mistyped fields distinct".to_string(),
        contracts: vec![Contract {
            op: "append".to_string(),
            description: "append entry as one canonical JSON line".to_string(),
            input_schema: serde_json::json!({
                "type": "object", "required": ["entry", "ledger_path"], "additionalProperties": false,
                "properties": {"entry": {"type": "object", "properties": {"idempotency_key": {"type": "string", "maxLength": 4096}}},
                               "ledger_path": {"type": "string", "minLength": 1, "maxLength": 4096}}
            }),
            mutation_class: Some(MutationClass::Write),
            required_capability: Some("ledger.write".to_string()),
        }],
        authority: Authority {
            mutation_class: MutationClass::Write,
            declared_valence: Valence::Candidate,
            required_capability: Some("ledger.write".to_string()),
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

/// Cross-process lock sidecar for one ledger: `<ledger>.lock`,
/// opened/created beside the ledger (same write root) and flock'd
/// exclusive for the whole scan-and-append. The sidecar is never
/// truncated or unlinked (unlinking would split the lock domain);
/// `File::lock` is released on drop, including process death, so a
/// crashed holder cannot wedge the ledger.
fn cross_process_lock(path: &Path) -> Result<std::fs::File, OrganelleError> {
    let mut lock_path = path.as_os_str().to_owned();
    lock_path.push(".lock");
    let f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&lock_path)
        .map_err(|e| {
            OrganelleError::failed(format!(
                // Wave121: bounded echo, not the full approved path.
                "append refused: cannot open ledger lock {}: {e}",
                echo(&Path::new(&lock_path).to_string_lossy())
            ))
        })?;
    f.lock().map_err(|e| {
        OrganelleError::failed(format!(
            "append refused: cannot flock ledger lock {}: {e}",
            echo(&Path::new(&lock_path).to_string_lossy())
        ))
    })?;
    Ok(f)
}

/// Per-path locks making idempotency scan-and-append atomic (F7).
fn path_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let map = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = map.lock().unwrap();
    guard
        .entry(path.to_path_buf())
        .or_insert_with(|| Arc::new(Mutex::new(())))
        .clone()
}

/// Writer seam so the F1 sync-before-Ok order is unit-testable with a
/// recording double (kill -9 between append and return is not
/// observable from inside the process).
trait SyncWriter {
    fn write_line(&mut self, bytes: &[u8]) -> std::io::Result<()>;
    fn sync(&mut self) -> std::io::Result<()>;
}

impl SyncWriter for std::fs::File {
    fn write_line(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.write_all(bytes)
    }
    fn sync(&mut self) -> std::io::Result<()> {
        self.sync_all()
    }
}

/// F1: write then sync; Ok only after the sync completes.
fn append_and_sync<W: SyncWriter>(w: &mut W, line: &str) -> std::io::Result<()> {
    w.write_line(line.as_bytes())?;
    w.sync()
}

fn sync_parent_dir(path: &Path) -> std::io::Result<()> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => std::fs::File::open(parent)?.sync_all(),
        _ => Ok(()),
    }
}

/// In-process idempotency index for one ledger: key -> entry_hash of
/// the line that claimed it, plus the byte offset already indexed.
/// Steady-state lookup is a hashmap hit; only bytes appended since
/// the last index pass are scanned (tail-scan), so appends are O(1)
/// amortized instead of an O(n) full rescan (O(n^2) over a ledger).
/// The index is a cache, never truth: a shrunk/replaced file (len <
/// offset, or inode change) invalidates it and forces a full rescan.
/// In-place same-length rewrites by another process are outside the
/// single-host ownership model documented above.
#[derive(Default)]
struct IdemIndex {
    offset: u64,
    inode: u64,
    by_key: HashMap<String, String>,
}

fn idem_index() -> &'static Mutex<HashMap<PathBuf, IdemIndex>> {
    static INDEX: OnceLock<Mutex<HashMap<PathBuf, IdemIndex>>> = OnceLock::new();
    INDEX.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(unix)]
fn inode_of(md: &std::fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.ino()
}
#[cfg(not(unix))]
fn inode_of(_md: &std::fs::Metadata) -> u64 {
    0
}

/// F3/WAVE4-4: resolve `key` against the ledger, fail-closed.
/// Ok(Some(hash)) = key already claimed by a line with that
/// entry_hash; Ok(None) = key free (incl. ledger not yet created);
/// Err = ledger unreadable/corrupt — caller must refuse, never
/// append blind (the old `.ok()?` fail-open duplicated entries
/// whenever the read failed, and skipped unparseable lines that
/// might have carried the key).
fn find_idempotent(path: &Path, key: &str) -> Result<Option<String>, OrganelleError> {
    let md = match std::fs::metadata(path) {
        Ok(md) => md,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(OrganelleError::failed(format!(
                "idempotency check failed (refusing append): {e}"
            )))
        }
    };
    let mut map = idem_index().lock().unwrap();
    let idx = map.entry(path.to_path_buf()).or_default();
    if md.len() < idx.offset || (idx.inode != 0 && inode_of(&md) != idx.inode) {
        *idx = IdemIndex::default();
    }
    if md.len() > idx.offset {
        let mut file = std::fs::File::open(path).map_err(|e| {
            OrganelleError::failed(format!("idempotency check failed (refusing append): {e}"))
        })?;
        file.seek(SeekFrom::Start(idx.offset)).map_err(|e| {
            OrganelleError::failed(format!("idempotency check failed (refusing append): {e}"))
        })?;
        // Scan only the unindexed tail, streaming (no whole-file read).
        let mut reader = BufReader::new(file.take(md.len() - idx.offset));
        let mut consumed: u64 = 0;
        loop {
            let mut raw = Vec::new();
            // Bounded line scan (wave87): a corrupt oversized line must
            // not force an unbounded allocation; fail closed instead.
            let n = reader
                .by_ref()
                .take(1_100_001)
                .read_until(b'\n', &mut raw)
                .map_err(|e| {
                    OrganelleError::failed(format!(
                        "idempotency check failed (refusing append): {e}"
                    ))
                })?;
            if n == 0 {
                break;
            }
            if raw.len() > 1_100_000 {
                return Err(OrganelleError::failed(
                    "idempotency check failed (refusing append): oversized ledger line",
                ));
            }
            if !raw.ends_with(b"\n") {
                // Torn/partial last line: it may carry the key; fail closed.
                return Err(OrganelleError::failed(
                    "idempotency check failed (refusing append): torn final ledger line",
                ));
            }
            let line = std::str::from_utf8(&raw[..raw.len() - 1]).map_err(|_| {
                OrganelleError::failed(
                    "idempotency check failed (refusing append): non-UTF8 ledger line",
                )
            })?;
            if !line.is_empty() {
                // Wave156: duplicate JSON keys were parsed last-wins,
                // hiding the first idempotency_key claim; a duplicate-
                // key line is corrupt and fails closed like the rest.
                let v: Value = match serde_json::from_str::<StrictValue>(line) {
                    Ok(StrictValue(v)) => v,
                    Err(e) if e.to_string().contains("duplicate") => {
                        return Err(OrganelleError::failed(
                            "idempotency check failed (refusing append): duplicate JSON object key in ledger line",
                        ));
                    }
                    Err(_) => {
                        return Err(OrganelleError::failed(
                            "idempotency check failed (refusing append): unparseable ledger line",
                        ));
                    }
                };
                // Wave121: a valid-JSON non-object line, or a mistyped
                // idempotency_key, is a corrupt ledger (this organelle
                // only writes entry objects): fail closed instead of
                // skipping a line that may have claimed the key.
                let obj = v.as_object().ok_or_else(|| {
                    OrganelleError::failed(
                        "idempotency check failed (refusing append): non-object ledger line",
                    )
                })?;
                if obj.get("idempotency_key").is_some_and(|k| !k.is_string()) {
                    return Err(OrganelleError::failed(
                        "idempotency check failed (refusing append): mistyped idempotency_key in ledger line",
                    ));
                }
                if let Some(k) = v["idempotency_key"].as_str().filter(|k| !k.is_empty()) {
                    // First claim wins; a later same-key line (only
                    // possible via out-of-band writes) never replaces it.
                    idx.by_key
                        .entry(k.to_string())
                        .or_insert_with(|| organelle_manifest::sha256_hex(&raw));
                }
            }
            consumed += n as u64;
        }
        idx.offset += consumed;
        idx.inode = inode_of(&md);
    }
    Ok(idx.by_key.get(key).cloned())
}

/// Record a just-appended line in the index so the next lookup does
/// not rescan it. Caller holds the per-path lock.
fn index_appended(path: &Path, key: Option<&str>, entry_hash: &str, line_len: u64) {
    let mut map = idem_index().lock().unwrap();
    let idx = map.entry(path.to_path_buf()).or_default();
    if let Ok(md) = std::fs::metadata(path) {
        // Only advance when the index was current before this append;
        // otherwise leave offset behind and let the tail-scan catch up.
        if idx.offset + line_len == md.len() {
            idx.offset = md.len();
            idx.inode = inode_of(&md);
            if let Some(k) = key {
                idx.by_key
                    .entry(k.to_string())
                    .or_insert_with(|| entry_hash.to_string());
            }
        }
    }
}

/// Wave156 (CLI): duplicate object keys were silently last-wins in
/// serde_json::Value parsing; reject them at any depth.
struct StrictValue(serde_json::Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(serde_json::Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(serde_json::Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k, v).is_some() {
                        return Err(serde::de::Error::custom("duplicate JSON object key"));
                    }
                }
                Ok(StrictValue(serde_json::Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}

pub struct LedgerAppend {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(LedgerAppend {
        manifest: manifest(),
    })
}

impl Organelle for LedgerAppend {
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
        if op != "append" {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )));
        }
        // Wave87: unknown fields were ignored, a missing/non-object
        // entry appended "null"/scalar lines, and a mistyped
        // idempotency_key silently dropped dedup. Validate shape,
        // key, and entry budget before touching the filesystem.
        let obj = input.as_object().ok_or_else(|| {
            OrganelleError::new(
                "rejected",
                format!("input must be an object, got {}", shape(&input)),
            )
        })?;
        for k in obj.keys() {
            if !matches!(k.as_str(), "entry" | "ledger_path") {
                return Err(OrganelleError::new(
                    "rejected",
                    format!("unknown field {}", echo(k)),
                ));
            }
        }
        let entry_v = field(&input, "entry")?;
        let _entry_obj = entry_v.as_object().ok_or_else(|| {
            OrganelleError::new(
                "rejected",
                format!("entry must be an object, got {}", shape(entry_v)),
            )
        })?;
        let entry = &input["entry"];
        check_entry(entry)?;
        let idem_key = match entry.get("idempotency_key") {
            None => None,
            Some(Value::String(k)) if k.is_empty() => None,
            Some(Value::String(k))
                if k.chars().count() <= 4096 && k.trim() == k && !k.chars().any(invisible) =>
            {
                Some(k.clone())
            }
            Some(v) => {
                return Err(OrganelleError::new(
                    "rejected",
                    format!(
                        "idempotency_key must be an unpadded string of at most 4096 chars without invisible/control characters, got {}",
                        shape(v)
                    ),
                ));
            }
        };
        let path_v = field(&input, "ledger_path")?;
        let path = path_v
            .as_str()
            .filter(|p| {
                !p.is_empty() && p.chars().count() <= 4096 && !p.chars().any(invisible)
            })
            .ok_or_else(|| {
                OrganelleError::new(
                    "rejected",
                    format!(
                        "ledger_path must be a string 1..=4096 chars without invisible/control characters, got {}",
                        shape(path_v)
                    ),
                )
            })?;
        // P1 lane 3: the host's approved write roots are the policy. The
        // returned canonical path is the one written — never re-derived.
        let approved = host.approve_write_path(path)?;
        let line = organelle_manifest::canonical_json_checked(&input["entry"])
            .map_err(|e| OrganelleError::failed(format!("append refused: {e}")))?
            + "\n";
        let entry_hash = organelle_manifest::sha256_hex(line.as_bytes());
        // F7+wave7: scan-and-append atomic per ledger path, in-process
        // and cross-process (flock sidecar held until return).
        let lock = path_lock(&approved);
        let _guard = lock.lock().unwrap();
        let _xlock = cross_process_lock(&approved)?;
        if let Some(key) = &idem_key {
            // Fail-closed: unreadable/corrupt ledger refuses (Err
            // propagates), it never appends blind.
            if let Some(original) = find_idempotent(&approved, key)? {
                if original != entry_hash {
                    // Squatting: key already claimed by a DIFFERENT
                    // entry. Refuse loudly; silently returning
                    // duplicate:true would drop this entry while
                    // reporting success.
                    return Err(OrganelleError::failed(format!(
                        "idempotency conflict: key already claimed by a different entry ({original})"
                    )));
                }
                return Ok(serde_json::json!({
                    "ok": true,
                    "path": approved.to_string_lossy(),
                    "bytes_written": 0,
                    "entry_hash": original,
                    "created": false,
                    "duplicate": true,
                }));
            }
        }
        let existed = approved.exists();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&approved)
            .map_err(|e| OrganelleError::failed(format!("append failed: {e}")))?;
        // F1: sync before Ok (and parent dir on create).
        append_and_sync(&mut file, &line)
            .map_err(|e| OrganelleError::failed(format!("append failed: {e}")))?;
        if !existed {
            sync_parent_dir(&approved)
                .map_err(|e| OrganelleError::failed(format!("append dir sync failed: {e}")))?;
        }
        index_appended(
            &approved,
            idem_key.as_deref(),
            &entry_hash,
            line.len() as u64,
        );
        Ok(serde_json::json!({
            "ok": true,
            "path": approved.to_string_lossy(),
            "bytes_written": line.len(),
            "entry_hash": entry_hash,
            "created": !existed,
            "duplicate": false,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn tmp_path(tag: &str) -> String {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "organelle-la-test-{tag}-{}.jsonl",
            std::process::id()
        ));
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
    fn wave7_cross_process_lock_excludes_second_holder() {
        let path = tmp_path("xlock");
        let _ = std::fs::remove_file(&path);
        let lock_file = cross_process_lock(Path::new(&path)).unwrap();
        // A second open of the sidecar (what another process does)
        // cannot take the flock while the first holder lives.
        let second = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("{path}.lock"))
            .unwrap();
        assert!(
            second.try_lock().is_err(),
            "flock must exclude a second holder"
        );
        drop(lock_file);
        second
            .try_lock()
            .expect("flock released on holder drop (crash-safe)");
        let _ = std::fs::remove_file(format!("{path}.lock"));
    }

    #[test]
    fn append_roundtrip() {
        let path = tmp_path("ok");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let entry = serde_json::json!({"b": 2, "a": 1});
        let out = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": entry, "ledger_path": path}),
            )
            .unwrap();
        assert_eq!(out.output["ok"], serde_json::json!(true));
        assert_eq!(out.output["created"], serde_json::json!(true));
        assert_eq!(out.output["entry_hash"].as_str().unwrap().len(), 64);
        // Canonical line on disk: keys sorted.
        let disk = std::fs::read_to_string(&path).unwrap();
        assert_eq!(disk, "{\"a\":1,\"b\":2}\n");
        // Second append: created=false.
        let out2 = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1}, "ledger_path": path}),
            )
            .unwrap();
        assert_eq!(out2.output["created"], serde_json::json!(false));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn traversal_refused() {
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {}, "ledger_path": "/tmp/../evil.jsonl"}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains(".."), "{}", e.reason);
    }

    #[test]
    fn write_outside_roots_denied_and_receipted() {
        // Roots cover a scratch dir; the ledger path points elsewhere.
        let mut root = std::env::temp_dir();
        root.push(format!("organelle-la-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let h = Host::new();
        h.set_write_roots(vec![root.clone()]).unwrap();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let outside = tmp_path("outside");
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1}, "ledger_path": outside}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("denied"), "{}", e.reason);
        assert!(!e.receipt_id.is_empty());
        // Fail-closed: nothing was written.
        assert!(!std::path::Path::new(&outside).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_roots_default_deny() {
        // A host with no write roots configured denies every write.
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let path = tmp_path("noroot");
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1}, "ledger_path": path}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("default deny"), "{}", e.reason);
        assert!(!std::path::Path::new(&path).exists());
    }

    #[test]
    fn symlink_escape_denied() {
        // root/link -> outside: writing through the symlink must be denied
        // even though the lexical path sits under the root.
        let mut root = std::env::temp_dir();
        root.push(format!("organelle-la-symroot-{}", std::process::id()));
        let mut outside = std::env::temp_dir();
        outside.push(format!("organelle-la-symout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let h = Host::new();
        h.set_write_roots(vec![root.clone()]).unwrap();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let via_link = root.join("link").join("evil.jsonl");
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {"x": 1},
                    "ledger_path": via_link.to_string_lossy()}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Failed);
        assert!(e.reason.contains("denied"), "{}", e.reason);
        assert!(!via_link.exists());
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn without_capability_denied() {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({"entry": {}, "ledger_path": tmp_path("denied")}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, organelle_host::CallVerdict::Denied);
    }

    #[test]
    fn f1_sync_called_before_ok() {
        #[derive(Default)]
        struct Double {
            events: Vec<&'static str>,
            fail_sync: bool,
        }
        impl SyncWriter for Double {
            fn write_line(&mut self, _b: &[u8]) -> std::io::Result<()> {
                self.events.push("write");
                Ok(())
            }
            fn sync(&mut self) -> std::io::Result<()> {
                self.events.push("sync");
                if self.fail_sync {
                    Err(std::io::Error::other("sync boom"))
                } else {
                    Ok(())
                }
            }
        }
        let mut d = Double::default();
        append_and_sync(&mut d, "{}\n").unwrap();
        assert_eq!(d.events, vec!["write", "sync"]);
        // Negative control: sync failure is an error, never Ok.
        let mut d2 = Double {
            fail_sync: true,
            ..Default::default()
        };
        assert!(append_and_sync(&mut d2, "{}\n").is_err());
    }

    #[test]
    fn f3_idempotent_retry_one_line_same_hash() {
        let path = tmp_path("idem");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let call = |key: &str| {
            h.call(
                &ctx,
                "la",
                "append",
                serde_json::json!({
                "entry": {"v": 1, "idempotency_key": key}, "ledger_path": path}),
            )
            .unwrap()
            .output
        };
        let first = call("k-1");
        let retry = call("k-1");
        assert_eq!(retry["duplicate"], serde_json::json!(true));
        assert_eq!(retry["entry_hash"], first["entry_hash"]);
        assert_eq!(retry["bytes_written"], serde_json::json!(0));
        // Negative control: different key appends a second line.
        let other = call("k-2");
        assert_eq!(other["duplicate"], serde_json::json!(false));
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 2);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn f7_concurrent_same_key_exactly_one_line() {
        let path = tmp_path("idem-conc");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let mut handles = Vec::new();
        for _ in 0..16 {
            let h = h.clone();
            let path = path.clone();
            handles.push(std::thread::spawn(move || {
                let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
                h.call(
                    &ctx,
                    "la",
                    "append",
                    serde_json::json!({
                    "entry": {"v": 1, "idempotency_key": "same"}, "ledger_path": path}),
                )
                .unwrap()
                .output
            }));
        }
        let outs: Vec<Value> = handles.into_iter().map(|t| t.join().unwrap()).collect();
        assert_eq!(
            outs.iter()
                .filter(|o| o["duplicate"] == serde_json::json!(false))
                .count(),
            1
        );
        let hash = outs[0]["entry_hash"].clone();
        assert!(outs.iter().all(|o| o["entry_hash"] == hash));
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wave44_squatted_key_different_entry_refused() {
        let path = tmp_path("squat");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        let call = |v: u64| {
            h.call(
                &ctx,
                "la",
                "append",
                serde_json::json!({
            "entry": {"v": v, "idempotency_key": "k"}, "ledger_path": path}),
            )
        };
        call(1).unwrap();
        // Same key, different entry: conflict, not silent duplicate.
        let e = call(2).unwrap_err();
        assert!(e.reason.contains("idempotency conflict"), "{}", e.reason);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
        // Negative control: same key + same entry is still a duplicate.
        let dup = call(1).unwrap().output;
        assert_eq!(dup["duplicate"], serde_json::json!(true));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wave44_corrupt_ledger_fails_closed() {
        // Unparseable existing line might carry the key: refuse, append nothing.
        for (tag, seed) in [
            ("garbage", "not json\n"),
            ("torn", "{\"idempotency_key\":\"k\""),
        ] {
            let path = tmp_path(tag);
            std::fs::write(&path, seed).unwrap();
            let h = rooted_host();
            h.register(organelle()).unwrap();
            let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
            let e = h
                .call(
                    &ctx,
                    "la",
                    "append",
                    serde_json::json!({
                "entry": {"v": 1, "idempotency_key": "k"}, "ledger_path": path}),
                )
                .unwrap_err();
            assert!(e.reason.contains("refusing append"), "{tag}: {}", e.reason);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), seed);
            let _ = std::fs::remove_file(&path);
        }
    }

    #[test]
    fn wave44_index_tail_scan_and_external_append() {
        // Many keyed appends stay correct (index hits), and an
        // out-of-band appended line is picked up by the tail-scan.
        let path = tmp_path("index");
        let _ = std::fs::remove_file(&path);
        let h = rooted_host();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec!["ledger.write".to_string()]);
        for i in 0..50 {
            let out = h
                .call(
                    &ctx,
                    "la",
                    "append",
                    serde_json::json!({
                "entry": {"v": i, "idempotency_key": format!("k-{i}")}, "ledger_path": path}),
                )
                .unwrap()
                .output;
            assert_eq!(out["duplicate"], serde_json::json!(false));
        }
        // Retry of an early key: duplicate via index, no new line.
        let dup = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({
            "entry": {"v": 3, "idempotency_key": "k-3"}, "ledger_path": path}),
            )
            .unwrap()
            .output;
        assert_eq!(dup["duplicate"], serde_json::json!(true));
        // Out-of-band append claims k-ext; tail-scan must see it.
        let ext_line = "{\"idempotency_key\":\"k-ext\",\"v\":9}\n";
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(ext_line.as_bytes())
            .unwrap();
        let e = h
            .call(
                &ctx,
                "la",
                "append",
                serde_json::json!({
            "entry": {"v": 10, "idempotency_key": "k-ext"}, "ledger_path": path}),
            )
            .unwrap_err();
        assert!(e.reason.contains("idempotency conflict"), "{}", e.reason);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 51);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
