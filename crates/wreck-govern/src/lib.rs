//! wreck-govern (codon `wg`): the deterministic merge authority.
//! propose / validate_change_id / classify / decide / canon_insert /
//! canon_get / canon_active / canon_to_policy. Proven, ReadOnly except
//! canon_insert. Seal key is explicit config via
//! `govern_organelle_with_key` (controlled custody, never defaulted);
//! legacy env constructor retained for wreck's own use.
//!
//! Vendored from wreck 821438d wreck-organelles (sovereignty build1b):
//! split from the combined wg/wp crate; shared helpers duplicated
//! verbatim from the original. Codon and ops unchanged.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use wreck_canon::{CanonRule, CanonStore};
use wreck_governor::{DecideOutcome, Governor};
use wreck_graph::{ChangeView, Policy};
use wreck_protocol::{ChangeClaim, Sha};

// ---------------------------------------------------------------------------
// shared helpers
// ---------------------------------------------------------------------------

fn shape_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn str_in(v: &Value, key: &str) -> Result<String, OrganelleError> {
    // Wave158: missing/null/mistyped distinct, naming shape; cap
    // counts characters as the error/schema state, not bytes.
    let s = match v.get(key) {
        None => return Err(rejected(format!("missing field {key:?}"))),
        Some(Value::Null) => {
            return Err(rejected(format!(
                "field {key:?} must be a string, got null"
            )))
        }
        Some(x) => x.as_str().ok_or_else(|| {
            rejected(format!(
                "field {key:?} must be a string, got {}",
                shape_of(x)
            ))
        })?,
    };
    if s.chars().count() > 100_000 {
        return Err(rejected(format!(
            "string field {key:?} exceeds 100000 chars"
        )));
    }
    Ok(s.to_string())
}

/// Wave27: optional fields keep their absent defaults, but a present
/// mistyped/oversized value is an error, never a silent default.
fn opt_merged(input: &Value) -> Result<HashSet<String>, OrganelleError> {
    match input.get("merged") {
        None => Ok(HashSet::new()),
        Some(v) => {
            let arr = v.as_array().ok_or_else(|| {
                rejected(format!(
                    "merged must be an array of strings, got {}",
                    shape_of(v)
                ))
            })?;
            if arr.len() > 100_000 {
                return Err(rejected("merged exceeds 100000 entries".to_string()));
            }
            let mut out = HashSet::new();
            for e in arr {
                let s = e
                    .as_str()
                    .ok_or_else(|| rejected("merged must be an array of strings".to_string()))?;
                // Wave57: padded/blank/duplicate entries would silently
                // never match a change_id (or dedupe away) — refuse.
                if !canonical_id(s) {
                    return Err(rejected(
                        "merged entries must be canonical change ids".to_string(),
                    ));
                }
                if !out.insert(s.to_string()) {
                    return Err(rejected("merged entries must not duplicate".to_string()));
                }
            }
            Ok(out)
        }
    }
}

fn opt_in_flight(input: &Value) -> Result<Vec<ChangeView>, OrganelleError> {
    match input.get("in_flight") {
        None => Ok(Vec::new()),
        Some(v) => {
            let arr = v.as_array().ok_or_else(|| {
                rejected(format!("in_flight must be an array, got {}", shape_of(v)))
            })?;
            if arr.len() > 10_000 {
                return Err(rejected("in_flight exceeds 10000 entries".to_string()));
            }
            check_budget(v, "in_flight")?;
            for v in arr {
                check_fields(v, VIEW_FIELDS, "in_flight view")?;
            }
            serde_json::from_value(v.clone()).map_err(|e| {
                rejected(format!(
                    "in_flight deserialize: {}",
                    bounded(&e.to_string())
                ))
            })
        }
    }
}

