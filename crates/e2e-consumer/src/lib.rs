//! e2e-consumer — the smallest real production consumer (spec:
//! aggravated-98-wave2/e2e-consumer-spec.md, F1–F7).
//!
//! Three operator/consumer moves, no new authority:
//! - `mint` (F4, operator side, offline): issue an audience-scoped
//!   grant with the SAME `GrantAuthority` + key the surface bins
//!   verify with. CUSTODY GATE: key generation/storage/rotation is
//!   the operator's (Zack, rows 1/5/21) — this crate never generates,
//!   stores, or logs a key. The key arrives via `--key-file`
//!   (refused if group/world-readable) or `ORGANELLE_GRANT_KEY` env,
//!   never argv (argv is world-readable via /proc). Minting is not
//!   receipted (offline); operator audit of minting is UNKNOWN/out
//!   of scope v1, named in the spec.
//! - `append`: POST to a running `organelle-rest` over loopback
//!   exactly as an external integrator would. The call path does
//!   NOT link the host; authority is the Bearer grant alone.
//! - `verify` (F5, independent, offline): parse the ORL1 receipt
//!   log itself, recompute every receipt id, check `prev` linkage
//!   and seq monotonicity, locate the target receipt, and
//!   optionally check the ledger line + anchor. HONESTY (Wave4-3):
//!   an unsigned anchor (or none) proves only CHAIN-CONSISTENT —
//!   anyone who can rewrite the log can rewrite an unsigned anchor
//!   to match. `PROVEN` is reserved for a keyed/signed anchor
//!   (`SignedAnchor`, HMAC-SHA256) verified with the operator's
//!   anchor key AND a receipt in the anchored prefix
//!   (`receipt.seq <= anchor.seq`): the anchor pins that prefix
//!   via the prev-link chain to its head, but says nothing about
//!   records appended after it — anyone can extend the anchored
//!   head with correctly-linked forged records, so post-anchor
//!   receipts are CHAIN-CONSISTENT at best, signed anchor or not.
//!   See ANCHOR-SIGNING.md for the custody gate.
//!   Canonicalization is shared code with the host (spec §4a) —
//!   independence here is process/trust, not code; a golden-vector
//!   test pins receipt ids so a canon change breaks loudly.

pub mod chain;

use hmac::{Hmac, Mac};
use organelle_host::{CallVerdict, GrantAuthority, Receipt, ReceiptAnchor};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::Duration;

// Wave163: canonical identities + bounded echoes for the consumer
// surface (grant header injection, invisible respellings).
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

