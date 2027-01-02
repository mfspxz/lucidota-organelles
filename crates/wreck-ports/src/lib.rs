//! wreck-ports (codon `wp`): substrate execution ports. Local git
//! workspaces (init/fork/commit/diff/merge) + capability-token custody.
//! Candidate, Write-gated. Workspaces are temp dirs owned by the
//! organelle (declared ephemeral).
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
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use wreck_adapters::local::{LocalGit, LocalMergePort};
use wreck_adapters::token_custodian::{Adjudication, MintedToken, Minter, TokenCustodian};
use wreck_governor::MergePort;
use wreck_protocol::{ChangeClaim, DecisionRecord, ScopeItem, Sha, Verdict};

// ---------------------------------------------------------------------------
// shared helpers
// ---------------------------------------------------------------------------

/// Wave162: JSON shape name for missing/null/mistyped distinction.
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
fn str_in(v: &Value, key: &str) -> Result<String, OrganelleError> {
    str_in_capped(v, key, 1, 256)
}

/// Wave28: name-like fields were unbounded and empty names accepted.
/// Wave92: schema maxLength counts characters; handler counted bytes,
/// rejecting schema-valid multibyte names/content.
fn str_in_capped(v: &Value, key: &str, min: usize, max: usize) -> Result<String, OrganelleError> {
    // Wave127: missing and mistyped were one message.
    let s = match v.get(key) {
        None => {
            return Err(OrganelleError::failed(format!(
                "missing string field {key:?}"
            )))
        }
        Some(x) => x.as_str().ok_or_else(|| {
            OrganelleError::failed(format!(
                "mistyped string field {key:?}: must be string, got {}",
                shape(x)
            ))
        })?,
    };
    let n = s.chars().count();
    if n < min || n > max {
        return Err(failed(format!(
            "field {key:?} length must be {min}..={max} chars"
        )));
    }
    Ok(s.to_string())
}

/// Wave92: format/bidi/separator chars are not char::is_control.
fn is_format_char(c: char) -> bool {
    // Wave127: extended invisible set (variation selectors, tag
    // chars, Hangul fillers, grapheme joiner, braille blank, ...).
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
/// Wave92: op/field/name echoes were unbounded with control/bidi.
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_format_char(c) {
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
fn canonical_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.trim() == s
        && s.chars().count() <= max
        && !s.chars().any(|c| c.is_control() || is_format_char(c))
}

const MAX_FILES: usize = 1000;
const MAX_FILE_BYTES: usize = 1_000_000;
const MAX_TOTAL_FILE_BYTES: usize = 10_000_000;
const MAX_WORKSPACES: usize = 64;
const MAX_FORKS: usize = 256;

/// A workspace-relative file path that cannot escape the repo: no
/// absolute paths, no `.`/`..` segments, no `.git`, no backslashes.
fn valid_rel_path(path: &str) -> bool {
    // Wave59: nested .git segments were accepted (git silently drops
    // nested-repo contents on add), as were control/non-ASCII bytes
    // (git diff --name-only quoting then breaks measured-path
    // matching) and space-padded segments.
    !path.is_empty()
        && path.len() <= 4096
        && path.is_ascii()
        && !path.chars().any(char::is_control)
        && !path.starts_with('/')
        && !path.ends_with('/')
        && !path.contains('\\')
        // Wave162: Windows-hostile segment chars (ADS colon, pipe,
        // wildcard, quote) and trailing-dot aliases broke checkout.
        && !path.chars().any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        && path.split('/').all(|seg| {
            !seg.is_empty()
                && seg != "."
                && seg != ".."
                && !seg.eq_ignore_ascii_case(".git")
                && !seg.ends_with('.')
                && seg.trim() == seg
        })
}

/// Wave59: canonical identity names (workspace, repo, change_id):
/// non-blank, unpadded, no control chars. Internal spaces preserved.
fn canonical_name(v: &Value, key: &str) -> Result<String, OrganelleError> {
    let s = str_in(v, key)?;
    if !canonical_text(&s, 256) {
        return Err(failed(format!("field {key:?} must be canonical")));
    }
    Ok(s)
}

/// Wave59: unknown/typo'd top-level fields were silently ignored.
fn check_fields(v: &Value, allowed: &[&str]) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| failed(format!("input must be object, got {}", shape(v))))?;
    for (k, val) in obj {
        if !allowed.contains(&k.as_str()) {
            return Err(failed(format!(
                "unknown field \"{}\" (value: {})",
                bounded(k),
                shape(val)
            )));
        }
    }
    Ok(())
}

