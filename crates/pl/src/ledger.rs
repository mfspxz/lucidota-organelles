//! Ledger I/O: strict parsing, serialized locked append with fsync,
//! hash-chain verification. Corruption is a hard failure, never skipped.
use crate::canon;
use crate::time;
use serde_json::{Map, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;

/// The schema version `append` stamps on new records (H-06).
///
/// v1 is the original record format. v2 changes no byte discipline —
/// the canonical hash still covers every field of the record, the
/// `schema` value included — it marks the generation in which the
/// composed path's receipt fields (`arguments_hash`, `approver_did`,
/// `policy_version`, `issued_at`, `completed_at`) are first-class,
/// hash-bound record fields. Verification never branches on the
/// version: each record's hash is recomputed over its own bytes, so a
/// chain may mix v1 and v2 records and every record verifies under its
/// own version. Readers accept exactly the versions in
/// [`schema_supported`] and refuse everything else.
pub const SCHEMA: i64 = 2;
/// The original record format; still read and verified, never stamped.
pub const SCHEMA_LEGACY: i64 = 1;
pub const GENESIS: &str = "GENESIS";

/// The schema versions a stored record may carry. Anything else is
/// corruption or a future format this build must not pretend to read.
pub fn schema_supported(v: Option<i64>) -> bool {
    matches!(v, Some(SCHEMA_LEGACY) | Some(SCHEMA))
}

#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    #[error("io: {0}")]
    Io(String),
    #[error("AUDIT FAIL ledger line {line}: {msg}")]
    Corrupt { line: usize, msg: String },
    #[error("AUDIT FAIL chain line {line}: {msg}")]
    Chain { line: usize, msg: String },
}

pub fn ledger_path() -> String {
    std::env::var("PL_LEDGER").unwrap_or("/home/hatch/workspace/proof-ledger/ledger.jsonl".into())
}

/// Strict read: every line must parse as a JSON object with a
/// supported schema version (see [`schema_supported`]).
/// Invalid line -> hard failure (I3: no silent corruption).
/// A non-empty file whose final line is not newline-terminated is reported
/// as TRUNCATED, not silently accepted.
pub fn read_strict() -> Result<Vec<Map<String, Value>>, LedgerError> {
    read_strict_at(&ledger_path())
}

/// Path-explicit strict read (lane3e): production composition threads an
/// operator-approved ledger path; no env/default fallback on this path.
#[tracing::instrument(name = "ledger.read_strict_at", fields(path = %path), err)]
pub fn read_strict_at(path: &str) -> Result<Vec<Map<String, Value>>, LedgerError> {
    let raw = match fs::read(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(LedgerError::Io(e.to_string())),
    };
    if !raw.is_empty() && *raw.last().unwrap() != b'\n' {
        // Find the 1-based line number of the unterminated tail.
        let ln = raw.iter().filter(|b| **b == b'\n').count() + 1;
        return Err(LedgerError::Corrupt {
            line: ln,
            msg: "truncated: final line not newline-terminated (partial write?) — run `pl repair`"
                .into(),
        });
    }
    let text = String::from_utf8(raw).map_err(|e| LedgerError::Corrupt {
        line: 0,
        msg: format!("not UTF-8: {}", e),
    })?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let ln = i + 1;
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let v: Value = serde_json::from_str(t).map_err(|e| LedgerError::Corrupt {
            line: ln,
            msg: format!("invalid JSON: {}", e),
        })?;
        let m = v
            .as_object()
            .ok_or_else(|| LedgerError::Corrupt {
                line: ln,
                msg: "top-level must be an object".into(),
            })?
            .clone();
        if !schema_supported(m.get("schema").and_then(|v| v.as_i64())) {
            return Err(LedgerError::Corrupt {
                line: ln,
                msg: format!(
                    "unsupported schema: {:?}",
                    m.get("schema").and_then(|v| v.as_i64())
                ),
            });
        }
        out.push(m);
    }
    Ok(out)
}

// Hash-chain helper: last entry's hash (GENESIS when empty). No caller
// yet; kept for the chain logic, not deleted.
#[allow(dead_code)]
fn tail_hash(entries: &[Map<String, Value>]) -> String {
    entries
        .last()
        .and_then(|e| e.get("hash"))
        .and_then(|v| v.as_str())
        .unwrap_or(GENESIS)
        .to_string()
}

/// File locking: real on host, no-op on wasm32 (the WASM governor core
/// never touches the local filesystem; the Worker persists to D1).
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

/// Append with exclusive lock, chain link, fsync. All-or-nothing.
#[tracing::instrument(name = "ledger.append", skip(e), fields(kind = e.get("kind").and_then(|v| v.as_str()).unwrap_or("?")), err)]
pub fn append(e: Map<String, Value>) -> Result<(), LedgerError> {
    append_at(&ledger_path(), e)
}

