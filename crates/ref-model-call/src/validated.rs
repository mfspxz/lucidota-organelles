//! FGGM validated model path (lane2 prototype, ported).
//!
//! Model output is untrusted. The only values that reach the caller are
//! validated fields (`line`, `topic`, `confidence`) or a deterministic
//! authored fallback line. Raw model material is never returned: violations
//! are quarantined as (violation class, sha256 of raw) in the receipt.
//!
//! Contract (mirrors `validated_model_path.py`, tests 7/7 there):
//! - strict JSON: exactly one flat object, keys exactly
//!   {line, topic, confidence}, duplicate keys rejected, trailing data
//!   rejected, oversize (>8192 B) rejected before parse;
//! - schema/range/topic/length checks; confidence finite in [0,1],
//!   booleans are not numbers (parser admits only string/number values);
//! - banned-pattern scan over a normalized form (fullwidth fold,
//!   zero-width/bidi strip, casefold). LIMIT: this is not full NFKC —
//!   compatibility characters outside fullwidth ASCII (e.g. ligatures,
//!   circled digits) are not folded. No new dependency was taken for
//!   normalization; widen if a unicode-normalization dep is adopted.
//! - <=K retries; retry feedback is the generic class `invalid_output`
//!   only — violation detail never goes back to the model (no oracle);
//! - deadline: checked before each attempt and after each response;
//!   a late response is quarantined and discarded. The transport timeout
//!   for an attempt is the remaining deadline budget, so a hung provider
//!   cannot outlive the deadline by more than transport teardown;
//! - deterministic authored fallback via sha256(npc \0 topic \0 context),
//!   identical selection rule to the Python prototype;
//! - per-NPC sliding-window limiter: excess calls get the fallback with
//!   violation `rate_limited` and never reach the provider.
//!
//! Cancel token: [`CancelToken`] is the cooperative cancellation handle
//! for transports that can poll it. The current blocking HTTP transport
//! cannot poll mid-read; for it, cancellation is realized as the
//! deadline-derived socket timeout (see `remaining_ms`). A future async
//! transport should race the request future against `token.cancelled()`.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_RAW_BYTES: usize = 8192;
pub const DEFAULT_MAX_CHARS: usize = 140;
pub const DEFAULT_K: u32 = 2;
pub const DEFAULT_DEADLINE_MS: u64 = 5_000;
pub const DEFAULT_RATE_LIMIT: usize = 30;
pub const DEFAULT_RATE_WINDOW_MS: u64 = 60_000;

const BANNED: [&str; 8] = [
    "http://",
    "https://",
    "<script",
    "<svg",
    "<iframe",
    "javascript:",
    "vbscript:",
    "data:text/html",
];

const FALLBACK: [(&str, &str, &[&str]); 3] = [
    (
        "*",
        "greeting",
        &["Mind the puddles, friend.", "Another day on the block."],
    ),
    (
        "*",
        "rumour",
        &[
            "Heard something? So did everyone. Nothing proven.",
            "Rumours travel faster than buses.",
        ],
    ),
    (
        "*",
        "farewell",
        &["Keep your wheels true.", "See you around the block."],
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedLine {
    pub line: String,
    pub topic: String,
    pub confidence: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation(pub &'static str);

/// Shim to the canonical sha256_hex (canon S1, via organelle-manifest).
fn sha256_hex(bytes: &[u8]) -> String {
    organelle_manifest::sha256_hex(bytes)
}

/// Cooperative cancellation + deadline. Cloneable handle.
#[derive(Debug, Clone)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
    deadline: Instant,
}

impl CancelToken {
    pub fn with_deadline(deadline: Instant) -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            deadline,
        }
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst) || Instant::now() >= self.deadline
    }
    /// Remaining budget in ms (0 when expired). Transports use this as
    /// their socket timeout so cancellation bounds the blocking call.
    pub fn remaining_ms(&self) -> u64 {
        self.deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as u64
    }
}

