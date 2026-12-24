//! RFC 6902 operational state projection of the proof ledger.
//!
//! Rust port of `projection.py` (the Python reference is the spec — this
//! module ports it faithfully, it does not redesign it). The ledger stays
//! append-only and authoritative; the projection is the live-query layer.
//!
//! `derive_ops` is pure: it reads the doc, never mutates it.

use serde_json::{Map, Value, json};
use std::path::Path;

pub const SCHEMA: u64 = 1;
pub const BUILDER: &str = concat!("pl project v", env!("CARGO_PKG_VERSION"));

/// Honest-fail message for wasm32: `pl project` is a host-side read layer
/// (filesystem + flock(2)); it cannot run where neither exists. This
/// function compiles on every target so the wasm32 dispatch arm in main.rs
/// can reference it.
pub fn unavailable_message() -> &'static str {
    "pl project is unavailable on wasm32: the projection is a host-side read \
     layer requiring the local filesystem and flock(2), neither of which \
     exists on wasm32"
}

/// Process id for the `<out>.tmp.<pid>` name. wasm32 has no processes;
/// the value is unreachable there (`pl project` fails before this point).
#[cfg(not(target_arch = "wasm32"))]
fn pid() -> u32 {
    std::process::id()
}
#[cfg(target_arch = "wasm32")]
fn pid() -> u32 {
    0
}

// ---------------------------------------------------------------------------
// Error type. Every error names the file and the problem (AC-5).
#[derive(Debug)]
pub enum Error {
    /// Filesystem failure (missing file, write error, lock error).
    Io { path: String, msg: String },
    /// Bad ledger/projection content, with 1-based line where applicable.
    Read {
        path: String,
        line: usize,
        msg: String,
    },
    /// Patch application failure (integrity of the derived fold).
    Patch { msg: String },
    /// Schema refusal: a projection doc we do not understand.
    Schema { msg: String },
    /// Incremental continuity failure: the ledger was rotated/shrunk since
    /// the projection was built (SPEC-GAP-PL-010). Fail-closed: the caller
    /// either falls back to full replay (loud) or refuses outright.
    Continuity { path: String, msg: String },
}

impl Error {
    /// Exit code, consistent with `ledger::read_strict`'s choice in the
    /// `pl` CLI: content/integrity failures -> 3, schema refusal -> 4.
    pub fn exit_code(&self) -> u8 {
        match self {
            Error::Io { .. } | Error::Read { .. } | Error::Patch { .. } => 3,
            Error::Schema { .. } => 4,
            Error::Continuity { .. } => 3,
        }
    }

    fn io(path: &Path, e: std::io::Error) -> Error {
        Error::Io {
            path: path.display().to_string(),
            msg: e.to_string(),
        }
    }

    fn read(path: &Path, line: usize, msg: impl Into<String>) -> Error {
        Error::Read {
            path: path.display().to_string(),
            line,
            msg: msg.into(),
        }
    }

    fn patch(msg: impl Into<String>) -> Error {
        Error::Patch { msg: msg.into() }
    }

    fn schema(msg: impl Into<String>) -> Error {
        Error::Schema { msg: msg.into() }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io { path, msg } => write!(f, "projection: {}: {}", path, msg),
            Error::Read { path, line, msg } => {
                if *line > 0 {
                    write!(f, "projection: {} line {}: {}", path, line, msg)
                } else {
                    write!(f, "projection: {}: {}", path, msg)
                }
            }
            Error::Patch { msg } => write!(f, "projection: patch failed: {}", msg),
            Error::Schema { msg } => write!(f, "projection: schema refused: {}", msg),
            Error::Continuity { path, msg } => {
                write!(f, "projection: {}: continuity check failed: {}", path, msg)
            }
        }
    }
}

impl std::error::Error for Error {}

// ---------------------------------------------------------------------------
// JSON Pointer (RFC 6901)

/// `~` -> `~0`, then `/` -> `~1` (order matters).
pub fn escape_pointer(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

pub fn unescape_pointer(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

fn resolve<'a>(doc: &'a Value, pointer: &str) -> Result<&'a Value, Error> {
    if pointer.is_empty() {
        return Ok(doc);
    }
    if !pointer.starts_with('/') {
        return Err(Error::patch(format!("invalid JSON pointer: {:?}", pointer)));
    }
    let mut cur = doc;
    for raw in pointer[1..].split('/') {
        let tok = unescape_pointer(raw);
        cur = match cur {
            Value::Object(m) => m
                .get(&tok)
                .ok_or_else(|| Error::patch(format!("no such key: {}", tok)))?,
            Value::Array(a) => {
                let i: usize = tok
                    .parse()
                    .map_err(|_| Error::patch(format!("bad array index: {}", tok)))?;
                a.get(i)
                    .ok_or_else(|| Error::patch(format!("index out of range: {}", i)))?
            }
            _ => return Err(Error::patch(format!("not a container at {:?}", tok))),
        };
    }
    Ok(cur)
}

fn resolve_mut<'a>(doc: &'a mut Value, pointer: &str) -> Result<&'a mut Value, Error> {
    if pointer.is_empty() {
        return Ok(doc);
    }
    if !pointer.starts_with('/') {
        return Err(Error::patch(format!("invalid JSON pointer: {:?}", pointer)));
    }
    let mut cur = doc;
    for raw in pointer[1..].split('/') {
        let tok = unescape_pointer(raw);
        cur = match cur {
            Value::Object(m) => m
                .get_mut(&tok)
                .ok_or_else(|| Error::patch(format!("no such key: {}", tok)))?,
            Value::Array(a) => {
                let i: usize = tok
                    .parse()
                    .map_err(|_| Error::patch(format!("bad array index: {}", tok)))?;
                a.get_mut(i)
                    .ok_or_else(|| Error::patch(format!("index out of range: {}", i)))?
            }
            _ => return Err(Error::patch(format!("not a container at {:?}", tok))),
        };
    }
    Ok(cur)
}