/// Path-explicit append (lane3e): same lock/chain/fsync discipline,
/// caller-supplied path only.
pub fn append_at(path: &str, mut e: Map<String, Value>) -> Result<(), LedgerError> {
    let path = path.to_string();
    let mut f = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&path)
        .map_err(|e| LedgerError::Io(e.to_string()))?;
    lock_exclusive(&f).map_err(|e| LedgerError::Io(format!("lock: {}", e)))?;
    let result = (|| -> Result<(), LedgerError> {
        // re-read tail under lock (I: serialize writers)
        let text = fs::read_to_string(&path).map_err(|e| LedgerError::Io(e.to_string()))?;
        let mut prev = GENESIS.to_string();
        let mut count = 0;
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            count += 1;
            // The pre-scan enforces the SAME invariant as the strict
            // reader (parse_line: JSON object with a supported schema)
            // — never extend a chain that read_strict would refuse to
            // read.
            let m = parse_line(t).map_err(|msg| LedgerError::Corrupt { line: count, msg })?;
            if let Some(h) = m.get("hash").and_then(|v| v.as_str()) {
                prev = h.to_string();
            }
        }
        e.insert("schema".into(), Value::Number(SCHEMA.into()));
        e.insert("prev_hash".into(), Value::String(prev));
        let observed = time::now_iso();
        e.entry(String::from("observed_at"))
            .or_insert(Value::String(observed.clone()));
        e.insert("recorded_at".into(), Value::String(observed));
        if !e.contains_key("actor") {
            e.insert("actor".into(), Value::String("lucidota".into()));
        }
        let h = canon::hash_record(&Value::Object(e.clone())).map_err(LedgerError::Io)?;
        e.insert("hash".into(), Value::String(h));
        let line = canon::canonical(&Value::Object(e)).map_err(LedgerError::Io)?;
        // Single write() of record + newline: a crash mid-append leaves at
        // most one unterminated tail line, which read_strict reports as
        // truncated and `pl repair` can amputate. Never two partial writes.
        let mut buf = line.into_bytes();
        buf.push(b'\n');
        f.write_all(&buf)
            .map_err(|e| LedgerError::Io(e.to_string()))?;
        f.flush().map_err(|e| LedgerError::Io(e.to_string()))?;
        // durability: fsync before reporting success
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let r = libc_fsync(f.as_raw_fd());
            if r != 0 {
                return Err(LedgerError::Io("fsync failed".into()));
            }
        }
        Ok(())
    })();
    let _ = unlock(&f);
    result
}

#[cfg(unix)]
unsafe extern "C" {
    fn fsync(fd: i32) -> i32;
}
#[cfg(unix)]
fn libc_fsync(fd: i32) -> i32 {
    unsafe { fsync(fd) }
}

/// Result of an explicit tail repair.
#[derive(Debug)]
pub struct RepairReport {
    pub truncated_at_line: usize,
    pub removed_bytes: usize,
    pub removed_sha256: String,
    pub kept_records: usize,
    pub head_hash: String,
    pub reason: String,
}

fn sha_hex(b: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{:02x}", x))
        .collect()
}

fn parse_line(line: &str) -> Result<Map<String, Value>, String> {
    let v: Value = serde_json::from_str(line).map_err(|e| format!("invalid JSON: {}", e))?;
    let m = v.as_object().ok_or("top-level must be an object")?.clone();
    match m.get("schema").and_then(|v| v.as_i64()) {
        v if schema_supported(v) => Ok(m),
        other => Err(format!("unsupported schema: {:?}", other)),
    }
}

/// Repair a crash-torn tail. Explicit and recorded, never silent.
///
/// Scans for the first unparseable line. Repair is allowed ONLY when the
/// corruption is confined to the final line (the crash-during-append
/// shape: one partial write at the tail). Mid-file corruption is refused —
/// that is tampering or a bug, and amputating it would destroy evidence.
/// On success the torn bytes are truncated away and a `repair` record is
/// appended describing exactly what was removed (line, byte count,
/// sha256 of the removed bytes).
pub fn repair() -> Result<RepairReport, LedgerError> {
    repair_at(&ledger_path())
}

