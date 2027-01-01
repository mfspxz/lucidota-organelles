//! ref-episodes (codon `ep`) — A33 WINEPI-style episode mining, verbatim w3 temporal episodes.rs:1-227 + Event. ReadOnly, Proven.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
fn err(msg: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", msg)
}
fn bad_identity_char(c: char) -> bool {
    // Wave109: type names rejected only C0/DEL control, so C1 and
    // bidi/invisible lookalikes passed as distinct types.
    c.is_control() || is_invisible(c)
}
fn candidate_space(n_types: usize, max_len: usize) -> usize {
    let mut total: usize = 0;
    let mut level: usize = 1;
    for _ in 0..max_len {
        level = level.saturating_mul(n_types);
        total = total.saturating_add(level);
    }
    total
}

/// Wave146: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is marked with U+2026.
fn is_invisible(c: char) -> bool {
    matches!(c,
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
        .map(|c| {
            if c.is_control() || is_invisible(c) {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
/// Wave146: name the actual JSON shape; missing vs null vs mistyped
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
        .ok_or_else(|| err(format!("{key}: missing required field")))
}
fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input must be an object, got {}", shape(input))))?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy)]
pub struct Event {
    pub epoch_secs: i64,
    pub type_idx: usize,
    pub tz_unknown: bool,
}
// WINEPI-class episode mining (Mannila, Toivonen & Verkamo 1997) over a
// single long event stream — the hypertimeline's shape (R2 §1.2).
//
// Definitions (stated, not assumed):
// - An **episode** is a serial (totally ordered) sequence of event types,
//   e.g. [provider_created_time, provider_modified_time].
// - **Windows**: fixed grid, one window starting each day, width W days
//   (default 7). A window covers events with day in [start, start + W).
// - **Support** of an episode = the number of windows in which the episode
//   occurs as an ordered subsequence (WINEPI window support). Support is
//   reported as an absolute count AND as a fraction of all windows.
// - Mining is **level-wise Apriori**: L1 = frequent types; L(k+1) extends
//   frequent k-episodes by one type, keeping only extensions whose
//   contiguous (k)-subsequences are all frequent.
//
// Support-threshold selection has no principled optimum (R2 §1.6) — the
// threshold is a stated parameter in every artifact, and episodes are
// reported with their support, never as bare "patterns found".

use std::collections::HashMap;

/// A mined episode with its support.
#[derive(Debug, Clone, Serialize)]
pub struct Episode {
    /// Event-type names in order.
    pub types: Vec<String>,
    /// Windows containing the episode.
    pub support: usize,
    /// support / total windows.
    pub support_frac: f64,
    /// Length of the episode (number of events).
    pub len: usize,
}

/// Episode-mining configuration.
#[derive(Debug, Clone, Copy)]
pub struct EpisodeConfig {
    /// Window width in days.
    pub window_days: i64,
    /// Minimum window support (absolute count).
    pub min_support: usize,
    /// Maximum episode length.
    pub max_len: usize,
}

impl Default for EpisodeConfig {
    fn default() -> Self {
        EpisodeConfig {
            window_days: 7,
            min_support: 20,
            max_len: 3,
        }
    }
}

/// Build the per-window event-type sequences.
/// Windows start each day from the first event day to the last; each window
/// covers [start_day, start_day + window_days). Events must be sorted by time.
fn build_windows(events: &[Event], window_days: i64) -> (Vec<Vec<usize>>, i64) {
    if events.is_empty() {
        return (vec![], 0);
    }
    let first_day = events.first().unwrap().epoch_secs.div_euclid(86_400);
    let last_day = events.last().unwrap().epoch_secs.div_euclid(86_400);
    let n_windows = (last_day - first_day + 1).max(0) as usize;
    let mut windows: Vec<Vec<usize>> = vec![Vec::new(); n_windows];
    for e in events {
        let d = e.epoch_secs.div_euclid(86_400);
        // The event belongs to every window starting in (d - W, d].
        let lo = (d - window_days + 1).max(first_day);
        for w in lo..=d {
            windows[(w - first_day) as usize].push(e.type_idx);
        }
    }
    (windows, first_day)
}

/// Does `episode` occur as an ordered subsequence of `window`?
fn occurs(episode: &[usize], window: &[usize]) -> bool {
    let mut need = 0;
    for &t in window {
        if need < episode.len() && t == episode[need] {
            need += 1;
        }
    }
    need == episode.len()
}

/// Count window support of one episode. `masks` holds one u32 presence
/// bitmask per window (bit t set iff type t occurs in the window); episodes
/// whose types are not all present skip the subsequence scan.
fn support_of(episode: &[usize], windows: &[Vec<usize>], masks: &[u32]) -> usize {
    let mut need_mask: u32 = 0;
    for &t in episode {
        need_mask |= 1u32 << t;
    }
    windows
        .iter()
        .zip(masks.iter())
        .filter(|(w, m)| (**m & need_mask) == need_mask && occurs(episode, w))
        .count()
}

/// Mine frequent serial episodes up to `max_len`.
/// `type_names` maps type_idx -> name. Returns episodes sorted by
/// (length, support desc, types).
pub fn mine_episodes(
    events: &[Event],
    type_names: &[String],
    cfg: &EpisodeConfig,
) -> (Vec<Episode>, usize) {
    // Direct-API guard: invalid config / type indices must not panic
    // (u32 presence-mask shift) or explode the candidate space.
    if events.is_empty()
        || events.len() > 100_000
        || !(1..=3660).contains(&cfg.window_days)
        || cfg.min_support == 0
        || !(1..=10).contains(&cfg.max_len)
        || type_names.is_empty()
        || type_names.len() > 32
        || candidate_space(type_names.len(), cfg.max_len) > 100_000
        || events.iter().any(|e| e.type_idx >= type_names.len())
    {
        return (vec![], 0);
    }
    // Wave109: a huge day span allocated one window Vec per day.
    let first_day = events
        .iter()
        .map(|e| e.epoch_secs.div_euclid(86_400))
        .min()
        .unwrap();
    let last_day = events
        .iter()
        .map(|e| e.epoch_secs.div_euclid(86_400))
        .max()
        .unwrap();
    if last_day - first_day > 36_600 {
        return (vec![], 0);
    }
    // Wave146: duplicate/blank/invisible type names emitted
    // duplicate-identity episodes via the direct API (handler already
    // rejected them); window-entry work was unbounded direct.
    {
        let mut seen = std::collections::HashSet::new();
        if type_names.iter().any(|t| {
            t.trim().is_empty()
                || *t != t.trim()
                || t.chars().any(bad_identity_char)
                || !seen.insert(t.clone())
        }) {
            return (vec![], 0);
        }
    }
    let per_event = cfg.window_days.min(last_day - first_day + 1).max(0) as usize;
    if events.len().saturating_mul(per_event) > 10_000_000 {
        return (vec![], 0);
    }
    let mut sorted = events.to_vec();
    sorted.sort_by_key(|e| e.epoch_secs);
    let (windows, _) = build_windows(&sorted, cfg.window_days);
    let total_windows = windows.len();
    if total_windows == 0 {
        return (vec![], 0);
    }
    // Presence bitmask per window (vocabulary is small: 8 kinds).
    let masks: Vec<u32> = windows
        .iter()
        .map(|w| {
            let mut m: u32 = 0;
            for &t in w {
                m |= 1u32 << t;
            }
            m
        })
        .collect();

    let mut out: Vec<Episode> = Vec::new();
    // Level 1: single types.
    let mut level: Vec<Vec<usize>> = Vec::new();
    for (t, name) in type_names.iter().enumerate() {
        let sup = support_of(&[t], &windows, &masks);
        if sup >= cfg.min_support {
            level.push(vec![t]);
            out.push(Episode {
                types: vec![name.clone()],
                support: sup,
                support_frac: sup as f64 / total_windows as f64,
                len: 1,
            });
        }
    }
    // Levels 2..=max_len with Apriori pruning on contiguous subsequences.
    for _ in 2..=cfg.max_len {
        if level.is_empty() {
            break;
        }
        let level_set: std::collections::HashSet<Vec<usize>> = level.iter().cloned().collect();
        let mut next: Vec<Vec<usize>> = Vec::new();
        for prefix in &level {
            for t in 0..type_names.len() {
                let mut cand = prefix.clone();
                cand.push(t);
                // Apriori: every contiguous (k-1)-subsequence must be frequent.
                let k = cand.len();
                let mut ok = true;
                for start in 0..=k - (k - 1) {
                    let sub = &cand[start..start + k - 1];
                    if !level_set.contains(sub) {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                let sup = support_of(&cand, &windows, &masks);
                if sup >= cfg.min_support {
                    next.push(cand.clone());
                    out.push(Episode {
                        types: cand.iter().map(|&i| type_names[i].clone()).collect(),
                        support: sup,
                        support_frac: sup as f64 / total_windows as f64,
                        len: k,
                    });
                }
            }
        }
        next.sort();
        next.dedup();
        level = next;
    }
    out.sort_by(|a, b| {
        a.len
            .cmp(&b.len)
            .then(b.support.cmp(&a.support))
            .then(a.types.cmp(&b.types))
    });
    (out, total_windows)
}

/// Count events per type (for the run manifest).
pub fn type_counts(events: &[Event], n_types: usize) -> Vec<usize> {
    // Wave109: unbounded n_types was an unbounded allocation.
    if n_types > 100_000 {
        return Vec::new();
    }
    let mut counts = vec![0usize; n_types];
    for e in events {
        if e.type_idx < n_types {
            counts[e.type_idx] += 1;
        }
    }
    counts
}

/// Build the event-type vocabulary from kind names (sorted, deterministic).
pub fn vocabulary(kinds: &[String]) -> (Vec<String>, HashMap<String, usize>) {
    let mut names: Vec<String> = kinds.to_vec();
    names.sort();
    names.dedup();
    let map: HashMap<String, usize> = names
        .iter()
        .enumerate()
        .map(|(i, k)| (k.clone(), i))
        .collect();
    (names, map)
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "mine" => {
            check_fields(
                input,
                &[
                    "events",
                    "type_names",
                    "window_days",
                    "min_support",
                    "max_len",
                ],
            )?;
            // Optionals first: mistyped config must not be masked by
            // malformed required fields.
            let d = EpisodeConfig::default();
            let opt_i64 = |key: &str, default: i64| -> Result<i64, OrganelleError> {
                match input.get(key) {
                    None => Ok(default),
                    Some(v) => v
                        .as_i64()
                        .ok_or_else(|| err(format!("{key} must be an integer, got {}", shape(v)))),
                }
            };
            let window_days = opt_i64("window_days", d.window_days)?;
            if !(1..=3660).contains(&window_days) {
                return Err(err("window_days must be 1..3660"));
            }
            let min_support = opt_i64("min_support", d.min_support as i64)?;
            if !(1..=9_007_199_254_740_991).contains(&min_support) {
                return Err(err("min_support must be 1..=2^53-1"));
            }
            let max_len = opt_i64("max_len", d.max_len as i64)?;
            if !(1..=10).contains(&max_len) {
                return Err(err("max_len must be 1..10"));
            }
            // Shape cap on borrowed input before cloning/validating entries.
            let type_names_v = field(input, "type_names")?;
            let type_names_raw = type_names_v.as_array().ok_or_else(|| {
                err(format!(
                    "type_names must be an array, got {}",
                    shape(type_names_v)
                ))
            })?;
            if type_names_raw.is_empty() || type_names_raw.len() > 32 {
                return Err(err("type_names must have 1..32 entries (u32 mask)"));
            }
            let type_names: Vec<String> = type_names_raw
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    v.as_str()
                        .filter(|t| {
                            !t.trim().is_empty()
                                && *t == t.trim()
                                && t.chars().count() <= 4096
                                && !t.chars().any(bad_identity_char)
                        })
                        .map(String::from)
                        .ok_or_else(|| {
                            err(format!(
                                "type_names[{i}] must be a non-blank canonical string <=4096 chars, got {}",
                                shape(v)
                            ))
                        })
                })
                .collect::<Result<_, OrganelleError>>()?;
            {
                let mut seen = std::collections::HashSet::new();
                if type_names.iter().any(|t| !seen.insert(t.clone())) {
                    return Err(err("type_names entries must be unique"));
                }
            }
            let events_v = field(input, "events")?;
            let events_raw = events_v
                .as_array()
                .ok_or_else(|| err(format!("events must be an array, got {}", shape(events_v))))?;
            if events_raw.len() > 100_000 {
                return Err(err("events exceeds 100000 entries"));
            }
            let events: Vec<Event> = events_raw
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let a = e.as_array().filter(|a| a.len() == 2).ok_or_else(|| {
                        err(format!(
                            "events[{i}] must be [epoch_secs,type_idx], got {}",
                            shape(e)
                        ))
                    })?;
                    // Wave146: epoch_secs beyond 2^53 accepted (silent
                    // rounding for JSON consumers).
                    let epoch_secs = a[0]
                        .as_i64()
                        .filter(|v| v.unsigned_abs() <= 9_007_199_254_740_992)
                        .ok_or_else(|| {
                            err(format!(
                                "events[{i}][0] epoch_secs within 2^53 integer required, got {}",
                                shape(&a[0])
                            ))
                        })?;
                    let type_idx = a[1].as_u64().ok_or_else(|| {
                        err(format!(
                            "events[{i}][1] type_idx integer required, got {}",
                            shape(&a[1])
                        ))
                    })? as usize;
                    Ok(Event {
                        epoch_secs,
                        type_idx,
                        tz_unknown: false,
                    })
                })
                .collect::<Result<_, OrganelleError>>()?;
            if events.iter().any(|e| e.type_idx >= type_names.len()) {
                return Err(err("type_idx out of range"));
            }
            let mut span_days = 0i64;
            if let (Some(first), Some(last)) = (
                events.iter().map(|e| e.epoch_secs).min(),
                events.iter().map(|e| e.epoch_secs).max(),
            ) {
                span_days = last.div_euclid(86_400) - first.div_euclid(86_400);
                if span_days > 36_600 {
                    return Err(err("event day span too large"));
                }
            }
            let per_event = window_days.min(span_days + 1).max(0) as usize;
            if events.len().saturating_mul(per_event) > 10_000_000 {
                return Err(err("episode window work exceeds cap"));
            }
            // Candidate/output budget: geometric count over all levels,
            // not just types^max_len (emitted episodes are bounded by it).
            let mut cand_space: usize = 0;
            let mut level_space: usize = 1;
            for _ in 0..max_len {
                level_space = level_space.saturating_mul(type_names.len());
                cand_space = cand_space.saturating_add(level_space);
                if cand_space > 100_000 {
                    return Err(err("episode candidate space exceeds cap"));
                }
            }
            // Wave109: candidate-space and window-entry caps were
            // separate, so candidates x window scans (and 4096-char type
            // names cloned into every emitted episode) were unbounded
            // products of two capped quantities.
            let window_entries = events.len().saturating_mul(per_event);
            let scan_work = cand_space
                .saturating_mul(window_entries.saturating_add(span_days.max(0) as usize + 1));
            if scan_work > 10_000_000 {
                return Err(err("episode scan work exceeds cap"));
            }
            let max_name_chars = type_names
                .iter()
                .map(|t| t.chars().count())
                .max()
                .unwrap_or(0);
            let output_chars = cand_space
                .saturating_mul(max_len as usize)
                .saturating_mul(max_name_chars);
            if output_chars > 10_000_000 {
                return Err(err("episode output size exceeds cap"));
            }
            let cfg = EpisodeConfig {
                window_days,
                min_support: min_support as usize,
                max_len: max_len as usize,
            };
            let (eps, total_windows) = mine_episodes(&events, &type_names, &cfg);
            Ok(
                serde_json::json!({"episodes": serde_json::to_value(&eps).unwrap(),
                "total_windows": total_windows, "n_events": events.len()}),
            )
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "episodes".to_string(),
        codon: "ep".to_string(),
        version: "1.0.0".to_string(),
        description: "Reference episode mining organelle (inventory A33)".to_string(),
        contracts: vec![Contract {
            op: "mine".to_string(),
            description: "WINEPI episode mining over day windows; config optional; canonical unique type_names identity; epoch_secs within 2^53; type_idx in range; event day span <=36600; 10000000 work cap".to_string(),
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["events","type_names"],"properties":{"events":{"type":"array","description":"epoch_secs within 2^53; type_idx in range; event day span <=36600; 10000000 work cap","maxItems":100000,"items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer"}}},"type_names":{"type":"array","description":"canonical unique type_names identity","minItems":1,"maxItems":32,"items":{"type":"string","minLength":1,"maxLength":4096}},"window_days":{"type":"integer","minimum":1,"maximum":3660,"default":7},"min_support":{"type":"integer","minimum":1,"maximum":9007199254740991u64,"default":20},"max_len":{"type":"integer","minimum":1,"maximum":10,"default":3}}}),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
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
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(super::manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