/// Split a pointer into (parent pointer, unescaped final token).
fn parent_of(pointer: &str) -> Result<(&str, String), Error> {
    if pointer.is_empty() || !pointer.starts_with('/') {
        return Err(Error::patch(format!(
            "cannot address parent of {:?}",
            pointer
        )));
    }
    let stripped = &pointer[1..];
    let (head, raw) = match stripped.rfind('/') {
        Some(i) => (&stripped[..i], &stripped[i + 1..]),
        None => ("", stripped),
    };
    // rpartition semantics: head empty <=> raw is the whole stripped tail,
    // in which case the parent is the document root.
    let parent_ptr = if head.is_empty() {
        ""
    } else {
        &pointer[..pointer.len() - raw.len() - 1]
    };
    Ok((parent_ptr, unescape_pointer(raw)))
}

// ---------------------------------------------------------------------------
// Patch ops. RFC 6902 `move`/`copy`/`test` are unrepresentable here — the
// enum is the hard error the work order requires.

#[derive(Debug, Clone, PartialEq)]
pub enum PatchOp {
    Add { path: String, value: Value },
    Remove { path: String },
    Replace { path: String, value: Value },
}

impl PatchOp {
    /// JSON form for the patch log / `--dump-patches` output.
    pub fn to_json(&self) -> Value {
        match self {
            PatchOp::Add { path, value } => json!({"op": "add", "path": path, "value": value}),
            PatchOp::Remove { path } => json!({"op": "remove", "path": path}),
            PatchOp::Replace { path, value } => {
                json!({"op": "replace", "path": path, "value": value})
            }
        }
    }
}