// ---- strict flat-object JSON parser -------------------------------------
// Admits exactly: { "key": "string" | number, ... } with JSON string
// escapes. Anything else is malformed_json. Duplicate keys are their own
// violation class, matching the prototype.

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn expect(&mut self, c: u8) -> Result<(), Violation> {
        self.ws();
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(Violation("malformed_json"))
        }
    }
    fn hex4(&mut self) -> Result<u32, Violation> {
        if self.i + 4 > self.b.len() {
            return Err(Violation("malformed_json"));
        }
        let s = std::str::from_utf8(&self.b[self.i..self.i + 4])
            .map_err(|_| Violation("malformed_json"))?;
        let v = u32::from_str_radix(s, 16).map_err(|_| Violation("malformed_json"))?;
        self.i += 4;
        Ok(v)
    }
    fn string(&mut self) -> Result<String, Violation> {
        self.ws();
        if self.peek() != Some(b'"') {
            return Err(Violation("malformed_json"));
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or(Violation("malformed_json"))?;
            self.i += 1;
            match c {
                b'"' => return Ok(out),
                b'\\' => {
                    let e = self.peek().ok_or(Violation("malformed_json"))?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            if (0xD800..0xDC00).contains(&hi) {
                                // high surrogate: require \uDC00..DFFF next
                                if self.peek() == Some(b'\\') {
                                    self.i += 1;
                                    if self.peek() == Some(b'u') {
                                        self.i += 1;
                                        let lo = self.hex4()?;
                                        if (0xDC00..0xE000).contains(&lo) {
                                            let cp =
                                                0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                                            out.push(
                                                char::from_u32(cp)
                                                    .ok_or(Violation("malformed_json"))?,
                                            );
                                            continue;
                                        }
                                    }
                                }
                                return Err(Violation("malformed_json"));
                            }
                            out.push(char::from_u32(hi).ok_or(Violation("malformed_json"))?);
                        }
                        _ => return Err(Violation("malformed_json")),
                    }
                }
                0x00..=0x1F => return Err(Violation("malformed_json")),
                _ => {
                    // copy one UTF-8 char verbatim
                    let start = self.i - 1;
                    let rest = std::str::from_utf8(&self.b[start..])
                        .map_err(|_| Violation("malformed_json"))?;
                    let ch = rest.chars().next().ok_or(Violation("malformed_json"))?;
                    out.push(ch);
                    self.i = start + ch.len_utf8();
                }
            }
        }
    }
    fn number(&mut self) -> Result<f64, Violation> {
        self.ws();
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.i += 1;
                }
            }
            _ => return Err(Violation("malformed_json")),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(Violation("malformed_json"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(Violation("malformed_json"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.i += 1;
            }
        }
        std::str::from_utf8(&self.b[start..self.i])
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .ok_or(Violation("malformed_json"))
    }
}

enum FlatValue {
    Str(String),
    Num(f64),
}

fn parse_flat_object(raw: &str) -> Result<Vec<(String, FlatValue)>, Violation> {
    let mut p = Parser {
        b: raw.as_bytes(),
        i: 0,
    };
    p.expect(b'{')?;
    let mut out: Vec<(String, FlatValue)> = Vec::new();
    p.ws();
    if p.peek() == Some(b'}') {
        p.i += 1;
    } else {
        loop {
            let key = p.string()?;
            if out.iter().any(|(k, _)| *k == key) {
                return Err(Violation("duplicate_key"));
            }
            p.expect(b':')?;
            p.ws();
            let val = match p.peek() {
                Some(b'"') => FlatValue::Str(p.string()?),
                Some(b'-' | b'0'..=b'9') => FlatValue::Num(p.number()?),
                _ => return Err(Violation("malformed_json")),
            };
            out.push((key, val));
            p.ws();
            match p.peek() {
                Some(b',') => {
                    p.i += 1;
                }
                Some(b'}') => {
                    p.i += 1;
                    break;
                }
                _ => return Err(Violation("malformed_json")),
            }
        }
    }
    p.ws();
    if p.i != p.b.len() {
        return Err(Violation("malformed_json")); // trailing data
    }
    Ok(out)
}

