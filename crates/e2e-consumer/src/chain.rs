//! Composition chain runner: the smallest fix for "compose any
//! capability into anything" (composition-contract.md §5.1).
//!
//! A chain spec is JSON:
//! ```json
//! {"name": "seal-doc", "transport": "rest",
//!  "caps": ["cas.write", "ledger.write"],
//!  "steps": [
//!    {"codon": "tt", "op": "transform",
//!     "input": {"text": "Title", "mode": "slug"}},
//!    {"codon": "la", "op": "append",
//!     "input": {"entry": {}, "ledger_path": "/abs/under/write/root.jsonl"},
//!     "bind": {"entry.slug": "$.steps[0].output.result"}}]}
//! ```
//! `bind` maps a dotted input field to a prior step's
//! `output`/`input`/`receipt_id` (`$.steps[N].output[.path...]`,
//! N strictly before the current step). No other templating exists:
//! literal inputs stay literal, so a spec is auditable as written.
//!
//! Discipline, fail-closed at every stage:
//! - Preflight against host discovery (`GET /api/organelles`) or a
//!   manifests file captured from it: every codon/op must exist,
//!   must declare the chain's transport (a `wp` step over REST is
//!   refused BEFORE anything executes, not denied mid-chain), and
//!   the spec's `caps` must cover exactly the ops' required
//!   capabilities — missing caps refuse, unused caps refuse
//!   (least privilege is checked, not advised). Omitted `caps`
//!   derives exactly the required set.
//! - Scoped mint: each step gets its own audience-scoped,
//!   single-use grant carrying only that op's required capability
//!   (or none). The chain never holds a blanket grant.
//! - Sequencing stops at the first non-ok verdict; later steps do
//!   not run. The denial/failure receipt id is recorded. A step
//!   may declare `expect: {"dotted.output.path": <json>}` —
//!   assertions checked against the step output; a mismatch is
//!   `expect_failed` and stops the chain (this is how a chain
//!   refuses to merge on a rejecting governor verdict: the host
//!   verdict is ok, the *governance* verdict is in the payload).
//! - The chain record binds spec hash + per-step input/output
//!   payloads + receipt ids in order (receipts commit to hashes,
//!   not payloads, so the record retains the payloads), plus
//!   offline receipt-log verification when a log path is given:
//!   the whole ORL1 chain is re-verified (`load_verified_chain`)
//!   and every step receipt must appear in it, in chain order,
//!   with matching codon/op. A step-ok chain whose receipts do
//!   not verify offline is NOT ok.

use crate::{call_raw, load_verified_chain, mint};
use serde_json::{json, Value};
use std::collections::BTreeSet;
#[cfg(unix)]
use std::io::{BufRead, BufReader};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

pub struct ChainOptions {
    /// REST base `http://127.0.0.1:<port>` (transport "rest";
    /// also the discovery source unless `manifests` is set).
    pub base: Option<String>,
    /// Unix socket path (transport "unix").
    pub socket: Option<PathBuf>,
    /// Manifests JSON file (`{"organelles": [...]}` as served by
    /// `GET /api/organelles`, or a bare array). Required for unix
    /// chains (the unix surface has no discovery op); optional
    /// override for REST.
    pub manifests: Option<PathBuf>,
    /// Durable receipt log to verify offline after execution.
    pub receipt_log: Option<PathBuf>,
    pub caller: String,
    pub ttl_secs: u64,
}

fn transport_name(spec: &Value) -> Result<&str, String> {
    match spec["transport"].as_str() {
        Some(t @ ("rest" | "unix")) => Ok(t),
        other => Err(format!(
            "spec.transport must be \"rest\" or \"unix\", got {other:?}"
        )),
    }
}

fn manifest_transport(chain_transport: &str) -> &'static str {
    match chain_transport {
        "rest" => "rest",
        _ => "unix_socket",
    }
}

