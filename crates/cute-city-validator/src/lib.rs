//! Rust port of the Cute City canonical primitives validator.
//!
//! Reference implementation: `../slot4-contracts/validate.py` (Python).
//! Specs: `../../scram-build/lane4-primitives-schema.md` (the 19
//! primitives) and `../slot2e-receipt-serialization-spec.md` (Receipt
//! canonical serialization, chain construction, signature parameters).
//!
//! All 10 checks are ported with identical violation codes and message
//! semantics. Where Python semantics are load-bearing (truthiness,
//! `repr` formatting in messages, JCS number presentation), they are
//! replicated deliberately and called out in comments. Ed25519
//! verification uses ed25519-dalek's `verify_strict` (spec section 6);
//! no crypto is hand-rolled in this crate.
//!
//! A dataset is a JSON object with any of the schema's table keys
//! (memberships, capabilities, work_orders, receipts, evidence,
//! reservations, relationships, places, organizations, resources,
//! artifacts, messages, schedules) plus an optional `receipt_keys`
//! object mapping an `issued_by` Person id to that issuer's Ed25519
//! verifying key as hex. `validate` returns violation strings;
//! empty = contract holds.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// Python-semantics helpers
// ---------------------------------------------------------------------------

/// Python truthiness for JSON values: null/false/0/""/[]/{} are falsy.
pub fn py_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().map(|i| i != 0).unwrap_or_else(|| {
            n.as_u64()
                .map(|u| u != 0)
                .unwrap_or_else(|| n.as_f64().map(|f| f != 0.0).unwrap_or(false))
        }),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Python `str(value)` as used inside f-string messages.
pub fn py_str(v: &Value) -> String {
    match v {
        Value::Null => "None".to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        other => canonical_json(other),
    }
}

/// Python `repr(value)` for the scalar shapes messages actually format.
pub fn py_repr(v: &Value) -> String {
    match v {
        Value::String(s) => py_repr_str(s),
        Value::Null => "None".to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Number(n) => n.to_string(),
        other => canonical_json(other),
    }
}

fn py_repr_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// Python list repr of string-ish values: `['a', 'b']`.
fn py_list_repr(items: &[Value]) -> String {
    let parts: Vec<String> = items.iter().map(py_repr).collect();
    format!("[{}]", parts.join(", "))
}

/// Stable map key for an arbitrary JSON value (canonical form).
fn vkey(v: &Value) -> String {
    canonical_json(v)
}

/// Wave92: echoes in violations/errors were unbounded.
pub(crate) fn bounded(s: &str) -> String {
    bounded_len(s, 64)
}

/// Wave127: extended invisible set; violation messages echoed ids and
/// holder values unbounded (5000-char ids with variation selectors).
fn bounded_len(s: &str, max: usize) -> String {
    // Fast path: short printable-ASCII needs no sanitizing (keeps
    // validate() over 30k-receipt chains inside its timing bound).
    if s.len() <= max && s.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return s.to_string();
    }
    let mut out: String = s
        .chars()
        .take(max)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                    | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                    | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                    | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > max {
        out.push('…');
    }
    out
}

/// Wave163: a holder/target/source identity counts only when it is
/// a canonical non-blank string (whitespace/invisible-only and
/// mistyped values are absent, not holders).
fn is_identity(v: Option<&Value>) -> bool {
    match v {
        Some(Value::String(s)) => {
            !s.trim().is_empty()
                && s.trim() == s.as_str()
                && !s.chars().any(|c| {
                    c.is_control()
                        || matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}'
                            | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                            | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                            | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                            | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                            | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
                })
        }
        _ => false,
    }
}

fn sanitize_violations(v: Vec<String>) -> Vec<String> {
    v.iter().map(|s| bounded_len(s, 384)).collect()
}

fn table<'a>(ds: &'a Value, key: &str) -> &'a [Value] {
    match ds.get(key) {
        Some(Value::Array(a)) => a,
        _ => &[],
    }
}

fn field<'a>(rec: &'a Value, key: &str) -> Option<&'a Value> {
    rec.get(key)
}

// ---------------------------------------------------------------------------
// Canonical JSON (slot 2e spec section 3): keys sorted by UTF-8 byte
// order recursively, no whitespace, minimal escape set, raw non-ASCII,
// integers plain decimal, non-integer numbers per RFC 8785 (JCS).
// ---------------------------------------------------------------------------

