//! ref-temporal-network (codon `te`) — temporal network analysis
//! (cap315, wave7): time-respecting paths over timestamped directed
//! events. Waiting at nodes is allowed (FIFO network), so earliest
//! arrival is exact by a Dijkstra-style label-setting search where an
//! event is usable only at/after the traveller's ready time — a static
//! path whose timestamps decrease is NOT a temporal path, and the
//! `reachable` op reports exactly that gap (static-only nodes).
//! Acquired from unmapped `algo:3d-temporal-network-analysis`.
//! Fail-closed: non-finite times, negative durations, empty node ids,
//! self-events, end before start.
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}
#[derive(Clone)]
struct Event {
    from: String,
    to: String,
    time: f64,
    duration: f64,
}

/// Wave136: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the earlier set leaked these through error echoes
/// and identity checks; truncation is now marked with U+2026.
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
/// Wave136: name the actual JSON shape; non-object inputs and
/// mistyped fields were masked behind a generic "required".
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
/// Wave136: missing vs null vs mistyped are distinct error classes.
#[allow(dead_code)]
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    field_named(input, key, key)
}
#[allow(dead_code)]
fn field_named<'a>(input: &'a Value, key: &str, name: &str) -> Result<&'a Value, OrganelleError> {
    input
        .get(key)
        .ok_or_else(|| err(format!("{name}: missing required field")))
}
#[allow(dead_code)]
/// Wave106: canonical identity (non-blank unpadded, <=4096 chars, no
/// control/invisible/bidi lookalikes).
fn canonical(s: &str) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= 4096
        && !s.chars().any(|c| c.is_control() || is_invisible(c))
}