/// Wave89: `ts` seals verdicts; "banana" is not a timestamp.
fn real_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
    {
        return false;
    }
    let num = |a: usize, z: usize| -> Option<u32> {
        if s[a..z].bytes().all(|c| c.is_ascii_digit()) {
            s[a..z].parse().ok()
        } else {
            None
        }
    };
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(sec)) = (
        num(0, 4),
        num(5, 7),
        num(8, 10),
        num(11, 13),
        num(14, 16),
        num(17, 19),
    ) else {
        return false;
    };
    if y == 0 || !(1..=12).contains(&mo) || d == 0 || h > 23 || mi > 59 || sec > 59 {
        return false;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let dim = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if d > dim[(mo - 1) as usize] {
        return false;
    }
    let mut rest = &s[19..];
    if let Some(r) = rest.strip_prefix('.') {
        let digits = r.bytes().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return false;
        }
        rest = &r[digits..];
    }
    if rest == "Z" {
        return true;
    }
    let rb = rest.as_bytes();
    rb.len() == 6
        && (rb[0] == b'+' || rb[0] == b'-')
        && rb[3] == b':'
        && rest[1..3].bytes().all(|c| c.is_ascii_digit())
        && rest[4..6].bytes().all(|c| c.is_ascii_digit())
        && rest[1..3].parse::<u32>().is_ok_and(|v| v <= 23)
        && rest[4..6].parse::<u32>().is_ok_and(|v| v <= 59)
}

fn opt_ts(input: &Value) -> Result<String, OrganelleError> {
    match input.get("ts") {
        None => Ok(String::new()),
        Some(v) => {
            let s = v
                .as_str()
                .ok_or_else(|| rejected(format!("ts must be a string, got {}", shape_of(v))))?;
            if s.len() > 128
                || s.trim() != s
                || s.trim().is_empty()
                || s.chars().any(|c| c.is_control())
                || !real_timestamp(s)
            {
                return Err(rejected(
                    "ts must be a real RFC3339 timestamp, <=128 chars".to_string(),
                ));
            }
            Ok(s.to_string())
        }
    }
}

fn failed(s: String) -> OrganelleError {
    OrganelleError::failed(s)
}

/// Wave123: bad caller input is `rejected`, not organelle failure.
fn rejected(s: String) -> OrganelleError {
    OrganelleError::new("rejected", s)
}

fn invisible(c: char) -> bool {
    // Wave158: extended invisible set.
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}

/// Wave89: bounded/masked error echo.
fn bounded(s: &str) -> String {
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

/// Wave89: nested inputs are budgeted (nodes/string-bytes/depth,
/// counted iteratively) BEFORE any whole-value clone/deserialize —
/// a 200k-entry view or 5MB rule statement must not be cloned whole
/// only to be rejected downstream.
fn check_budget(v: &Value, what: &str) -> Result<(), OrganelleError> {
    let mut nodes = 0usize;
    let mut string_bytes = 0usize;
    let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
    while let Some((cur, depth)) = stack.pop() {
        nodes += 1;
        if nodes > 100_000 || depth > 128 {
            return Err(rejected(format!(
                "{what} exceeds budget (100000 nodes / depth 128)"
            )));
        }
        match cur {
            Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(m) => {
                for (k, x) in m {
                    string_bytes += k.len();
                    stack.push((x, depth + 1));
                }
            }
            Value::String(s) => string_bytes += s.len(),
            _ => {}
        }
        if string_bytes > 1_000_000 {
            return Err(rejected(format!(
                "{what} exceeds budget (1000000 string bytes)"
            )));
        }
    }
    Ok(())
}

fn contract(op: &str, description: &str, schema: Value) -> Contract {
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: schema,
        // Wave158: read-only ops declare it per-contract.
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    }
}

fn contract_gated(
    op: &str,
    description: &str,
    schema: Value,
    class: MutationClass,
    cap: &str,
) -> Contract {
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: schema,
        mutation_class: Some(class),
        required_capability: Some(cap.to_string()),
    }
}

fn obj_schema(props: Value, required: &[&str]) -> Value {
    serde_json::json!({ "type": "object", "properties": props, "required": required,
        "additionalProperties": false })
}