fn canonical_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            // Wave92: RFC 8785 short escapes for backspace/formfeed.
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// RFC 8785 section 3.2.2.3 number presentation (ECMAScript
/// Number::toString). Mirrors the Python reference's `_jcs_number`:
/// take the shortest round-trip digits (ryu, as Python takes repr)
/// and re-present them under ECMAScript rules.
fn jcs_number(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string(); // also -0.0: ECMAScript prints "0"
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let mut buf = ryu::Buffer::new();
    let s = buf.format_finite(x.abs()).to_string();
    let (mant, exp) = match s.find(['e', 'E']) {
        Some(i) => (s[..i].to_string(), s[i + 1..].parse::<i64>().unwrap_or(0)),
        None => (s.clone(), 0),
    };
    let (ip, fp) = match mant.find('.') {
        Some(i) => (mant[..i].to_string(), mant[i + 1..].to_string()),
        None => (mant.clone(), String::new()),
    };
    let mut digits = format!("{}{}", ip, fp);
    let mut power: i64 = exp - fp.len() as i64; // value = int(digits) * 10^power
    digits = digits.trim_start_matches('0').to_string();
    let trimmed = digits.trim_end_matches('0').to_string();
    power += (digits.len() - trimmed.len()) as i64;
    digits = trimmed;
    let k = digits.len() as i64;
    let n = power + k; // value = digits * 10^(n-k)
    let body = if k <= n && n <= 21 {
        format!("{}{}", digits, "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        let n = n as usize;
        format!("{}.{}", &digits[..n], &digits[n..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{}", "0".repeat((-n) as usize), digits)
    } else {
        let mut b = digits[..1].to_string();
        if k > 1 {
            b.push('.');
            b.push_str(&digits[1..]);
        }
        b.push('e');
        b.push(if n - 1 >= 0 { '+' } else { '-' });
        b.push_str(&(n - 1).abs().to_string());
        b
    };
    format!("{}{}", sign, body)
}

pub fn canonical_json(v: &Value) -> String {
    // Wave163: recursive encoding overflowed the stack on deeply
    // nested values (direct API has no organelle depth bound).
    enum Frame<'a> {
        Value(&'a Value),
        Text(&'static str),
        Key(&'a String),
    }
    let mut out = String::new();
    let mut stack: Vec<Frame> = vec![Frame::Value(v)];
    while let Some(frame) = stack.pop() {
        match frame {
            Frame::Text(t) => out.push_str(t),
            Frame::Key(k) => {
                out.push('"');
                out.push_str(&canonical_escape(k));
                out.push_str("\":");
            }
            Frame::Value(v) => match v {
                Value::Null => out.push_str("null"),
                Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
                Value::String(s) => {
                    out.push('"');
                    out.push_str(&canonical_escape(s));
                    out.push('"');
                }
                Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        out.push_str(&i.to_string());
                    } else if let Some(u) = n.as_u64() {
                        out.push_str(&u.to_string());
                    } else {
                        out.push_str(&jcs_number(n.as_f64().expect("number is i64/u64/f64")));
                    }
                }
                Value::Array(a) => {
                    out.push('[');
                    stack.push(Frame::Text("]"));
                    for (i, item) in a.iter().enumerate().rev() {
                        stack.push(Frame::Value(item));
                        if i > 0 {
                            stack.push(Frame::Text(","));
                        }
                    }
                }
                Value::Object(o) => {
                    let mut keys: Vec<&String> = o.keys().collect();
                    keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
                    out.push('{');
                    stack.push(Frame::Text("}"));
                    for (i, k) in keys.iter().enumerate().rev() {
                        stack.push(Frame::Value(&o[*k]));
                        stack.push(Frame::Key(k));
                        if i > 0 {
                            stack.push(Frame::Text(","));
                        }
                    }
                }
            },
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Check 1: Membership — at most one active per (person, organization) pair
// ---------------------------------------------------------------------------

pub fn check_membership_one_active_per_pair(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let mut seen: HashMap<(String, String), Value> = HashMap::new();
    for m in table(ds, "memberships") {
        if field(m, "status") != Some(&Value::String("active".into())) {
            continue;
        }
        // Wave163: active membership with null/blank person or
        // organization is malformed, not a pair member.
        if !is_identity(field(m, "person")) || !is_identity(field(m, "organization")) {
            violations.push(format!(
                "MEMBERSHIP_ONE_ACTIVE_PER_PAIR: {} active membership lacks canonical person/organization",
                bounded(&py_str(field(m, "id").unwrap_or(&Value::Null)))
            ));
            continue;
        }
        let pair = (
            vkey(field(m, "person").unwrap_or(&Value::Null)),
            vkey(field(m, "organization").unwrap_or(&Value::Null)),
        );
        if let Some(prev) = seen.get(&pair) {
            violations.push(format!(
                "MEMBERSHIP_ONE_ACTIVE_PER_PAIR: {} duplicates active membership {} for person={} organization={}",
                py_str(field(m, "id").unwrap_or(&Value::Null)),
                py_str(prev),
                py_str(field(m, "person").unwrap_or(&Value::Null)),
                py_str(field(m, "organization").unwrap_or(&Value::Null)),
            ));
        } else {
            seen.insert(pair, field(m, "id").cloned().unwrap_or(Value::Null));
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 2: Capability — exactly one holder (Person xor Organization)
// ---------------------------------------------------------------------------

pub fn check_capability_exactly_one_holder(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    for c in table(ds, "capabilities") {
        let has_person = is_identity(field(c, "holder_person"));
        let has_org = is_identity(field(c, "holder_org"));
        if has_person == has_org {
            violations.push(format!(
                "CAPABILITY_EXACTLY_ONE_HOLDER: {} has holder_person={} holder_org={}",
                py_str(field(c, "id").unwrap_or(&Value::Null)),
                py_repr(field(c, "holder_person").unwrap_or(&Value::Null)),
                py_repr(field(c, "holder_org").unwrap_or(&Value::Null)),
            ));
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 3: WorkOrder — `done` requires a linked Receipt or Evidence
// ---------------------------------------------------------------------------

pub fn check_workorder_done_requires_proof(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let mut proven: HashSet<String> = HashSet::new();
    for r in table(ds, "receipts") {
        // Wave92: null subject "proved" a work order with no id.
        if let Some(subject) = field(r, "subject_work_order").filter(|v| !v.is_null()) {
            proven.insert(vkey(subject));
        }
    }
    for e in table(ds, "evidence") {
        // Wave92: disproven evidence counted as proof of done.
        // Wave163: unknown/missing/invalid verdicts did too —
        // only proven evidence proves a done work order.
        if field(e, "verdict") != Some(&Value::String("proven".into())) {
            continue;
        }
        if let Some(subject) = field(e, "supports_work_order").filter(|v| !v.is_null()) {
            proven.insert(vkey(subject));
        }
    }
    for w in table(ds, "work_orders") {
        if field(w, "state") == Some(&Value::String("done".into()))
            && !proven.contains(&vkey(field(w, "id").unwrap_or(&Value::Null)))
        {
            violations.push(format!(
                "WORKORDER_DONE_REQUIRES_PROOF: {} is done with no linked Receipt or Evidence",
                py_str(field(w, "id").unwrap_or(&Value::Null)),
            ));
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 4: Evidence — ternary verdict only, and at least one source
// ---------------------------------------------------------------------------

const TERNARY_VERDICTS: [&str; 3] = ["proven", "disproven", "unknown"];

pub fn check_evidence_ternary_and_sourced(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    for e in table(ds, "evidence") {
        let verdict = field(e, "verdict").unwrap_or(&Value::Null);
        let ok = matches!(verdict, Value::String(s) if TERNARY_VERDICTS.contains(&s.as_str()));
        if !ok {
            violations.push(format!(
                "EVIDENCE_TERNARY_VERDICT: {} verdict={} not in ['disproven', 'proven', 'unknown']",
                py_str(field(e, "id").unwrap_or(&Value::Null)),
                py_repr(verdict),
            ));
        }
        let sourced = ["artifact", "observation", "external_uri"]
            .iter()
            .any(|f| is_identity(field(e, f)));
        if !sourced {
            violations.push(format!(
                "EVIDENCE_REQUIRES_SOURCE: {} has no artifact, observation, or external_uri",
                py_str(field(e, "id").unwrap_or(&Value::Null)),
            ));
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 5: Reservation — exactly one target and exactly one holder
// ---------------------------------------------------------------------------

pub fn check_reservation_exactly_one_target_and_holder(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let targets = ["target_place", "target_event", "target_resource"];
    let holders = ["holder_person", "holder_org"];
    for r in table(ds, "reservations") {
        let n_targets = targets.iter().filter(|f| is_identity(field(r, f))).count();
        let n_holders = holders.iter().filter(|f| is_identity(field(r, f))).count();
        if n_targets != 1 {
            violations.push(format!(
                "RESERVATION_EXACTLY_ONE_TARGET: {} sets {} targets",
                py_str(field(r, "id").unwrap_or(&Value::Null)),
                n_targets,
            ));
        }
        if n_holders != 1 {
            violations.push(format!(
                "RESERVATION_EXACTLY_ONE_HOLDER: {} sets {} holders",
                py_str(field(r, "id").unwrap_or(&Value::Null)),
                n_holders,
            ));
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 6: Relationship collapse check (schema section 17, FK wins).
// A Relationship edge whose (kind, from_type, to_type) is also expressed
// by a structural foreign key is classified EXACT_RESTATEMENT /
// ANNOTATED_RESTATEMENT / DIRECTION_MISMATCH / CONTRADICTION; only
// CONTRADICTION is a contract violation. Set-membership, O(F + R).
// ---------------------------------------------------------------------------

/// (kind, from_type, to_type) -> (dataset key, structural field, source label)
const STRUCTURAL: [(&str, &str, &str, &str, &str, &str); 10] = [
    (
        "depends_on",
        "WorkOrder",
        "WorkOrder",
        "work_orders",
        "depends_on",
        "WorkOrder.depends_on[]",
    ),
    (
        "part_of",
        "Place",
        "Place",
        "places",
        "parent_place",
        "Place.parent_place",
    ),
    (
        "located_at",
        "Organization",
        "Place",
        "organizations",
        "home_place",
        "Organization.home_place",
    ),
    (
        "located_at",
        "Resource",
        "Place",
        "resources",
        "home_place",
        "Resource.home_place",
    ),
    (
        "supersedes",
        "Artifact",
        "Artifact",
        "artifacts",
        "supersedes",
        "Artifact.supersedes",
    ),
    (
        "prev_receipt",
        "Receipt",
        "Receipt",
        "receipts",
        "prev_receipt",
        "Receipt.prev_receipt",
    ),
    (
        "member_of",
        "Membership",
        "Organization",
        "memberships",
        "organization",
        "Membership.organization",
    ),
    (
        "belongs_to",
        "Membership",
        "Person",
        "memberships",
        "person",
        "Membership.person",
    ),
    (
        "belongs_to",
        "WorkOrder",
        "Project",
        "work_orders",
        "project",
        "WorkOrder.project",
    ),
    (
        "belongs_to",
        "Message",
        "Conversation",
        "messages",
        "conversation",
        "Message.conversation",
    ),
];

const SYMMETRIC_KINDS: [&str; 1] = ["partner_of"];

fn structural_lookup(kind: &str, from_type: &str, to_type: &str) -> Option<&'static str> {
    STRUCTURAL
        .iter()
        .find(|(k, f, t, _, _, _)| *k == kind && *f == from_type && *t == to_type)
        .map(|e| e.5)
}

fn is_named_exception(rel: &Value) -> bool {
    if field(rel, "kind") != Some(&Value::String("supersedes".into())) {
        return false;
    }
    let ft = py_str(field(rel, "from_type").unwrap_or(&Value::Null));
    let tt = py_str(field(rel, "to_type").unwrap_or(&Value::Null));
    (ft == "Evidence" && tt == "Evidence") || ft == "Claim" || tt == "Claim"
}

fn structural_links(ds: &Value) -> HashSet<(String, String, String)> {
    let mut links = HashSet::new();
    for (kind, _ft, _tt, table_key, field_name, _src) in STRUCTURAL.iter() {
        for record in table(ds, table_key) {
            let value = match field(record, field_name) {
                None | Some(Value::Null) => continue,
                Some(v) => v,
            };
            let targets: Vec<&Value> = match value {
                Value::Array(a) => a.iter().collect(),
                v => vec![v],
            };
            for target in targets {
                links.insert((
                    vkey(field(record, "id").unwrap_or(&Value::Null)),
                    kind.to_string(),
                    vkey(target),
                ));
            }
        }
    }
    links
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CollapseRow {
    pub rel_id: Value,
    pub category: String,
    pub structural_source: Option<String>,
    pub action: String,
}

pub fn collapse_report(ds: &Value) -> Vec<CollapseRow> {
    let links = structural_links(ds);
    let mut rows = Vec::new();
    for rel in table(ds, "relationships") {
        let rel_id = field(rel, "id").cloned().unwrap_or(Value::Null);
        let kind = py_str(field(rel, "kind").unwrap_or(&Value::Null));
        let ft = py_str(field(rel, "from_type").unwrap_or(&Value::Null));
        let tt = py_str(field(rel, "to_type").unwrap_or(&Value::Null));
        let has_triple = structural_lookup(&kind, &ft, &tt).is_some();
        let has_rtriple = structural_lookup(&kind, &tt, &ft).is_some();
        let source = if has_triple {
            structural_lookup(&kind, &ft, &tt)
        } else if has_rtriple {
            structural_lookup(&kind, &tt, &ft)
        } else {
            None
        };
        let key = (
            vkey(field(rel, "from_id").unwrap_or(&Value::Null)),
            kind.clone(),
            vkey(field(rel, "to_id").unwrap_or(&Value::Null)),
        );
        let rkey = (
            vkey(field(rel, "to_id").unwrap_or(&Value::Null)),
            kind.clone(),
            vkey(field(rel, "from_id").unwrap_or(&Value::Null)),
        );

        if is_named_exception(rel) || (!has_triple && !has_rtriple) {
            rows.push(CollapseRow {
                rel_id,
                category: "NO_STRUCTURAL_COUNTERPART".into(),
                structural_source: None,
                action: "KEEP".into(),
            });
            continue;
        }

        let symmetric = SYMMETRIC_KINDS.contains(&kind.as_str());
        if links.contains(&key) || (symmetric && links.contains(&rkey)) {
            let note = match field(rel, "note") {
                Some(v) if py_truthy(v) => py_str(v),
                _ => String::new(),
            };
            let note = note.trim().to_string();
            let has_history = match field(rel, "status_history") {
                Some(Value::Array(h)) => h.iter().any(|s| s != &Value::String("active".into())),
                _ => false,
            };
            let (category, action) = if field(rel, "status") == Some(&Value::String("ended".into()))
            {
                let category = if !note.is_empty() || has_history {
                    "ANNOTATED_RESTATEMENT"
                } else {
                    "EXACT_RESTATEMENT"
                };
                (category, "KEEP") // ended: never collapsed retroactively
            } else if note.is_empty() && !has_history {
                ("EXACT_RESTATEMENT", "DELETE_EDGE")
            } else {
                ("ANNOTATED_RESTATEMENT", "DEMOTE_TO_ANNOTATION")
            };
            rows.push(CollapseRow {
                rel_id,
                category: category.into(),
                structural_source: source.map(|s| s.to_string()),
                action: action.into(),
            });
            continue;
        }

        if links.contains(&rkey) && !symmetric {
            rows.push(CollapseRow {
                rel_id,
                category: "DIRECTION_MISMATCH".into(),
                structural_source: source.map(|s| s.to_string()),
                action: "FLAG_FOR_REVIEW".into(),
            });
            continue;
        }

        rows.push(CollapseRow {
            rel_id,
            category: "CONTRADICTION".into(),
            structural_source: source.map(|s| s.to_string()),
            action: "REJECT_PER_FK_WINS".into(),
        });
    }
    rows
}

pub fn check_relationship_collapse(ds: &Value) -> Vec<String> {
    collapse_report(ds)
        .iter()
        .filter(|r| r.category == "CONTRADICTION")
        .map(|r| {
            format!(
                "RELATIONSHIP_STRUCTURAL_CONTRADICTION: {} asserts a link that {} does not hold (FK wins)",
                py_str(&r.rel_id),
                r.structural_source.as_deref().unwrap_or(""),
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Check 7: Graph acyclicity — WorkOrder depends_on AND Place tree.
// One generic cycle detector, ported line-for-line from the Python
// reference's iterative DFS so the reported cycle path is identical.
// ---------------------------------------------------------------------------

fn find_cycle(
    edges: &[(String, Vec<String>)],
    display: &HashMap<String, String>,
) -> Option<Vec<String>> {
    // Wave92: linear find+clone per node was quadratic, and duplicate
    // node records' edges beyond the first were never searched.
    let mut succ_map: HashMap<&str, Vec<&str>> = HashMap::new();
    for (k, succs) in edges {
        let entry = succ_map.entry(k.as_str()).or_default();
        for succ in succs {
            if !entry.contains(&succ.as_str()) {
                entry.push(succ.as_str());
            }
        }
    }
    const WHITE: u8 = 0;
    const GREY: u8 = 1;
    const BLACK: u8 = 2;
    let mut colour: HashMap<&str, u8> = succ_map.keys().map(|k| (*k, WHITE)).collect();
    for (root, _) in edges {
        if colour[root.as_str()] != WHITE {
            continue;
        }
        let mut stack: Vec<(&str, usize)> = vec![(root.as_str(), 0)];
        let mut path: Vec<&str> = vec![root.as_str()];
        colour.insert(root.as_str(), GREY);
        while let Some((node, _)) = stack.last().copied() {
            let succs: &[&str] = succ_map.get(node).map(|v| v.as_slice()).unwrap_or(&[]);
            let mut advanced = false;
            loop {
                let idx = stack.last().map(|(_, i)| *i).unwrap_or(0);
                if idx >= succs.len() {
                    break;
                }
                stack.last_mut().expect("stack non-empty").1 = idx + 1;
                let nxt = succs[idx];
                if !colour.contains_key(nxt) {
                    continue; // dangling ref: not this check's problem
                }
                if colour[nxt] == GREY {
                    let start = path
                        .iter()
                        .position(|p| *p == nxt)
                        .expect("grey node on path");
                    let mut cycle: Vec<String> =
                        path[start..].iter().map(|k| display[*k].clone()).collect();
                    cycle.push(display[nxt].clone());
                    return Some(cycle);
                }
                if colour[nxt] == WHITE {
                    colour.insert(nxt, GREY);
                    stack.push((nxt, 0));
                    path.push(nxt);
                    advanced = true;
                    break;
                }
            }
            if !advanced {
                colour.insert(node, BLACK);
                stack.pop();
                path.pop();
            }
        }
    }
    None
}

pub fn check_graph_acyclicity(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let mut display: HashMap<String, String> = HashMap::new();
    let key_of = |v: &Value, display: &mut HashMap<String, String>| -> String {
        let k = vkey(v);
        display.entry(k.clone()).or_insert_with(|| py_str(v));
        k
    };
    let mut wo_edges: Vec<(String, Vec<String>)> = Vec::new();
    for w in table(ds, "work_orders") {
        let id = key_of(field(w, "id").unwrap_or(&Value::Null), &mut display);
        // Wave127: mistyped depends_on (bare string) was silently
        // treated as no dependencies, hiding cycles.
        let deps = match field(w, "depends_on") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) => a.iter().map(|d| key_of(d, &mut display)).collect(),
            Some(_) => {
                violations.push(format!(
                    "DATASET_MALFORMED: work_order {} depends_on must be array",
                    bounded(&py_str(field(w, "id").unwrap_or(&Value::Null)))
                ));
                Vec::new()
            }
        };
        wo_edges.push((id, deps));
    }
    if let Some(cycle) = find_cycle(&wo_edges, &display) {
        violations.push(format!(
            "WORKORDER_DEPENDS_ON_CYCLE: depends_on cycle {}",
            cycle.join(" -> ")
        ));
    }
    let mut place_edges: Vec<(String, Vec<String>)> = Vec::new();
    for p in table(ds, "places") {
        let id = key_of(field(p, "id").unwrap_or(&Value::Null), &mut display);
        // Wave127: mistyped parent_place (array/object/number) was
        // silently treated as a parent id or ignored.
        let parents = match field(p, "parent_place") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::String(v)) if !v.is_empty() => {
                vec![key_of(&Value::String(v.clone()), &mut display)]
            }
            Some(Value::String(_)) => Vec::new(),
            Some(_) => {
                violations.push(format!(
                    "DATASET_MALFORMED: place {} parent_place must be string or null",
                    bounded(&py_str(field(p, "id").unwrap_or(&Value::Null)))
                ));
                Vec::new()
            }
        };
        place_edges.push((id, parents));
    }
    if let Some(cycle) = find_cycle(&place_edges, &display) {
        violations.push(format!(
            "PLACE_PARENT_PLACE_CYCLE: parent_place cycle {}",
            cycle.join(" -> ")
        ));
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 8: Organization last-owner protection (schema section 2)
// ---------------------------------------------------------------------------

pub fn check_organization_last_owner(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let mut active_owners: HashMap<String, usize> = HashMap::new();
    for m in table(ds, "memberships") {
        if field(m, "role") == Some(&Value::String("owner".into()))
            && field(m, "status") == Some(&Value::String("active".into()))
            && is_identity(field(m, "person"))
            && is_identity(field(m, "organization"))
        {
            *active_owners
                .entry(vkey(field(m, "organization").unwrap_or(&Value::Null)))
                .or_insert(0) += 1;
        }
    }
    for o in table(ds, "organizations") {
        if field(o, "status") != Some(&Value::String("active".into())) {
            continue;
        }
        let count = active_owners
            .get(&vkey(field(o, "id").unwrap_or(&Value::Null)))
            .copied()
            .unwrap_or(0);
        if count < 1 {
            violations.push(format!(
                "ORGANIZATION_NO_ACTIVE_OWNER: {} is active but has no active owner Membership (last-owner protection)",
                py_str(field(o, "id").unwrap_or(&Value::Null)),
            ));
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 9: Resource overbooking (schema section 11). Sweep-line over
// Schedule windows; windows half-open [starts_at, ends_at) — ends sort
// before starts at the same instant.
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Dt {
    epoch_micros: i128,
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    min: u32,
    sec: u32,
    micros: u32,
    offset_secs: Option<i64>,
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_dt(value: &Value) -> Option<Dt> {
    // Wave92: separators were ignored, invalid dates/times/offsets
    // (2026-02-31, +99:99, +0530 as 530h) parsed into instants, and
    // every 'Z' anywhere was replaced.
    let s = match value {
        Value::String(s) => s.as_str(),
        _ => return None,
    };
    let bytes = s.as_bytes();
    if bytes.len() < 19
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !(bytes[10] == b'T' || bytes[10] == b' ')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    let num = |a: usize, b: usize| -> Option<i64> {
        let part = s.get(a..b)?;
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    };
    let year = num(0, 4)?;
    let month = num(5, 7)? as u32;
    let day = num(8, 10)? as u32;
    let hour = num(11, 13)? as u32;
    let min = num(14, 16)? as u32;
    let sec = num(17, 19)? as u32;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if year < 1 || day < 1 || day > days_in_month || hour >= 24 || min >= 60 || sec >= 60 {
        return None;
    }
    let mut rest = &s[19..];
    let mut micros: u32 = 0;
    if let Some(r) = rest.strip_prefix('.') {
        let digits: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return None;
        }
        let mut frac = digits.clone();
        frac.truncate(6);
        while frac.len() < 6 {
            frac.push('0');
        }
        micros = frac.parse().ok()?;
        rest = &r[digits.len()..];
    }
    let offset_secs: Option<i64> = if rest.is_empty() {
        None
    } else if rest == "Z" {
        Some(0)
    } else {
        let sign = match rest.as_bytes()[0] {
            b'+' => 1i64,
            b'-' => -1i64,
            _ => return None,
        };
        let parts: Vec<&str> = rest[1..].split(':').collect();
        if parts.len() > 3
            || parts
                .iter()
                .any(|p| p.len() != 2 || !p.bytes().all(|c| c.is_ascii_digit()))
        {
            return None;
        }
        let oh: i64 = parts[0].parse().ok()?;
        let om: i64 = if parts.len() > 1 {
            parts[1].parse().ok()?
        } else {
            0
        };
        let os: i64 = if parts.len() > 2 {
            parts[2].parse().ok()?
        } else {
            0
        };
        if oh > 23 || om >= 60 || os >= 60 {
            return None;
        }
        Some(sign * (oh * 3600 + om * 60 + os))
    };
    let days = days_from_civil(year, month, day);
    let local = days * 86400 + hour as i64 * 3600 + min as i64 * 60 + sec as i64;
    let epoch_secs = local - offset_secs.unwrap_or(0);
    Some(Dt {
        epoch_micros: epoch_secs as i128 * 1_000_000 + micros as i128,
        year,
        month,
        day,
        hour,
        min,
        sec,
        micros,
        offset_secs,
    })
}

impl Dt {
    /// Python `datetime.isoformat()` for the shapes the corpus produces.
    fn isoformat(&self) -> String {
        let mut out = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.min, self.sec
        );
        if self.micros != 0 {
            out.push_str(&format!(".{:06}", self.micros));
        }
        if let Some(off) = self.offset_secs {
            let sign = if off < 0 { "-" } else { "+" };
            let a = off.abs();
            out.push_str(&format!("{}{:02}:{:02}", sign, a / 3600, (a % 3600) / 60));
            if a % 60 != 0 {
                out.push_str(&format!(":{:02}", a % 60));
            }
        }
        out
    }
}

pub fn check_resource_overbooking(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let mut schedules: HashMap<String, &Value> = HashMap::new();
    for s in table(ds, "schedules") {
        // Wave92: duplicate ids silently overwrote.
        let key = vkey(field(s, "id").unwrap_or(&Value::Null));
        if schedules.insert(key, s).is_some() {
            violations.push(format!(
                "DATASET_MALFORMED: duplicate schedule id {}",
                bounded(&py_str(field(s, "id").unwrap_or(&Value::Null)))
            ));
        }
    }
    // Wave127: integral floats (2.0) are JSON Schema integers and
    // u64 quantities overflow i64; both were called malformed and
    // the overbooking check was skipped.
    fn nonneg_int(v: &Value) -> Option<i128> {
        if let Some(i) = v.as_i64() {
            return (i >= 0).then_some(i as i128);
        }
        if let Some(u) = v.as_u64() {
            return Some(u as i128);
        }
        match v.as_f64() {
            Some(f) if f.is_finite() && f.fract() == 0.0 && f >= 0.0 && f < 1e36 => Some(f as i128),
            _ => None,
        }
    }
    let mut quantities: HashMap<String, Option<i128>> = HashMap::new();
    for r in table(ds, "resources") {
        // Wave92: float/negative quantity silently skipped the check.
        let quantity = match field(r, "quantity") {
            None | Some(Value::Null) => None,
            Some(q) => match nonneg_int(q) {
                Some(n) => Some(n),
                None => {
                    violations.push(format!(
                        "RESOURCE_QUANTITY_MALFORMED: {} quantity={} must be a non-negative integer",
                        bounded(&py_str(field(r, "id").unwrap_or(&Value::Null))),
                        bounded(&py_repr(q))
                    ));
                    None
                }
            },
        };
        let key = vkey(field(r, "id").unwrap_or(&Value::Null));
        if quantities.insert(key, quantity).is_some() {
            violations.push(format!(
                "DATASET_MALFORMED: duplicate resource id {}",
                bounded(&py_str(field(r, "id").unwrap_or(&Value::Null)))
            ));
        }
    }
    let mut malformed_windows: HashSet<String> = HashSet::new();
    // Insertion-ordered grouping, mirroring the Python dict.
    let mut by_resource: Vec<(String, Vec<(Dt, Dt, i128)>)> = Vec::new();
    for r in table(ds, "reservations") {
        if field(r, "status") != Some(&Value::String("confirmed".into())) {
            continue;
        }
        let target = match field(r, "target_resource") {
            Some(t) if py_truthy(t) => t,
            _ => continue,
        };
        let tkey = vkey(target);
        if !quantities.contains_key(&tkey) {
            continue;
        }
        let sched = match schedules.get(&vkey(field(r, "schedule").unwrap_or(&Value::Null))) {
            Some(s) => *s,
            None => continue, // window unknown from this dataset
        };
        let start = parse_dt(field(sched, "starts_at").unwrap_or(&Value::Null));
        let end = parse_dt(field(sched, "ends_at").unwrap_or(&Value::Null));
        let (start, end) = match (start, end) {
            (Some(a), Some(b)) if b.epoch_micros > a.epoch_micros => (a, b),
            _ => {
                // Wave92: invalid/inverted windows silently ignored.
                let sid = vkey(field(sched, "id").unwrap_or(&Value::Null));
                if malformed_windows.insert(sid) {
                    violations.push(format!(
                        "SCHEDULE_WINDOW_MALFORMED: {} window is invalid or inverted",
                        bounded(&py_str(field(sched, "id").unwrap_or(&Value::Null)))
                    ));
                }
                continue;
            }
        };
        // Wave92: negative party_size masked overbooking; mistyped
        // party_size silently became 1.
        let size = match field(r, "party_size") {
            None | Some(Value::Null) => 1,
            Some(v) => match nonneg_int(v).filter(|n| *n > 0) {
                Some(n) => n,
                None => {
                    violations.push(format!(
                        "RESERVATION_PARTY_SIZE_MALFORMED: {} party_size={} must be a positive integer",
                        bounded(&py_str(field(r, "id").unwrap_or(&Value::Null))),
                        bounded(&py_repr(v))
                    ));
                    continue;
                }
            },
        };
        match by_resource.iter_mut().find(|(k, _)| *k == tkey) {
            Some((_, wins)) => wins.push((start, end, size)),
            None => by_resource.push((tkey, vec![(start, end, size)])),
        }
    }
    for (resource_key, windows) in &by_resource {
        let quantity = match quantities.get(resource_key) {
            Some(Some(q)) => *q,
            _ => continue,
        };
        // (instant, kind, size, when) — kind 0 = end, 1 = start.
        let mut events: Vec<(i128, u8, i128, Dt)> = Vec::new();
        for (start, end, size) in windows {
            events.push((start.epoch_micros, 1, *size, start.clone()));
            events.push((end.epoch_micros, 0, *size, end.clone()));
        }
        events.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        let mut running: i128 = 0;
        for (_, kind, size, when) in &events {
            running += if *kind == 1 { *size } else { -*size };
            if *kind == 1 && running > quantity {
                violations.push(format!(
                    "RESOURCE_OVERBOOKED: {} has {} confirmed units at {} exceeding quantity {}",
                    py_str(&serde_json::from_str(resource_key).unwrap_or(Value::Null)),
                    running,
                    when.isoformat(),
                    quantity,
                ));
                break;
            }
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Check 10: Receipt Ed25519 signature verification + chain.
// Spec: slot2e-receipt-serialization-spec.md sections 1-6.
//   signing_input(R) = "cute-city/receipt/v1" || 0x00 ||
//                      canonical_json(all section 19 fields except signature)
//   signature        = pure Ed25519 (RFC 8032), lowercase hex
//   receipt_digest   = SHA-256(signing_input), lowercase hex
// Verification is dalek `verify_strict` per spec section 6. Key
// resolution for `issued_by` is out of scope: keys come from the
// dataset's `receipt_keys` map; no key = fail closed.
// ---------------------------------------------------------------------------

pub const RECEIPT_DOMAIN_TAG: &[u8] = b"cute-city/receipt/v1\x00";
pub const RECEIPT_SIGNING_FIELDS: [&str; 9] = [
    "id",
    "kind",
    "subject_work_order",
    "subject_project",
    "subject_artifact",
    "issued_by",
    "issued_at",
    "detail",
    "prev_receipt",
];
const RECEIPT_OPTIONAL_FIELDS: [&str; 4] = [
    "subject_work_order",
    "subject_project",
    "subject_artifact",
    "prev_receipt",
];

pub fn receipt_signing_object(r: &Value) -> Value {
    let mut obj = Map::new();
    for f in RECEIPT_SIGNING_FIELDS {
        obj.insert(f.to_string(), field(r, f).cloned().unwrap_or(Value::Null));
    }
    Value::Object(obj)
}

pub fn receipt_signing_input(r: &Value) -> Vec<u8> {
    let mut out = RECEIPT_DOMAIN_TAG.to_vec();
    out.extend_from_slice(canonical_json(&receipt_signing_object(r)).as_bytes());
    out
}

pub fn receipt_digest(r: &Value) -> String {
    hex::encode(Sha256::digest(&receipt_signing_input(r)))
}

pub fn receipt_chain_digest(chain: &[Value]) -> String {
    // Wave59: empty chain panicked. It is defined as sha256 of the
    // empty input instead.
    let mut it = chain.iter();
    let Some(first) = it.next() else {
        return hex::encode(Sha256::digest(b""));
    };
    let mut d = receipt_digest(first);
    for r in it {
        let joined = format!("{}{}", d, receipt_digest(r));
        d = hex::encode(Sha256::digest(joined.as_bytes()));
    }
    d
}

/// Manual match for ^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{6}Z$
/// (ASCII digits; the Python reference's `\d` also admits non-ASCII
/// decimal digits — see the port report's divergence notes).
fn issued_at_is_canonical(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 27 {
        return false;
    }
    let digit = |i: usize| b[i].is_ascii_digit();
    (0..4).all(&digit)
        && b[4] == b'-'
        && (5..7).all(&digit)
        && b[7] == b'-'
        && (8..10).all(&digit)
        && b[10] == b'T'
        && (11..13).all(&digit)
        && b[13] == b':'
        && (14..16).all(&digit)
        && b[16] == b':'
        && (17..19).all(&digit)
        && b[19] == b'.'
        && (20..26).all(&digit)
        && b[26] == b'Z'
        && {
            // Wave29: shape alone admitted 2026-99-99T99:99:99; the date
            // and time must also be real (leap years included).
            let num = |a: usize, z: usize| {
                s[a..z]
                    .bytes()
                    .fold(0u32, |acc, c| acc * 10 + u32::from(c - b'0'))
            };
            let (year, month, day) = (num(0, 4), num(5, 7), num(8, 10));
            let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
            let days = match month {
                1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
                4 | 6 | 9 | 11 => 30,
                2 if leap => 29,
                2 => 28,
                _ => 0,
            };
            year >= 1
                && days > 0
                && day >= 1
                && day <= days
                && num(11, 13) < 24
                && num(14, 16) < 60
                && num(17, 19) < 60
        }
}

fn hex_decode_strict(s: &str) -> Option<Vec<u8>> {
    // Wave92: whitespace-padded/uppercase key hex was leniently
    // accepted as key material; spec form is lowercase hex.
    if !s.len().is_multiple_of(2)
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    {
        return None;
    }
    hex::decode(s).ok()
}

fn ed25519_verify_strict(pub_bytes: &[u8], sig: &[u8], msg: &[u8]) -> bool {
    use ed25519_dalek::{Signature, VerifyingKey};
    if pub_bytes.len() != 32 || sig.len() != 64 {
        return false;
    }
    let mut pk = [0u8; 32];
    pk.copy_from_slice(pub_bytes);
    let vk = match VerifyingKey::from_bytes(&pk) {
        Ok(k) => k,
        Err(_) => return false,
    };
    let mut sb = [0u8; 64];
    sb.copy_from_slice(sig);
    let signature = Signature::from_bytes(&sb);
    vk.verify_strict(msg, &signature).is_ok()
}

pub fn check_receipt_signatures(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    // Issuer -> key bytes (None = unusable key material, fail closed).
    // Insertion order preserved, mirroring the Python dict.
    let mut keys: Vec<(String, Option<Vec<u8>>)> = Vec::new();
    if let Some(Value::Object(map)) = ds.get("receipt_keys") {
        for (issuer, pub_hex) in map {
            let decoded = match pub_hex {
                Value::String(h) => hex_decode_strict(h),
                _ => None,
            };
            keys.push((issuer.clone(), decoded));
        }
    }
    let key_for = |issuer: &str| -> Option<&Option<Vec<u8>>> {
        keys.iter().find(|(k, _)| k == issuer).map(|(_, v)| v)
    };
    let signed: Vec<&Value> = table(ds, "receipts")
        .iter()
        .filter(|r| matches!(r, Value::Object(o) if o.contains_key("signature")))
        .collect();
    // Wave92: duplicate signed receipt ids collapsed in chain maps.
    {
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut reported: HashSet<String> = HashSet::new();
        for r in &signed {
            let key = vkey(field(r, "id").unwrap_or(&Value::Null));
            if !seen_ids.insert(key.clone()) && reported.insert(key) {
                violations.push(format!(
                    "RECEIPT_DUPLICATE_ID: {} appears more than once",
                    bounded(&py_str(field(r, "id").unwrap_or(&Value::Null)))
                ));
            }
        }
    }

    for r in &signed {
        let rid = py_str(field(r, "id").unwrap_or(&Value::Null));
        let missing: Vec<Value> = RECEIPT_SIGNING_FIELDS
            .iter()
            .filter(|f| field(r, f).is_none() && !RECEIPT_OPTIONAL_FIELDS.contains(f))
            .map(|f| Value::String(f.to_string()))
            .collect();
        if !missing.is_empty() {
            violations.push(format!(
                "RECEIPT_FIELD_MISSING: {} lacks required field(s) {}",
                rid,
                py_list_repr(&missing),
            ));
            continue;
        }
        let sig_hex = field(r, "signature").cloned().unwrap_or(Value::Null);
        let sig_ok = matches!(&sig_hex, Value::String(s) if s.len() == 128
            && s.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
        if !sig_ok {
            violations.push(format!(
                "RECEIPT_SIGNATURE_MALFORMED: {} signature is not 128 lowercase hex chars",
                rid,
            ));
            continue;
        }
        let sig_hex = match &sig_hex {
            Value::String(s) => s.clone(),
            _ => unreachable!(),
        };
        let issued_at = field(r, "issued_at").unwrap_or(&Value::Null);
        if !issued_at_is_canonical(&py_str(issued_at)) {
            violations.push(format!(
                "RECEIPT_ISSUED_AT_NONCANONICAL: {} issued_at={} is not YYYY-MM-DDTHH:MM:SS.ffffffZ",
                rid,
                py_repr(issued_at),
            ));
            continue;
        }
        let issued_by = field(r, "issued_by").unwrap_or(&Value::Null);
        let issuer_name = match issued_by {
            Value::String(s) => Some(s.clone()),
            _ => None,
        };
        let pub_bytes: Option<Vec<u8>> = match &issuer_name {
            Some(name) => match key_for(name) {
                Some(Some(b)) => Some(b.clone()),
                _ => None,
            },
            None => None,
        };
        let pub_bytes = match pub_bytes {
            Some(b) => b,
            None => {
                violations.push(format!(
                    "RECEIPT_KEY_UNRESOLVED: {} has no verifying key for issued_by={} (fail closed)",
                    rid,
                    py_repr(issued_by),
                ));
                continue;
            }
        };
        let msg = receipt_signing_input(r);
        let sig = hex::decode(&sig_hex).unwrap_or_default();
        if ed25519_verify_strict(&pub_bytes, &sig, &msg) {
            continue;
        }
        // Distinct diagnosis where the evidence supports it: the
        // signature is genuine but belongs to a different issuer's key.
        let wrong = keys.iter().find(|(iss, pk)| {
            Some(iss) != issuer_name.as_ref()
                && matches!(pk, Some(b) if ed25519_verify_strict(b, &sig, &msg))
        });
        match wrong {
            Some((iss, _)) => violations.push(format!(
                "RECEIPT_WRONG_KEY: {} signature verifies under the key of {}, not issued_by={}",
                rid,
                iss,
                py_repr(issued_by),
            )),
            None => violations.push(format!(
                "RECEIPT_SIGNATURE_INVALID: {} signature does not verify for issued_by={}",
                rid,
                py_repr(issued_by),
            )),
        }
    }

    violations.extend(check_receipt_chain(&signed));
    violations
}

fn check_receipt_chain(signed: &[&Value]) -> Vec<String> {
    let mut violations = Vec::new();
    let mut by_id: HashSet<String> = HashSet::new();
    for r in signed {
        by_id.insert(vkey(field(r, "id").unwrap_or(&Value::Null)));
    }
    // Insertion-ordered children map, mirroring the Python dict.
    // Wave59: indexed by prev key; the linear scans made chain
    // checking quadratic in the number of signed receipts.
    let mut children: Vec<(String, Vec<Value>)> = Vec::new();
    let mut child_index: HashMap<String, usize> = HashMap::new();
    let mut genesis: Vec<Value> = Vec::new();
    for r in signed {
        let prev = field(r, "prev_receipt").unwrap_or(&Value::Null);
        if prev.is_null() {
            genesis.push(field(r, "id").cloned().unwrap_or(Value::Null));
        } else if !by_id.contains(&vkey(prev)) {
            violations.push(format!(
                "RECEIPT_CHAIN_LINK_BROKEN: {} prev_receipt={} names no receipt in the dataset",
                py_str(field(r, "id").unwrap_or(&Value::Null)),
                py_repr(prev),
            ));
        } else {
            let pk = vkey(prev);
            match child_index.get(&pk) {
                Some(&i) => children[i]
                    .1
                    .push(field(r, "id").cloned().unwrap_or(Value::Null)),
                None => {
                    child_index.insert(pk.clone(), children.len());
                    children.push((pk, vec![field(r, "id").cloned().unwrap_or(Value::Null)]));
                }
            }
        }
    }
    for (prev_key, kids) in &children {
        if kids.len() > 1 {
            let mut sorted = kids.clone();
            sorted.sort_by(|a, b| py_str(a).cmp(&py_str(b)));
            let prev_display = py_str(&serde_json::from_str(prev_key).unwrap_or(Value::Null));
            violations.push(format!(
                "RECEIPT_CHAIN_LINK_BROKEN: receipts {} all claim prev_receipt={} (chain branches)",
                py_list_repr(&sorted),
                prev_display,
            ));
        }
    }
    // Wave127: multiple genesis receipts formed parallel chains
    // silently; a chain has exactly one genesis.
    if genesis.len() > 1 {
        violations.push(format!(
            "RECEIPT_CHAIN_LINK_BROKEN: {} genesis receipts (multiple chains); exactly one genesis expected",
            genesis.len()
        ));
    }
    let mut visited: HashSet<String> = HashSet::new();
    let mut stack: Vec<Value> = genesis.clone();
    while let Some(cur) = stack.pop() {
        let ck = vkey(&cur);
        if visited.contains(&ck) {
            continue;
        }
        visited.insert(ck.clone());
        if let Some(&i) = child_index.get(&ck) {
            stack.extend(children[i].1.iter().cloned());
        }
    }
    let unreachable: Vec<Value> = signed
        .iter()
        .filter(|r| !visited.contains(&vkey(field(r, "id").unwrap_or(&Value::Null))))
        .map(|r| field(r, "id").cloned().unwrap_or(Value::Null))
        .collect();
    if !unreachable.is_empty() {
        violations.push(format!(
            "RECEIPT_CHAIN_LINK_BROKEN: receipt(s) {} not reachable from a genesis receipt (cycle or orphaned link)",
            py_list_repr(&unreachable),
        ));
    }
    violations
}

// ---------------------------------------------------------------------------
// validate(): all 10 checks, in the reference implementation's order.
// ---------------------------------------------------------------------------

/// Wave29: present-but-mistyped dataset structure was silently treated as
/// empty tables, so malformed datasets validated clean. Shape violations
/// are reported first; absent tables keep their empty default.
const DATASET_TABLES: [&str; 13] = [
    "memberships",
    "capabilities",
    "work_orders",
    "receipts",
    "evidence",
    "reservations",
    "relationships",
    "places",
    "organizations",
    "resources",
    "artifacts",
    "messages",
    "schedules",
];

fn dataset_shape_violations(ds: &Value) -> Vec<String> {
    let mut violations = Vec::new();
    let Some(obj) = ds.as_object() else {
        // Wave163: name the actual shape.
        let shape = match ds {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        return vec![format!(
            "DATASET_MALFORMED: dataset must be object, got {shape}"
        )];
    };
    for key in DATASET_TABLES {
        if let Some(v) = obj.get(key) {
            match v.as_array() {
                Some(rows) => {
                    for (i, row) in rows.iter().enumerate() {
                        if !row.is_object() {
                            violations
                                .push(format!("DATASET_MALFORMED: {key}[{i}] must be object"));
                        }
                    }
                }
                None => violations.push(format!("DATASET_MALFORMED: {key} must be array")),
            }
        }
    }
    if let Some(v) = obj.get("receipt_keys") {
        if !v.is_object() {
            violations.push("DATASET_MALFORMED: receipt_keys must be object".to_string());
        }
    }
    // Wave59: unknown top-level keys (typo'd table names) were
    // silently ignored, so the dataset validated clean unchecked.
    for key in obj.keys() {
        if key != "receipt_keys" && !DATASET_TABLES.contains(&key.as_str()) {
            violations.push(format!("DATASET_MALFORMED: unknown table {}", bounded(key)));
        }
    }
    violations
}

pub fn validate(ds: &Value) -> Vec<String> {
    let mut violations = dataset_shape_violations(ds);
    violations.extend(check_membership_one_active_per_pair(ds));
    violations.extend(check_capability_exactly_one_holder(ds));
    violations.extend(check_workorder_done_requires_proof(ds));
    violations.extend(check_evidence_ternary_and_sourced(ds));
    violations.extend(check_reservation_exactly_one_target_and_holder(ds));
    violations.extend(check_relationship_collapse(ds));
    violations.extend(check_graph_acyclicity(ds));
    violations.extend(check_organization_last_owner(ds));
    violations.extend(check_resource_overbooking(ds));
    violations.extend(check_receipt_signatures(ds));
    sanitize_violations(violations)
}

pub mod organelle;