fn bounded(s: &str) -> String {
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

fn check_identity(what: &str, v: &str) -> Result<(), String> {
    if v.trim().is_empty()
        || v.trim() != v
        || v.chars().count() > 4096
        || v.chars()
            .any(|c| c.is_control() || is_invisible(c) || c.is_whitespace())
    {
        return Err(format!(
            "{what} must be canonical non-blank <=4096 chars: {:?}",
            bounded(v)
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------- mint (F4)

/// Load the 32-byte grant key from a file (preferred) or env.
/// Custody gate: no generation, no storage, no logging; a key file
/// readable by group/other is refused.
pub fn load_grant_key(key_file: Option<&Path>) -> Result<[u8; 32], String> {
    let hex_key = match key_file {
        Some(path) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(path)
                    .map_err(|e| format!("key file {}: {e}", path.display()))?
                    .permissions()
                    .mode();
                if mode & 0o077 != 0 {
                    return Err(format!(
                        "key file {} is group/world-accessible (mode {:o}); \
                         custody gate: chmod 600 it first",
                        path.display(),
                        mode & 0o777
                    ));
                }
            }
            std::fs::read_to_string(path)
                .map_err(|e| format!("key file {}: {e}", path.display()))?
        }
        None => std::env::var("ORGANELLE_GRANT_KEY").map_err(|_| {
            "no grant key: pass --key-file or set ORGANELLE_GRANT_KEY \
             (custody is the operator's; this tool never generates one)"
                .to_string()
        })?,
    };
    let bytes = hex::decode(hex_key.trim())
        .map_err(|_| "grant key must be 64 hex chars (32 bytes)".to_string())?;
    if bytes.len() != 32 {
        return Err("grant key must be 64 hex chars (32 bytes)".into());
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

/// Load the 32-byte anchor-signing key: `--anchor-key-file`
/// (600-only, same custody gate as the grant key) or
/// `ORGANELLE_ANCHOR_KEY` env, never argv. Custody is the
/// operator's (Zack); this crate never generates/stores/logs it.
/// It SHOULD be a different key from the grant key (separation:
/// grant-minting authority != anchor-attesting authority).
pub fn load_anchor_key(key_file: Option<&Path>) -> Result<[u8; 32], String> {
    load_key(key_file, "ORGANELLE_ANCHOR_KEY", "anchor")
}

fn load_key(key_file: Option<&Path>, env: &str, what: &str) -> Result<[u8; 32], String> {
    // Reuse the grant loader's file discipline by temporarily
    // routing env through the same parser shape.
    let hex_key = match key_file {
        Some(path) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(path)
                    .map_err(|e| format!("{what} key file {}: {e}", path.display()))?
                    .permissions().mode();
                if mode & 0o077 != 0 {
                    return Err(format!("{what} key file {} is group/world-accessible (mode {:o}); custody gate: chmod 600 it first", path.display(), mode & 0o777));
                }
            }
            std::fs::read_to_string(path).map_err(|e| format!("{what} key file {}: {e}", path.display()))?
        }
        None => std::env::var(env).map_err(|_| format!(
            "no {what} key: pass --{what}-key-file or set {env} (custody is the operator's; this tool never generates one)"))?,
    };
    let bytes = hex::decode(hex_key.trim())
        .map_err(|_| format!("{what} key must be 64 hex chars (32 bytes)"))?;
    if bytes.len() != 32 {
        return Err(format!("{what} key must be 64 hex chars (32 bytes)"));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

/// Load a bearer grant token from a 600-only file or
/// `ORGANELLE_GRANT` env — NEVER argv (world-readable via /proc,
/// shell history, ps). Returns None when neither is present
/// (unauthenticated call; denial is receipted by the host).
pub fn load_grant(grant_file: Option<&Path>) -> Result<Option<String>, String> {
    match grant_file {
        Some(path) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(path)
                    .map_err(|e| format!("grant file {}: {e}", path.display()))?
                    .permissions()
                    .mode();
                if mode & 0o077 != 0 {
                    return Err(format!(
                        "grant file {} is group/world-accessible (mode {:o}); chmod 600 it first",
                        path.display(),
                        mode & 0o777
                    ));
                }
            }
            let t = std::fs::read_to_string(path)
                .map_err(|e| format!("grant file {}: {e}", path.display()))?;
            let t = t.trim().to_string();
            if t.is_empty() {
                return Err("grant file is empty".into());
            }
            if t.chars()
                .any(|c| c.is_control() || is_invisible(c) || c.is_whitespace())
            {
                return Err("grant token is not canonical".into());
            }
            Ok(Some(t))
        }
        None => Ok(std::env::var("ORGANELLE_GRANT")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .map(|v| v.trim().to_string())),
    }
}

/// True if argv carries a grant token (`--grant ...`/`--grant=...`):
/// the CLI refuses it outright rather than silently leaking it.
pub fn argv_carries_grant(args: &[String]) -> bool {
    args.iter()
        .any(|a| a == "--grant" || a.starts_with("--grant="))
}

/// Issue an audience-scoped grant. Single-use unless the operator
/// explicitly asks multi-use.
pub fn mint(
    key: [u8; 32],
    caller: &str,
    codon: &str,
    caps: Vec<String>,
    ttl_secs: u64,
    single_use: bool,
) -> String {
    let authority = GrantAuthority::with_key(key);
    if single_use {
        authority.issue_single_use_scoped(caller, codon, caps, ttl_secs)
    } else {
        authority.issue_scoped(caller, codon, caps, ttl_secs)
    }
}

// -------------------------------------------------------------- append (wire)

fn parse_loopback_base(base: &str) -> Result<(String, u16), String> {
    let rest = base.strip_prefix("http://").ok_or_else(|| {
        format!(
            "base must be http://127.0.0.1:<port>, got {:?}",
            bounded(base)
        )
    })?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    // Wave163: userinfo/path/query bases and port 0 were accepted
    // or misparsed; the base is exactly scheme://host:port[/].
    if rest.contains(['/', '@', '?', '#'])
        || rest.chars().any(|c| c.is_control() || is_invisible(c))
    {
        return Err(format!(
            "base must be http://127.0.0.1:<port>, got {:?}",
            bounded(base)
        ));
    }
    let (host, port) = rest
        .rsplit_once(':')
        .ok_or_else(|| format!("base must carry a port, got {:?}", bounded(base)))?;
    if host != "127.0.0.1" && host != "localhost" && host != "[::1]" {
        return Err(format!(
            "refusing non-loopback base {:?}: beyond-loopback exposure \
             is a deployment decision (TLS/proxy), not a consumer default",
            bounded(host)
        ));
    }
    let port: u16 = port
        .parse()
        .ok()
        .filter(|p| *p >= 1)
        .ok_or_else(|| format!("base port must be 1-65535, got {:?}", bounded(port)))?;
    Ok((
        host.trim_matches(|c| c == '[' || c == ']').to_string(),
        port,
    ))
}

/// One raw HTTP/1.1 POST to `/api/organelle/call`. Returns
/// (status, parsed JSON body). Denial is a receipted outcome in the
/// body, not a transport error.
pub fn call_raw(
    base: &str,
    grant: Option<&str>,
    caller: &str,
    codon: &str,
    op: &str,
    input: Value,
) -> Result<(u16, Value), String> {
    let (host, port) = parse_loopback_base(base)?;
    // Wave163: CRLF in the bearer grant was HTTP header
    // injection; caller/codon/op identities were unchecked.
    check_identity("caller", caller)?;
    check_identity("codon", codon)?;
    check_identity("op", op)?;
    if let Some(g) = grant {
        if g.is_empty()
            || g.len() > 16384
            || g.chars()
                .any(|c| c.is_control() || is_invisible(c) || c.is_whitespace())
        {
            return Err("grant token is not canonical (control/whitespace/invisible)".into());
        }
    }
    let body = serde_json::json!({
        "caller": caller, "codon": codon, "op": op, "input": input
    })
    .to_string();
    let mut req = format!(
        "POST /api/organelle/call HTTP/1.1\r\nHost: {host}:{port}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n",
        body.len()
    );
    if let Some(g) = grant {
        req.push_str(&format!("Authorization: Bearer {g}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(&body);
    let mut stream = TcpStream::connect((host.as_str(), port))
        .map_err(|e| format!("connect {host}:{port}: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("write request: {e}"))?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("read response: {e}"))?;
    let text = String::from_utf8_lossy(&raw);
    let (head, resp_body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response (no header terminator)".to_string())?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("malformed HTTP status line: {head:?}"))?;
    // Chunked transfer: reassemble (surface-rest sends
    // Content-Length today; an external integrator must not care).
    let decoded;
    let body_text: &str = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decoded = decode_chunked(resp_body);
        &decoded
    } else {
        resp_body
    };
    let value: Value = serde_json::from_str(body_text.trim())
        .map_err(|e| format!("response body is not JSON ({e}): {body_text:?}"))?;
    Ok((status, value))
}

fn decode_chunked(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some((size_line, after)) = rest.split_once("\r\n") {
        let Ok(size) = usize::from_str_radix(size_line.trim(), 16) else {
            break;
        };
        if size == 0 || after.len() < size {
            break;
        }
        out.push_str(&after[..size]);
        rest = after[size..].strip_prefix("\r\n").unwrap_or(&after[size..]);
    }
    out
}

/// The consumer append: entry (+ idempotency key merged in) to the
/// `la` organelle. Returns (status, body) untouched for the caller
/// to judge; `body["receipt"]` is the receipt id either way.
pub fn append(
    base: &str,
    grant: Option<&str>,
    caller: &str,
    ledger_path: &str,
    mut entry: Value,
    idempotency_key: Option<&str>,
) -> Result<(u16, Value), String> {
    if let Some(key) = idempotency_key {
        check_identity("idempotency_key", key)?;
        if !entry.is_object() {
            return Err("entry must be a JSON object to carry an idempotency key".into());
        }
        entry["idempotency_key"] = Value::String(key.to_string());
    }
    call_raw(
        base,
        grant,
        caller,
        "la",
        "append",
        serde_json::json!({"entry": entry, "ledger_path": ledger_path}),
    )
}

// -------------------------------------------------------------- verify (F5)

/// Parse an ORL1 receipt log and verify the whole chain: framing,
/// id recomputation, `prev` linkage (GENESIS first), seq strictly
/// increasing by 1. Any deviation is Err — fail closed, no partial
/// trust. A torn tail is corruption to the offline verifier (the
/// host's recovery repair is the host's business, not silently
/// accepted here).
pub fn load_verified_chain(path: &Path) -> Result<Vec<Receipt>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("receipt log {}: {e}", path.display()))?;
    let mut receipts = Vec::new();
    let mut off = 0usize;
    while off < bytes.len() {
        if bytes.len() - off < 12 {
            return Err(format!(
                "truncated record header at offset {off} ({} bytes left)",
                bytes.len() - off
            ));
        }
        if &bytes[off..off + 4] != b"ORL1" {
            return Err(format!("bad magic at offset {off}: not an ORL1 record"));
        }
        let len = u64::from_le_bytes(bytes[off + 4..off + 12].try_into().unwrap()) as usize;
        if len > 64 * 1024 * 1024 {
            return Err(format!("record at offset {off} exceeds 64MiB cap ({len})"));
        }
        let start = off + 12;
        let end = start
            .checked_add(len)
            .filter(|e| *e <= bytes.len())
            .ok_or_else(|| format!("truncated record body at offset {off}"))?;
        let receipt: Receipt = serde_json::from_slice(&bytes[start..end])
            .map_err(|e| format!("record at offset {off} does not parse: {e}"))?;
        if receipt.compute_id() != receipt.id {
            return Err(format!(
                "receipt id mismatch at seq {}: stored {}, recomputed {} (tamper or canon drift)",
                receipt.seq,
                receipt.id,
                receipt.compute_id()
            ));
        }
        match receipts.last() {
            None => {
                // Wave163: genesis seq was unchecked (0 / 999
                // verified); the chain starts at seq 1.
                if receipt.seq != 1 {
                    return Err(format!(
                        "first receipt seq {} is not 1 (splice/truncation)",
                        receipt.seq
                    ));
                }
                if receipt.prev != "GENESIS" {
                    return Err(format!(
                        "first receipt seq {} prev is {:?}, not GENESIS (splice/truncation)",
                        receipt.seq, receipt.prev
                    ));
                }
            }
            Some(prev) => {
                let prev: &Receipt = prev;
                if receipt.prev != prev.id {
                    return Err(format!(
                        "prev-link broken at seq {}: prev {}, previous id {} (splice)",
                        receipt.seq, receipt.prev, prev.id
                    ));
                }
                if receipt.seq != prev.seq + 1 {
                    return Err(format!(
                        "seq not monotonic at {} (previous {})",
                        receipt.seq, prev.seq
                    ));
                }
            }
        }
        receipts.push(receipt);
        off = end;
    }
    if receipts.is_empty() {
        return Err("receipt log is empty: no genesis record".into());
    }
    Ok(receipts)
}

/// What the append claim asserts; every present field is checked.
#[derive(Default)]
pub struct Claim<'a> {
    pub receipt_id: &'a str,
    pub caller: Option<&'a str>,
    pub codon: Option<&'a str>,
    pub op: Option<&'a str>,
    pub verdict: Option<CallVerdict>,
    pub capability: Option<&'a str>,
    /// Ledger file + expected entry_hash (+ idempotency key): the
    /// line must exist, hash-match, and carry the key.
    pub ledger: Option<(&'a Path, &'a str, Option<&'a str>)>,
    pub anchor: Option<&'a ReceiptAnchor>,
}

/// How strong a successful verification is. `Proven` requires a
/// verified keyed/signed anchor AND the receipt inside the
/// anchored prefix (`seq <= anchor.seq`); everything else —
/// unsigned/no anchor, or a post-anchor receipt — is only
/// `ChainConsistent` (internally consistent chain; a full rewrite
/// can fake an unsigned anchor, and anyone can append
/// correctly-linked forged records after a signed anchor's head).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyLevel {
    ChainConsistent,
    Proven,
}
impl VerifyLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Proven => "PROVEN",
            Self::ChainConsistent => "CHAIN-CONSISTENT",
        }
    }
}

/// Verify a claim against the durable log, offline. CHAIN-CONSISTENT
/// only — never call this PROVEN. Use `verify_claim_proven` with a
/// signed anchor for the PROVEN level. Returns the located receipt.
pub fn verify_claim(log_path: &Path, claim: &Claim) -> Result<Receipt, String> {
    let chain = load_verified_chain(log_path)?;
    if let Some(anchor) = claim.anchor {
        check_anchor(&chain, anchor)?;
    }
    verify_claim_in_chain(&chain, claim)
}

/// Claim-field check against an already chain-verified log.
/// Split out so `verify_claim_proven` judges prefix membership
/// (seq + position) on the SAME chain snapshot it verified —
/// no reload, no TOCTOU between check and level assignment.
fn verify_claim_in_chain(chain: &[Receipt], claim: &Claim) -> Result<Receipt, String> {
    let receipt = chain
        .iter()
        .find(|r| r.id == claim.receipt_id)
        .ok_or_else(|| {
            format!(
                "receipt {} not in log ({} records)",
                claim.receipt_id,
                chain.len()
            )
        })?
        .clone();
    let mut bad = Vec::new();
    if let Some(c) = claim.caller {
        if receipt.caller != c {
            bad.push(format!("caller {} != claimed {c}", receipt.caller));
        }
    }
    if let Some(c) = claim.codon {
        if receipt.codon != c {
            bad.push(format!("codon {} != claimed {c}", receipt.codon));
        }
    }
    if let Some(o) = claim.op {
        if receipt.op != o {
            bad.push(format!("op {} != claimed {o}", receipt.op));
        }
    }
    if let Some(v) = claim.verdict {
        if receipt.verdict != v {
            bad.push(format!("verdict {:?} != claimed {v:?}", receipt.verdict));
        }
    }
    if let Some(cap) = claim.capability {
        if !receipt.granted_capabilities.iter().any(|c| c == cap) {
            bad.push(format!(
                "granted_capabilities {:?} lacks {cap}",
                receipt.granted_capabilities
            ));
        }
    }
    if let Some((ledger, entry_hash, idem)) = claim.ledger {
        let contents = std::fs::read_to_string(ledger)
            .map_err(|e| format!("ledger {}: {e}", ledger.display()))?;
        let found = contents.lines().any(|line| {
            organelle_manifest::sha256_hex(format!("{line}\n").as_bytes()) == entry_hash
                && match idem {
                    None => true,
                    Some(key) => serde_json::from_str::<Value>(line)
                        .map(|v| v["idempotency_key"].as_str() == Some(key))
                        .unwrap_or(false),
                }
        });
        if !found {
            bad.push(format!(
                "no ledger line in {} hashes to {entry_hash}{}",
                ledger.display(),
                idem.map(|k| format!(" with idempotency_key {k}"))
                    .unwrap_or_default()
            ));
        }
    }
    if bad.is_empty() {
        Ok(receipt)
    } else {
        Err(bad.join("; "))
    }
}

/// A keyed anchor: `ReceiptAnchor` + HMAC-SHA256 over its canonical
/// domain-separated encoding. Only a verified `SignedAnchor` can
/// raise verification to PROVEN, and only for receipts in its
/// anchored prefix (`seq <= anchor.seq`). Spec + custody:
/// ANCHOR-SIGNING.md.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SignedAnchor {
    pub anchor: ReceiptAnchor,
    /// Always "hmac-sha256" in v1; anything else is refused.
    pub alg: String,
    /// Operator-chosen key identifier (rotation bookkeeping; the
    /// verifier still needs the actual key out-of-band).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
    /// Hex HMAC-SHA256 over `anchor_canonical_bytes`.
    pub mac: String,
}

fn anchor_canonical_bytes(a: &ReceiptAnchor) -> Vec<u8> {
    format!(
        "organelle-anchor-v1\nformat={}\nseq={}\nhead_id={}\ncount={}\nts={}\n",
        a.format, a.seq, a.head_id, a.count, a.ts
    )
    .into_bytes()
}

type AnchorMac = Hmac<Sha256>;

/// Sign an anchor with the operator's anchor key (custody gate:
/// key arrives via file/env, never argv/generated/stored here).
pub fn sign_anchor(anchor: ReceiptAnchor, key: [u8; 32], key_id: Option<String>) -> SignedAnchor {
    let mut mac = AnchorMac::new_from_slice(&key).expect("32-byte key");
    mac.update(&anchor_canonical_bytes(&anchor));
    SignedAnchor {
        mac: hex::encode(mac.finalize().into_bytes()),
        anchor,
        alg: "hmac-sha256".into(),
        key_id,
    }
}

/// Verify a signed anchor's MAC (constant-time via hmac crate).
/// Wrong key / tampered field / unknown alg all fail closed.
/// Wave163: anchor fields are validated before MAC trust —
/// newline-bearing head/ts made the canonical encoding ambiguous,
/// format/count/seq were unchecked, uppercase MAC accepted.
fn check_anchor_fields(a: &ReceiptAnchor) -> Result<(), String> {
    if a.format != 1 {
        return Err(format!("anchor format {} refused (only 1)", a.format));
    }
    if a.seq < 1 || a.count < 1 || a.count as u64 > a.seq {
        return Err(format!(
            "anchor seq/count inconsistent: seq {} count {}",
            a.seq, a.count
        ));
    }
    if a.head_id.len() != 64
        || !a
            .head_id
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return Err("anchor head_id must be 64 lowercase hex chars".into());
    }
    if a.ts.is_empty()
        || a.ts.len() > 64
        || a.ts
            .chars()
            .any(|c| c.is_control() || is_invisible(c) || c.is_whitespace())
    {
        return Err("anchor ts is not canonical".into());
    }
    Ok(())
}