/// Wave57: unknown/typo'd fields are refused per op (direct handle
/// bypasses the host schema gate; a typo'd optional field must not
/// silently fall back to its absent default). Nested claim/view/policy
/// objects are closed at their top level too.
fn check_fields(input: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = input.as_object().ok_or_else(|| {
        rejected(format!(
            "{what} input must be an object, got {}",
            shape_of(input)
        ))
    })?;
    for k in obj.keys() {
        if !allowed.contains(&k.as_str()) {
            return Err(rejected(format!(
                "unknown field {:?} in {what} input",
                bounded(k)
            )));
        }
    }
    Ok(())
}

const VIEW_FIELDS: &[&str] = &[
    "change_id",
    "files",
    "symbols",
    "invariants",
    "contracts",
    "dependencies",
    "skipped",
    "blob_provenance",
];
const CLAIM_FIELDS: &[&str] = &[
    "change_id",
    "agent_id",
    "task_id",
    "base",
    "head",
    "intent",
    "scope",
    "claims",
    "evidence",
    "dependencies",
    "status",
];

fn canonical_id(s: &str) -> bool {
    // Wave89: invisible padding (BOM/ZWSP/word-joiner) bypassed the
    // trim/control checks and made distinct identities.
    !s.is_empty() && s.chars().count() <= 256 && s.trim() == s && !s.chars().any(invisible)
}

fn to_json<T: serde::Serialize>(t: &T) -> Result<Value, OrganelleError> {
    serde_json::to_value(t).map_err(|e| failed(format!("serialize: {e}")))
}

fn from_json<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, OrganelleError> {
    check_budget(v, "nested input")?;
    serde_json::from_value(v.clone())
        .map_err(|e| rejected(format!("deserialize: {}", bounded(&e.to_string()))))
}

fn manifest_base(
    name: &str,
    codon: &str,
    version: &str,
    description: &str,
    contracts: Vec<Contract>,
    valence: Valence,
    transports: Vec<Transport>,
) -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: name.to_string(),
        codon: codon.to_string(),
        version: version.to_string(),
        description: description.to_string(),
        contracts,
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: valence,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports,
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

// ---------------------------------------------------------------------------
// wreck-govern (wg)
// ---------------------------------------------------------------------------

/// Wave89: nested claim/view/policy/rule schemas were bare
/// `{"type":"object"}` — the declared contract said nothing about
/// the fields the handler actually closes over.
fn view_schema() -> Value {
    obj_schema(
        serde_json::json!({
            "change_id": {"type": "string", "maxLength": 256},
            "files": {"type": "array", "maxItems": 100000, "items": {"type": "object"}},
            "symbols": {"type": "array", "maxItems": 100000, "items": {"type": "string", "maxLength": 4096}},
            "invariants": {"type": "array", "maxItems": 100000, "items": {"type": "string", "maxLength": 4096}},
            "contracts": {"type": "array", "maxItems": 100000, "items": {"type": "string", "maxLength": 256}},
            "dependencies": {"type": "array", "maxItems": 100000, "items": {"type": "string", "maxLength": 256}},
            "skipped": {"type": "array", "maxItems": 100000, "items": {"type": "object"}},
            "blob_provenance": {"type": "array", "maxItems": 100000, "items": {"type": "object"}}
        }),
        &[
            "change_id",
            "files",
            "symbols",
            "invariants",
            "contracts",
            "dependencies",
        ],
    )
}
fn claim_schema() -> Value {
    obj_schema(
        serde_json::json!({
            "change_id": {"type": "string", "maxLength": 256}, "agent_id": {"type": "string", "maxLength": 256},
            "task_id": {"type": "string", "maxLength": 256}, "base": {"type": "string", "maxLength": 256},
            "head": {"type": "string", "maxLength": 256}, "intent": {"type": "string", "maxLength": 4096},
            "scope": {"type": "array", "maxItems": 100000, "items": {"type": "object"}},
            "claims": {"type": "array", "maxItems": 100000, "items": {"type": "object"}},
            "evidence": {"type": "array", "maxItems": 100000, "items": {"type": "object"}},
            "dependencies": {"type": "array", "maxItems": 100000, "items": {"type": "string", "maxLength": 256}},
            "status": {"type": "string", "maxLength": 256}
        }),
        &[
            "change_id",
            "agent_id",
            "task_id",
            "base",
            "head",
            "intent",
            "scope",
            "claims",
            "evidence",
            "dependencies",
            "status",
        ],
    )
}
fn policy_schema() -> Value {
    obj_schema(
        serde_json::json!({"rules": {"type": "array", "maxItems": 1000, "items": obj_schema(
            serde_json::json!({
                "id": {"type": "string", "maxLength": 256}, "forbidden_contract": {"type": "string", "maxLength": 256},
                "reason": {"type": "string", "maxLength": 100000},
                "file_patterns": {"type": "array", "maxItems": 1000, "items": {"type": "string", "maxLength": 4096}}
            }),
            &["id", "forbidden_contract", "reason"],
        )}}),
        &["rules"],
    )
}
fn rule_schema() -> Value {
    obj_schema(
        serde_json::json!({
            "id": {"type": "string", "maxLength": 256},
            "statement": {"type": "string", "maxLength": 100000},
            "authority": {"type": "string", "maxLength": 100000},
            "created": {"type": "string", "maxLength": 10},
            "supersedes": {"maxLength": 256},
            "forbids_contract": {"maxLength": 256},
            "contract_file_patterns": {"type": "array", "maxItems": 1000, "items": {"type": "string", "maxLength": 4096}}
        }),
        &["id", "statement", "authority", "created"],
    )
}