/// Apply RFC 6902 ops to `doc` in place. Raises on invalid op.
pub fn apply_patch(doc: &mut Value, ops: &[PatchOp]) -> Result<(), Error> {
    for op in ops {
        match op {
            PatchOp::Add { path, value } => {
                let (parent_ptr, key) = parent_of(path)?;
                let parent = resolve_mut(doc, parent_ptr)?;
                match parent {
                    Value::Object(m) => {
                        m.insert(key, value.clone());
                    }
                    Value::Array(a) => {
                        if key == "-" {
                            a.push(value.clone());
                        } else {
                            let i: usize = key.parse().map_err(|_| {
                                Error::patch(format!("bad array index in add: {}", path))
                            })?;
                            // Python list.insert clamps to the end; match it.
                            a.insert(i.min(a.len()), value.clone());
                        }
                    }
                    _ => {
                        return Err(Error::patch(format!(
                            "add target not a container: {}",
                            path
                        )));
                    }
                }
            }
            PatchOp::Replace { path, value } => {
                let (parent_ptr, key) = parent_of(path)?;
                let parent = resolve_mut(doc, parent_ptr)?;
                match parent {
                    Value::Object(m) => {
                        if !m.contains_key(&key) {
                            return Err(Error::patch(format!("replace target missing: {}", path)));
                        }
                        m.insert(key, value.clone());
                    }
                    Value::Array(a) => {
                        let i: usize = key.parse().map_err(|_| {
                            Error::patch(format!("bad array index in replace: {}", path))
                        })?;
                        *a.get_mut(i).ok_or_else(|| {
                            Error::patch(format!("replace index out of range: {}", path))
                        })? = value.clone();
                    }
                    _ => {
                        return Err(Error::patch(format!(
                            "replace target not a container: {}",
                            path
                        )));
                    }
                }
            }
            PatchOp::Remove { path } => {
                let (parent_ptr, key) = parent_of(path)?;
                let parent = resolve_mut(doc, parent_ptr)?;
                match parent {
                    Value::Object(m) => {
                        m.remove(&key).ok_or_else(|| {
                            Error::patch(format!("remove target missing: {}", path))
                        })?;
                    }
                    Value::Array(a) => {
                        let i: usize = key.parse().map_err(|_| {
                            Error::patch(format!("bad array index in remove: {}", path))
                        })?;
                        if i >= a.len() {
                            return Err(Error::patch(format!(
                                "remove index out of range: {}",
                                path
                            )));
                        }
                        a.remove(i);
                    }
                    _ => {
                        return Err(Error::patch(format!(
                            "remove target not a container: {}",
                            path
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Record -> patch derivation. Pure: reads `doc`, never mutates it.

fn str_field<'a>(rec: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    rec.get(k).and_then(|v| v.as_str())
}

/// Python truthiness for the `rec.get(..)` guards: None/"" /0/false/[]/{}
/// are falsy, everything else truthy.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(m)) => !m.is_empty(),
    }
}

fn claim_view(rec: &Map<String, Value>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("id".into(), rec.get("id").cloned().unwrap_or(Value::Null));
    m.insert(
        "subject".into(),
        rec.get("subject").cloned().unwrap_or(Value::Null),
    );
    m.insert(
        "text".into(),
        rec.get("text").cloned().unwrap_or(Value::Null),
    );
    m.insert(
        "actor".into(),
        rec.get("actor").cloned().unwrap_or(Value::Null),
    );
    let observed = rec.get("observed_at").cloned().unwrap_or(Value::Null);
    m.insert("first_observed_at".into(), observed.clone());
    m.insert("last_observed_at".into(), observed);
    m.insert("state".into(), json!("claimed"));
    m.insert("last_evidence".into(), Value::Null);
    m.insert("assertions".into(), json!(0));
    m.insert("verifications".into(), json!(0));
    m.insert("last_verification".into(), Value::Null);
    m.insert("probe_targets".into(), json!([]));
    m.insert("stub".into(), json!(false));
    m
}

fn stub_view(claim_id: &str, observed_at: Option<&str>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("id".into(), json!(claim_id));
    m.insert("subject".into(), Value::Null);
    m.insert("text".into(), Value::Null);
    m.insert("actor".into(), Value::Null);
    let observed = observed_at.map(|s| json!(s)).unwrap_or(Value::Null);
    m.insert("first_observed_at".into(), observed.clone());
    m.insert("last_observed_at".into(), observed);
    m.insert("state".into(), json!("claimed"));
    m.insert("last_evidence".into(), Value::Null);
    m.insert("assertions".into(), json!(0));
    m.insert("verifications".into(), json!(0));
    m.insert("last_verification".into(), Value::Null);
    m.insert("probe_targets".into(), json!([]));
    m.insert("stub".into(), json!(true));
    m
}

fn counter(view: &Map<String, Value>, key: &str, idx: usize) -> Result<u64, Error> {
    view.get(key).and_then(|v| v.as_u64()).ok_or_else(|| {
        Error::schema(format!(
            "record {}: claim view missing counter {:?}",
            idx, key
        ))
    })
}

/// Derive RFC 6902 ops for one ledger record against the current doc.
/// Pure: reads `doc`, never mutates it. `idx` is the 0-based record index,
/// used only for error context.
pub fn derive_ops(
    rec: &Map<String, Value>,
    doc: &Value,
    idx: usize,
) -> Result<Vec<PatchOp>, Error> {
    let mut ops = Vec::new();
    let kind = str_field(rec, "kind").unwrap_or("");
    if kind == "claim" {
        let cid = str_field(rec, "id")
            .ok_or_else(|| Error::schema(format!("record {}: claim missing id", idx)))?;
        let base = format!("/claims/{}", escape_pointer(cid));
        match resolve(doc, &base) {
            // Late claim after orphan assertions: a stub view already exists.
            // Merge instead of clobbering — preserve accumulated evidence
            // (parity with projection.py: assertions, verifications,
            // probe_targets, last_evidence, last_verification; the stub's
            // first_observed_at wins when truthy).
            Ok(Value::Object(existing)) => {
                let mut merged = claim_view(rec);
                for k in [
                    "assertions",
                    "verifications",
                    "probe_targets",
                    "last_evidence",
                    "last_verification",
                ] {
                    if let Some(v) = existing.get(k) {
                        merged.insert(k.into(), v.clone());
                    }
                }
                if truthy(existing.get("first_observed_at")) {
                    merged.insert(
                        "first_observed_at".into(),
                        existing
                            .get("first_observed_at")
                            .cloned()
                            .unwrap_or(Value::Null),
                    );
                }
                ops.push(PatchOp::Replace {
                    path: base,
                    value: Value::Object(merged),
                });
            }
            Err(_) => {
                // No view yet: plain add (mirrors Python's KeyError catch).
                ops.push(PatchOp::Add {
                    path: base,
                    value: Value::Object(claim_view(rec)),
                });
            }
            Ok(other) => {
                return Err(Error::schema(format!(
                    "record {}: claim view at {:?} is not an object: {}",
                    idx, base, other
                )));
            }
        }
        return Ok(ops);
    }
    if kind == "assertion" || kind == "verification" {
        let cid = match str_field(rec, "claim_id") {
            Some(c) => c,
            None => return Ok(ops),
        };
        let base = format!("/claims/{}", escape_pointer(cid));
        // A missing claim view becomes a stub so the projection is total
        // over the ledger (mirrors Python's KeyError catch).
        let stub_holder: Map<String, Value>;
        let view: &Map<String, Value> = match resolve(doc, &base) {
            Ok(Value::Object(m)) => m,
            _ => {
                stub_holder = stub_view(cid, str_field(rec, "observed_at"));
                ops.push(PatchOp::Add {
                    path: base.clone(),
                    value: Value::Object(stub_holder.clone()),
                });
                &stub_holder
            }
        };
        if truthy(rec.get("observed_at")) {
            ops.push(PatchOp::Replace {
                path: format!("{}/last_observed_at", base),
                value: rec.get("observed_at").cloned().unwrap_or(Value::Null),
            });
        }
        if kind == "assertion" {
            if truthy(rec.get("state")) {
                ops.push(PatchOp::Replace {
                    path: format!("{}/state", base),
                    value: rec.get("state").cloned().unwrap_or(Value::Null),
                });
            }
            ops.push(PatchOp::Replace {
                path: format!("{}/last_evidence", base),
                value: rec.get("evidence").cloned().unwrap_or(Value::Null),
            });
            ops.push(PatchOp::Replace {
                path: format!("{}/assertions", base),
                value: json!(counter(view, "assertions", idx)? + 1),
            });
        } else {
            // verification
            let mut lv = Map::new();
            lv.insert(
                "result".into(),
                rec.get("result").cloned().unwrap_or(Value::Null),
            );
            lv.insert(
                "exit_code".into(),
                rec.get("exit_code").cloned().unwrap_or(Value::Null),
            );
            lv.insert(
                "duration_ms".into(),
                rec.get("duration_ms").cloned().unwrap_or(Value::Null),
            );
            lv.insert(
                "observed_at".into(),
                rec.get("observed_at").cloned().unwrap_or(Value::Null),
            );
            ops.push(PatchOp::Replace {
                path: format!("{}/last_verification", base),
                value: Value::Object(lv),
            });
            ops.push(PatchOp::Replace {
                path: format!("{}/verifications", base),
                value: json!(counter(view, "verifications", idx)? + 1),
            });
        }
        if truthy(rec.get("target")) {
            let t = rec.get("target").cloned().unwrap_or(Value::Null);
            let targets: Vec<Value> = view
                .get("probe_targets")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            if !targets.contains(&t) {
                let mut nt = targets;
                nt.push(t);
                ops.push(PatchOp::Replace {
                    path: format!("{}/probe_targets", base),
                    value: Value::Array(nt),
                });
            }
        }
        return Ok(ops);
    }
    // Unknown kinds derive nothing; the ledger stays authoritative.
    Ok(ops)
}

// ---------------------------------------------------------------------------
// Builder

fn fresh_doc() -> Value {
    json!({"schema": SCHEMA, "claims": {}, "_meta": {}})
}

/// Read a JSONL ledger: strip, skip blanks, hard error naming file+line.
pub fn read_ledger(path: &Path) -> Result<Vec<Map<String, Value>>, Error> {
    let raw = std::fs::read(path).map_err(|e| Error::io(path, e))?;
    let text =
        String::from_utf8(raw).map_err(|e| Error::read(path, 0, format!("not UTF-8: {}", e)))?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(t)
            .map_err(|e| Error::read(path, i + 1, format!("bad JSON: {}", e)))?;
        match v {
            Value::Object(m) => out.push(m),
            _ => {
                return Err(Error::read(path, i + 1, "top-level must be an object"));
            }
        }
    }
    Ok(out)
}

/// Fold records into a state doc via derived RFC 6902 ops.
/// Returns (doc, patch_log) where patch_log[i] is the op list derived
/// from records[i].
///
/// Per-record isolation (parity with projection.py): one malformed record
/// must not kill the whole replay. A record whose ops fail to derive (or
/// fail to apply — unreachable for known failure modes, since derive
/// fails before any apply) is skipped, logs an empty op list, and is
/// reported in `_meta.errors`. The ledger stays authoritative; the
/// projection is the lossy live-query layer.
pub fn replay(
    records: &[Map<String, Value>],
    built_at: &str,
) -> Result<(Value, Vec<Vec<PatchOp>>), Error> {
    let mut doc = fresh_doc();
    let mut patch_log: Vec<Vec<PatchOp>> = Vec::new();
    let mut errors: Vec<Value> = Vec::new();
    for (i, rec) in records.iter().enumerate() {
        let ops = match derive_ops(rec, &doc, i) {
            Ok(ops) => match apply_patch(&mut doc, &ops) {
                Ok(()) => ops,
                Err(e) => {
                    errors.push(isolation_error(i, rec, &e));
                    Vec::new()
                }
            },
            Err(e) => {
                errors.push(isolation_error(i, rec, &e));
                Vec::new()
            }
        };
        patch_log.push(ops);
    }
    let tip = records
        .last()
        .and_then(|r| r.get("hash"))
        .cloned()
        .unwrap_or(Value::Null);
    let meta = json!({
        "ledger_hash": tip,
        "ledger_records": records.len(),
        "built_at": built_at,
        "builder": BUILDER,
        "errors": errors,
    });
    doc.as_object_mut()
        .expect("fresh_doc is an object")
        .insert("_meta".into(), meta);
    Ok((doc, patch_log))
}

/// One `_meta.errors` entry: the record index, the best id we have
/// (`id`, falling back to `claim_id` — mirrors projection.py's
/// `rec.get("id") or rec.get("claim_id")`), and the failure.
fn isolation_error(idx: usize, rec: &Map<String, Value>, e: &Error) -> Value {
    let id = rec
        .get("id")
        .filter(|v| truthy(Some(*v)))
        .or_else(|| rec.get("claim_id").filter(|v| truthy(Some(*v))))
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "record": idx,
        "id": id,
        "error": e.to_string(),
    })
}

/// File locking: real on host, no-op on wasm32 (projection never runs there —
/// `pl project` fails honestly before reaching this code).
#[cfg(not(target_arch = "wasm32"))]
fn lock_exclusive(f: &std::fs::File) -> std::io::Result<()> {
    fs2::FileExt::lock_exclusive(f)
}
#[cfg(target_arch = "wasm32")]
fn lock_exclusive(_f: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}
#[cfg(not(target_arch = "wasm32"))]
fn unlock(f: &std::fs::File) -> std::io::Result<()> {
    fs2::FileExt::unlock(f)
}
#[cfg(target_arch = "wasm32")]
fn unlock(_f: &std::fs::File) -> std::io::Result<()> {
    Ok(())
}

/// Write the doc atomically under an exclusive flock on `<out>.lock`:
/// `<out>.tmp.<pid>` + fsync + rename. Readers never lock and can never
/// observe a torn document.
pub fn atomic_write_json(path: &Path, doc: &Value) -> Result<(), Error> {
    let lock_path = format!("{}.lock", path.display());
    let lock_path = Path::new(&lock_path);
    let tmp_path = format!("{}.tmp.{}", path.display(), pid());
    let tmp_path = Path::new(&tmp_path);
    let lockf = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(lock_path)
        .map_err(|e| Error::io(lock_path, e))?;
    lock_exclusive(&lockf).map_err(|e| Error::Io {
        path: lock_path.display().to_string(),
        msg: format!("lock: {}", e),
    })?;
    let result = (|| -> Result<(), Error> {
        let mut s = serde_json::to_string_pretty(doc)
            .map_err(|e| Error::patch(format!("serialize: {}", e)))?;
        s.push('\n');
        {
            use std::io::Write;
            let mut f = std::fs::File::create(tmp_path).map_err(|e| Error::io(tmp_path, e))?;
            f.write_all(s.as_bytes())
                .map_err(|e| Error::io(tmp_path, e))?;
            f.flush().map_err(|e| Error::io(tmp_path, e))?;
            f.sync_all().map_err(|e| Error::io(tmp_path, e))?;
        }
        std::fs::rename(tmp_path, path).map_err(|e| Error::io(path, e))?;
        Ok(())
    })();
    let _ = std::fs::remove_file(tmp_path);
    let _ = unlock(&lockf);
    result
}

/// Lock-free read. Atomic rename means we only ever see complete docs.
pub fn read_projection(path: &Path) -> Result<Value, Error> {
    let text = std::fs::read_to_string(path).map_err(|e| Error::io(path, e))?;
    serde_json::from_str(&text).map_err(|e| Error::read(path, 0, format!("bad JSON: {}", e)))
}

pub fn ledger_tip(path: &Path) -> Result<(Option<String>, usize), Error> {
    let records = read_ledger(path)?;
    match records.last() {
        Some(r) => Ok((
            r.get("hash")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            records.len(),
        )),
        None => Ok((None, 0)),
    }
}

/// Replay the ledger into the projection file. Returns the built doc.
/// Full replay always — the explicit primitive. For the checkpointed
/// incremental path see [`build_incremental`].
pub fn build(
    ledger: &Path,
    out: &Path,
    built_at: &str,
    dump_patches: Option<&Path>,
) -> Result<Value, Error> {
    let (doc, _) = full_replay_into(ledger, out, built_at, dump_patches, false)?;
    Ok(doc)
}

/// Shared full-replay core: parse the whole ledger, fold from scratch,
/// optionally stamp `_meta.rebuilt_from`, write the patch dump and the
/// atomic output. Returns (doc, records_replayed).
fn full_replay_into(
    ledger: &Path,
    out: &Path,
    built_at: &str,
    dump_patches: Option<&Path>,
    stamp_rebuilt: bool,
) -> Result<(Value, usize), Error> {
    let records = read_ledger(ledger)?;
    let n = records.len();
    let (mut doc, patch_log) = replay(&records, built_at)?;
    if stamp_rebuilt {
        doc.as_object_mut()
            .expect("replay returns an object")
            .get_mut("_meta")
            .expect("replay sets _meta")
            .as_object_mut()
            .expect("_meta is an object")
            .insert("rebuilt_from".into(), json!("full"));
    }
    write_patch_dump(dump_patches, &patch_log, 0)?;
    atomic_write_json(out, &doc)?;
    Ok((doc, n))
}

/// Write the `--dump-patches` JSONL. `base` is the record index offset so
/// incremental builds emit the true ledger indices of the tail ops.
fn write_patch_dump(
    dump_patches: Option<&Path>,
    patch_log: &[Vec<PatchOp>],
    base: usize,
) -> Result<(), Error> {
    if let Some(dp) = dump_patches {
        let mut s = String::new();
        for (k, ops) in patch_log.iter().enumerate() {
            let entry = json!({
                "record": base + k,
                "ops": ops.iter().map(|o| o.to_json()).collect::<Vec<_>>(),
            });
            s.push_str(
                &serde_json::to_string(&entry)
                    .map_err(|e| Error::patch(format!("serialize patch log: {}", e)))?,
            );
            s.push('\n');
        }
        std::fs::write(dp, s).map_err(|e| Error::io(dp, e))?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Incremental tail-replay (SPEC-GAP-PL-010)
//
// The projection doc is its own checkpoint: `_meta.ledger_records` (N) and
// `_meta.ledger_hash` (tip built from). No sidecar file — there is nothing
// to desync. The continuity check (record N-1's hash == stored tip) IS the
// integrity proof; on mismatch we never guess.

/// Options for [`build_incremental`].
#[derive(Debug, Clone, Copy, Default)]
pub struct BuildOptions {
    /// Refuse (hard [`Error::Continuity`], exit 3) instead of the default
    /// loud full-replay fallback when the continuity check fails.
    pub no_full_fallback: bool,
    /// Ignore any existing projection and replay from scratch.
    pub force_full: bool,
}

/// How a [`build_incremental`] call resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildMode {
    /// No usable checkpoint (missing/corrupt/schema projection) or
    /// `force_full` — the whole ledger was replayed.
    Full,
    /// The ledger was rotated/shrunk vs the checkpoint and the loud
    /// full-replay fallback fired (`_meta.rebuilt_from == "full"`).
    FallbackFull,
    /// Tail records `[N..]` were replayed onto the existing projection.
    Incremental,
    /// The projection was already current — nothing was written.
    NoOp,
}

impl BuildMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            BuildMode::Full => "full",
            BuildMode::FallbackFull => "fallback_full",
            BuildMode::Incremental => "incremental",
            BuildMode::NoOp => "noop",
        }
    }
}

/// Outcome of [`build_incremental`].
#[derive(Debug)]
pub struct BuildReport {
    pub mode: BuildMode,
    pub doc: Value,
    /// Records replayed in this call (0 for [`BuildMode::NoOp`]).
    pub applied: usize,
    /// Set when `mode == FallbackFull`: why the fallback fired.
    pub fallback_reason: Option<String>,
}

/// Non-blank ledger lines as (1-based physical line number, text).
/// Indices into this vec are the record indices `read_ledger` would assign
/// (it skips blanks the same way), but the lines are NOT parsed here — the
/// incremental path parses only the continuity record and the tail.
fn record_lines(path: &Path) -> Result<Vec<(usize, String)>, Error> {
    let raw = std::fs::read(path).map_err(|e| Error::io(path, e))?;
    let text =
        String::from_utf8(raw).map_err(|e| Error::read(path, 0, format!("not UTF-8: {}", e)))?;
    Ok(text
        .lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let t = l.trim();
            (!t.is_empty()).then(|| (i + 1, t.to_string()))
        })
        .collect())
}