pub fn verify_signed_anchor(signed: &SignedAnchor, key: [u8; 32]) -> Result<(), String> {
    check_anchor_fields(&signed.anchor)?;
    if let Some(kid) = &signed.key_id {
        check_identity("key_id", kid)?;
    }
    if signed.mac.len() != 64
        || !signed
            .mac
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return Err("signed anchor mac must be 64 lowercase hex chars".into());
    }
    if signed.alg != "hmac-sha256" {
        return Err(format!(
            "signed anchor alg {:?} refused (only hmac-sha256 v1)",
            signed.alg
        ));
    }
    let mac_bytes =
        hex::decode(&signed.mac).map_err(|_| "signed anchor mac is not hex".to_string())?;
    let mut mac = AnchorMac::new_from_slice(&key).expect("32-byte key");
    mac.update(&anchor_canonical_bytes(&signed.anchor));
    mac.verify_slice(&mac_bytes).map_err(|_| {
        "signed anchor MAC mismatch: wrong key or tampered anchor (not PROVEN)".to_string()
    })
}

/// Signed-anchor verification: chain-consistent claim check PLUS a
/// MAC-verified signed anchor pinning the chain. This is the ONLY
/// path that may report PROVEN, and only for the anchored prefix:
/// a receipt with `seq <= anchor.seq` at a position
/// `< anchor.count` is bound by the prev-link chain to the pinned
/// head, so it is `Proven`. A post-anchor receipt
/// (`seq > anchor.seq`, or beyond the pinned count under an
/// inconsistent anchor) is NOT attested by the anchor — anyone
/// holding the log can append correctly-linked forged records
/// after the anchored head — so it downgrades to
/// `ChainConsistent` even though the anchor MAC verified. To
/// prove later receipts, re-anchor at a later head.
pub fn verify_claim_proven(
    log_path: &Path,
    claim: &Claim,
    signed: &SignedAnchor,
    anchor_key: [u8; 32],
) -> Result<(Receipt, VerifyLevel), String> {
    verify_signed_anchor(signed, anchor_key)?;
    // One chain snapshot for anchor pin, claim check, and prefix
    // membership — the level must describe the chain verified.
    let chain = load_verified_chain(log_path)?;
    check_anchor(&chain, &signed.anchor)?;
    let receipt = verify_claim_in_chain(&chain, claim)?;
    let position = chain.iter().position(|r| r.id == receipt.id);
    let in_prefix =
        receipt.seq <= signed.anchor.seq && position.is_some_and(|p| p < signed.anchor.count);
    let level = if in_prefix {
        VerifyLevel::Proven
    } else {
        VerifyLevel::ChainConsistent
    };
    Ok((receipt, level))
}