fn wg_manifest() -> OrganelleManifest {
    manifest_base(
        "wreck-govern", "wg", "0.1.0",
        "deterministic merge authority: change claims, policy classification, sealed verdicts, canon rules; strict fields (missing/null/mistyped named), extended-invisible identities rejected, echoes masked",
        vec![
            contract("propose", "propose a change claim (PROPOSED; intent <=4096 bytes)",
                obj_schema(serde_json::json!({"change_id": {"type": "string", "maxLength": 256}, "agent_id": {"type": "string", "maxLength": 256}, "task_id": {"type": "string", "maxLength": 256}, "base": {"type": "string", "maxLength": 256}, "head": {"type": "string", "maxLength": 256}, "intent": {"type": "string", "maxLength": 4096}}), &["change_id", "agent_id", "task_id", "base", "head", "intent"])),
            contract("validate_change_id", "validate a change_id at the boundary",
                obj_schema(serde_json::json!({"id": {"type": "string", "maxLength": 256}}), &["id"])),
            contract("classify", "classify conflicts between two change views under a policy",
                obj_schema(serde_json::json!({"a": view_schema(), "b": view_schema(), "merged": {"type": "array", "maxItems": 100000, "items": {"type": "string", "maxLength": 256}}, "policy": policy_schema()}), &["a", "b", "policy"])),
            contract("decide", "run the deterministic governor: claim + view -> sealed verdict (accept_pending carries verdict_token, required by wp.workspace_merge)",
                obj_schema(serde_json::json!({"claim": claim_schema(), "view": view_schema(), "in_flight": {"type": "array", "maxItems": 10000, "items": view_schema()}, "merged": {"type": "array", "maxItems": 100000, "items": {"type": "string", "maxLength": 256}}, "ts": {"type": "string", "maxLength": 128}}), &["claim", "view"])),
            contract_gated("canon_insert", "insert a canon rule (append-only; supersession via supersedes)",
                obj_schema(serde_json::json!({"rule": rule_schema()}), &["rule"]),
                MutationClass::Write, "wg.canon.write"),
            contract("canon_get", "resolve a canon rule by id",
                obj_schema(serde_json::json!({"id": {"type": "string", "maxLength": 256}}), &["id"])),
            contract("canon_active", "all active (non-superseded) canon rules",
                obj_schema(serde_json::json!({}), &[])),
            contract("canon_to_policy", "compile the canon store to a governor Policy",
                obj_schema(serde_json::json!({}), &[])),
        ],
        Valence::Proven,
        Transport::all().to_vec(),
    )
}