fn check_fields(input: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let o = input
        .as_object()
        .ok_or_else(|| err(format!("input object required, got {}", shape(input))))?;
    for k in o.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(err(format!("unknown field {}", echo(k))));
        }
    }
    Ok(())
}
fn norm0(x: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x
    }
}
fn exact_f64(x: &Value) -> Option<f64> {
    // Integers beyond 2^53 in magnitude round through as_f64; reject
    // rather than silently change the caller's value. Compare the
    // integer magnitude before conversion (wave72 lesson).
    if let Some(u) = x.as_u64() {
        if u > 9_007_199_254_740_992 {
            return None;
        }
    } else if let Some(i) = x.as_i64() {
        if i.unsigned_abs() > 9_007_199_254_740_992 {
            return None;
        }
    }
    x.as_f64().filter(|f| f.is_finite())
}
fn finite(v: &Value, what: &str) -> Result<f64, OrganelleError> {
    let x = exact_f64(v).ok_or_else(|| {
        err(format!(
            "{what}: expected finite number within 2^53 exact-integer range, got {}",
            shape(v)
        ))
    })?;
    if !x.is_finite() {
        return Err(err(format!("{what}: finite required")));
    }
    Ok(norm0(x))
}
fn node(v: &Value, what: &str) -> Result<String, OrganelleError> {
    let s = v
        .as_str()
        .ok_or_else(|| err(format!("{what}: expected string, got {}", shape(v))))?;
    // Wave106: canonical identity; invisible/bidi lookalikes were
    // distinct nodes beside the plain form.
    if !canonical(s) {
        return Err(err(format!(
            "{what}: non-blank, unpadded, <=4096 chars, no control required"
        )));
    }
    Ok(s.to_string())
}
fn parse_events(input: &Value) -> Result<Vec<Event>, OrganelleError> {
    let evs = field(input, "events")?.as_array().ok_or_else(|| {
        err(format!(
            "events: expected array, got {}",
            shape(&input["events"])
        ))
    })?;
    if evs.is_empty() || evs.len() > 100_000 {
        return Err(err("events: 1..=100000 required"));
    }
    // Wave106: total identity-text budget on borrowed strings before
    // cloning event endpoints.
    let mut budget = 10_000_000usize;
    for e in evs {
        for key in ["from", "to"] {
            if let Some(s) = e[key].as_str() {
                budget = budget
                    .checked_sub(s.len())
                    .ok_or_else(|| err("events: total identity text budget exceeded"))?;
            }
        }
    }
    let _ = budget;
    let mut out = Vec::with_capacity(evs.len());
    for (ei, e) in evs.iter().enumerate() {
        check_fields(e, &["from", "to", "time", "duration"])?;
        let from = node(
            field_named(e, "from", &format!("events[{ei}].from"))?,
            &format!("events[{ei}].from"),
        )?;
        let to = node(
            field_named(e, "to", &format!("events[{ei}].to"))?,
            &format!("events[{ei}].to"),
        )?;
        if from == to {
            return Err(err(format!("events[{ei}]: from != to required")));
        }
        let time = finite(
            field_named(e, "time", &format!("events[{ei}].time"))?,
            &format!("events[{ei}].time"),
        )?;
        let duration = match e.get("duration") {
            Some(v) => {
                let d = finite(v, &format!("events[{ei}].duration"))?;
                if d < 0.0 {
                    return Err(err(format!("events[{ei}].duration: >=0 required")));
                }
                d
            }
            None => 0.0,
        };
        if !(time + duration).is_finite() {
            return Err(err(format!("events[{ei}]: time+duration overflow")));
        }
        out.push(Event {
            from,
            to,
            time,
            duration,
        });
    }
    Ok(out)
}
/// Earliest ready-time per node + parent event index. FIFO (waiting
/// allowed, duration >= 0) => first time a node leaves the min-heap
/// its label is final.
fn earliest(events: &[Event], source: &str, start: f64) -> HashMap<String, (f64, Option<usize>)> {
    let mut by_from: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, e) in events.iter().enumerate() {
        by_from.entry(&e.from).or_default().push(i);
    }
    let mut best: HashMap<String, (f64, Option<usize>)> = HashMap::new();
    best.insert(source.to_string(), (start, None));
    // (ready_time bits via total_cmp wrapper, node) min-heap
    #[derive(PartialEq)]
    struct Key(f64, String);
    impl Eq for Key {}
    impl PartialOrd for Key {
        fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(o))
        }
    }
    impl Ord for Key {
        fn cmp(&self, o: &Self) -> std::cmp::Ordering {
            self.0.total_cmp(&o.0).then_with(|| self.1.cmp(&o.1))
        }
    }
    let mut heap = BinaryHeap::new();
    heap.push(Reverse(Key(start, source.to_string())));
    let mut settled: HashSet<String> = HashSet::new();
    while let Some(Reverse(Key(t, u))) = heap.pop() {
        if !settled.insert(u.clone()) {
            continue;
        }
        if let Some(idxs) = by_from.get(u.as_str()) {
            for &i in idxs {
                let e = &events[i];
                if e.time < t {
                    continue;
                } // departed before we were ready
                let arrival = e.time + e.duration;
                let cur = best.get(&e.to).map(|v| v.0).unwrap_or(f64::INFINITY);
                if arrival < cur {
                    best.insert(e.to.clone(), (arrival, Some(i)));
                    heap.push(Reverse(Key(arrival, e.to.clone())));
                }
            }
        }
    }
    best
}
pub fn earliest_arrival(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["events", "source", "target", "start_time"])?;
    let start = finite(field(input, "start_time")?, "start_time")?;
    let source = node(field(input, "source")?, "source")?;
    let target = node(field(input, "target")?, "target")?;
    let events = parse_events(input)?;
    if source == target {
        return Ok(serde_json::json!({"source": source, "target": target,
            "reachable": true, "arrival_time": start, "travel_time": 0.0, "path": []}));
    }
    let best = earliest(&events, &source, start);
    match best.get(&target) {
        None => Ok(serde_json::json!({"source": source, "target": target,
            "reachable": false, "arrival_time": Value::Null, "path": [],
            "note": "no time-respecting path (static connectivity does not imply temporal)"})),
        Some(&(arrival, _)) => {
            if !(arrival - start).is_finite() {
                return Err(err("travel_time overflow"));
            }
            let mut path = Vec::new();
            let mut cur = target.clone();
            while let Some((_, Some(i))) = best.get(&cur) {
                let e = &events[*i];
                path.push(serde_json::json!({"from": e.from, "to": e.to,
                    "depart": e.time, "arrive": e.time + e.duration}));
                cur = e.from.clone();
            }
            path.reverse();
            Ok(serde_json::json!({"source": source, "target": target,
                "reachable": true, "arrival_time": arrival,
                "travel_time": arrival - start, "hops": path.len(), "path": path}))
        }
    }
}
pub fn reachable(input: &Value) -> Result<Value, OrganelleError> {
    check_fields(input, &["events", "source", "start_time", "end_time"])?;
    let end = match input.get("end_time") {
        Some(v) => finite(v, "end_time")?,
        None => f64::INFINITY,
    };
    let start = finite(field(input, "start_time")?, "start_time")?;
    if end < start {
        return Err(err("end_time must be >= start_time"));
    }
    let source = node(field(input, "source")?, "source")?;
    let events = parse_events(input)?;
    let best = earliest(&events, &source, start);
    let mut rows: Vec<Value> = best
        .iter()
        .filter(|(_, (t, _))| *t <= end)
        .map(|(n, (t, _))| serde_json::json!({"node": n, "earliest_arrival": t}))
        .collect();
    rows.sort_by(|a, b| {
        a["earliest_arrival"]
            .as_f64()
            .unwrap()
            .total_cmp(&b["earliest_arrival"].as_f64().unwrap())
            .then_with(|| a["node"].as_str().cmp(&b["node"].as_str()))
    });
    // Static reachability ignoring timestamps, for the temporal gap.
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in &events {
        adjacency.entry(&e.from).or_default().push(&e.to);
    }
    let mut static_seen: HashSet<String> = HashSet::from([source.clone()]);
    let mut stack = vec![source.clone()];
    while let Some(u) = stack.pop() {
        if let Some(tos) = adjacency.get(u.as_str()) {
            for to in tos {
                if static_seen.insert((*to).to_string()) {
                    stack.push((*to).to_string());
                }
            }
        }
    }
    let temporal: HashSet<&str> = rows.iter().map(|r| r["node"].as_str().unwrap()).collect();
    let mut static_only: Vec<&str> = static_seen
        .iter()
        .map(|s| s.as_str())
        .filter(|n| !temporal.contains(n))
        .collect();
    static_only.sort();
    Ok(serde_json::json!({"source": source, "start_time": start,
        "end_time": if end.is_finite() { serde_json::json!(end) } else { Value::Null },
        "reachable": rows, "reachable_count": rows.len(),
        "static_only": static_only,
        "note": "static_only = connected ignoring timestamps but not by any time-respecting path in window"}))
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "earliest_arrival" => earliest_arrival(input),
        "reachable" => reachable(input),
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(), name: "temporal-network".to_string(), codon: "te".to_string(),
        version: "1.0.0".to_string(), description: "Temporal network analysis: earliest-arrival time-respecting paths and temporal reachability vs static".to_string(),
        contracts: vec![Contract { op: "earliest_arrival".to_string(), description: "Earliest arrival via time-respecting path (waiting allowed, FIFO)".to_string(), input_schema: serde_json::json!({"type":"object","required":["events","source","target","start_time"],"additionalProperties":false,"properties":{"events":{"type":"array","minItems":1,"maxItems":100000,"description":"canonical from/to node identities, from != to, total identity text at most 10000000 bytes (handler-enforced)","items":{"type":"object","additionalProperties":false,"required":["from","to","time"],"properties":{"from":{"type":"string","minLength":1,"maxLength":4096},"to":{"type":"string","minLength":1,"maxLength":4096},"time":{"type":"number","description":"finite, integers within 2^53 exact range (handler-enforced)"},"duration":{"type":"number","minimum":0,"default":0,"description":"finite non-negative, integers within 2^53 exact range (handler-enforced)"}}}},"source":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity: non-blank unpadded, no control/invisible (handler-enforced)"},"target":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity: non-blank unpadded, no control/invisible (handler-enforced)"},"start_time":{"type":"number","description":"finite, integers within 2^53 exact range (handler-enforced)"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "reachable".to_string(), description: "Temporally reachable set in window plus static-only gap".to_string(), input_schema: serde_json::json!({"type":"object","required":["events","source","start_time"],"additionalProperties":false,"properties":{"events":{"type":"array","minItems":1,"maxItems":100000,"description":"canonical from/to node identities, from != to, total identity text at most 10000000 bytes (handler-enforced)","items":{"type":"object","additionalProperties":false,"required":["from","to","time"],"properties":{"from":{"type":"string","minLength":1,"maxLength":4096},"to":{"type":"string","minLength":1,"maxLength":4096},"time":{"type":"number","description":"finite, integers within 2^53 exact range (handler-enforced)"},"duration":{"type":"number","minimum":0,"default":0,"description":"finite non-negative, integers within 2^53 exact range (handler-enforced)"}}}},"source":{"type":"string","minLength":1,"maxLength":4096,"description":"canonical identity: non-blank unpadded, no control/invisible (handler-enforced)"},"start_time":{"type":"number","description":"finite, integers within 2^53 exact range (handler-enforced)"},"end_time":{"type":"number","description":"finite, at least start_time, integers within 2^53 exact range; absent means unbounded (handler-enforced)"}}}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None }],
        authority: Authority { mutation_class: MutationClass::ReadOnly, declared_valence: Valence::Proven, required_capability: None, granted_capabilities: vec![] },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy { content_addressed: true, algorithm: RECEIPT_ALGORITHM.to_string(), chain: true },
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
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ev() -> Value {
        serde_json::json!([
        {"from":"a","to":"b","time":10.0},
        {"from":"b","to":"c","time":1.0},
        {"from":"a","to":"c","time":12.0,"duration":2.0},
        {"from":"c","to":"d","time":15.0}])
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn decreasing_timestamps_not_a_path() {
        // static a->b->c exists but b->c departs at 1 < arrival 10; direct a->c arrives 14
        let o = earliest_arrival(
            &serde_json::json!({"events":ev(),"source":"a","target":"c","start_time":0.0}),
        )
        .unwrap();
        assert_eq!(o["reachable"], true);
        assert_eq!(o["arrival_time"], 14.0);
        assert_eq!(o["hops"], 1);
    }
    #[test]
    fn waiting_and_duration() {
        let o = earliest_arrival(
            &serde_json::json!({"events":ev(),"source":"a","target":"d","start_time":0.0}),
        )
        .unwrap();
        assert_eq!(o["arrival_time"], 15.0);
        assert_eq!(o["path"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn unreachable_temporally() {
        let o = earliest_arrival(&serde_json::json!({"events":[
            {"from":"a","to":"b","time":10.0},{"from":"b","to":"c","time":1.0}],
            "source":"a","target":"c","start_time":0.0}))
        .unwrap();
        assert_eq!(o["reachable"], false);
    }
    #[test]
    fn reachable_static_gap() {
        let o = reachable(
            &serde_json::json!({"events":ev(),"source":"a","start_time":0.0,"end_time":13.0}),
        )
        .unwrap();
        // b at 10 in window; c earliest 14 > 13 and d 15: both static-only in window
        assert_eq!(o["reachable_count"], 2);
        assert_eq!(o["static_only"], serde_json::json!(["c", "d"]));
    }
    #[test]
    fn later_departure_can_win() {
        // slow early edge vs fast late edge: FIFO earliest arrival picks arrival 6 not 100
        let o = earliest_arrival(&serde_json::json!({"events":[
            {"from":"a","to":"b","time":0.0,"duration":100.0},
            {"from":"a","to":"b","time":5.0,"duration":1.0}],
            "source":"a","target":"b","start_time":0.0}))
        .unwrap();
        assert_eq!(o["arrival_time"], 6.0);
    }
    #[test]
    fn fail_closed() {
        assert!(earliest_arrival(
            &serde_json::json!({"events":[],"source":"a","target":"b","start_time":0.0})
        )
        .is_err());
        assert!(earliest_arrival(&serde_json::json!({"events":[{"from":"a","to":"a","time":0.0}],"source":"a","target":"b","start_time":0.0})).is_err());
        assert!(earliest_arrival(&serde_json::json!({"events":[{"from":"a","to":"b","time":0.0,"duration":-1.0}],"source":"a","target":"b","start_time":0.0})).is_err());
        assert!(reachable(
            &serde_json::json!({"events":ev(),"source":"a","start_time":5.0,"end_time":1.0})
        )
        .is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