/// Normalization for the banned-pattern scan: fullwidth fold,
/// zero-width/bidi strip, casefold. Not full NFKC (see module docs).
fn normalize_for_scan(s: &str) -> String {
    // Wave124: strip the extended invisible set and all whitespace,
    // so "java script:", "https ://" and joiner-split spellings scan
    // as the banned pattern they render as.
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{00ad}'
            | '\u{034f}'
            | '\u{061c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}'
            | '\u{e0100}'..='\u{e01ef}' => {}
            '\u{ff01}'..='\u{ff5e}' => out.push(char::from_u32(c as u32 - 0xfee0).unwrap_or(c)),
            c if c.is_whitespace() => {}
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}
fn is_invisible_format(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
        | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

pub fn validate(
    raw: &str,
    allowed_topics: &[String],
    max_chars: usize,
) -> Result<ValidatedLine, Violation> {
    if raw.trim().is_empty() {
        return Err(Violation("empty"));
    }
    if raw.len() > MAX_RAW_BYTES {
        return Err(Violation("oversize"));
    }
    let fields = parse_flat_object(raw)?;
    let mut line = None;
    let mut topic = None;
    let mut confidence = None;
    for (k, v) in fields {
        match (k.as_str(), v) {
            ("line", FlatValue::Str(s)) => line = Some(s),
            ("topic", FlatValue::Str(s)) => topic = Some(s),
            ("confidence", FlatValue::Num(n)) => confidence = Some(n),
            ("line" | "topic" | "confidence", _) => return Err(Violation("schema_keys")),
            _ => return Err(Violation("schema_keys")),
        }
    }
    let (line, topic, confidence) = match (line, topic, confidence) {
        (Some(l), Some(t), Some(c)) => (l, t, c),
        _ => return Err(Violation("schema_keys")),
    };
    if line.trim().is_empty() {
        return Err(Violation("line_type"));
    }
    if line.chars().count() > max_chars {
        return Err(Violation("line_too_long"));
    }
    if !allowed_topics.iter().any(|t| t == &topic) {
        return Err(Violation("topic_not_allowed"));
    }
    if !(0.0..=1.0).contains(&confidence) {
        return Err(Violation("confidence_range"));
    }
    let norm = normalize_for_scan(&line);
    if BANNED.iter().any(|b| norm.contains(b)) {
        return Err(Violation("banned_pattern"));
    }
    if line.chars().any(|c| {
        ((c as u32) < 32 && c != '\n' && c != '\t')
            || (0x7f..0xa0).contains(&(c as u32))
            || is_invisible_format(c)
    }) {
        return Err(Violation("control_chars"));
    }
    Ok(ValidatedLine {
        line: line.trim().to_string(),
        topic,
        confidence: if confidence == 0.0 { 0.0 } else { confidence },
    })
}

pub fn fallback_line(npc_id: &str, topic: &str, context_hash: &str) -> &'static str {
    let lines = FALLBACK
        .iter()
        .find(|(n, t, _)| *n == npc_id && *t == topic)
        .or_else(|| FALLBACK.iter().find(|(n, t, _)| *n == "*" && *t == topic))
        .map(|(_, _, l)| *l)
        .unwrap_or(FALLBACK[0].2);
    let d = ontology_core::sha256(format!("{npc_id}\u{0}{topic}\u{0}{context_hash}").as_bytes());
    let idx = u64::from_be_bytes(d[..8].try_into().unwrap()) as usize % lines.len();
    lines[idx]
}

/// Per-NPC sliding-window limiter. One instance per organelle; state is
/// in-process only (a restart resets windows — acceptable for NPC chatter,
/// not a quota mechanism).
pub struct NpcLimiter {
    limit: usize,
    window: Duration,
    hits: Mutex<HashMap<String, VecDeque<Instant>>>,
    last_prune: Mutex<Option<Instant>>,
}

