//! ConstraintReplay — RFC 6902 JSON Patch + ledger-style replay. Authoritative state is
//! base + ordered patch log; a failing `test` op proves drift instead of accepting it.
use serde_json::{json, Value};

/// SHA-256 hex — shim to the canonical ontology-core implementation
/// (canon S1; the compact in-crate copy that lived here is deleted).
pub use ontology_core::sha256_hex;

/// Canonical JSON for hashing: object keys sorted recursively, so a digest depends on
/// content alone — never on map insertion order or serde_json's preserve_order feature
/// (a workspace-mate enabling it must not be able to change what a hash means).
pub fn canonical_json(v: &Value) -> String {
    match v {
        Value::Object(m) => {
            let mut ks: Vec<&String> = m.keys().collect();
            ks.sort();
            format!(
                "{{{}}}",
                ks.iter()
                    .map(|k| format!(
                        "{}:{}",
                        serde_json::to_string(k).unwrap(),
                        canonical_json(&m[*k])
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(canonical_json).collect::<Vec<_>>().join(",")
        ),
        _ => v.to_string(),
    }
}
pub fn canonical_hash(v: &Value) -> String {
    sha256_hex(canonical_json(v).as_bytes())
}
fn unescape(s: &str) -> String {
    s.replace("~1", "/").replace("~0", "~")
}
/// M11 (AUDIT_2 port): a `~` not followed by 0 or 1 is an invalid escape and
/// errors — never silently passed through as a literal key character.
fn check_escapes(token: &str) -> Result<(), String> {
    let b = token.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'~' {
            match b.get(i + 1) {
                Some(b'0') | Some(b'1') => i += 2,
                _ => return Err(format!("invalid escape in pointer token: {token}")),
            }
        } else {
            i += 1;
        }
    }
    Ok(())
}
/// M12 (AUDIT_2 port): canonical array index — digits only, no leading zero on
/// a multi-digit index ("01" errors; it is not index 1).
fn idx(part: &str) -> Result<usize, String> {
    if part.is_empty()
        || !part.bytes().all(|b| b.is_ascii_digit())
        || (part.len() > 1 && part.starts_with('0'))
    {
        return Err(format!("bad index: {part}"));
    }
    part.parse::<usize>().map_err(|_| "bad index".to_string())
}
fn ptr(path: &str) -> Result<Vec<String>, String> {
    if path.is_empty() {
        return Ok(vec![]);
    }
    match path.strip_prefix('/') {
        Some(rest) => rest
            .split('/')
            .map(|t| {
                check_escapes(t)?;
                Ok(unescape(t))
            })
            .collect(),
        None => Err(format!("invalid JSON pointer: {path}")),
    }
}
fn get<'a>(doc: &'a Value, path: &str) -> Result<&'a Value, String> {
    let mut cur = doc;
    for part in ptr(path)? {
        cur = match cur {
            Value::Object(m) => m.get(&part).ok_or_else(|| format!("no key {part}"))?,
            Value::Array(a) => a
                .get(idx(&part)?)
                .ok_or_else(|| "index out of range".to_string())?,
            _ => return Err(format!("cannot descend at {part}")),
        };
    }
    Ok(cur)
}
fn parent_mut<'a>(doc: &'a mut Value, path: &str) -> Result<(&'a mut Value, String), String> {
    let parts = ptr(path)?;
    let (last, parents) = parts.split_last().ok_or("empty path")?;
    let mut cur = doc;
    for part in parents {
        cur = match cur {
            Value::Object(m) => m.get_mut(part).ok_or_else(|| format!("no key {part}"))?,
            Value::Array(a) => {
                let i = idx(part)?;
                a.get_mut(i).ok_or("index out of range")?
            }
            _ => return Err("cannot descend".into()),
        };
    }
    Ok((cur, last.clone()))
}
fn add(doc: &mut Value, path: &str, value: Value) -> Result<(), String> {
    if path.is_empty() {
        *doc = value;
        return Ok(());
    }
    let (parent, last) = parent_mut(doc, path)?;
    match parent {
        Value::Object(m) => {
            m.insert(last, value);
            Ok(())
        }
        Value::Array(a) => {
            if last == "-" {
                a.push(value);
                return Ok(());
            }
            let i = idx(&last)?;
            if i > a.len() {
                return Err("index out of range".into());
            }
            a.insert(i, value);
            Ok(())
        }
        _ => Err("add target is not a container".into()),
    }
}
fn remove(doc: &mut Value, path: &str) -> Result<Value, String> {
    let (parent, last) = parent_mut(doc, path)?;
    match parent {
        Value::Object(m) => m.remove(&last).ok_or_else(|| format!("no key {last}")),
        Value::Array(a) => {
            let i = idx(&last)?;
            if i >= a.len() {
                Err("index out of range".into())
            } else {
                Ok(a.remove(i))
            }
        }
        _ => Err("remove target is not a container".into()),
    }
}