/// GET /api/organelles from a loopback REST surface.
fn fetch_manifests(base: &str) -> Result<Vec<Value>, String> {
    let rest = base
        .strip_prefix("http://")
        .ok_or_else(|| format!("base must be http://127.0.0.1:<port>, got {base:?}"))?
        .trim_end_matches('/');
    let (host, port) = rest
        .rsplit_once(':')
        .ok_or_else(|| format!("base must carry a port, got {base:?}"))?;
    if host != "127.0.0.1" && host != "localhost" && host != "[::1]" {
        return Err(format!("refusing non-loopback base {host:?}"));
    }
    let port: u16 = port.parse().map_err(|_| format!("bad port {port:?}"))?;
    let host = host.trim_matches(|c| c == '[' || c == ']');
    let mut stream = TcpStream::connect((host, port))
        .map_err(|e| format!("discovery connect {host}:{port}: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(
            format!(
                "GET /api/organelles HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .map_err(|e| format!("discovery write: {e}"))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("discovery read: {e}"))?;
    let text = String::from_utf8_lossy(&raw);
    let (_, body) = text
        .split_once("\r\n\r\n")
        .ok_or("malformed discovery response")?;
    let value: Value =
        serde_json::from_str(body.trim()).map_err(|e| format!("discovery body not JSON: {e}"))?;
    parse_manifests(&value)
}

fn parse_manifests(value: &Value) -> Result<Vec<Value>, String> {
    let arr = value["organelles"]
        .as_array()
        .or_else(|| value.as_array())
        .ok_or("manifests must be {\"organelles\": [...]} or a bare array")?;
    Ok(arr.clone())
}

fn load_manifests(opts: &ChainOptions) -> Result<(Vec<Value>, String), String> {
    if let Some(path) = &opts.manifests {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("manifests {}: {e}", path.display()))?;
        let value: Value =
            serde_json::from_str(&raw).map_err(|e| format!("manifests not JSON: {e}"))?;
        Ok((parse_manifests(&value)?, format!("file:{}", path.display())))
    } else if let Some(base) = &opts.base {
        Ok((fetch_manifests(base)?, format!("GET {base}/api/organelles")))
    } else {
        Err(
            "no discovery source: pass --base (REST) or --manifests <file>; \
             preflight without manifests would be guessing"
                .into(),
        )
    }
}

/// Parse `$.steps[N].(output|input|receipt_id)[.path...]`.
fn parse_bind(expr: &str) -> Result<(usize, String, Vec<String>), String> {
    let rest = expr
        .strip_prefix("$.steps[")
        .ok_or_else(|| format!("bind {expr:?} must start with $.steps[N]."))?;
    let (idx, rest) = rest
        .split_once("].")
        .ok_or_else(|| format!("bind {expr:?} must be $.steps[N].output[.path]"))?;
    let idx: usize = idx
        .parse()
        .map_err(|_| format!("bind {expr:?}: step index not a number"))?;
    let mut parts = rest.split('.');
    let root = parts.next().unwrap_or("").to_string();
    if !matches!(root.as_str(), "output" | "input" | "receipt_id") {
        return Err(format!(
            "bind {expr:?}: root must be output|input|receipt_id"
        ));
    }
    let path: Vec<String> = parts.map(|s| s.to_string()).collect();
    if path.iter().any(|p| p.is_empty()) {
        return Err(format!("bind {expr:?}: empty path segment"));
    }
    Ok((idx, root, path))
}

fn resolve_bind(expr: &str, done: &[Value]) -> Result<Value, String> {
    let (idx, root, path) = parse_bind(expr)?;
    let step = done
        .get(idx)
        .ok_or_else(|| format!("bind {expr:?}: step {idx} has not run"))?;
    let mut cur = step[root.as_str()].clone();
    for seg in &path {
        cur = match (&cur, seg.parse::<usize>()) {
            (Value::Array(a), Ok(i)) => a
                .get(i)
                .cloned()
                .ok_or_else(|| format!("bind {expr:?}: index {i} out of range"))?,
            (Value::Object(_), _) => cur
                .get(seg)
                .cloned()
                .ok_or_else(|| format!("bind {expr:?}: no field {seg:?}"))?,
            _ => return Err(format!("bind {expr:?}: cannot descend into {cur}")),
        };
    }
    Ok(cur)
}

fn set_dotted(input: &mut Value, dotted: &str, value: Value) -> Result<(), String> {
    let parts: Vec<&str> = dotted.split('.').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(format!("bind target {dotted:?}: empty segment"));
    }
    let mut cur = input;
    for part in &parts[..parts.len() - 1] {
        if !cur.is_object() {
            return Err(format!("bind target {dotted:?}: input is not an object"));
        }
        cur = cur
            .as_object_mut()
            .unwrap()
            .entry(part.to_string())
            .or_insert_with(|| json!({}));
    }
    if !cur.is_object() {
        return Err(format!("bind target {dotted:?}: parent is not an object"));
    }
    cur.as_object_mut()
        .unwrap()
        .insert(parts[parts.len() - 1].to_string(), value);
    Ok(())
}

struct Preflight {
    /// Required capability per step (None = read-only/no cap).
    step_caps: Vec<Option<String>>,
    caps: Vec<String>,
    discovery: Value,
}

fn preflight(spec: &Value, opts: &ChainOptions) -> Result<Preflight, String> {
    let transport = transport_name(spec)?;
    match transport {
        "rest" if opts.base.is_none() => {
            return Err("transport rest requires --base".into());
        }
        "unix" if opts.socket.is_none() => {
            return Err("transport unix requires --socket".into());
        }
        _ => {}
    }
    // Wave163: unknown spec fields were silently ignored.
    if let Some(obj) = spec.as_object() {
        const SPEC_FIELDS: [&str; 5] = ["name", "transport", "caps", "steps", "description"];
        for k in obj.keys() {
            if !SPEC_FIELDS.contains(&k.as_str()) {
                return Err(format!("spec: unknown field {k:?}"));
            }
        }
    } else {
        return Err("spec must be an object".into());
    }
    let steps = spec["steps"]
        .as_array()
        .filter(|s| !s.is_empty())
        .ok_or("spec.steps must be a non-empty array")?;
    let (manifests, source) = load_manifests(opts)?;
    let want_transport = manifest_transport(transport);
    let mut step_caps = Vec::new();
    let mut required: BTreeSet<String> = BTreeSet::new();
    for (i, step) in steps.iter().enumerate() {
        // Wave163: unknown step fields and mistyped expect were
        // silently ignored (expect assertions never checked).
        if let Some(obj) = step.as_object() {
            const STEP_FIELDS: [&str; 5] = ["codon", "op", "input", "bind", "expect"];
            for k in obj.keys() {
                if !STEP_FIELDS.contains(&k.as_str()) {
                    return Err(format!("step {i}: unknown field {k:?}"));
                }
            }
        } else {
            return Err(format!("step {i}: must be an object"));
        }
        if let Some(expect) = step.get("expect") {
            if !expect.is_object() {
                return Err(format!("step {i}: expect must be an object"));
            }
        }
        let codon = step["codon"]
            .as_str()
            .ok_or_else(|| format!("step {i}: codon must be a string"))?;
        let op = step["op"]
            .as_str()
            .ok_or_else(|| format!("step {i}: op must be a string"))?;
        if let Some(input) = step.get("input") {
            if !input.is_object() {
                return Err(format!("step {i} ({codon}.{op}): input must be an object"));
            }
        }
        if let Some(bind) = step.get("bind") {
            let bind = bind
                .as_object()
                .ok_or_else(|| format!("step {i}: bind must be an object"))?;
            for expr in bind.values() {
                let expr = expr
                    .as_str()
                    .ok_or_else(|| format!("step {i}: bind values must be strings"))?;
                let (idx, _, _) = parse_bind(expr)?;
                if idx >= i {
                    return Err(format!(
                        "step {i}: bind {expr:?} references step {idx}, not a prior step"
                    ));
                }
            }
        }
        // Wave163: duplicate codon manifests were first-wins.
        let mut matching = manifests
            .iter()
            .filter(|m| m["codon"].as_str() == Some(codon));
        let manifest = matching.next().ok_or_else(|| {
            format!("step {i}: codon {codon:?} not registered on this host (discovery: {source})")
        })?;
        if matching.next().is_some() {
            return Err(format!(
                "step {i}: duplicate manifest for codon {codon:?} (discovery: {source})"
            ));
        }
        let transports: Vec<&str> = manifest["transports"]
            .as_array()
            .map(|a| a.iter().filter_map(|t| t.as_str()).collect())
            .unwrap_or_default();
        if !transports.contains(&want_transport) {
            return Err(format!(
                "step {i}: {codon} does not declare transport {want_transport:?} \
                 (declares {transports:?}); refusing before execution instead of \
                 being denied mid-chain"
            ));
        }
        let contract = manifest["contracts"]
            .as_array()
            .and_then(|cs| cs.iter().find(|c| c["op"].as_str() == Some(op)))
            .ok_or_else(|| format!("step {i}: {codon} has no op {op:?}"))?;
        // Wave163: mistyped required_capability was dropped to
        // None, minting a capless grant for a capped op.
        fn cap_of(v: &Value, what: &str) -> Result<Option<String>, String> {
            match v {
                Value::Null => Ok(None),
                Value::String(s) if !s.trim().is_empty() && s.trim() == s.as_str() => {
                    Ok(Some(s.clone()))
                }
                _ => Err(format!(
                    "{what} required_capability must be a string or null"
                )),
            }
        }
        let cap = match cap_of(&contract["required_capability"], "contract")? {
            Some(c) => Some(c),
            None => cap_of(&manifest["authority"]["required_capability"], "authority")?,
        };
        if let Some(c) = &cap {
            required.insert(c.clone());
        }
        step_caps.push(cap);
    }
    let caps: Vec<String> = match spec.get("caps") {
        Some(v) => {
            let declared_list: Vec<String> = v
                .as_array()
                .ok_or("spec.caps must be an array of strings")?
                .iter()
                .map(|c| {
                    c.as_str()
                        .map(|s| s.to_string())
                        .ok_or("spec.caps must be an array of strings")
                })
                .collect::<Result<_, _>>()?;
            // Wave163: duplicate/blank caps silently deduped.
            let declared: BTreeSet<String> = declared_list.iter().cloned().collect();
            if declared.len() != declared_list.len()
                || declared_list
                    .iter()
                    .any(|c| c.trim().is_empty() || c.trim() != c.as_str())
            {
                return Err("spec.caps must be unique canonical capability names".into());
            }
            let missing: Vec<&String> = required.difference(&declared).collect();
            if !missing.is_empty() {
                return Err(format!(
                    "spec.caps missing required capabilities {missing:?}"
                ));
            }
            let unused: Vec<&String> = declared.difference(&required).collect();
            if !unused.is_empty() {
                return Err(format!(
                    "spec.caps declares unused capabilities {unused:?}; \
                     least privilege: declare exactly what the chain needs"
                ));
            }
            declared.into_iter().collect()
        }
        None => required.into_iter().collect(),
    };
    let codons: Vec<String> = manifests
        .iter()
        .filter_map(|m| m["codon"].as_str().map(|s| s.to_string()))
        .collect();
    let manifests_hash = organelle_manifest::hash_value(&Value::Array(manifests));
    Ok(Preflight {
        step_caps,
        caps,
        discovery: json!({
            "source": source,
            "manifests_hash": manifests_hash,
            "codons": codons,
        }),
    })
}

#[cfg(unix)]
fn call_unix(
    socket: &std::path::Path,
    grant: &str,
    caller: &str,
    codon: &str,
    op: &str,
    input: Value,
    id: u64,
) -> Result<Value, String> {
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(socket)
        .map_err(|e| format!("unix connect {}: {e}", socket.display()))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| e.to_string())?;
    let req = json!({
        "id": id, "caller": caller, "grant": grant,
        "codon": codon, "op": op, "input": input,
    });
    stream
        .write_all(format!("{req}\n").as_bytes())
        .map_err(|e| format!("unix write: {e}"))?;
    let mut line = String::new();
    BufReader::new(stream)
        .read_line(&mut line)
        .map_err(|e| format!("unix read: {e}"))?;
    serde_json::from_str(line.trim()).map_err(|e| format!("unix response not JSON: {e}"))
}