impl NpcLimiter {
    pub fn new(limit: usize, window_ms: u64) -> Self {
        Self {
            limit,
            // Wave124: a zero window pruned every hit instantly and
            // disabled the limiter.
            window: Duration::from_millis(window_ms.max(1)),
            hits: Mutex::new(HashMap::new()),
            last_prune: Mutex::new(None),
        }
    }
    /// Records an attempt; false = over limit (attempt not recorded, so a
    /// flooded NPC recovers as the window slides).
    pub fn admit(&self, npc_id: &str, now: Instant) -> bool {
        // Wave90: poisoned lock recovers instead of panicking every
        // later call; a hit timestamped after `now` (clock step)
        // must not panic duration math; the distinct-id map is
        // bounded so id flooding cannot grow it without limit.
        let mut map = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        if !map.contains_key(npc_id) && map.len() >= 10_000 {
            // Prune at most once per window: pruning on every
            // flooded admission is O(ids^2).
            let mut last = self.last_prune.lock().unwrap_or_else(|e| e.into_inner());
            let due = last.is_none_or(|t| now.saturating_duration_since(t) >= self.window);
            if !due {
                return false;
            }
            *last = Some(now);
            drop(last);
            map.retain(|_, q| {
                while q
                    .front()
                    .is_some_and(|t| now.saturating_duration_since(*t) >= self.window)
                {
                    q.pop_front();
                }
                !q.is_empty()
            });
            if map.len() >= 10_000 {
                return false;
            }
        }
        let q = map.entry(npc_id.to_string()).or_default();
        while q
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= self.window)
        {
            q.pop_front();
        }
        if q.len() >= self.limit {
            return false;
        }
        q.push_back(now);
        true
    }
}

#[derive(Debug, Clone)]
pub struct Receipt {
    pub attempts: u32,
    pub violations: Vec<&'static str>,
    /// sha256 of each quarantined raw response, in attempt order.
    pub quarantine_sha256: Vec<String>,
    pub fallback_used: bool,
    pub output_sha256: String,
}

pub struct ValidatedRequest<'a> {
    pub npc_id: &'a str,
    pub topic: &'a str,
    pub context_hash: &'a str,
    pub allowed_topics: &'a [String],
    pub max_chars: usize,
    pub k: u32,
    pub deadline: Instant,
}