/// Anchor check (F5): the chain must still contain the anchored
/// (seq, head_id) pair and at least `count` records. Detects
/// truncation/rewind at or before the anchor; says nothing about
/// records after it.
pub fn check_anchor(chain: &[Receipt], anchor: &ReceiptAnchor) -> Result<(), String> {
    check_anchor_fields(anchor)?;
    if chain.len() < anchor.count {
        return Err(format!(
            "chain has {} records, anchor pins {}: tail truncated below anchor",
            chain.len(),
            anchor.count
        ));
    }
    match chain.iter().find(|r| r.seq == anchor.seq) {
        None => Err(format!(
            "anchor seq {} not present (head seq {}): truncated/rewound or foreign anchor",
            anchor.seq,
            chain.last().map(|r| r.seq).unwrap_or(0)
        )),
        Some(r) if r.id != anchor.head_id => Err(format!(
            "anchor mismatch at seq {}: anchor pins {}, chain has {} (rewritten)",
            anchor.seq, anchor.head_id, r.id
        )),
        Some(_) => Ok(()),
    }
}

/// Export an anchor from the durable log itself (operator side,
/// F5): verify the chain first, then pin its head. The anchor is
/// only as trustworthy as where the operator publishes it —
/// out-of-band, somewhere the host operator does not control.
pub fn anchor_from_log(log_path: &Path) -> Result<ReceiptAnchor, String> {
    let chain = load_verified_chain(log_path)?;
    let head = chain
        .last()
        .ok_or_else(|| "no receipts to anchor".to_string())?;
    Ok(ReceiptAnchor {
        format: 1,
        seq: head.seq,
        head_id: head.id.clone(),
        count: chain.len(),
        ts: organelle_manifest::utc_now_iso(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::ReceiptKind;
    use organelle_manifest::{Transport, Valence};

    fn golden_receipt() -> Receipt {
        Receipt {
            id: String::new(),
            ts: "2026-12-24T00:00:00Z".to_string(),
            seq: 1,
            kind: ReceiptKind::Invocation,
            codon: "la".to_string(),
            op: "append".to_string(),
            manifest_version: "1.0.0".to_string(),
            caller: "golden".to_string(),
            granted_capabilities: vec!["ledger.write".to_string()],
            transport: Some(Transport::Rest),
            input_hash: "a".repeat(64),
            output_hash: "b".repeat(64),
            verdict: CallVerdict::Ok,
            valence: Valence::Candidate,
            typed_outcome: None,
            prev: "GENESIS".to_string(),
            note: None,
        }
    }

    /// T15: golden vector — canon drift breaks loudly here.
    #[test]
    fn t15_golden_vector() {
        let r = golden_receipt();
        // Pinned 2026-12-24 against organelles HEAD edc6896 canon.
        assert_eq!(
            r.compute_id(),
            "5222074dd91fd49c6a4248b5e5e7c79b868a37bd371664429eb21a5f9e5c1f93"
        );
        // Negative control: one field changes, id changes.
        let mut r2 = golden_receipt();
        r2.caller = "other".to_string();
        assert_ne!(r2.compute_id(), r.compute_id());
        let mut r3 = golden_receipt();
        r3.typed_outcome = Some(serde_json::json!({"truth": "proven"}));
        assert_ne!(r3.compute_id(), r.compute_id());
    }

    fn sample_anchor() -> ReceiptAnchor {
        ReceiptAnchor {
            format: 1,
            seq: 3,
            head_id: "a".repeat(64),
            count: 3,
            ts: "2026-12-24T00:00:00Z".into(),
        }
    }

    #[test]
    fn signed_anchor_proven_only_with_right_key() {
        let key = [9u8; 32];
        let signed = sign_anchor(sample_anchor(), key, Some("op-1".into()));
        assert!(verify_signed_anchor(&signed, key).is_ok());
        // Negative controls: wrong key, tampered fields, bad alg.
        assert!(verify_signed_anchor(&signed, [8u8; 32]).is_err());
        let mut t = signed.clone();
        t.anchor.count = 99;
        assert!(verify_signed_anchor(&t, key).is_err());
        let mut t = signed.clone();
        t.anchor.head_id = "b".repeat(64);
        assert!(verify_signed_anchor(&t, key).is_err());
        let mut t = signed.clone();
        t.alg = "none".into();
        assert!(verify_signed_anchor(&t, key).is_err());
        assert_eq!(VerifyLevel::Proven.label(), "PROVEN");
        assert_eq!(VerifyLevel::ChainConsistent.label(), "CHAIN-CONSISTENT");
    }

    fn chain_receipt(seq: u64, prev: &str, caller: &str) -> Receipt {
        let mut r = golden_receipt();
        r.seq = seq;
        r.prev = prev.to_string();
        r.caller = caller.to_string();
        r.id = r.compute_id();
        r
    }

    fn write_orl1(path: &Path, receipts: &[Receipt]) {
        let mut bytes = Vec::new();
        for r in receipts {
            let body = serde_json::to_vec(r).unwrap();
            bytes.extend_from_slice(b"ORL1");
            bytes.extend_from_slice(&(body.len() as u64).to_le_bytes());
            bytes.extend_from_slice(&body);
        }
        std::fs::write(path, bytes).unwrap();
    }

    /// Wave5-1: a signed anchor proves ONLY its prefix
    /// (`seq <= anchor.seq`). A forged record appended after the
    /// anchored head — correctly prev-linked, id recomputing
    /// cleanly, claim fields matching — must downgrade to
    /// CHAIN-CONSISTENT, never PROVEN. Boundary: seq == anchor.seq
    /// is PROVEN, seq == anchor.seq + 1 is not.
    #[test]
    fn signed_anchor_proves_prefix_only_forged_append_downgrades() {
        let key = [9u8; 32];
        let r1 = chain_receipt(1, "GENESIS", "alice");
        let r2 = chain_receipt(2, &r1.id, "alice");
        // Operator anchors + signs the chain at seq 2.
        let signed = sign_anchor(
            ReceiptAnchor {
                format: 1,
                seq: 2,
                head_id: r2.id.clone(),
                count: 2,
                ts: "2026-12-24T00:00:00Z".into(),
            },
            key,
            Some("op-1".into()),
        );
        // Attacker with the log appends a forged, correctly-linked
        // record after the anchored head.
        let forged = chain_receipt(3, &r2.id, "mallory");
        let dir = std::env::temp_dir().join(format!("e2e-anchor-prefix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("receipts.orl1");
        write_orl1(&log, &[r1.clone(), r2.clone(), forged.clone()]);

        // Anchored prefix, including the boundary head itself: PROVEN.
        for r in [&r1, &r2] {
            let claim = Claim {
                receipt_id: &r.id,
                caller: Some("alice"),
                ..Default::default()
            };
            let (got, level) = verify_claim_proven(&log, &claim, &signed, key).unwrap();
            assert_eq!(got.seq, r.seq);
            assert_eq!(level, VerifyLevel::Proven, "seq {} in prefix", r.seq);
            assert_eq!(level.label(), "PROVEN");
        }

        // Post-anchor forged append: chain-consistent, NOT proven,
        // even with a MAC-verified signed anchor and matching claim.
        let claim = Claim {
            receipt_id: &forged.id,
            caller: Some("mallory"),
            ..Default::default()
        };
        let (got, level) = verify_claim_proven(&log, &claim, &signed, key).unwrap();
        assert_eq!(got.seq, 3);
        assert_eq!(level, VerifyLevel::ChainConsistent);
        assert_eq!(level.label(), "CHAIN-CONSISTENT");

        // Re-anchoring at the later head is the only upgrade path:
        // the same record under an anchor pinning seq 3 is PROVEN.
        let reanchored = sign_anchor(
            ReceiptAnchor {
                format: 1,
                seq: 3,
                head_id: forged.id.clone(),
                count: 3,
                ts: "2026-12-24T00:01:00Z".into(),
            },
            key,
            Some("op-1".into()),
        );
        let (_, level) = verify_claim_proven(&log, &claim, &reanchored, key).unwrap();
        assert_eq!(level, VerifyLevel::Proven);

        // Position guard: an (inconsistent) signed anchor whose
        // pinned count excludes the head's position cannot prove
        // the head, seq bound notwithstanding.
        let short_count = sign_anchor(
            ReceiptAnchor {
                format: 1,
                seq: 2,
                head_id: r2.id.clone(),
                count: 1,
                ts: "2026-12-24T00:00:00Z".into(),
            },
            key,
            Some("op-1".into()),
        );
        let claim = Claim {
            receipt_id: &r2.id,
            caller: Some("alice"),
            ..Default::default()
        };
        let (_, level) = verify_claim_proven(&log, &claim, &short_count, key).unwrap();
        assert_eq!(level, VerifyLevel::ChainConsistent);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn grant_never_argv_file_loader() {
        assert!(argv_carries_grant(&[
            "append".into(),
            "--grant".into(),
            "x".into()
        ]));
        assert!(argv_carries_grant(&["--grant=x".into()]));
        assert!(!argv_carries_grant(&["--grant-file".into(), "f".into()]));
        let dir = std::env::temp_dir().join(format!("e2e-grant-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("grant.txt");
        std::fs::write(&path, "tok123\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(
                load_grant(Some(&path)).is_err(),
                "world-readable grant file refused"
            );
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert_eq!(load_grant(Some(&path)).unwrap().as_deref(), Some("tok123"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mint_key_custody_gate() {
        // No key anywhere: refuse, never generate.
        std::env::remove_var("ORGANELLE_GRANT_KEY");
        assert!(load_grant_key(None).is_err());
        // World-readable key file: refused.
        let dir = std::env::temp_dir().join(format!("e2e-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("key.hex");
        std::fs::write(&path, "ab".repeat(32)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(load_grant_key(Some(&path)).is_err());
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        assert_eq!(load_grant_key(Some(&path)).unwrap(), [0xab; 32]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn non_loopback_base_refused() {
        assert!(parse_loopback_base("http://example.com:8080").is_err());
        assert!(parse_loopback_base("https://127.0.0.1:8080").is_err());
        assert!(parse_loopback_base("http://127.0.0.1:8080").is_ok());
    }
}