fn seal_key() -> Result<Vec<u8>, OrganelleError> {
    let hex = std::env::var("WRECK_SEAL_KEY")
        .map_err(|_| failed("WRECK_SEAL_KEY env not set (64 hex chars)".to_string()))?;
    if hex.len() != 64 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(failed("WRECK_SEAL_KEY must be 64 hex chars".to_string()));
    }
    (0..32)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).map_err(|e| failed(e.to_string())))
        .collect()
}

pub struct GovernOrganelle {
    manifest: OrganelleManifest,
    canon: Mutex<CanonStore>,
    seal_key: Vec<u8>,
}

pub fn govern_organelle() -> Result<Arc<dyn Organelle>, OrganelleError> {
    Ok(Arc::new(GovernOrganelle {
        manifest: wg_manifest(),
        canon: Mutex::new(CanonStore::new()),
        seal_key: seal_key()?,
    }))
}

/// Gated constructor for production composition (sovereignty build 1):
/// the seal key arrives as explicit config from controlled custody
/// (env `WRECK_SEAL_KEY` parsed by the composition env parser), never
/// read from process env here, never defaulted. Composition refuses
/// Full36 without it — fail-closed, no silent unsealed governor.
pub fn govern_organelle_with_key(key: [u8; 32]) -> Arc<dyn Organelle> {
    Arc::new(GovernOrganelle {
        manifest: wg_manifest(),
        canon: Mutex::new(CanonStore::new()),
        seal_key: key.to_vec(),
    })
}