/// Non-unix (Windows): no unix-socket transport. Fail closed with a
/// named error; the REST transport (`--base`) is the Windows path.
#[cfg(not(unix))]
fn call_unix(
    _socket: &std::path::Path,
    _grant: &str,
    _caller: &str,
    _codon: &str,
    _op: &str,
    _input: Value,
    _id: u64,
) -> Result<Value, String> {
    Err("unix socket transport unsupported on this platform; use --base REST".into())
}

/// Run a chain spec. Always returns the chain record; the record's
/// `verdict` is `ok` only if every step returned ok AND (when a
/// receipt log was given) offline verification passed. Preflight
/// and step failures are recorded, never silently swallowed.
pub fn run_chain(spec: &Value, key: [u8; 32], opts: &ChainOptions) -> Value {
    let mut record = json!({
        "name": spec["name"].as_str().unwrap_or("<unnamed>"),
        "spec_hash": organelle_manifest::hash_value(spec),
        "transport": spec["transport"],
        "caller": opts.caller,
        "steps": [],
        "verdict": "preflight_failed",
    });
    let pre = match preflight(spec, opts) {
        Ok(p) => p,
        Err(e) => {
            record["error"] = json!(e);
            return record;
        }
    };
    record["caps"] = json!(pre.caps);
    record["discovery"] = pre.discovery;
    let transport = transport_name(spec).unwrap_or("rest").to_string();
    let mut done: Vec<Value> = Vec::new();
    for (i, step) in spec["steps"].as_array().unwrap().iter().enumerate() {
        let codon = step["codon"].as_str().unwrap();
        let op = step["op"].as_str().unwrap();
        let mut input = step.get("input").cloned().unwrap_or_else(|| json!({}));
        let mut bind_error: Option<String> = None;
        if let Some(bind) = step["bind"].as_object() {
            for (target, expr) in bind {
                match resolve_bind(expr.as_str().unwrap(), &done)
                    .and_then(|v| set_dotted(&mut input, target, v))
                {
                    Ok(()) => {}
                    Err(e) => {
                        bind_error = Some(e);
                        break;
                    }
                }
            }
        }
        if let Some(e) = bind_error {
            done.push(json!({
                "codon": codon, "op": op, "input": input,
                "verdict": "bind_failed", "error": e, "receipt_id": Value::Null,
            }));
            record["verdict"] = json!("failed");
            record["steps"] = json!(done);
            return record;
        }
        // Scoped mint: audience = this codon, caps = only this
        // op's required capability, single-use.
        let caps: Vec<String> = pre.step_caps[i].clone().into_iter().collect();
        let grant = mint(key, &opts.caller, codon, caps, opts.ttl_secs, true);
        let result = if transport == "rest" {
            call_raw(
                opts.base.as_deref().unwrap(),
                Some(&grant),
                &opts.caller,
                codon,
                op,
                input.clone(),
            )
            .map(|(_status, body)| body)
        } else {
            call_unix(
                opts.socket.as_deref().unwrap(),
                &grant,
                &opts.caller,
                codon,
                op,
                input.clone(),
                i as u64 + 1,
            )
        };
        match result {
            Ok(body) if body["ok"] == json!(true) => {
                let expect_error = step["expect"].as_object().and_then(|expect| {
                    expect.iter().find_map(|(path, want)| {
                        let mut cur = &body["output"];
                        for seg in path.split('.') {
                            let next = match (cur, seg.parse::<usize>()) {
                                (Value::Array(a), Ok(i)) => a.get(i),
                                (Value::Object(_), _) => cur.get(seg),
                                _ => None,
                            };
                            match next {
                                Some(v) => cur = v,
                                None => return Some(format!("expect {path}: no such output path")),
                            }
                        }
                        (cur != want).then(|| format!("expect {path} == {want}, got {cur}"))
                    })
                });
                if let Some(e) = expect_error {
                    done.push(json!({
                        "codon": codon, "op": op, "input": input,
                        "output": body["output"],
                        "error": e,
                        "receipt_id": body["receipt"],
                        "verdict": "expect_failed",
                    }));
                    record["verdict"] = json!("failed");
                    record["steps"] = json!(done);
                    return finish(record, opts);
                }
                done.push(json!({
                    "codon": codon, "op": op, "input": input,
                    "output": body["output"],
                    "receipt_id": body["receipt"],
                    "verdict": "ok",
                }));
            }
            Ok(body) => {
                done.push(json!({
                    "codon": codon, "op": op, "input": input,
                    "output": Value::Null,
                    "error": body["error"],
                    "receipt_id": body["receipt"],
                    "verdict": "failed",
                }));
                record["verdict"] = json!("failed");
                record["steps"] = json!(done);
                return finish(record, opts);
            }
            Err(e) => {
                done.push(json!({
                    "codon": codon, "op": op, "input": input,
                    "output": Value::Null, "error": e,
                    "receipt_id": Value::Null, "verdict": "transport_failed",
                }));
                record["verdict"] = json!("failed");
                record["steps"] = json!(done);
                return finish(record, opts);
            }
        }
    }
    record["verdict"] = json!("ok");
    record["steps"] = json!(done);
    finish(record, opts)
}