fn parse_record_line(
    ledger: &Path,
    lineno: usize,
    text: &str,
) -> Result<Map<String, Value>, Error> {
    let v: Value = serde_json::from_str(text)
        .map_err(|e| Error::read(ledger, lineno, format!("bad JSON: {}", e)))?;
    match v {
        Value::Object(m) => Ok(m),
        _ => Err(Error::read(ledger, lineno, "top-level must be an object")),
    }
}

fn record_hash(rec: &Map<String, Value>) -> Option<String> {
    rec.get("hash")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

/// A usable checkpoint: (projection doc, record count N, tip hash).
/// Anything else (missing/corrupt/schema/degenerate) is `None`, and the
/// caller falls back to full replay — the projection is a cache, and a
/// cache that cannot be trusted is rebuilt, not guessed at.
fn read_checkpoint(out: &Path) -> Option<(Value, u64, Option<String>)> {
    let text = match std::fs::read_to_string(out) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return None;
        }
        Err(_) => return None,
    };
    let doc: Value = serde_json::from_str(&text).ok()?;
    if doc.get("schema").and_then(|v| v.as_u64()) != Some(SCHEMA) {
        return None;
    }
    let meta = doc.get("_meta").and_then(|v| v.as_object());
    let n = meta
        .and_then(|m| m.get("ledger_records"))
        .and_then(|v| v.as_u64())?;
    let h = meta
        .and_then(|m| m.get("ledger_hash"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Some((doc, n, h))
}

/// Checkpointed build: replay only the tail when the existing projection
/// is a trustworthy checkpoint, otherwise full replay (loud) or refusal.
///
/// Algorithm (per the PL-010 work order §1.1):
/// 1. Load the existing projection (lock-free); it is its own checkpoint.
/// 2. `N = _meta.ledger_records`. Fail-closed continuity check: record
///    N-1's hash must equal `_meta.ledger_hash`.
/// 3. Replay records `[N..]` through the same `derive_ops`/`apply_patch`
///    path (true record indices feed `derive_ops` for error context).
/// 4. Update `_meta`, atomic flock+tmp+fsync+rename write.
/// 5. `N == current count` → no write at all (idempotent).
///
/// The ledger is snapshotted at read time; records appended while the
/// build runs appear in the next build (same semantics as full replay).
pub fn build_incremental(
    ledger: &Path,
    out: &Path,
    built_at: &str,
    dump_patches: Option<&Path>,
    opts: &BuildOptions,
) -> Result<BuildReport, Error> {
    if opts.force_full {
        let (doc, applied) = full_replay_into(ledger, out, built_at, dump_patches, false)?;
        return Ok(BuildReport {
            mode: BuildMode::Full,
            doc,
            applied,
            fallback_reason: None,
        });
    }

    let ckpt = read_checkpoint(out);
    let (mut doc, n, ck_hash) = match ckpt {
        Some(t) => t,
        None => {
            // No usable checkpoint: missing, corrupt, schema-refused, or
            // degenerate. Loud about it, then full replay — never guess.
            eprintln!(
                "projection: {}: no usable checkpoint (missing/corrupt/schema) — full replay",
                out.display()
            );
            let (doc, applied) = full_replay_into(ledger, out, built_at, dump_patches, false)?;
            return Ok(BuildReport {
                mode: BuildMode::Full,
                doc,
                applied,
                fallback_reason: None,
            });
        }
    };

    // Degenerate checkpoint (0 records): incremental == full replay.
    if n == 0 {
        let (doc, applied) = full_replay_into(ledger, out, built_at, dump_patches, false)?;
        return Ok(BuildReport {
            mode: BuildMode::Full,
            doc,
            applied,
            fallback_reason: None,
        });
    }
    let n_usize = n as usize;

    // Lazy line scan: parse only the continuity record and the tail.
    // Reaching the tail is O(file size); parsing is O(tail).
    let lines = record_lines(ledger)?;
    let total = lines.len();

    // Fail-closed continuity check: the ledger must still contain the
    // exact prefix the projection was built from.
    let continuous = if total < n_usize {
        false
    } else {
        let (lno, text) = &lines[n_usize - 1];
        let rec = parse_record_line(ledger, *lno, text)?;
        record_hash(&rec) == ck_hash
    };
    if !continuous {
        let reason = format!(
            "projection was built from {} records ending {:?}, ledger now has {} records",
            n,
            ck_hash.as_deref().unwrap_or("<null>"),
            total,
        );
        if opts.no_full_fallback {
            return Err(Error::Continuity {
                path: ledger.display().to_string(),
                msg: reason,
            });
        }
        // Loud fallback: stderr AND a `_meta.rebuilt_from` note naming it.
        // Silent fallback would hide ledger rewrites — never do that.
        eprintln!(
            "projection: {}: CONTINUITY CHECK FAILED ({}) — falling back to full replay",
            ledger.display(),
            reason,
        );
        let (doc, applied) = full_replay_into(ledger, out, built_at, dump_patches, true)?;
        return Ok(BuildReport {
            mode: BuildMode::FallbackFull,
            doc,
            applied,
            fallback_reason: Some(reason),
        });
    }

    if total == n_usize {
        // Idempotent no-op: already current. No write — mtime untouched,
        // no lock churn. The caller reports "current" on stderr.
        return Ok(BuildReport {
            mode: BuildMode::NoOp,
            doc,
            applied: 0,
            fallback_reason: None,
        });
    }

    // Replay the tail through the identical derive/apply path. Per-record
    // isolation (parity with replay()/projection.py): a malformed tail
    // record is skipped and reported in `_meta.errors`, never a hard
    // error — the projection is the lossy live-query layer.
    let mut tail_log: Vec<Vec<PatchOp>> = Vec::new();
    let mut tip: Option<String> = None;
    let mut tail_errors: Vec<Value> = Vec::new();
    for (k, (lno, text)) in lines.iter().enumerate().skip(n_usize) {
        let rec = parse_record_line(ledger, *lno, text)?;
        tip = record_hash(&rec);
        let ops = match derive_ops(&rec, &doc, k) {
            Ok(ops) => match apply_patch(&mut doc, &ops) {
                Ok(()) => ops,
                Err(e) => {
                    tail_errors.push(isolation_error(k, &rec, &e));
                    Vec::new()
                }
            },
            Err(e) => {
                tail_errors.push(isolation_error(k, &rec, &e));
                Vec::new()
            }
        };
        tail_log.push(ops);
    }
    let applied = tail_log.len();
    {
        let meta = doc
            .as_object_mut()
            .expect("checkpoint is an object")
            .get_mut("_meta")
            .expect("checkpoint has _meta")
            .as_object_mut()
            .expect("_meta is an object");
        meta.insert(
            "ledger_hash".into(),
            tip.map(Value::String).unwrap_or(Value::Null),
        );
        meta.insert("ledger_records".into(), json!(total as u64));
        meta.insert("built_at".into(), json!(built_at));
        // Extend `_meta.errors` with tail failures (checkpoint may predate
        // the errors field — older full builds lacked it).
        let errs = meta
            .entry("errors")
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(arr) = errs.as_array_mut() {
            arr.extend(tail_errors);
        }
        // `builder` deliberately unchanged per the work order §1.1: the
        // checkpoint was authored by that builder; the tail-replay only
        // extends it. (Differential tests normalize builder/built_at.)
        meta.remove("rebuilt_from");
    }
    write_patch_dump(dump_patches, &tail_log, n_usize)?;
    atomic_write_json(out, &doc)?;
    Ok(BuildReport {
        mode: BuildMode::Incremental,
        doc,
        applied,
        fallback_reason: None,
    })
}

// ---------------------------------------------------------------------------
// Staleness check

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Current,
    Stale,
    Missing,
    Corrupt,
    SchemaMismatch,
}