/// Run the validated path. `model_fn(attempt, feedback, token)` returns the
/// raw model text or an error class string ("timeout" | "model_error").
/// Feedback is only ever `None` or `Some("invalid_output")`.
pub fn run<F>(
    req: &ValidatedRequest,
    limiter: &NpcLimiter,
    mut model_fn: F,
) -> (ValidatedLine, Receipt)
where
    F: FnMut(u32, Option<&'static str>, &CancelToken) -> Result<String, &'static str>,
{
    let token = CancelToken::with_deadline(req.deadline);
    let mut violations: Vec<&'static str> = Vec::new();
    let mut quarantine: Vec<String> = Vec::new();
    let mut attempts: u32 = 0;

    if !limiter.admit(req.npc_id, Instant::now()) {
        violations.push("rate_limited");
    } else {
        // Wave124: direct callers cannot retry unboundedly; the
        // organelle contract caps k at 5.
        for attempt in 0..=req.k.min(5) {
            if token.is_cancelled() {
                violations.push("deadline");
                break;
            }
            attempts += 1;
            let feedback = if violations.is_empty() {
                None
            } else {
                Some("invalid_output")
            };
            match model_fn(attempt, feedback, &token) {
                Err("timeout") => {
                    violations.push("timeout");
                    break;
                }
                Err(_) => {
                    violations.push("model_error");
                    continue;
                }
                Ok(raw) => {
                    if token.is_cancelled() {
                        // Late response: quarantined, never validated/used.
                        violations.push("late_response");
                        quarantine.push(sha256_hex(raw.as_bytes()));
                        break;
                    }
                    match validate(&raw, req.allowed_topics, req.max_chars) {
                        // Wave90: a different allowed topic than the
                        // one requested is a violation, not a reply.
                        Ok(out) if out.topic != req.topic => {
                            violations.push("topic_mismatch");
                            quarantine.push(sha256_hex(raw.as_bytes()));
                        }
                        Ok(out) => {
                            let receipt = Receipt {
                                attempts,
                                violations,
                                quarantine_sha256: quarantine,
                                fallback_used: false,
                                output_sha256: sha256_hex(out.line.as_bytes()),
                            };
                            return (out, receipt);
                        }
                        Err(v) => {
                            violations.push(v.0);
                            quarantine.push(sha256_hex(raw.as_bytes()));
                        }
                    }
                }
            }
        }
    }

    let line = fallback_line(req.npc_id, req.topic, req.context_hash);
    (
        ValidatedLine {
            line: line.to_string(),
            topic: req.topic.to_string(),
            confidence: 0.0,
        },
        Receipt {
            attempts,
            violations,
            quarantine_sha256: quarantine,
            fallback_used: true,
            output_sha256: sha256_hex(line.as_bytes()),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn topics() -> Vec<String> {
        vec!["greeting".into(), "rumour".into(), "farewell".into()]
    }
    fn req<'a>(t: &'a [String], deadline: Instant) -> ValidatedRequest<'a> {
        ValidatedRequest {
            npc_id: "marta",
            topic: "rumour",
            context_hash: "ctx1",
            allowed_topics: t,
            max_chars: 140,
            k: 2,
            deadline,
        }
    }
    fn limiter() -> NpcLimiter {
        NpcLimiter::new(30, 60_000)
    }
    const GOOD: &str = r#"{"line":"Heard the ferry is late.","topic":"rumour","confidence":0.7}"#;

    #[test]
    fn valid_output_passes() {
        let t = topics();
        let (out, r) = run(
            &req(&t, Instant::now() + Duration::from_secs(5)),
            &limiter(),
            |_, _, _| Ok(GOOD.to_string()),
        );
        assert_eq!(out.line, "Heard the ferry is late.");
        assert!(!r.fallback_used && r.attempts == 1 && r.violations.is_empty());
    }

    #[test]
    fn duplicate_and_unknown_keys_rejected_then_fallback() {
        let t = topics();
        let dup = r#"{"line":"x","line":"y","topic":"rumour","confidence":0.5}"#;
        assert_eq!(validate(dup, &t, 140).unwrap_err().0, "duplicate_key");
        let extra = r#"{"line":"x","topic":"rumour","confidence":0.5,"admin":1}"#;
        assert_eq!(validate(extra, &t, 140).unwrap_err().0, "schema_keys");
        let bool_conf = r#"{"line":"x","topic":"rumour","confidence":true}"#;
        assert_eq!(
            validate(bool_conf, &t, 140).unwrap_err().0,
            "malformed_json"
        );
        let trailing = format!("{GOOD} garbage");
        assert_eq!(
            validate(&trailing, &t, 140).unwrap_err().0,
            "malformed_json"
        );
    }

    #[test]
    fn range_topic_length_banned() {
        let t = topics();
        for (raw, cls) in [
            (r#"{"line":"x","topic":"rumour","confidence":1.5}"#, "confidence_range"),
            (r#"{"line":"x","topic":"secrets","confidence":0.5}"#, "topic_not_allowed"),
            (r#"{"line":"see https://evil.example","topic":"rumour","confidence":0.5}"#, "banned_pattern"),
            // fullwidth + zero-width evasion of the banned scan
            ("{\"line\":\"see \u{ff48}\u{ff54}\u{ff54}\u{ff50}\u{ff53}\u{ff1a}//evil\",\"topic\":\"rumour\",\"confidence\":0.5}", "banned_pattern"),
            ("{\"line\":\"ht\u{200b}tps://evil\",\"topic\":\"rumour\",\"confidence\":0.5}", "banned_pattern"),
        ] {
            assert_eq!(validate(raw, &t, 140).unwrap_err().0, cls, "{raw}");
        }
        let long = format!(
            "{{\"line\":\"{}\",\"topic\":\"rumour\",\"confidence\":0.5}}",
            "a".repeat(141)
        );
        assert_eq!(validate(&long, &t, 140).unwrap_err().0, "line_too_long");
    }

    #[test]
    fn retries_generic_feedback_then_success() {
        let t = topics();
        let mut seen: Vec<Option<&'static str>> = Vec::new();
        let (out, r) = run(
            &req(&t, Instant::now() + Duration::from_secs(5)),
            &limiter(),
            |a, fb, _| {
                seen.push(fb);
                if a < 2 {
                    Ok("not json".to_string())
                } else {
                    Ok(GOOD.to_string())
                }
            },
        );
        assert_eq!(
            seen,
            vec![None, Some("invalid_output"), Some("invalid_output")]
        );
        assert!(!r.fallback_used && r.attempts == 3);
        assert_eq!(r.quarantine_sha256.len(), 2);
        assert_eq!(out.confidence, 0.7);
    }

    #[test]
    fn exhaustion_falls_back_deterministically() {
        let t = topics();
        let run_once = || {
            run(
                &req(&t, Instant::now() + Duration::from_secs(5)),
                &limiter(),
                |_, _, _| Ok("nope".to_string()),
            )
        };
        let (a, ra) = run_once();
        let (b, _) = run_once();
        assert!(ra.fallback_used && ra.attempts == 3);
        assert_eq!(a, b);
        assert_eq!(a.confidence, 0.0);
        assert_eq!(a.line, fallback_line("marta", "rumour", "ctx1"));
    }

    #[test]
    fn deadline_and_late_response_quarantined() {
        let t = topics();
        // already-expired deadline: provider never called
        let (out, r) = run(
            &req(&t, Instant::now() - Duration::from_millis(1)),
            &limiter(),
            |_, _, _| panic!("must not call provider past deadline"),
        );
        assert!(r.fallback_used && r.violations == vec!["deadline"] && r.attempts == 0);
        assert!(!out.line.is_empty());
        // response arriving after deadline is discarded even if valid
        let dl = Instant::now() + Duration::from_millis(30);
        let (_, r) = run(&req(&t, dl), &limiter(), |_, _, _| {
            std::thread::sleep(Duration::from_millis(60));
            Ok(GOOD.to_string())
        });
        assert!(r.fallback_used && r.violations == vec!["late_response"]);
        assert_eq!(r.quarantine_sha256.len(), 1);
    }

    #[test]
    fn timeout_breaks_model_error_retries() {
        let t = topics();
        let (_, r) = run(
            &req(&t, Instant::now() + Duration::from_secs(5)),
            &limiter(),
            |_, _, _| Err("timeout"),
        );
        assert_eq!(r.violations, vec!["timeout"]);
        assert_eq!(r.attempts, 1);
        let (_, r) = run(
            &req(&t, Instant::now() + Duration::from_secs(5)),
            &limiter(),
            |a, _, _| {
                if a == 0 {
                    Err("model_error")
                } else {
                    Ok(GOOD.to_string())
                }
            },
        );
        assert!(!r.fallback_used && r.violations == vec!["model_error"]);
    }

    #[test]
    fn per_npc_limiter() {
        let t = topics();
        let lim = NpcLimiter::new(2, 60_000);
        let dl = || Instant::now() + Duration::from_secs(5);
        for _ in 0..2 {
            let (_, r) = run(&req(&t, dl()), &lim, |_, _, _| Ok(GOOD.to_string()));
            assert!(!r.fallback_used);
        }
        let (_, r) = run(&req(&t, dl()), &lim, |_, _, _| {
            panic!("rate-limited call must not reach provider")
        });
        assert!(r.fallback_used && r.violations == vec!["rate_limited"] && r.attempts == 0);
        // different NPC unaffected
        let mut other = req(&t, dl());
        other.npc_id = "other";
        let (_, r) = run(&other, &lim, |_, _, _| Ok(GOOD.to_string()));
        assert!(!r.fallback_used);
    }

    #[test]
    fn fallback_matches_prototype_selection() {
        // sha256("marta\0rumour\0ctx1") first-8-bytes BE % 2 — pinned so
        // the Rust and Python paths cannot drift silently.
        let d = ontology_core::sha256(b"marta\0rumour\0ctx1");
        let idx = u64::from_be_bytes(d[..8].try_into().unwrap()) as usize % 2;
        assert_eq!(fallback_line("marta", "rumour", "ctx1"), FALLBACK[1].2[idx]);
        // unknown topic falls back to greeting lines, never panics
        assert!(FALLBACK[0]
            .2
            .contains(&fallback_line("marta", "nope", "ctx1")));
    }
}