/// Offline receipt-log verification, bound into the record.
fn finish(mut record: Value, opts: &ChainOptions) -> Value {
    let Some(log) = &opts.receipt_log else {
        record["receipt_log_verification"] = json!({
            "verified": false,
            "note": "no --receipt-log given; receipt ids are host-asserted only",
        });
        return record;
    };
    let verification = match load_verified_chain(log) {
        Ok(chain) => {
            let mut positions = Vec::new();
            let mut cursor = 0usize;
            let mut problem: Option<String> = None;
            for step in record["steps"].as_array().unwrap() {
                // Wave163: a step claiming ok/failed with no
                // receipt id was skipped, verifying vacuously.
                let Some(id) = step["receipt_id"].as_str() else {
                    if step["verdict"].as_str() != Some("transport_failed")
                        && step["verdict"].as_str() != Some("bind_failed")
                    {
                        problem = Some(format!(
                            "step {}.{} verdict {} carries no receipt id",
                            step["codon"].as_str().unwrap_or(""),
                            step["op"].as_str().unwrap_or(""),
                            step["verdict"].as_str().unwrap_or("")
                        ));
                        break;
                    }
                    continue;
                };
                match chain[cursor..].iter().position(|r| r.id == id) {
                    Some(rel) => {
                        let r = &chain[cursor + rel];
                        if r.codon != step["codon"].as_str().unwrap_or("")
                            || r.op != step["op"].as_str().unwrap_or("")
                        {
                            problem = Some(format!(
                                "receipt {id} is {}.{}, step claims {}.{}",
                                r.codon,
                                r.op,
                                step["codon"].as_str().unwrap_or(""),
                                step["op"].as_str().unwrap_or("")
                            ));
                            break;
                        }
                        positions.push(json!({"receipt_id": id, "seq": r.seq}));
                        cursor += rel + 1;
                    }
                    None => {
                        problem = Some(format!(
                            "receipt {id} not in log {} in chain order",
                            log.display()
                        ));
                        break;
                    }
                }
            }
            match problem {
                None => json!({
                    "verified": true,
                    "log": log.display().to_string(),
                    "receipts_total": chain.len(),
                    "positions": positions,
                    "level": "CHAIN-CONSISTENT (unsigned; PROVEN needs a signed anchor)",
                }),
                Some(p) => json!({"verified": false, "log": log.display().to_string(), "error": p}),
            }
        }
        Err(e) => json!({"verified": false, "log": log.display().to_string(), "error": e}),
    };
    if verification["verified"] != json!(true) && record["verdict"] == json!("ok") {
        record["verdict"] = json!("receipt_verification_failed");
    }
    record["receipt_log_verification"] = verification;
    record
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifests_file() -> (tempfile_path::Dir, PathBuf) {
        let dir = tempfile_path::Dir::new();
        let path = dir.0.join("manifests.json");
        std::fs::write(
            &path,
            json!({"organelles": [
                {"codon": "tt", "transports": ["native", "unix_socket", "mcp", "rest"],
                 "authority": {"required_capability": null},
                 "contracts": [{"op": "transform", "required_capability": null}]},
                {"codon": "wp", "transports": ["native", "unix_socket"],
                 "authority": {"required_capability": null},
                 "contracts": [{"op": "workspace_init", "required_capability": "wp.workspace"}]},
            ]})
            .to_string(),
        )
        .unwrap();
        (dir, path)
    }

    // Minimal tempdir without a dev-dependency.
    mod tempfile_path {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let p = std::env::temp_dir().join(format!(
                    "e2e-chain-test-{}-{:?}",
                    std::process::id(),
                    std::thread::current().id()
                ));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn opts(manifests: PathBuf) -> ChainOptions {
        ChainOptions {
            base: Some("http://127.0.0.1:1".into()),
            socket: Some(PathBuf::from("/nonexistent.sock")),
            manifests: Some(manifests),
            receipt_log: None,
            caller: "test".into(),
            ttl_secs: 60,
        }
    }

    #[test]
    fn preflight_refuses_wp_over_rest_before_execution() {
        let (_d, m) = manifests_file();
        let spec = json!({"name": "x", "transport": "rest", "steps": [
            {"codon": "wp", "op": "workspace_init", "input": {"ws": "w", "files": []}}]});
        let rec = run_chain(&spec, [7u8; 32], &opts(m));
        assert_eq!(rec["verdict"], json!("preflight_failed"));
        assert!(rec["error"].as_str().unwrap().contains("does not declare"));
        assert_eq!(rec["steps"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn preflight_refuses_unused_and_missing_caps() {
        let (_d, m) = manifests_file();
        let unused = json!({"name": "x", "transport": "unix", "caps": ["wp.workspace", "extra"],
            "steps": [{"codon": "wp", "op": "workspace_init", "input": {}}]});
        let rec = run_chain(&unused, [7u8; 32], &opts(m.clone()));
        assert!(rec["error"].as_str().unwrap().contains("unused"));
        let missing = json!({"name": "x", "transport": "unix", "caps": [],
            "steps": [{"codon": "wp", "op": "workspace_init", "input": {}}]});
        let rec = run_chain(&missing, [7u8; 32], &opts(m));
        assert!(rec["error"].as_str().unwrap().contains("missing"));
    }

    #[test]
    fn bind_resolution_and_forward_ref_refusal() {
        let done = vec![json!({"output": {"result": "slug-x"}, "input": {}, "receipt_id": "abc"})];
        assert_eq!(
            resolve_bind("$.steps[0].output.result", &done).unwrap(),
            json!("slug-x")
        );
        assert!(resolve_bind("$.steps[0].output.nope", &done).is_err());
        let (_d, m) = manifests_file();
        let spec = json!({"name": "x", "transport": "rest", "steps": [
            {"codon": "tt", "op": "transform", "input": {},
             "bind": {"text": "$.steps[0].output.result"}}]});
        let rec = run_chain(&spec, [7u8; 32], &opts(m));
        assert_eq!(rec["verdict"], json!("preflight_failed"));
    }
}