fn valid_fork_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name != "HEAD"
        && !name.starts_with(['-', '.'])
        && !name.ends_with('.')
        && !name.contains("..")
        && !name.ends_with(".lock")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Wave92: scope values were never validated (traversal paths, padded
/// ids, duplicates reached the diff view / merge claim).
fn validate_scope(scope: &[ScopeItem]) -> Result<(), OrganelleError> {
    if scope.len() > 1000 {
        return Err(failed("scope capped at 1000 items".to_string()));
    }
    let mut seen = std::collections::HashSet::new();
    for item in scope {
        let (kind, value) = match item {
            ScopeItem::File { path } => ("file", path),
            ScopeItem::Symbol { name } => ("symbol", name),
            ScopeItem::Contract { id } => ("contract", id),
        };
        let ok = if kind == "file" {
            valid_rel_path(value)
        } else {
            canonical_text(value, 256)
        };
        if !ok {
            return Err(failed(format!(
                "scope {kind} value invalid: {:?}",
                bounded(value)
            )));
        }
        if !seen.insert((kind, value.clone())) {
            return Err(failed(format!(
                "scope duplicate {kind} {:?}",
                bounded(value)
            )));
        }
    }
    Ok(())
}

fn failed(s: String) -> OrganelleError {
    OrganelleError::failed(s)
}

fn contract(op: &str, description: &str, schema: Value) -> Contract {
    Contract {
        op: op.to_string(),
        description: description.to_string(),
        input_schema: schema,
        // Wave92: explicit ReadOnly; None inherited the Write
        // authority and failed manifest validation (capability gate).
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
    serde_json::json!({ "type": "object", "additionalProperties": false,
                        "properties": props, "required": required })
}

fn name_schema() -> Value {
    serde_json::json!({"type": "string", "minLength": 1, "maxLength": 256})
}

fn file_list_schema() -> Value {
    serde_json::json!({
        "type": "array", "minItems": 1, "maxItems": 1000,
        "items": {"type": "object", "additionalProperties": false, "properties": {
            "path": {"type": "string", "minLength": 1, "maxLength": 4096},
            "content": {"type": "string", "maxLength": 1000000}},
            "required": ["path", "content"]}
    })
}

/// Wave127: scope/claim/verdict_token schemas were untyped objects;
/// the host gate accepted any shape and the handler was the only check.
fn scope_item_schema() -> Value {
    serde_json::json!({
        "type": "object", "additionalProperties": false, "required": ["kind"],
        "properties": {
            "kind": {"enum": ["file", "symbol", "contract"]},
            "path": {"type": "string", "minLength": 1, "maxLength": 4096},
            "name": {"type": "string", "minLength": 1, "maxLength": 256},
            "id": {"type": "string", "minLength": 1, "maxLength": 256}}})
}

fn claim_schema() -> Value {
    serde_json::json!({
        "type": "object", "additionalProperties": false,
        "required": ["change_id", "agent_id", "task_id", "base", "head", "intent",
                     "scope", "claims", "evidence", "dependencies", "status"],
        "properties": {
            "change_id": name_schema(), "agent_id": name_schema(),
            "task_id": name_schema(),
            "base": {"type": "string", "minLength": 1, "maxLength": 256},
            "head": {"type": "string", "minLength": 1, "maxLength": 256},
            "intent": {"type": "string", "minLength": 1, "maxLength": 4096},
            "scope": {"type": "array", "maxItems": 1000, "items": scope_item_schema()},
            "claims": {"type": "array", "maxItems": 1000, "items": {"type": "object"}},
            "evidence": {"type": "array", "maxItems": 1000, "items": {"type": "object"}},
            "dependencies": {"type": "array", "maxItems": 1000, "items": name_schema()},
            "status": {"enum": ["PROPOSED", "OBSERVED", "CHECKED", "PROVEN",
                                "ELIGIBLE", "MERGED", "REJECTED"]}}})
}

fn verdict_token_schema() -> Value {
    serde_json::json!({
        "type": "object", "additionalProperties": false,
        "required": ["change_id", "verdict", "base", "head", "canon", "contracts",
                     "claims_checked", "proofs", "tests", "conflicts", "policy",
                     "decision_hash", "parent_decision", "receipt"],
        "properties": {
            "change_id": name_schema(), "verdict": {},
            "base": {"type": "string", "minLength": 1, "maxLength": 256},
            "head": {"type": "string", "minLength": 1, "maxLength": 256},
            "canon": {"type": "array", "maxItems": 10000, "items": {"type": "string"}},
            "contracts": {"type": "array", "maxItems": 10000, "items": {"type": "string"}},
            "claims_checked": {"type": "integer", "minimum": 0},
            "proofs": {"type": "integer", "minimum": 0},
            "tests": {"type": "integer", "minimum": 0},
            "conflicts": {"type": "array", "maxItems": 10000, "items": {"type": "object"}},
            "policy": {"type": "object"},
            "decision_hash": {"type": "string", "minLength": 1, "maxLength": 256},
            "parent_decision": {"type": "string", "maxLength": 256},
            "merge": {},
            "provenance": {"type": "array", "maxItems": 10000, "items": {"type": "object"}},
            "receipt": {"type": "object"}}})
}

fn parse_files(v: &Value) -> Result<Vec<(String, String)>, OrganelleError> {
    // Wave28: paths went straight into LocalGit joins — "../evil",
    // absolute and .git paths escaped the workspace; duplicates and
    // unbounded counts/sizes were accepted.
    let arr = match v.get("files") {
        None => return Err(failed("missing files array".to_string())),
        Some(x) => x.as_array().ok_or_else(|| {
            failed(format!(
                "mistyped files field: must be array, got {}",
                shape(x)
            ))
        })?,
    };
    if arr.is_empty() || arr.len() > MAX_FILES {
        return Err(failed(format!("files must be 1..={MAX_FILES} entries")));
    }
    let mut seen = std::collections::HashSet::new();
    let mut total = 0usize;
    let mut out = Vec::with_capacity(arr.len());
    for f in arr {
        // Wave59: extra file fields (e.g. mode) were silently dropped.
        check_fields(f, &["path", "content"])?;
        let path = str_in_capped(f, "path", 1, 4096)?;
        let content = str_in_capped(f, "content", 0, MAX_FILE_BYTES)?;
        if !valid_rel_path(&path) {
            return Err(failed(format!("invalid file path {:?}", bounded(&path))));
        }
        // Wave92: case-insensitive duplicates collide on checkout.
        if !seen.insert(path.to_ascii_lowercase()) {
            return Err(failed(format!("duplicate file path {:?}", bounded(&path))));
        }
        total += content.len();
        if total > MAX_TOTAL_FILE_BYTES {
            return Err(failed("files exceed total size cap".to_string()));
        }
        out.push((path, content));
    }
    Ok(out)
}

fn to_json<T: serde::Serialize>(t: &T) -> Result<Value, OrganelleError> {
    serde_json::to_value(t).map_err(|e| failed(format!("serialize: {e}")))
}

fn from_json<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, OrganelleError> {
    serde_json::from_value(v.clone()).map_err(|e| failed(format!("deserialize: {e}")))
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
            // Wave92: authority claimed ReadOnly over Write contracts.
            mutation_class: MutationClass::Write,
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
// wreck-ports (wp)
// ---------------------------------------------------------------------------

/// Production-quality ephemeral minter: CSPRNG token material from
/// /dev/urandom, TTL enforced by the custodian. No custom crypto — just
/// random bearer tokens with a revocation set.
struct EphemeralMinter;

fn urandom_hex(n: usize) -> Result<String, String> {
    use std::io::Read;
    let mut f = std::fs::File::open("/dev/urandom").map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

impl Minter for EphemeralMinter {
    fn mint(&self, _repo: &str, ttl_secs: u64) -> Result<MintedToken, String> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Ok(MintedToken {
            id: format!("ephem-{}", urandom_hex(8)?),
            plaintext: format!("wreck-{}", urandom_hex(16)?),
            expires_at_unix: now + ttl_secs,
        })
    }
    fn revoke(&self, _token_id: &str) -> Result<(), String> {
        Ok(())
    }
}

struct Workspace {
    _tmp: TempDir,
    git: LocalGit,
    base: Sha,
    forks: HashMap<String, PathBuf>,
    heads: HashMap<String, Sha>,
}

fn wp_manifest() -> OrganelleManifest {
    manifest_base(
        "wreck-ports",
        "wp",
        "0.1.0",
        "substrate execution ports: local git workspaces and capability-token custody; strict invisible/missing-null-mistyped handling",
        vec![
            contract_gated(
                "workspace_init",
                "init a local git workspace from files -> base SHA; strict invisible/missing-null-mistyped handling",
                obj_schema(
                    serde_json::json!({"ws": name_schema(), "files": file_list_schema()}),
                    &["ws", "files"],
                ),
                MutationClass::Write,
                "wp.workspace",
            ),
            contract_gated(
                "workspace_fork",
                "fork the baseline in a workspace; strict invisible/missing-null-mistyped handling",
                obj_schema(
                    serde_json::json!({"ws": name_schema(), "name": name_schema()}),
                    &["ws", "name"],
                ),
                MutationClass::Write,
                "wp.workspace",
            ),
            contract_gated(
                "workspace_commit",
                "commit files on a fork -> head SHA; strict invisible/missing-null-mistyped handling",
                obj_schema(
                    serde_json::json!({"ws": name_schema(), "fork": name_schema(), "message": {"type": "string", "minLength": 1, "maxLength": 4096}, "files": file_list_schema()}),
                    &["ws", "fork", "files", "message"],
                ),
                MutationClass::Write,
                "wp.workspace",
            ),
            contract(
                "workspace_diff",
                "build the ChangeView (base, head) for a fork; strict invisible/missing-null-mistyped handling",
                obj_schema(
                    serde_json::json!({"ws": name_schema(), "fork": name_schema(), "change_id": name_schema(), "scope": {"type": "array", "maxItems": 1000, "items": scope_item_schema()}}),
                    &["ws", "fork", "change_id"],
                ),
            ),
            contract_gated(
                "workspace_merge",
                "execute the merge port for a claim -> new SHA; requires sealed wg verdict_token (accept, bound to claim, single-use); strict invisible/missing-null-mistyped handling",
                obj_schema(
                    serde_json::json!({"ws": name_schema(), "claim": claim_schema(), "verdict_token": verdict_token_schema()}),
                    &["ws", "claim", "verdict_token"],
                ),
                MutationClass::Write,
                "wp.merge",
            ),
            contract_gated(
                "token_for",
                "mint (or return cached) short-lived token for a repo; strict invisible/missing-null-mistyped handling",
                obj_schema(serde_json::json!({"repo": name_schema()}), &["repo"]),
                MutationClass::Write,
                "wp.tokens",
            ),
            contract_gated(
                "token_adjudicate",
                "adjudicate a presented token after a provider rejection; strict invisible/missing-null-mistyped handling",
                obj_schema(
                    serde_json::json!({"repo": name_schema(), "presented": {"type": "string", "maxLength": 4096}}),
                    &["repo", "presented"],
                ),
                MutationClass::Write,
                "wp.tokens",
            ),
            contract_gated(
                "token_revoke",
                "revoke a repo's token; strict invisible/missing-null-mistyped handling",
                obj_schema(serde_json::json!({"repo": name_schema()}), &["repo"]),
                MutationClass::Write,
                "wp.tokens",
            ),
        ],
        Valence::Candidate,
        vec![Transport::Native, Transport::UnixSocket],
    )
}

pub struct PortsOrganelle {
    manifest: OrganelleManifest,
    workspaces: Mutex<HashMap<String, Workspace>>,
    custodian: TokenCustodian<EphemeralMinter>,
    /// WRECK seal key shared with wg (Q3). `None` = workspace_merge
    /// always denied: no key, no verdict verification, no merge.
    seal_key: Option<[u8; 32]>,
    /// decision_hashes of verdict tokens already consumed (single-use).
    consumed_verdicts: Mutex<std::collections::HashSet<String>>,
    /// Wave92: distinct repos tracked for token custody (flood cap).
    repos: Mutex<std::collections::HashSet<String>>,
}

/// Legacy constructor without a seal key: workspace_merge fails
/// closed. Production composition uses [`ports_organelle_with_key`].
pub fn ports_organelle() -> Arc<dyn Organelle> {
    Arc::new(PortsOrganelle {
        manifest: wp_manifest(),
        workspaces: Mutex::new(HashMap::new()),
        custodian: TokenCustodian::new(EphemeralMinter, 3600, 300),
        seal_key: None,
        consumed_verdicts: Mutex::new(std::collections::HashSet::new()),
        repos: Mutex::new(std::collections::HashSet::new()),
    })
}

/// Production constructor (Q3): the same explicit seal key wg seals
/// verdict tokens with, from controlled custody. Never env-read,
/// never defaulted here.
pub fn ports_organelle_with_key(key: [u8; 32]) -> Arc<dyn Organelle> {
    Arc::new(PortsOrganelle {
        manifest: wp_manifest(),
        workspaces: Mutex::new(HashMap::new()),
        custodian: TokenCustodian::new(EphemeralMinter, 3600, 300),
        seal_key: Some(key),
        consumed_verdicts: Mutex::new(std::collections::HashSet::new()),
        repos: Mutex::new(std::collections::HashSet::new()),
    })
}

impl PortsOrganelle {
    /// Q3 gate: a merge executes only under a sealed wg Accept
    /// verdict token bound to this exact claim, verified under the
    /// shared seal key, consumed single-use. Every failure is a
    /// denial with a named reason; nothing merges on a raw claim.
    /// Validates without consuming; returns decision_hash. Wave127:
    /// consumption is split out so an unknown workspace cannot burn
    /// the single-use token, while seal/policy/status denials keep
    /// precedence over workspace lookup (pinned).
    fn verify_verdict_token(
        &self,
        claim: &ChangeClaim,
        input: &Value,
    ) -> Result<String, OrganelleError> {
        let key = self.seal_key.ok_or_else(|| {
            failed(
                "workspace_merge denied: no seal key configured on wp;                  verdict tokens cannot be verified (fail-closed)"
                    .to_string(),
            )
        })?;
        let token_v = input.get("verdict_token").ok_or_else(|| {
            failed(
                "workspace_merge denied: sealed wg verdict_token required                  (run wg.decide first; raw claims do not merge)"
                    .to_string(),
            )
        })?;
        let token: DecisionRecord = from_json(token_v).map_err(|e| {
            failed(format!(
                "workspace_merge denied: malformed verdict_token: {e}"
            ))
        })?;
        // Wave92: Accept verdict with failed policy / conflicts, or a
        // Rejected/Merged claim, still merged.
        if !token.policy.pass {
            return Err(failed(
                "workspace_merge denied: verdict policy did not pass".to_string(),
            ));
        }
        if !token.conflicts.is_empty() {
            return Err(failed(
                "workspace_merge denied: verdict carries conflicts".to_string(),
            ));
        }
        if matches!(
            claim.status,
            wreck_protocol::ChangeStatus::Rejected | wreck_protocol::ChangeStatus::Merged
        ) {
            return Err(failed(format!(
                "workspace_merge denied: claim status {:?} is terminal",
                claim.status
            )));
        }
        if token.verdict != Verdict::Accept {
            return Err(failed(format!(
                "workspace_merge denied: verdict is not Accept ({:?})",
                token.verdict
            )));
        }
        if token.merge.is_some() {
            return Err(failed(
                "workspace_merge denied: verdict_token already carries a merge record".to_string(),
            ));
        }
        if token.change_id != claim.change_id
            || token.base.as_str() != claim.base.as_str()
            || token.head.as_str() != claim.head.as_str()
        {
            return Err(failed(format!(
                "workspace_merge denied: verdict_token binds {}/{}/{} but claim is {}/{}/{}",
                token.change_id,
                token.base.as_str(),
                token.head.as_str(),
                claim.change_id,
                claim.base.as_str(),
                claim.head.as_str()
            )));
        }
        let fresh = token
            .compute_hash()
            .map_err(|e| failed(format!("workspace_merge denied: verdict hash: {e}")))?;
        if token.decision_hash != fresh {
            return Err(failed(
                "workspace_merge denied: verdict_token decision_hash stale (mutated after sealing)"
                    .to_string(),
            ));
        }
        token.verify_receipt_with(&key).map_err(|e| {
            failed(format!(
                "workspace_merge denied: verdict_token seal does not verify: {e}"
            ))
        })?;
        Ok(token.decision_hash.clone())
    }

    fn consume_verdict_token(&self, decision_hash: &str) -> Result<(), OrganelleError> {
        // Single-use: consume before merging, so a failed merge does
        // not leave a replayable token (re-decide for a fresh one).
        let mut consumed = self
            .consumed_verdicts
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if consumed.len() >= 100_000 && !consumed.contains(decision_hash) {
            return Err(failed(
                "workspace_merge denied: consumed-verdict registry full".to_string(),
            ));
        }
        if !consumed.insert(decision_hash.to_string()) {
            return Err(failed(
                "workspace_merge denied: verdict_token already consumed (replay)".to_string(),
            ));
        }
        Ok(())
    }

    fn ws_mut<F, T>(&self, ws: &str, f: F) -> Result<T, OrganelleError>
    where
        F: FnOnce(&mut Workspace) -> Result<T, String>,
    {
        // Wave92: poisoned lock failed every later call forever.
        let mut map = self.workspaces.lock().unwrap_or_else(|e| e.into_inner());
        let w = map
            .get_mut(ws)
            .ok_or_else(|| failed(format!("unknown workspace {:?}", bounded(ws))))?;
        f(w).map_err(failed)
    }

    /// Wave92: token custody maps grew without bound per distinct repo.
    fn track_repo(&self, repo: &str) -> Result<(), OrganelleError> {
        let mut repos = self.repos.lock().unwrap_or_else(|e| e.into_inner());
        if !repos.contains(repo) {
            if repos.len() >= 1024 {
                return Err(failed("token repo cap reached (1024)".to_string()));
            }
            repos.insert(repo.to_string());
        }
        Ok(())
    }
}

impl Organelle for PortsOrganelle {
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
            "workspace_init" => {
                check_fields(&input, &["ws", "files"])?;
                let ws = canonical_name(&input, "ws")?;
                let files = parse_files(&input)?;
                let refs: Vec<(&str, &str)> = files
                    .iter()
                    .map(|(p, c)| (p.as_str(), c.as_str()))
                    .collect();
                // Wave28: duplicate ws silently overwrote (dropping the
                // old TempDir = deleting the old workspace). Check under
                // the lock and hold it across init so concurrent inits
                // cannot both pass.
                let mut map = self.workspaces.lock().unwrap_or_else(|e| e.into_inner());
                if map.contains_key(&ws) {
                    return Err(failed(format!(
                        "workspace {:?} already exists",
                        bounded(&ws)
                    )));
                }
                if map.len() >= MAX_WORKSPACES {
                    return Err(failed(format!("workspace cap reached ({MAX_WORKSPACES})")));
                }
                let tmp = TempDir::new().map_err(|e| failed(e.to_string()))?;
                let git = LocalGit::new(tmp.path());
                let base = git.init_baseline(&refs).map_err(failed)?;
                let base_s = base.as_str().to_string();
                map.insert(
                    ws.clone(),
                    Workspace {
                        _tmp: tmp,
                        git,
                        base,
                        forks: HashMap::new(),
                        heads: HashMap::new(),
                    },
                );
                Ok(serde_json::json!({"ws": ws, "base": base_s}))
            }
            "workspace_fork" => {
                check_fields(&input, &["ws", "name"])?;
                let ws = canonical_name(&input, "ws")?;
                let name = str_in(&input, "name")?;
                if !valid_fork_name(&name) {
                    return Err(failed(format!("invalid fork name {:?}", bounded(&name))));
                }
                self.ws_mut(&ws, |w| {
                    if w.forks.contains_key(&name) {
                        return Err(format!("fork {name:?} already exists"));
                    }
                    if w.forks.len() >= MAX_FORKS {
                        return Err(format!("fork cap reached ({MAX_FORKS})"));
                    }
                    let p = w.git.fork(&name)?;
                    w.forks.insert(name.clone(), p.clone());
                    Ok(serde_json::json!({"ws": ws, "fork": name, "path": p.to_string_lossy()}))
                })
            }
            "workspace_commit" => {
                check_fields(&input, &["ws", "fork", "message", "files"])?;
                let ws = canonical_name(&input, "ws")?;
                let fork = str_in(&input, "fork")?;
                // Wave162: malformed fork names reported as unknown
                // forks; invisible commit messages entered git.
                if !valid_fork_name(&fork) {
                    return Err(failed(format!("invalid fork name {:?}", bounded(&fork))));
                }
                let message = str_in_capped(&input, "message", 1, 4096)?;
                if message.chars().any(|c| {
                    (c.is_control() && c != '\n' && c != '\t')
                        || (is_format_char(c) && !matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}'))
                }) {
                    return Err(failed(
                        "message must be canonical prose, no control/invisible chars".to_string(),
                    ));
                }
                let files = parse_files(&input)?;
                self.ws_mut(&ws, |w| {
                    let path = w
                        .forks
                        .get(&fork)
                        .cloned()
                        .ok_or_else(|| format!("unknown fork {fork:?}"))?;
                    let refs: Vec<(&str, &str)> = files
                        .iter()
                        .map(|(p, c)| (p.as_str(), c.as_str()))
                        .collect();
                    let head = w.git.commit_change(&path, &refs, &message)?;
                    let head_s = head.as_str().to_string();
                    w.heads.insert(fork.clone(), head);
                    Ok(serde_json::json!({"ws": ws, "fork": fork, "head": head_s}))
                })
            }
            "workspace_diff" => {
                check_fields(&input, &["ws", "fork", "change_id", "scope"])?;
                let ws = canonical_name(&input, "ws")?;
                let fork = str_in(&input, "fork")?;
                if !valid_fork_name(&fork) {
                    return Err(failed(format!("invalid fork name {:?}", bounded(&fork))));
                }
                let change_id = canonical_name(&input, "change_id")?;
                // Absent scope defaults empty; present-but-mistyped was
                // silently swallowed to empty (wave28).
                let scope: Vec<ScopeItem> = match input.get("scope") {
                    None => Vec::new(),
                    Some(v) => {
                        // Wave92: count cap before cloning/parsing.
                        if let Some(items) = v.as_array() {
                            if items.len() > 1000 {
                                return Err(failed("scope capped at 1000 items".to_string()));
                            }
                        }
                        // Wave59: unknown scope-item fields were
                        // silently ignored by serde.
                        if let Some(items) = v.as_array() {
                            for item in items {
                                let allowed: &[&str] =
                                    match item.get("kind").and_then(|k| k.as_str()) {
                                        Some("file") => &["kind", "path"],
                                        Some("symbol") => &["kind", "name"],
                                        Some("contract") => &["kind", "id"],
                                        _ => &["kind", "path", "name", "id"],
                                    };
                                check_fields(item, allowed)?;
                            }
                        }
                        let parsed: Vec<ScopeItem> = serde_json::from_value(v.clone())
                            .map_err(|e| failed(format!("invalid scope: {e}")))?;
                        validate_scope(&parsed)?;
                        parsed
                    }
                };
                self.ws_mut(&ws, |w| {
                    let path = w
                        .forks
                        .get(&fork)
                        .cloned()
                        .ok_or_else(|| format!("unknown fork {fork:?}"))?;
                    let head = w
                        .heads
                        .get(&fork)
                        .cloned()
                        .ok_or_else(|| format!("no commit on fork {fork:?}"))?;
                    let view = w.git.diff_view(&change_id, &scope, &path, &w.base, &head)?;
                    to_json(&view).map_err(|e| e.to_string())
                })
            }
            "workspace_merge" => {
                check_fields(&input, &["ws", "claim", "verdict_token"])?;
                let ws = canonical_name(&input, "ws")?;
                let claim_v = input
                    .get("claim")
                    .ok_or_else(|| failed("missing claim".to_string()))?;
                if !claim_v.is_object() {
                    return Err(failed(format!(
                        "mistyped claim field: must be object, got {}",
                        shape(claim_v)
                    )));
                }
                let claim: ChangeClaim = from_json(claim_v)?;
                // Wave92: deserialized claim bypassed propose()
                // validation (padded ids, traversal scope, unbounded
                // claims/evidence/dependencies).
                let claim_ok = ChangeClaim::validate_change_id(&claim.change_id).is_ok()
                    && canonical_text(&claim.agent_id, 256)
                    && canonical_text(&claim.task_id, 256)
                    && !claim.intent.trim().is_empty()
                    && claim.intent.chars().count() <= 4096
                    && !claim
                        .intent
                        .chars()
                        .any(|c| (c.is_control() && c != '\n' && c != '\t') || is_format_char(c))
                    && claim.claims.len() <= 1000
                    && claim.evidence.len() <= 1000
                    && claim.dependencies.len() <= 1000
                    && claim.dependencies.iter().all(|d| canonical_text(d, 256))
                    // Wave162: duplicate dependencies passed boundary
                    // validation and reached the verdict-token gate.
                    && claim
                        .dependencies
                        .iter()
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        == claim.dependencies.len();
                if !claim_ok {
                    return Err(failed(
                        "claim invalid: fields fail boundary validation".to_string(),
                    ));
                }
                validate_scope(&claim.scope)
                    .map_err(|e| failed(format!("claim invalid: {}", e.message)))?;
                // Wave127: validate first (seal/policy/status denials
                // pinned), then workspace, then consume — an unknown
                // workspace no longer burns the single-use token.
                let decision_hash = self.verify_verdict_token(&claim, &input)?;
                {
                    let map = self.workspaces.lock().unwrap_or_else(|e| e.into_inner());
                    if !map.contains_key(&ws) {
                        return Err(failed(format!("unknown workspace {:?}", bounded(&ws))));
                    }
                }
                self.consume_verdict_token(&decision_hash)?;
                self.ws_mut(&ws, |w| {
                    let port = LocalMergePort {
                        baseline: w.git.baseline_path(),
                        forks: w.forks.clone(),
                    };
                    let sha = port.merge(&claim)?;
                    Ok(serde_json::json!({"merge_sha": sha.as_str()}))
                })
            }
            "token_for" => {
                check_fields(&input, &["repo"])?;
                let repo = canonical_name(&input, "repo")?;
                self.track_repo(&repo)?;
                let t = self.custodian.token_for(&repo).map_err(failed)?;
                // Wave92: first 8 chars of live token plaintext leaked.
                Ok(serde_json::json!({"len": t.len()}))
            }
            "token_adjudicate" => {
                check_fields(&input, &["repo", "presented"])?;
                let repo = canonical_name(&input, "repo")?;
                // Wave127: adjudicating bogus repos filled the custody
                // cap; only token_for mints custody.
                let _ = &repo;
                let presented = str_in_capped(&input, "presented", 0, 4096)?;
                // Wave162: padded/invisible presented tokens
                // adjudicated instead of malformed-rejected.
                if !presented.is_empty()
                    && (presented.trim() != presented
                        || presented
                            .chars()
                            .any(|c| c.is_whitespace() || c.is_control() || is_format_char(c)))
                {
                    return Err(failed(
                        "presented must be canonical, unpadded, no whitespace/invisible chars"
                            .to_string(),
                    ));
                }
                let a = self.custodian.adjudicate(&repo, &presented);
                let s = match a {
                    Adjudication::Superseded => "superseded",
                    Adjudication::Current => "current",
                };
                Ok(serde_json::json!({"adjudication": s}))
            }
            "token_revoke" => {
                check_fields(&input, &["repo"])?;
                let repo = canonical_name(&input, "repo")?;
                // Wave127: revoking a never-minted repo reported
                // success and minted custody tracking for it.
                {
                    let mut repos = self.repos.lock().unwrap_or_else(|e| e.into_inner());
                    if !repos.remove(&repo) {
                        return Err(failed(format!("unknown repo {:?}", bounded(&repo))));
                    }
                }
                self.custodian.revoke(&repo).map_err(failed)?;
                Ok(serde_json::json!({"revoked": true}))
            }
            _ => Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;
    use organelle_manifest::validate_manifest_json;

    fn caps() -> Vec<String> {
        vec![
            "wp.workspace".to_string(),
            "wp.merge".to_string(),
            "wp.tokens".to_string(),
        ]
    }

    #[test]
    fn static_manifest_validates_and_matches_rust() {
        let txt = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/wreck-ports.manifest.json"
        ))
        .expect("manifest file reads");
        let v: Value = serde_json::from_str(&txt).expect("manifest JSON parses");
        let m = validate_manifest_json(&v).expect("static manifest must validate");
        assert_eq!(m.name, "wreck-ports");
        assert_eq!(m.codon, "wp");
        assert_eq!(serde_json::to_value(wp_manifest()).unwrap(), v);
    }

    #[test]
    fn ports_drive_a_real_git_workspace_with_receipts() {
        let host = Host::new();
        host.register(ports_organelle())
            .expect("ports registration");
        let ctx = CallContext::new("wp-test", caps());

        // full local-git roundtrip: init -> fork -> commit -> diff -> merge
        let init = host
            .call(
                &ctx,
                "wp",
                "workspace_init",
                serde_json::json!({
                    "ws": "w1", "files": [{"path": "a.txt", "content": "hello"}],
                }),
            )
            .expect("init");
        assert_eq!(init.output["base"].as_str().unwrap().len(), 40);

        host.call(
            &ctx,
            "wp",
            "workspace_fork",
            serde_json::json!({"ws": "w1", "name": "chg-1"}),
        )
        .expect("fork");
        let commit = host
            .call(
                &ctx,
                "wp",
                "workspace_commit",
                serde_json::json!({
                    "ws": "w1", "fork": "chg-1", "message": "change a",
                    "files": [{"path": "a.txt", "content": "hello world"}],
                }),
            )
            .expect("commit");
        assert_eq!(commit.output["head"].as_str().unwrap().len(), 40);

        let view = host
            .call(
                &ctx,
                "wp",
                "workspace_diff",
                serde_json::json!({
                    "ws": "w1", "fork": "chg-1", "change_id": "chg-1", "scope": [],
                }),
            )
            .expect("diff");
        assert!(view.output.get("change_id").is_some());

        // token custody through the real custodian
        let t1 = host
            .call(&ctx, "wp", "token_for", serde_json::json!({"repo": "r1"}))
            .expect("token_for");
        assert!(t1.output["len"].as_u64().unwrap() > 16);
        let adj = host
            .call(
                &ctx,
                "wp",
                "token_adjudicate",
                serde_json::json!({"repo": "r1", "presented": "bogus"}),
            )
            .expect("adjudicate");
        assert!(adj.output["adjudication"].is_string());

        let n = host.verify_chain().expect("receipt chain must verify");
        assert!(n >= 6, "expected >=6 receipts, got {n}");
    }

    // -- Q3: verdict-token gate ---------------------------------------

    fn sealed_token(claim: &ChangeClaim, key: &[u8; 32]) -> Value {
        let mut rec = wreck_protocol::DecisionRecord::draft(
            claim,
            Verdict::Accept,
            vec![],
            vec![],
            1,
            1,
            0,
            vec![],
            wreck_protocol::PolicyResult {
                pass: true,
                rule: "default-allow".into(),
            },
            "GENESIS",
        )
        .unwrap();
        rec.seal(key, "wreck-govern", "2026-12-26T00:00:00Z")
            .unwrap();
        serde_json::to_value(&rec).unwrap()
    }

    #[test]
    fn merge_requires_sealed_verdict_token() {
        let key = [0x5au8; 32];
        let host = Host::new();
        host.register(ports_organelle_with_key(key)).unwrap();
        let ctx = CallContext::new("wp-q3", caps());
        let init = host
            .call(
                &ctx,
                "wp",
                "workspace_init",
                serde_json::json!({
                    "ws": "w1", "files": [{"path": "a.txt", "content": "hello"}],
                }),
            )
            .unwrap();
        let base = init.output["base"].as_str().unwrap().to_string();
        host.call(
            &ctx,
            "wp",
            "workspace_fork",
            serde_json::json!({"ws": "w1", "name": "chg-1"}),
        )
        .unwrap();
        let commit = host
            .call(
                &ctx,
                "wp",
                "workspace_commit",
                serde_json::json!({
                    "ws": "w1", "fork": "chg-1", "message": "change a",
                    "files": [{"path": "a.txt", "content": "hello world"}],
                }),
            )
            .unwrap();
        let head = commit.output["head"].as_str().unwrap().to_string();
        let claim = ChangeClaim::propose(
            "chg-1",
            "agent-1",
            "task-1",
            Sha::new(&base).unwrap(),
            Sha::new(&head).unwrap(),
            "test",
        )
        .unwrap();
        let claim_v = serde_json::to_value(&claim).unwrap();

        // No token: denied, nothing merges.
        let e = host
            .call(
                &ctx,
                "wp",
                "workspace_merge",
                serde_json::json!({"ws": "w1", "claim": claim_v}),
            )
            .unwrap_err();
        // Host input-schema validation rejects first (verdict_token is
        // required in the contract); handler check is defense in depth.
        assert!(e.reason.contains("verdict_token"), "{}", e.reason);

        // Token sealed under the wrong key: denied.
        let forged = sealed_token(&claim, &[0x99u8; 32]);
        let e = host
            .call(
                &ctx,
                "wp",
                "workspace_merge",
                serde_json::json!({
                    "ws": "w1", "claim": claim_v, "verdict_token": forged,
                }),
            )
            .unwrap_err();
        assert!(e.reason.contains("seal does not verify"), "{}", e.reason);

        // Token bound to a different head: denied.
        let mut other = claim.clone();
        other.head = Sha::new(&"c".repeat(40)).unwrap();
        let mismatched = sealed_token(&other, &key);
        let e = host
            .call(
                &ctx,
                "wp",
                "workspace_merge",
                serde_json::json!({
                    "ws": "w1", "claim": claim_v, "verdict_token": mismatched,
                }),
            )
            .unwrap_err();
        assert!(e.reason.contains("binds"), "{}", e.reason);

        // Genuine sealed accept token: merges.
        let token = sealed_token(&claim, &key);
        let merged = host
            .call(
                &ctx,
                "wp",
                "workspace_merge",
                serde_json::json!({
                    "ws": "w1", "claim": claim_v, "verdict_token": token,
                }),
            )
            .expect("sealed accept token merges");
        assert_eq!(merged.output["merge_sha"].as_str().unwrap().len(), 40);

        // Replay of the same token: denied.
        let e = host
            .call(
                &ctx,
                "wp",
                "workspace_merge",
                serde_json::json!({
                    "ws": "w1", "claim": claim_v, "verdict_token": token,
                }),
            )
            .unwrap_err();
        assert!(e.reason.contains("already consumed"), "{}", e.reason);
    }

    #[test]
    fn merge_denied_without_seal_key_configured() {
        let host = Host::new();
        host.register(ports_organelle()).unwrap();
        let ctx = CallContext::new("wp-q3-nokey", caps());
        let claim = ChangeClaim::propose(
            "chg-1",
            "a",
            "t",
            Sha::new(&"a".repeat(40)).unwrap(),
            Sha::new(&"b".repeat(40)).unwrap(),
            "test",
        )
        .unwrap();
        let e = host
            .call(
                &ctx,
                "wp",
                "workspace_merge",
                serde_json::json!({
                    "ws": "w1", "claim": serde_json::to_value(&claim).unwrap(),
                    "verdict_token": sealed_token(&claim, &[0x5au8; 32]),
                }),
            )
            .unwrap_err();
        assert!(e.reason.contains("no seal key"), "{}", e.reason);
    }
}