/// Apply one RFC 6902 patch document atomically: on any error the document is unchanged.
pub fn apply_patch(doc: &mut Value, patch: &Value) -> Result<(), String> {
    let ops = patch.as_array().ok_or("patch must be an array")?;
    let mut work = doc.clone();
    for op in ops {
        let kind = op.get("op").and_then(|v| v.as_str()).ok_or("missing op")?;
        let path = op
            .get("path")
            .and_then(|v| v.as_str())
            .ok_or("missing path")?;
        match kind {
            "add" => add(
                &mut work,
                path,
                op.get("value").cloned().ok_or("missing value")?,
            )?,
            "remove" => {
                remove(&mut work, path)?;
            }
            "replace" => {
                let v = op.get("value").cloned().ok_or("missing value")?;
                if path.is_empty() {
                    work = v;
                } else {
                    get(&work, path)?;
                    remove(&mut work, path)?;
                    add(&mut work, path, v)?;
                }
            }
            "move" => {
                let from = op
                    .get("from")
                    .and_then(|v| v.as_str())
                    .ok_or("missing from")?;
                let v = remove(&mut work, from)?;
                add(&mut work, path, v)?;
            }
            "copy" => {
                let from = op
                    .get("from")
                    .and_then(|v| v.as_str())
                    .ok_or("missing from")?;
                let v = get(&work, from)?.clone();
                add(&mut work, path, v)?;
            }
            // M13: a test op without a value is malformed, not a test against Null.
            "test" => {
                let want = op.get("value").ok_or("missing value")?;
                if get(&work, path)? != want {
                    return Err(format!("test failed at {path}"));
                }
            }
            other => return Err(format!("unknown op {other}")),
        }
    }
    *doc = work;
    Ok(())
}

/// A constraint state under version control: a base document and the patch log applied to it.
/// Maximum operations in one JSON Patch document (a data bound, not a policy preset).
pub const MAX_PATCH_OPS: usize = 4096;

#[derive(Default)]
pub struct ConstraintLog {
    pub base: Value,
    pub log: Vec<Value>,
}
impl ConstraintLog {
    pub fn new(base: Value) -> Self {
        Self { base, log: vec![] }
    }
    pub fn append(&mut self, patch: Value) -> Result<(), String> {
        let mut state = self.replay()?;
        Self::apply_checked(&mut state, &patch)?;
        self.log.push(patch);
        Ok(())
    }
    /// Reconstruct authoritative state by replaying the log. Snapshot patches are ENFORCED:
    /// `_from_sha256` must equal the hash of the state at that point, else a hard error.
    pub fn replay(&self) -> Result<Value, String> {
        let mut state = self.base.clone();
        for patch in &self.log {
            Self::apply_checked(&mut state, patch)?;
        }
        Ok(state)
    }
    fn apply_checked(state: &mut Value, patch: &Value) -> Result<(), String> {
        if let Some(ops) = patch.as_array() {
            // Work bound (P18 twin): a single patch carries at most MAX_PATCH_OPS
            // operations — a bounded source file must not amplify into unbounded replay.
            if ops.len() > MAX_PATCH_OPS {
                return Err(format!(
                    "patch too large: {} ops (max {MAX_PATCH_OPS})",
                    ops.len()
                ));
            }
            for op in ops {
                if let Some(tag) = op.get("_from_sha256").and_then(|v| v.as_str()) {
                    if canonical_hash(state) != tag {
                        return Err("snapshot base hash mismatch".into());
                    }
                }
            }
        }
        apply_patch(state, patch)
    }
    /// A compaction snapshot: replace the whole state, tagged with the replaced state's hash.
    pub fn snapshot_patch(from: &Value, to: &Value) -> Value {
        json!([{ "op": "replace", "path": "", "value": to, "_from_sha256": canonical_hash(from) }])
    }
}