impl CheckStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            CheckStatus::Current => "current",
            CheckStatus::Stale => "stale",
            CheckStatus::Missing => "missing",
            CheckStatus::Corrupt => "corrupt",
            CheckStatus::SchemaMismatch => "schema_mismatch",
        }
    }

    /// Pinned per the pl-009 work order + lane decision: check failure
    /// states (stale/missing/corrupt) all exit 3 — Python's stale=2
    /// collided with `pl`'s "usage". The JSON body distinguishes them.
    /// Schema refusal is 4 (schema/evidence failure).
    pub fn exit_code(&self) -> u8 {
        match self {
            CheckStatus::Current => 0,
            CheckStatus::Stale | CheckStatus::Missing | CheckStatus::Corrupt => 3,
            CheckStatus::SchemaMismatch => 4,
        }
    }
}

pub struct CheckOutcome {
    pub status: CheckStatus,
    pub report: Value,
}

/// Currency check. Never errors on projection state — missing, corrupt,
/// and schema-mismatched projections are reported in the JSON body with
/// their exit code. Ledger read failures are hard errors (exit 3).
pub fn check(ledger: &Path, out: &Path) -> Result<CheckOutcome, Error> {
    let out_s = out.display().to_string();
    let text = match std::fs::read_to_string(out) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CheckOutcome {
                status: CheckStatus::Missing,
                report: json!({"status": "missing", "projection": out_s}),
            });
        }
        Err(e) => return Err(Error::io(out, e)),
    };
    let doc: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            return Ok(CheckOutcome {
                status: CheckStatus::Corrupt,
                report: json!({
                    "status": "corrupt",
                    "projection": out_s,
                    "error": e.to_string(),
                }),
            });
        }
    };
    // §1.8: refuse a projection doc whose schema we do not understand.
    match doc.get("schema").and_then(|v| v.as_u64()) {
        Some(s) if s == SCHEMA => {}
        _ => {
            return Ok(CheckOutcome {
                status: CheckStatus::SchemaMismatch,
                report: json!({
                    "status": "schema_mismatch",
                    "projection": out_s,
                    "error": format!("projection schema not understood (expected {})", SCHEMA),
                }),
            });
        }
    }
    let (tip_hash, tip_n) = ledger_tip(ledger)?;
    let meta = doc.get("_meta").and_then(|v| v.as_object());
    let proj_hash = meta
        .and_then(|m| m.get("ledger_hash"))
        .cloned()
        .unwrap_or(Value::Null);
    let proj_n = meta
        .and_then(|m| m.get("ledger_records"))
        .and_then(|v| v.as_u64());
    let tip_json = tip_hash.clone().map(Value::String).unwrap_or(Value::Null);
    if proj_hash == tip_json {
        Ok(CheckOutcome {
            status: CheckStatus::Current,
            report: json!({
                "status": "current",
                "ledger_hash": tip_hash,
                "ledger_records": tip_n,
                "projection_records": proj_n,
            }),
        })
    } else {
        // SPEC-GAP-PL-010 (AC-6): the stale report carries `behind_by`
        // (record-count delta) — cheap, both counts are known here.
        let behind_by = proj_n.map(|p| tip_n as i64 - p as i64);
        Ok(CheckOutcome {
            status: CheckStatus::Stale,
            report: json!({
                "status": "stale",
                "ledger_hash": tip_hash,
                "ledger_records": tip_n,
                "projection_hash": proj_hash,
                "projection_records": proj_n,
                "behind_by": behind_by,
            }),
        })
    }
}