/// Path-explicit repair (lane3e).
pub fn repair_at(path: &str) -> Result<RepairReport, LedgerError> {
    let path = path.to_string();
    let raw = fs::read(&path).map_err(|e| LedgerError::Io(e.to_string()))?;
    // Byte offset where each line starts.
    let mut starts: Vec<usize> = vec![0];
    for (i, b) in raw.iter().enumerate() {
        if *b == b'\n' {
            starts.push(i + 1);
        }
    }
    let n_lines = if raw.is_empty() {
        0
    } else if raw.last() == Some(&b'\n') {
        starts.len() - 1
    } else {
        starts.len()
    };
    // Find the first bad line.
    let mut first_bad: Option<usize> = None; // 0-based
    let mut kept: Vec<Map<String, Value>> = Vec::new();
    for li in 0..n_lines {
        let end = if li + 1 < starts.len() {
            starts[li + 1]
        } else {
            raw.len()
        };
        let mut s = starts[li];
        let mut e = end;
        if e > s && raw[e - 1] == b'\n' {
            e -= 1;
        }
        let _ = &mut s;
        let line = std::str::from_utf8(&raw[s..e]).unwrap_or("");
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        match parse_line(t) {
            Ok(m) => kept.push(m),
            Err(_) => {
                first_bad = Some(li);
                break;
            }
        }
    }
    let bad = match first_bad {
        None => return Err(LedgerError::Io("ledger healthy: nothing to repair".into())),
        Some(b) => b,
    };
    // Repairable only if the bad line is the last line.
    if bad + 1 != n_lines {
        return Err(LedgerError::Corrupt {
            line: bad + 1,
            msg: "mid-file corruption: refusing automatic repair (manual intervention required)"
                .into(),
        });
    }
    // The kept prefix must itself chain-verify.
    verify_chain(&kept).map_err(|e| LedgerError::Chain {
        line: 0,
        msg: format!("prefix chain broken, refusing repair: {}", e),
    })?;
    let cut_at = starts[bad];
    let removed = &raw[cut_at..];
    let reason = if raw.last() == Some(&b'\n') {
        "corrupt tail line (complete but unparseable)"
    } else {
        "truncated tail line (partial write)"
    };
    let report = RepairReport {
        truncated_at_line: bad + 1,
        removed_bytes: removed.len(),
        removed_sha256: sha_hex(removed),
        kept_records: kept.len(),
        head_hash: kept
            .last()
            .and_then(|e| e.get("hash"))
            .and_then(|v| v.as_str())
            .unwrap_or(GENESIS)
            .to_string(),
        reason: reason.to_string(),
    };
    // Truncate under an exclusive lock, then append the repair record
    // through the normal locked+fsync path.
    let f = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| LedgerError::Io(e.to_string()))?;
    lock_exclusive(&f).map_err(|e| LedgerError::Io(format!("lock: {}", e)))?;
    let r = (|| -> Result<(), LedgerError> {
        f.set_len(cut_at as u64)
            .map_err(|e| LedgerError::Io(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            if libc_fsync(f.as_raw_fd()) != 0 {
                return Err(LedgerError::Io("fsync failed".into()));
            }
        }
        Ok(())
    })();
    let _ = unlock(&f);
    r?;
    let mut m = Map::new();
    m.insert("kind".into(), Value::String("repair".into()));
    m.insert("reason".into(), Value::String(report.reason.clone()));
    m.insert(
        "truncated_at_line".into(),
        Value::Number((report.truncated_at_line as i64).into()),
    );
    m.insert(
        "removed_bytes".into(),
        Value::Number((report.removed_bytes as i64).into()),
    );
    m.insert(
        "removed_sha256".into(),
        Value::String(report.removed_sha256.clone()),
    );
    m.insert(
        "kept_records".into(),
        Value::Number((report.kept_records as i64).into()),
    );
    append_at(&path, m)?;
    Ok(report)
}

/// Verify chain integrity (I1, I2): prev_hash continuity + hash recomputation.
#[tracing::instrument(name = "ledger.verify_chain", skip(entries), fields(count = entries.len()), err)]
pub fn verify_chain(entries: &[Map<String, Value>]) -> Result<usize, LedgerError> {
    let mut prev = GENESIS.to_string();
    for (i, e) in entries.iter().enumerate() {
        let ln = i + 1;
        let got_prev =
            e.get("prev_hash")
                .and_then(|v| v.as_str())
                .ok_or_else(|| LedgerError::Chain {
                    line: ln,
                    msg: "missing prev_hash".into(),
                })?;
        if got_prev != prev {
            return Err(LedgerError::Chain {
                line: ln,
                msg: "prev_hash mismatch".into(),
            });
        }
        let mut no_hash = e.clone();
        let h = no_hash
            .remove("hash")
            .and_then(|v| v.as_str().map(|s| s.to_string()))
            .ok_or_else(|| LedgerError::Chain {
                line: ln,
                msg: "missing hash".into(),
            })?;
        let recomputed = canon::hash_record(&Value::Object(no_hash)).map_err(LedgerError::Io)?;
        if recomputed != h {
            return Err(LedgerError::Chain {
                line: ln,
                msg: "hash mismatch".into(),
            });
        }
        prev = h;
    }
    Ok(entries.len())
}