impl Organelle for GovernOrganelle {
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
        match op {
            "propose" => {
                check_fields(
                    &input,
                    &["change_id", "agent_id", "task_id", "base", "head", "intent"],
                    "propose",
                )?;
                // Wave57: padded identities are non-canonical; blank
                // intent records no reason for the change.
                if !canonical_id(&str_in(&input, "agent_id")?)
                    || !canonical_id(&str_in(&input, "task_id")?)
                {
                    return Err(rejected(
                        "agent_id and task_id must be canonical ids".to_string(),
                    ));
                }
                let intent = str_in(&input, "intent")?;
                if intent.trim().is_empty() || intent.chars().any(invisible) {
                    return Err(rejected(
                        "intent must be non-blank, no controls/bidi".to_string(),
                    ));
                }
                let claim = ChangeClaim::propose(
                    &str_in(&input, "change_id")?,
                    &str_in(&input, "agent_id")?,
                    &str_in(&input, "task_id")?,
                    Sha::new(&str_in(&input, "base")?).map_err(rejected)?,
                    Sha::new(&str_in(&input, "head")?).map_err(rejected)?,
                    &str_in(&input, "intent")?,
                )
                .map_err(rejected)?;
                to_json(&claim)
            }
            "validate_change_id" => {
                check_fields(&input, &["id"], "validate_change_id")?;
                ChangeClaim::validate_change_id(&str_in(&input, "id")?).map_err(rejected)?;
                Ok(serde_json::json!({"valid": true}))
            }
            "classify" => {
                check_fields(&input, &["a", "b", "merged", "policy"], "classify")?;
                for k in ["a", "b"] {
                    if let Some(v) = input.get(k) {
                        check_fields(v, VIEW_FIELDS, "classify view")?;
                    }
                }
                if let Some(p) = input.get("policy") {
                    check_fields(p, &["rules"], "classify policy")?;
                    if let Some(rules) = p.get("rules").and_then(|r| r.as_array()) {
                        for r in rules {
                            check_fields(
                                r,
                                &["id", "forbidden_contract", "reason", "file_patterns"],
                                "policy rule",
                            )?;
                        }
                    }
                }
                // Wave123: policy rules validated — blank/bidi ids,
                // control reasons, matcher-impossible patterns, and
                // duplicate rule ids were silently classified under.
                if let Some(rules) = input
                    .get("policy")
                    .and_then(|p| p.get("rules"))
                    .and_then(|r| r.as_array())
                {
                    if rules.len() > 1000 {
                        return Err(rejected("policy rules exceed 1000".to_string()));
                    }
                    let mut seen_ids = HashSet::new();
                    for r in rules {
                        let id = r.get("id").and_then(|v| v.as_str()).unwrap_or("");
                        let forbids = r
                            .get("forbidden_contract")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let reason = r.get("reason").and_then(|v| v.as_str()).unwrap_or("");
                        if !canonical_id(id)
                            || !canonical_id(forbids)
                            || reason.trim().is_empty()
                            || reason.chars().count() > 100_000
                            || reason.chars().any(invisible)
                            || !seen_ids.insert(id.to_string())
                        {
                            return Err(rejected(
                                "policy rules need canonical id/forbidden_contract, clean reason, unique ids"
                                    .to_string(),
                            ));
                        }
                        if let Some(pats) = r.get("file_patterns") {
                            let arr = pats.as_array().ok_or_else(|| {
                                rejected("file_patterns must be an array".to_string())
                            })?;
                            if arr.len() > 1000
                                || arr.iter().any(|p| {
                                    let Some(p) = p.as_str() else { return true };
                                    let body = p.strip_suffix('*').unwrap_or(p);
                                    // Wave158: "src/*" bounded prefix
                                    // (see wreck-canon pattern_shape).
                                    let core = body.strip_suffix('/').unwrap_or(body);
                                    p.chars().count() > 4096
                                        || core.is_empty()
                                        || body.contains('*')
                                        || body.contains('\\')
                                        || body.starts_with('/')
                                        || (body.ends_with('/') && !p.ends_with("/*"))
                                        || core
                                            .split('/')
                                            .any(|s| s.is_empty() || s == "." || s == "..")
                                        || p.chars().any(invisible)
                                })
                            {
                                return Err(rejected(
                                    "file_patterns must be <=1000 relative exact/trailing-* patterns"
                                        .to_string(),
                                ));
                            }
                        }
                    }
                }
                // Wave89: scalar optionals validated before nested
                // deserialization, so mistyped merged is not masked
                // by a malformed view/policy.
                let merged = opt_merged(&input)?;
                let a: ChangeView = from_json(
                    input
                        .get("a")
                        .ok_or_else(|| rejected("missing a".to_string()))?,
                )?;
                let b: ChangeView = from_json(
                    input
                        .get("b")
                        .ok_or_else(|| rejected("missing b".to_string()))?,
                )?;
                let policy: Policy = from_json(
                    input
                        .get("policy")
                        .ok_or_else(|| rejected("missing policy".to_string()))?,
                )?;
                let conflicts = wreck_graph::classify(&a, &b, &merged, &policy);
                to_json(&conflicts)
            }
            "decide" => {
                check_fields(
                    &input,
                    &["claim", "view", "in_flight", "merged", "ts"],
                    "decide",
                )?;
                if let Some(c) = input.get("claim") {
                    check_fields(c, CLAIM_FIELDS, "decide claim")?;
                }
                if let Some(v) = input.get("view") {
                    check_fields(v, VIEW_FIELDS, "decide view")?;
                }
                // Wave89: ts/merged scalars first (see classify).
                let ts = opt_ts(&input)?;
                let merged = opt_merged(&input)?;
                let in_flight = opt_in_flight(&input)?;
                let mut claim: ChangeClaim = from_json(
                    input
                        .get("claim")
                        .ok_or_else(|| rejected("missing claim".to_string()))?,
                )?;
                let view: ChangeView = from_json(
                    input
                        .get("view")
                        .ok_or_else(|| rejected("missing view".to_string()))?,
                )?;
                // Wave123: an all-zero seal key is public knowledge;
                // tokens sealed under it are forgeable by anyone.
                if self.seal_key.iter().all(|b| *b == 0) {
                    return Err(failed(
                        "seal key must not be all zero (controlled custody)".to_string(),
                    ));
                }
                let policy = self
                    .canon
                    .lock()
                    .map_err(|_| failed("canon lock poisoned".to_string()))?
                    .to_policy();
                let mut gov = Governor::new(policy, self.seal_key.clone(), "wreck-govern");
                match gov
                    .decide(&mut claim, &view, &in_flight, &merged, &ts)
                    .map_err(failed)?
                {
                    DecideOutcome::AcceptPending { draft } => {
                        // Wave123: a sealed accept token needs a real
                        // timestamp; empty ts sealed timeless tokens.
                        if ts.is_empty() {
                            return Err(rejected(
                                "ts is required when decide accepts (sealed verdict token)"
                                    .to_string(),
                            ));
                        }
                        // Q3: the accept draft is UNSEALED (sealing
                        // normally happens post-merge in
                        // complete_merge), so wp had nothing
                        // unforgeable to check and merged on a raw
                        // claim. Seal a pre-merge copy as the verdict
                        // token: wp.workspace_merge requires it,
                        // verifies the envelope under the shared seal
                        // key, binds change_id/base/head, and consumes
                        // it single-use. `record` stays the unsealed
                        // draft for complete_merge-shaped consumers.
                        let mut token = draft.clone();
                        token
                            .seal(&self.seal_key, "wreck-govern", &ts)
                            .map_err(failed)?;
                        token.verify_receipt_with(&self.seal_key).map_err(failed)?;
                        Ok(serde_json::json!({
                            "outcome": "accept_pending",
                            "record": to_json(&draft)?,
                            "verdict_token": to_json(&token)?,
                        }))
                    }
                    DecideOutcome::Decided(rec) => {
                        Ok(serde_json::json!({"outcome": "decided", "record": to_json(&rec)?}))
                    }
                }
            }
            "canon_insert" => {
                check_fields(&input, &["rule"], "canon_insert")?;
                let rule: CanonRule = from_json(
                    input
                        .get("rule")
                        .ok_or_else(|| rejected("missing rule".to_string()))?,
                )?;
                let id = rule.id.clone();
                self.canon
                    .lock()
                    .map_err(|_| failed("canon lock poisoned".to_string()))?
                    .try_insert(rule)
                    .map_err(rejected)?;
                Ok(serde_json::json!({"inserted": id}))
            }
            "canon_get" => {
                check_fields(&input, &["id"], "canon_get")?;
                // Wave57: a padded id silently resolving to found:false
                // hides a caller bug; refuse non-canonical ids.
                if !canonical_id(&str_in(&input, "id")?) {
                    return Err(rejected("id must be a canonical rule id".to_string()));
                }
                let g = self
                    .canon
                    .lock()
                    .map_err(|_| failed("canon lock poisoned".to_string()))?;
                match g.get(&str_in(&input, "id")?) {
                    Some(r) => Ok(serde_json::json!({"found": true, "rule": to_json(r)?})),
                    None => Ok(serde_json::json!({"found": false})),
                }
            }
            "canon_active" => {
                check_fields(&input, &[], "canon_active")?;
                let g = self
                    .canon
                    .lock()
                    .map_err(|_| failed("canon lock poisoned".to_string()))?;
                to_json(&g.active())
            }
            "canon_to_policy" => {
                check_fields(&input, &[], "canon_to_policy")?;
                let g = self
                    .canon
                    .lock()
                    .map_err(|_| failed("canon lock poisoned".to_string()))?;
                to_json(&g.to_policy())
            }
            _ => Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;
    use organelle_manifest::validate_manifest_json;

    fn caps() -> Vec<String> {
        vec!["wg.canon.write".to_string()]
    }

    #[test]
    fn static_manifest_validates_and_matches_rust() {
        let txt = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/wreck-govern.manifest.json"
        ))
        .expect("manifest file reads");
        let v: Value = serde_json::from_str(&txt).expect("manifest JSON parses");
        let m = validate_manifest_json(&v).expect("static manifest must validate");
        assert_eq!(m.name, "wreck-govern");
        assert_eq!(m.codon, "wg");
        assert_eq!(serde_json::to_value(wg_manifest()).unwrap(), v);
    }

    #[test]
    fn govern_registers_and_decides_with_receipts() {
        let host = Host::new();
        host.register(govern_organelle_with_key([0xab; 32]))
            .expect("register");
        let ctx = CallContext::new("wg-test", caps());
        let sha = "a".repeat(40);

        // propose a claim through the real protocol constructor
        let claim = host
            .call(
                &ctx,
                "wg",
                "propose",
                serde_json::json!({
                    "change_id": "chg-1", "agent_id": "agent-9", "task_id": "t-1",
                    "base": sha, "head": sha, "intent": "test the organelle",
                }),
            )
            .expect("propose");
        assert_eq!(claim.output["change_id"], "chg-1");
        assert_eq!(claim.output["status"], "PROPOSED");

        // boundary validation rejects traversal
        assert!(host
            .call(
                &ctx,
                "wg",
                "validate_change_id",
                serde_json::json!({"id": "../../x"})
            )
            .is_err());

        // canon rule roundtrip through the real store
        host.call(
            &ctx,
            "wg",
            "canon_insert",
            serde_json::json!({"rule": {
            "id": "R-1", "statement": "no merges on Fridays", "authority": "test",
            "created": "2026-10-10", "supersedes": null,
            "forbids_contract": null, "contract_file_patterns": []}}),
        )
        .expect("canon_insert");
        let g = host
            .call(&ctx, "wg", "canon_get", serde_json::json!({"id": "R-1"}))
            .expect("canon_get");
        assert_eq!(g.output["found"], true);

        // decide runs the real governor; empty view + no evidence -> decided (rejected)
        let view = serde_json::json!({"change_id": "chg-1", "files": [], "symbols": [], "invariants": [], "contracts": [], "dependencies": []});
        let d = host.call(&ctx, "wg", "decide", serde_json::json!({
            "claim": claim.output, "view": view, "in_flight": [], "merged": [], "ts": "2026-10-10T00:00:00Z",
        })).expect("decide");
        assert_eq!(d.output["outcome"], "decided");
        assert_eq!(d.output["record"]["change_id"], "chg-1");

        let n = host.verify_chain().expect("receipt chain must verify");
        assert!(n >= 6, "expected >=6 receipts, got {n}");
    }

    #[test]
    fn decide_accept_pending_carries_sealed_verdict_token() {
        // Q3: wp.workspace_merge requires this token; it must be a
        // sealed Accept DecisionRecord bound to the claim, verifiable
        // under the seal key, while `record` stays the unsealed draft.
        let host = Host::new();
        host.register(govern_organelle_with_key([0xab; 32]))
            .unwrap();
        let ctx = CallContext::new("wg-q3", caps());
        let base = "a".repeat(40);
        let head = "b".repeat(40);
        let claim = serde_json::json!({
            "change_id": "chg-9", "agent_id": "agent-9", "task_id": "t-1",
            "base": base, "head": head, "intent": "test",
            "scope": [{"kind": "file", "path": "a.txt"}],
            "claims": [{"id": "C1", "statement": "safe", "kind": "preserves_api"}],
            "evidence": [{"id": "C1-E1", "kind": "test",
                          "reference": "C1: ran", "digest": "sha256:abc"}],
            "dependencies": [], "status": "PROPOSED",
        });
        let view = serde_json::json!({
            "change_id": "chg-9",
            "files": [{"path": "a.txt", "added": [[1, 2]], "removed": []}],
            "symbols": [], "invariants": [], "contracts": [], "dependencies": [],
        });
        let d = host
            .call(
                &ctx,
                "wg",
                "decide",
                serde_json::json!({
                    "claim": claim, "view": view, "in_flight": [], "merged": [],
                    "ts": "2026-12-26T00:00:00Z",
                }),
            )
            .expect("decide");
        assert_eq!(d.output["outcome"], "accept_pending", "{}", d.output);
        let token: wreck_protocol::DecisionRecord =
            serde_json::from_value(d.output["verdict_token"].clone()).unwrap();
        assert_eq!(token.verdict, wreck_protocol::Verdict::Accept);
        assert_eq!(token.change_id, "chg-9");
        assert_eq!(token.base.as_str(), base);
        assert_eq!(token.head.as_str(), head);
        assert!(token.merge.is_none());
        token
            .verify_receipt_with(&[0xab; 32])
            .expect("token seals verify");
        assert!(token.verify_receipt_with(&[0xcd; 32]).is_err());
        // Draft record remains unsealed for complete_merge consumers.
        assert_eq!(d.output["record"]["receipt"], serde_json::json!({}));
    }
}