// ---------------------------------------------------------------------------
// Unit tests (T-009-6/7/8 + pointer/patch edge cases)

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod tests {
    use super::*;

    fn rec(pairs: &[(&str, Value)]) -> Map<String, Value> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    // T-009-6: pointer escape/unescape incl. ~0/~1 round-trip.
    #[test]
    fn pointer_escape_round_trip() {
        assert_eq!(escape_pointer("a/b~c"), "a~1b~0c");
        assert_eq!(unescape_pointer("a~1b~0c"), "a/b~c");
        // order matters: escape ~ first
        assert_eq!(escape_pointer("~1"), "~01");
        assert_eq!(unescape_pointer("~01"), "~1");
        for s in ["", "a", "/", "~", "~/~", "a/b~c/d"] {
            assert_eq!(unescape_pointer(&escape_pointer(s)), s);
        }
    }

    #[test]
    fn apply_patch_add_replace_remove() {
        let mut doc = json!({"a": {"b": 1}, "arr": [1, 2]});
        apply_patch(
            &mut doc,
            &[PatchOp::Add {
                path: "/a/c".into(),
                value: json!(3),
            }],
        )
        .unwrap();
        assert_eq!(doc["a"]["c"], json!(3));
        apply_patch(
            &mut doc,
            &[PatchOp::Replace {
                path: "/a/b".into(),
                value: json!(9),
            }],
        )
        .unwrap();
        assert_eq!(doc["a"]["b"], json!(9));
        apply_patch(
            &mut doc,
            &[PatchOp::Remove {
                path: "/a/b".into(),
            }],
        )
        .unwrap();
        assert!(doc["a"].get("b").is_none());
        // replace of a missing key is a hard error (mirrors KeyError)
        let r = apply_patch(
            &mut doc,
            &[PatchOp::Replace {
                path: "/a/nope".into(),
                value: json!(1),
            }],
        );
        assert!(r.is_err());
        // list add with "-" appends
        apply_patch(
            &mut doc,
            &[PatchOp::Add {
                path: "/arr/-".into(),
                value: json!(3),
            }],
        )
        .unwrap();
        assert_eq!(doc["arr"], json!([1, 2, 3]));
    }

    // T-009-7: derive_ops purity — same (rec, doc) -> same ops, doc unmutated.
    #[test]
    fn derive_ops_pure() {
        let doc = fresh_doc();
        let before = doc.clone();
        let r = rec(&[
            ("kind", json!("assertion")),
            ("claim_id", json!("ghost")),
            ("state", json!("proven")),
            ("evidence", json!("e")),
            ("observed_at", json!("2026-10-09T00:00:00Z")),
        ]);
        let o1 = derive_ops(&r, &doc, 0).unwrap();
        let o2 = derive_ops(&r, &doc, 0).unwrap();
        assert_eq!(o1, o2);
        assert_eq!(doc, before, "derive_ops must not mutate the doc");
        assert_eq!(o1[0].to_json()["op"], json!("add")); // stub add first
    }

    // T-009-8: stub view for assertion-before-claim.
    #[test]
    fn stub_for_orphan_assertion() {
        let doc = fresh_doc();
        let r = rec(&[
            ("kind", json!("assertion")),
            ("claim_id", json!("ghost")),
            ("state", json!("proven")),
            ("evidence", json!("eg")),
        ]);
        let ops = derive_ops(&r, &doc, 4).unwrap();
        let mut d2 = doc.clone();
        apply_patch(&mut d2, &ops).unwrap();
        let ghost = &d2["claims"]["ghost"];
        assert_eq!(ghost["stub"], json!(true));
        assert_eq!(ghost["state"], json!("proven"));
        assert_eq!(ghost["assertions"], json!(1));
        assert_eq!(ghost["id"], json!("ghost"));
    }

    #[test]
    fn truthiness_matches_python_guards() {
        assert!(!truthy(None));
        assert!(!truthy(Some(&Value::Null)));
        assert!(!truthy(Some(&json!(""))));
        assert!(!truthy(Some(&json!(0))));
        assert!(!truthy(Some(&json!(false))));
        assert!(truthy(Some(&json!("x"))));
        assert!(truthy(Some(&json!(1))));
        assert!(truthy(Some(&json!(0.5))));
    }

    #[test]
    fn replay_sets_meta() {
        let records = vec![rec(&[
            ("kind", json!("claim")),
            ("id", json!("c1")),
            ("hash", json!("h1")),
        ])];
        let (doc, log) = replay(&records, "2026-10-09T00:00:00Z").unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(doc["_meta"]["ledger_hash"], json!("h1"));
        assert_eq!(doc["_meta"]["ledger_records"], json!(1));
        assert_eq!(doc["_meta"]["built_at"], json!("2026-10-09T00:00:00Z"));
        assert!(
            doc["_meta"]["builder"]
                .as_str()
                .unwrap()
                .starts_with("pl project v")
        );
        assert_eq!(doc["schema"], json!(1));
        // Per-record isolation contract: `_meta.errors` is always present,
        // empty on clean input (differential parity with projection.py).
        assert_eq!(doc["_meta"]["errors"], json!([]));
    }

    // Per-record isolation (parity with projection.py): a malformed record
    // is skipped, logs an empty op list, and is reported in `_meta.errors`;
    // the replay continues with the good records.
    #[test]
    fn replay_isolates_malformed_records() {
        let records = vec![
            rec(&[("kind", json!("claim")), ("hash", json!("h0"))]), // no id
            rec(&[
                ("kind", json!("claim")),
                ("id", json!("c1")),
                ("hash", json!("h1")),
            ]),
        ];
        let (doc, log) = replay(&records, "2026-10-09T00:00:00Z").unwrap();
        assert_eq!(log.len(), 2);
        assert!(log[0].is_empty(), "malformed record logs no ops");
        assert!(!log[1].is_empty());
        assert_eq!(doc["claims"]["c1"]["id"], json!("c1"));
        let errs = doc["_meta"]["errors"].as_array().unwrap();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0]["record"], json!(0));
        assert_eq!(errs[0]["id"], json!(null));
        assert!(
            errs[0]["error"]
                .as_str()
                .unwrap()
                .contains("claim missing id")
        );
    }

    // Late-claim merge (parity with projection.py): a claim arriving after
    // orphan assertions had built a stub must merge, not clobber.
    #[test]
    fn replay_late_claim_preserves_stub_evidence() {
        let records = vec![
            rec(&[
                ("kind", json!("assertion")),
                ("claim_id", json!("ghost")),
                ("state", json!("implemented")),
                ("evidence", json!("eg")),
                ("observed_at", json!("2026-10-08T22:00:04Z")),
            ]),
            rec(&[
                ("kind", json!("claim")),
                ("id", json!("ghost")),
                ("subject", json!("s")),
                ("observed_at", json!("2026-10-08T22:00:05Z")),
            ]),
        ];
        let (doc, _) = replay(&records, "2026-10-09T00:00:00Z").unwrap();
        let ghost = &doc["claims"]["ghost"];
        assert_eq!(ghost["stub"], json!(false), "late claim clears the stub");
        assert_eq!(ghost["assertions"], json!(1), "stub evidence preserved");
        assert_eq!(ghost["last_evidence"], json!("eg"));
        assert_eq!(ghost["subject"], json!("s"), "claim fields merged in");
        assert_eq!(ghost["state"], json!("claimed"));
        assert_eq!(doc["_meta"]["errors"], json!([]));
    }

    // AC-6: the wasm32 honest-fail path exists and names the missing
    // capabilities. (The wasm32 dispatch arm itself cannot execute on this
    // host — the target is not installed here; said honestly.)
    #[test]
    fn wasm32_honest_fail_message() {
        let m = unavailable_message();
        assert!(m.contains("wasm32"));
        assert!(m.contains("filesystem"));
        assert!(m.contains("flock"));
    }
}
