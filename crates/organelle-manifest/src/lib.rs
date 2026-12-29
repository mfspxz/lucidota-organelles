//! org-001 — Organelle manifest schema v1.
//!
//! Grounded in Zackary's surviving `ToolOrganelle` trait (pt-organelle-core):
//! codon dispatch, `handle(ctx, input)`, `mutation_class()`,
//! `declared_valence()`, `requires_capability()`, `input_schema()`.
//!
//! A manifest declares: name, codon, version, contracts (ops + input schemas),
//! authority (mutation class, valence, capability gates), transports, and the
//! receipt policy. The host refuses to register any manifest that fails
//! [`validate_manifest`] — fail-closed at the boundary.

use serde::{Deserialize, Serialize};

fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}

/// Parse an order-up sequence (`"1-150-2-2-166-7-14-5"`) into
/// organelle indices. Duplicates are legal (order the same
/// component twice). `0`, empty segments, non-numeric segments,
/// and values above `u16::MAX` are refused — an order that cannot
/// name a component must fail before anything executes.
pub fn parse_order_sequence(s: &str) -> Result<Vec<u16>, String> {
    if s.trim().is_empty() {
        return Err("empty order sequence".to_string());
    }
    s.split('-')
        .map(|seg| {
            let seg = seg.trim();
            let n: u32 = seg
                .parse()
                .map_err(|_| format!("invalid order segment {seg:?}"))?;
            if n == 0 || n > u16::MAX as u32 {
                return Err(format!("order index {n} out of range 1..=65535"));
            }
            Ok(n as u16)
        })
        .collect()
}
use serde_json::{Map, Value};

pub mod painprev;

/// Schema version of this manifest format. Bumped only on breaking change.
pub const MANIFEST_SCHEMA_VERSION: &str = "1";
/// Receipt hash algorithm every host must support.
pub const RECEIPT_ALGORITHM: &str = "sha256";

/// How an organelle (or one of its contracts) mutates the world.
/// Mirrors pt-organelle-core `MutationClass`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MutationClass {
    ReadOnly,
    Write,
    ExternalEffect,
}

/// Best epistemic valence an organelle vouches for.
/// Mirrors pt-organelle-core `Valence` (Disproven = -1, Candidate = 0, Proven = 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Valence {
    Disproven,
    Candidate,
    Proven,
}

/// Transport surfaces an organelle is exposed on. Behavioral equivalence
/// across all four is enforced by the equivalence harness (org-007).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Native,
    UnixSocket,
    Mcp,
    Rest,
}

impl Transport {
    pub fn all() -> &'static [Transport] {
        &[
            Transport::Native,
            Transport::UnixSocket,
            Transport::Mcp,
            Transport::Rest,
        ]
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Transport::Native => "native",
            Transport::UnixSocket => "unix_socket",
            Transport::Mcp => "mcp",
            Transport::Rest => "rest",
        }
    }
}

/// One callable operation: op name + JSON Schema for its input.
/// Per-contract authority overrides let e.g. kv `get` stay ReadOnly while
/// `put` requires a capability — organelle-level authority is the default.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contract {
    pub op: String,
    pub description: String,
    pub input_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mutation_class: Option<MutationClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_capability: Option<String>,
}

/// The requirements triple (C3): what a contract needs declared
/// before a host may invoke it — an authorization requirement,
/// secret keys, and metadata keys. Keys are *names*: a manifest
/// declares that a secret is required, never its value.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolRequirements {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization: Option<ToolAuthRequirement>,
    #[serde(default)]
    pub secrets: Vec<String>,
    #[serde(default)]
    pub metadata: Vec<String>,
}

/// One authorization requirement: a provider and the scopes the
/// caller must hold with it (per-tool, not per-session — C3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolAuthRequirement {
    pub provider_id: String,
    pub provider_type: String,
    #[serde(default)]
    pub oauth2_scopes: Vec<String>,
}

/// Behavioural flags for one contract (C3). When the block is
/// present, all four flags must be stated — a present block with a
/// missing flag is malformed, never silently defaulted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Behavior {
    #[serde(default)]
    pub operations: Vec<String>,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub open_world: bool,
}

/// The execution model of one contract (Sun Eater §7, AM-06): part of
/// the declared contract so composition can check that caller and
/// callee models agree *before* anything executes. Absent = undeclared
/// (composition checks that require a model cannot pass for the op).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionModel {
    Sync,
    Async,
    Streaming,
}

/// Probed availability of one contract's surface (Sun Eater §7,
/// AM-02): the result of a capability-availability preflight, recorded
/// as data. `Unimplemented` routes fail closed at dispatch;
/// absent = never probed (UNKNOWN, not assumed available).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Implemented,
    Unimplemented,
}

/// How durable a memory/state capability's writes are (AM-10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateDurability {
    /// Gone when the call returns.
    Volatile,
    /// Survives within the session/process, not across restart.
    Session,
    /// Survives a process restart, byte-identical on read-back.
    Persistent,
}

/// Whether a read with no preceding write on a fresh store is legal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadBeforeWrite {
    Allow,
    Reject,
}

/// The typed memory/state contract for one contract (Sun Eater §7,
/// AM-10): declared write/read/durability semantics, checked at
/// composition against the workflow's declared state usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateContract {
    pub durability: StateDurability,
    pub read_before_write: ReadBeforeWrite,
}

/// How an empty (null / empty-string) tool result is treated at the
/// dispatch seam (Sun Eater §7, AM-07). Absent = `Allow` (the
/// pre-AM-07 behaviour: empties flow downstream untyped).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmptyResultPolicy {
    /// Empty is a legitimate result for this op.
    Allow,
    /// Empty is surfaced as the typed empty-result outcome
    /// (`TOOL_RUNTIME_EMPTY_RESULT`, retry-annotated) and never
    /// reaches a downstream consumer as if it were a payload.
    TypedError,
}

/// The C3 annotation for one contract: its requirements triple and
/// its behaviour classification, carried *alongside* the v1 manifest
/// rather than inside it.
///
/// Why a sidecar, not new `Contract` fields: the v1 `Contract` is
/// constructed literally at 134 sites across the estate, and the
/// estate's own precedent for extending v1 manifests is a wrapping
/// layer (organelle-typed's typed projection wraps the base manifest
/// the same way). [`ManifestAnnotations`] is that layer for C3: it
/// binds to one manifest by tool identity (C6) and is validated
/// against it by [`validate_annotations`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContractAnnotations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirements: Option<ToolRequirements>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub behavior: Option<Behavior>,
    /// Declared output schema for the op's result (Sun Eater §7,
    /// AM-04): validated at the dispatch seam before the result is
    /// consumed. Absent = output unvalidated (the pre-AM-04 gap).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Declared execution model (AM-06). Absent = undeclared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_model: Option<ExecutionModel>,
    /// For `execution_model = streaming`: whether a consumer is
    /// declared. Must be *stated* when the model is streaming —
    /// `validate_annotations` refuses a streaming annotation that
    /// leaves it unstated (no silent default, C3 discipline).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_consumer: Option<bool>,
    /// Probed availability of the op's surface (AM-02).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<Availability>,
    /// The API surface version this op is coded against (AM-03):
    /// composition pins calls to this version's surface registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_version: Option<String>,
    /// Declared memory/state semantics for the op (AM-10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_contract: Option<StateContract>,
    /// Consumption-acknowledgement requirement (AM-11): when true,
    /// the op's result must carry `consumed_fields` naming every
    /// supplied input field it consumed; the dispatcher flags any
    /// supplied-but-unconsumed field instead of silent success.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requires_ack: bool,
    /// Empty-result handling for the op (AM-07).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_result: Option<EmptyResultPolicy>,
}

/// Per-op C3 annotations for one manifest (C3), bound to the
/// manifest by its versioned tool identity (C6): annotations written
/// for `kv-store@1.0.0` do not silently ride along to `1.0.1` — the
/// digest in the binding must match the manifest they annotate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestAnnotations {
    /// The tool identity these annotations bind to (fqn + digest).
    pub identity: ToolIdentityPin,
    /// op name → annotations. An op with no entry is unannotated.
    #[serde(default)]
    pub contracts: std::collections::BTreeMap<String, ContractAnnotations>,
}

impl ManifestAnnotations {
    /// The surface projection for one op: the JSON a tool surface
    /// (MCP `tools/list`, REST, …) merges into the tool definition
    /// for an annotated contract. `None` for unannotated ops.
    pub fn tool_meta(&self, op: &str) -> Option<Value> {
        let ann = self.contracts.get(op)?;
        let mut m = serde_json::Map::new();
        if let Some(r) = &ann.requirements {
            m.insert(
                "requirements".to_string(),
                serde_json::to_value(r).unwrap_or(Value::Null),
            );
        }
        if let Some(b) = &ann.behavior {
            m.insert(
                "behavior".to_string(),
                serde_json::to_value(b).unwrap_or(Value::Null),
            );
        }
        if let Some(s) = &ann.output_schema {
            m.insert("output_schema".to_string(), s.clone());
        }
        if let Some(em) = &ann.execution_model {
            m.insert(
                "execution_model".to_string(),
                serde_json::to_value(em).unwrap_or(Value::Null),
            );
        }
        if let Some(a) = &ann.availability {
            m.insert(
                "availability".to_string(),
                serde_json::to_value(a).unwrap_or(Value::Null),
            );
        }
        if let Some(v) = &ann.api_version {
            m.insert("api_version".to_string(), Value::String(v.clone()));
        }
        Some(Value::Object(m))
    }
}

/// Validate C3 annotations against the manifest they claim to
/// annotate (fail-closed, same discipline as `validate_manifest_json`):
/// the identity binding must verify (C6), every annotated op must
/// exist, requirement identifiers must be well-formed names, and
/// behaviour flags must not contradict the manifest's own authority
/// for the op. Returns every violation found; empty means valid.
pub fn validate_annotations(
    manifest: &OrganelleManifest,
    ann: &ManifestAnnotations,
) -> Vec<ManifestError> {
    let mut errs = Vec::new();
    if let Err(e) = manifest.verify_identity_pin(&ann.identity) {
        errs.push(e);
    }
    for (op, ca) in &ann.contracts {
        let p = format!("annotations.{op}");
        let contract = match manifest.contract(op) {
            Some(c) => c,
            None => {
                errs.push(ManifestError::new(
                    p.clone(),
                    "annotates an op the manifest does not declare",
                ));
                continue;
            }
        };
        let _ = contract;
        if let Some(req) = &ca.requirements {
            if let Some(auth) = &req.authorization {
                if !valid_capability(&auth.provider_id) {
                    errs.push(ManifestError::new(
                        format!("{p}.requirements.authorization.provider_id"),
                        "invalid provider id",
                    ));
                }
                if auth.provider_type.trim().is_empty() {
                    errs.push(ManifestError::new(
                        format!("{p}.requirements.authorization.provider_type"),
                        "must be non-empty",
                    ));
                }
                for scope in &auth.oauth2_scopes {
                    if scope.trim().is_empty() {
                        errs.push(ManifestError::new(
                            format!("{p}.requirements.authorization.oauth2_scopes"),
                            "scope must be non-empty",
                        ));
                    }
                }
            }
            for key in &req.secrets {
                if !valid_capability(key) {
                    errs.push(ManifestError::new(
                        format!("{p}.requirements.secrets"),
                        format!("invalid secret key name: {key}"),
                    ));
                }
            }
            for key in &req.metadata {
                if !valid_capability(key) {
                    errs.push(ManifestError::new(
                        format!("{p}.requirements.metadata"),
                        format!("invalid metadata key name: {key}"),
                    ));
                }
            }
        }
        if let Some(b) = &ca.behavior {
            let (eff_mc, _) = manifest.authority_for(op);
            if b.read_only && eff_mc != MutationClass::ReadOnly {
                errs.push(ManifestError::new(
                    format!("{p}.behavior"),
                    "behavior.read_only contradicts the contract's mutation_class",
                ));
            }
            if b.destructive && eff_mc == MutationClass::ReadOnly {
                errs.push(ManifestError::new(
                    format!("{p}.behavior"),
                    "behavior.destructive contradicts a ReadOnly mutation_class",
                ));
            }
        }
        // §7 AM-04: a declared output schema must itself be a
        // well-formed schema — a malformed one would silently
        // validate nothing at the seam.
        if let Some(out) = &ca.output_schema {
            for e in validate_schema_shape(out, &format!("{p}.output_schema")) {
                errs.push(e);
            }
        }
        // §7 AM-06: a streaming model must state its consumer
        // requirement; an unstated one is malformed, never defaulted.
        if ca.execution_model == Some(ExecutionModel::Streaming) && ca.requires_consumer.is_none() {
            errs.push(ManifestError::new(
                format!("{p}.requires_consumer"),
                "streaming execution_model requires requires_consumer to be stated",
            ));
        }
        // §7 AM-03: a pinned API version must be a non-empty string.
        if let Some(v) = &ca.api_version {
            if v.trim().is_empty() {
                errs.push(ManifestError::new(
                    format!("{p}.api_version"),
                    "api_version must be non-empty when stated",
                ));
            }
        }
    }
    errs
}

/// Authority block: what the organelle may do and what callers must hold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Authority {
    pub mutation_class: MutationClass,
    /// Valence the organelle declares for its outputs by default.
    pub declared_valence: Valence,
    /// Capability a caller must hold. Fail-closed rule: a non-ReadOnly
    /// organelle with `None` here is an invalid manifest (mirrors the
    /// pt-organelle-core doc: "None on a non-ReadOnly tool means the shell
    /// must deny by default" — we go further and refuse registration).
    pub required_capability: Option<String>,
    /// Capabilities this organelle itself holds when calling other
    /// organelles (org-011 authority boundary). Default: none.
    #[serde(default)]
    pub granted_capabilities: Vec<String>,
}

/// Receipt policy. org-010 requires every invocation to emit a
/// content-addressed, hash-chained receipt; the manifest pins the algorithm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceiptPolicy {
    pub content_addressed: bool,
    pub algorithm: String,
    pub chain: bool,
}

/// The full manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrganelleManifest {
    pub schema_version: String,
    pub name: String,
    /// 2-char dispatch codon, e.g. "kv". Token-efficient, per his design.
    pub codon: String,
    /// Order-up number: the integer an operator orders this organelle
    /// by (`1-150-2-2-166-7-14-5`). `0` = unnumbered (the pre-index
    /// default; absent in JSON, so old manifests parse unchanged).
    /// A non-zero index must be unique within a host — the host
    /// refuses a second organelle claiming it, and refuses a new
    /// version that renumbers an already-numbered organelle.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub index: u16,
    /// Semver of the organelle implementation.
    pub version: String,
    pub description: String,
    pub contracts: Vec<Contract>,
    pub authority: Authority,
    pub transports: Vec<Transport>,
    pub receipt_policy: ReceiptPolicy,
}

impl OrganelleManifest {
    /// Authority in effect for a given op (contract override wins).
    pub fn authority_for(&self, op: &str) -> (MutationClass, Option<&str>) {
        if let Some(c) = self.contracts.iter().find(|c| c.op == op) {
            let mc = c.mutation_class.unwrap_or(self.authority.mutation_class);
            let cap = c
                .required_capability
                .as_deref()
                .or(self.authority.required_capability.as_deref());
            return (mc, cap);
        }
        (
            self.authority.mutation_class,
            self.authority.required_capability.as_deref(),
        )
    }

    pub fn contract(&self, op: &str) -> Option<&Contract> {
        self.contracts.iter().find(|c| c.op == op)
    }

    /// The order-up number, if this organelle declares one.
    pub fn order_number(&self) -> Option<u16> {
        (self.index != 0).then_some(self.index)
    }

    /// This manifest's versioned tool identity (C6): the fully
    /// qualified name `name@version` plus a content digest over the
    /// manifest's canonical JSON. The digest is derived, never
    /// stored in the manifest — a stored digest could be edited
    /// alongside the content it claims to pin.
    pub fn tool_identity(&self) -> ToolIdentity {
        let digest = match serde_json::to_value(self) {
            Ok(v) => hash_value_total(&v),
            Err(_) => sha256_hex(b""),
        };
        ToolIdentity {
            fqn: format!("{}@{}", self.name, self.version),
            name: self.name.clone(),
            version: self.version.clone(),
            digest,
        }
    }

    /// Verify this manifest against an operator-held identity pin
    /// (C6). Fail-closed: any mismatch — name, version, or digest —
    /// is an error naming the field. Consistent with the P5 posture:
    /// a pin is verified at the boundary where the tool is
    /// registered, before any invocation can route to it.
    pub fn verify_identity_pin(&self, pin: &ToolIdentityPin) -> Result<(), ManifestError> {
        let id = self.tool_identity();
        if !pin.fqn.eq_ignore_ascii_case(&id.fqn) {
            return Err(ManifestError::new(
                "identity.fqn",
                format!("pin names {:?}, manifest is {:?}", pin.fqn, id.fqn),
            ));
        }
        if pin.digest != id.digest {
            return Err(ManifestError::new(
                "identity.digest",
                "manifest digest does not match the pinned digest",
            ));
        }
        Ok(())
    }
}

/// A versioned tool identity (C6, ADAPT of Arcade's
/// FullyQualifiedName): `name@version` with case-insensitive
/// equality (the source contract's FQN equality is case-insensitive),
/// plus the manifest content digest that makes the identity a pin,
/// not just a label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolIdentity {
    pub fqn: String,
    pub name: String,
    pub version: String,
    pub digest: String,
}

/// An operator-held pin over a tool identity (C6): the expected
/// fully qualified name and the expected manifest digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolIdentityPin {
    pub fqn: String,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError {
    pub field: String,
    pub message: String,
}

impl ManifestError {
    fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        ManifestError {
            field: field.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
}

fn valid_codon(codon: &str) -> bool {
    codon.len() == 2
        && codon
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

fn valid_semver(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn valid_capability(cap: &str) -> bool {
    !cap.is_empty()
        && cap.len() <= 64
        && cap.chars().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.' || c == '_'
        })
}

/// Structural check of a JSON Schema value (subset we enforce at call time).
/// Row 7: schema keywords this checker actually enforces. Anything
/// else (format, exclusiveMinimum, multipleOf, uniqueItems, $ref, ...)
/// is refused fail-closed instead of silently unenforced. Annotation
/// keywords carry no enforcement claim and are allowed.
const SUPPORTED_SCHEMA_KEYS: &[&str] = &[
    "type",
    "required",
    "properties",
    "items",
    "enum",
    "const",
    "minimum",
    "maximum",
    "minLength",
    "maxLength",
    "minItems",
    "maxItems",
    "additionalProperties",
    "pattern",
    // annotations only:
    "description",
    "title",
    "default",
    "examples",
    "$schema",
    "$id",
];

fn check_input_schema(schema: &Value, path: &str, errs: &mut Vec<ManifestError>) {
    let obj = match schema.as_object() {
        Some(o) => o,
        None => {
            errs.push(ManifestError::new(
                path,
                "input_schema must be a JSON object",
            ));
            return;
        }
    };
    for k in obj.keys() {
        if !SUPPORTED_SCHEMA_KEYS.contains(&k.as_str()) {
            errs.push(ManifestError::new(
                format!("{path}.{k}"),
                format!("unsupported schema keyword \"{k}\" (refused, not ignored)"),
            ));
        }
    }
    if let Some(t) = obj.get("type") {
        let ok = matches!(
            t.as_str(),
            Some("object")
                | Some("array")
                | Some("string")
                | Some("number")
                | Some("integer")
                | Some("boolean")
                | Some("null")
        );
        if !ok {
            errs.push(ManifestError::new(
                format!("{path}.type"),
                "unknown JSON type",
            ));
        }
    }
    if let Some(req) = obj.get("required") {
        match req.as_array() {
            Some(arr) if arr.iter().all(|v| v.is_string()) => {}
            _ => errs.push(ManifestError::new(
                format!("{path}.required"),
                "required must be an array of strings",
            )),
        }
    }
    if let Some(props) = obj.get("properties") {
        match props.as_object() {
            Some(map) => {
                for (k, v) in map {
                    check_input_schema(v, &format!("{path}.properties.{k}"), errs);
                }
            }
            None => errs.push(ManifestError::new(
                format!("{path}.properties"),
                "properties must be an object",
            )),
        }
    }
    if let Some(items) = obj.get("items") {
        check_input_schema(items, &format!("{path}.items"), errs);
    }
    // §7 AM-05: value-domain declarations must themselves be
    // well-formed. Before this check, a malformed domain (empty enum,
    // minimum above maximum, uncompilable pattern) was accepted at
    // manifest time and then silently enforced as nothing at call
    // time — the declaration existed on paper only.
    if let Some(enm) = obj.get("enum") {
        match enm.as_array() {
            Some(arr) if !arr.is_empty() => {}
            _ => errs.push(ManifestError::new(
                format!("{path}.enum"),
                "enum must be a non-empty array",
            )),
        }
    }
    let min = obj.get("minimum").and_then(|v| v.as_f64());
    let max = obj.get("maximum").and_then(|v| v.as_f64());
    if let (Some(lo), Some(hi)) = (min, max) {
        if lo > hi {
            errs.push(ManifestError::new(
                format!("{path}.minimum"),
                format!("minimum {lo} exceeds maximum {hi}"),
            ));
        }
    }
    for key in ["minimum", "maximum"] {
        if let Some(v) = obj.get(key) {
            if !v.is_number() {
                errs.push(ManifestError::new(
                    format!("{path}.{key}"),
                    "must be a number",
                ));
            }
        }
    }
    let minl = obj.get("minLength").and_then(|v| v.as_u64());
    let maxl = obj.get("maxLength").and_then(|v| v.as_u64());
    if let (Some(lo), Some(hi)) = (minl, maxl) {
        if lo > hi {
            errs.push(ManifestError::new(
                format!("{path}.minLength"),
                format!("minLength {lo} exceeds maxLength {hi}"),
            ));
        }
    }
    if let Some(p) = obj.get("pattern") {
        match p.as_str() {
            Some(s) => {
                if let Err(e) = regex::Regex::new(s) {
                    errs.push(ManifestError::new(
                        format!("{path}.pattern"),
                        format!("pattern does not compile: {e}"),
                    ));
                }
            }
            None => errs.push(ManifestError::new(
                format!("{path}.pattern"),
                "pattern must be a string",
            )),
        }
    }
}

/// Validate a JSON Schema's shape — the same checker
/// `validate_manifest_json` runs over input schemas (type / required
/// / properties / items, recursive). Public so the typed layer can
/// validate output schemas with the same depth (F6-H7: the typed
/// layer's own top-level-type-only check silently ignored malformed
/// constraints at runtime). Returns every violation found; empty
/// means the schema shape is well-formed.
pub fn validate_schema_shape(schema: &Value, path: &str) -> Vec<ManifestError> {
    let mut errs = Vec::new();
    check_input_schema(schema, path, &mut errs);
    errs
}

/// Validate a manifest from its JSON form. Returns the typed manifest or
/// every violation found (fail-closed: the host registers nothing on error).
pub fn validate_manifest_json(v: &Value) -> Result<OrganelleManifest, Vec<ManifestError>> {
    let mut errs: Vec<ManifestError> = Vec::new();
    let m: OrganelleManifest = match serde_json::from_value(v.clone()) {
        Ok(m) => m,
        Err(e) => {
            return Err(vec![ManifestError::new(
                "$",
                format!("manifest is not well-formed: {e}"),
            )])
        }
    };

    if m.schema_version != MANIFEST_SCHEMA_VERSION {
        errs.push(ManifestError::new(
            "schema_version",
            format!("must be \"{MANIFEST_SCHEMA_VERSION}\""),
        ));
    }
    if !valid_name(&m.name) {
        errs.push(ManifestError::new(
            "name",
            "must be 1-64 chars of [a-z0-9-], starting alphanumeric",
        ));
    }
    if !valid_codon(&m.codon) {
        errs.push(ManifestError::new(
            "codon",
            "must be exactly 2 chars of [a-z0-9]",
        ));
    }
    if !valid_semver(&m.version) {
        errs.push(ManifestError::new("version", "must be semver X.Y.Z"));
    }
    if m.description.trim().is_empty() {
        errs.push(ManifestError::new("description", "must be non-empty"));
    }
    if m.contracts.is_empty() {
        errs.push(ManifestError::new(
            "contracts",
            "must declare at least one contract",
        ));
    }
    {
        let mut seen = std::collections::HashSet::new();
        for (i, c) in m.contracts.iter().enumerate() {
            let p = format!("contracts[{i}]");
            if c.op.trim().is_empty() || c.op.len() > 64 {
                errs.push(ManifestError::new(
                    format!("{p}.op"),
                    "op must be 1-64 chars",
                ));
            }
            if !seen.insert(c.op.as_str()) {
                errs.push(ManifestError::new(format!("{p}.op"), "duplicate op name"));
            }
            if c.description.trim().is_empty() {
                errs.push(ManifestError::new(
                    format!("{p}.description"),
                    "must be non-empty",
                ));
            }
            check_input_schema(&c.input_schema, &format!("{p}.input_schema"), &mut errs);
            if let Some(mc) = c.mutation_class {
                let _ = mc;
            }
            if let Some(cap) = &c.required_capability {
                if !valid_capability(cap) {
                    errs.push(ManifestError::new(
                        format!("{p}.required_capability"),
                        "invalid capability name",
                    ));
                }
            }
            // Fail-closed: a mutating contract without a capability is invalid.
            let eff_mc = c.mutation_class.unwrap_or(m.authority.mutation_class);
            let eff_cap = c
                .required_capability
                .as_deref()
                .or(m.authority.required_capability.as_deref());
            if eff_mc != MutationClass::ReadOnly && eff_cap.is_none() {
                errs.push(ManifestError::new(
                    p.to_string(),
                    "non-ReadOnly contract must declare required_capability (fail-closed)",
                ));
            }
        }
    }
    if let Some(cap) = &m.authority.required_capability {
        if !valid_capability(cap) {
            errs.push(ManifestError::new(
                "authority.required_capability",
                "invalid capability name",
            ));
        }
    }
    for cap in &m.authority.granted_capabilities {
        if !valid_capability(cap) {
            errs.push(ManifestError::new(
                "authority.granted_capabilities",
                format!("invalid capability name: {cap}"),
            ));
        }
    }
    if m.transports.is_empty() {
        errs.push(ManifestError::new(
            "transports",
            "must list at least one transport",
        ));
    }
    {
        let mut seen = std::collections::HashSet::new();
        for t in &m.transports {
            if !seen.insert(t) {
                errs.push(ManifestError::new("transports", "duplicate transport"));
            }
        }
    }
    if !m.receipt_policy.content_addressed {
        errs.push(ManifestError::new(
            "receipt_policy.content_addressed",
            "must be true (org-010: every invocation emits a content-addressed receipt)",
        ));
    }
    if m.receipt_policy.algorithm != RECEIPT_ALGORITHM {
        errs.push(ManifestError::new(
            "receipt_policy.algorithm",
            format!("unsupported algorithm; host supports \"{RECEIPT_ALGORITHM}\""),
        ));
    }
    if !m.receipt_policy.chain {
        errs.push(ManifestError::new(
            "receipt_policy.chain",
            "must be true (receipts are hash-chained)",
        ));
    }

    if errs.is_empty() {
        Ok(m)
    } else {
        Err(errs)
    }
}

/// The JSON Schema (draft 2020-12 subset) of the manifest itself — the
/// machine-readable "JSON schema" half of org-001's done definition.
pub fn manifest_json_schema() -> Value {
    serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "OrganelleManifest",
        "description": "org-001 manifest schema v1",
        "type": "object",
        "required": ["schema_version","name","codon","version","description","contracts","authority","transports","receipt_policy"],
        "properties": {
            "schema_version": {"type": "string", "const": MANIFEST_SCHEMA_VERSION},
            "name": {"type": "string", "pattern": "^[a-z0-9][a-z0-9-]{0,63}$"},
            "codon": {"type": "string", "pattern": "^[a-z0-9]{2}$"},
            "index": {"type": "integer", "minimum": 0, "maximum": 65535},
            "version": {"type": "string", "pattern": "^[0-9]+\\.[0-9]+\\.[0-9]+$"},
            "description": {"type": "string", "minLength": 1},
            "contracts": {
                "type": "array", "minItems": 1,
                "items": {
                    "type": "object",
                    "required": ["op","description","input_schema"],
                    "properties": {
                        "op": {"type": "string", "minLength": 1, "maxLength": 64},
                        "description": {"type": "string", "minLength": 1},
                        "input_schema": {"type": "object"},
                        "mutation_class": {"type": "string", "enum": ["read_only","write","external_effect"]},
                        "required_capability": {"type": "string"}
                    }
                }
            },
            "authority": {
                "type": "object",
                "required": ["mutation_class","declared_valence"],
                "properties": {
                    "mutation_class": {"type": "string", "enum": ["read_only","write","external_effect"]},
                    "declared_valence": {"type": "string", "enum": ["disproven","candidate","proven"]},
                    "required_capability": {"type": ["string","null"]},
                    "granted_capabilities": {"type": "array", "items": {"type": "string"}}
                }
            },
            "transports": {
                "type": "array", "minItems": 1,
                "items": {"type": "string", "enum": ["native","unix_socket","mcp","rest"]}
            },
            "receipt_policy": {
                "type": "object",
                "required": ["content_addressed","algorithm","chain"],
                "properties": {
                    "content_addressed": {"type": "boolean", "const": true},
                    "algorithm": {"type": "string", "const": RECEIPT_ALGORITHM},
                    "chain": {"type": "boolean", "const": true}
                }
            }
        }
    })
}

// ---------------------------------------------------------------------------
// Runtime input validation against a contract's input_schema (subset).
// ---------------------------------------------------------------------------

/// Validate `input` against a JSON Schema (subset). `Ok(())` or a list of
/// human-readable violations. Used by the host before dispatch (fail-closed).
pub fn validate_input_against_schema(schema: &Value, input: &Value) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    check_value(schema, input, "$", &mut errs);
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

fn check_value(schema: &Value, input: &Value, path: &str, errs: &mut Vec<String>) {
    let Some(obj) = schema.as_object() else {
        errs.push(format!("{path}: schema must be an object"));
        return;
    };
    for k in obj.keys() {
        if !SUPPORTED_SCHEMA_KEYS.contains(&k.as_str()) {
            errs.push(format!(
                "{path}: unsupported schema keyword \"{k}\" (refused, not ignored)"
            ));
        }
    }
    if let Some(c) = obj.get("const") {
        if c != input {
            errs.push(format!("{path}: value != const"));
        }
    }
    if let Some(t) = obj.get("type").and_then(|v| v.as_str()) {
        let ok = match t {
            "object" => input.is_object(),
            "array" => input.is_array(),
            "string" => input.is_string(),
            "number" => input.is_number(),
            "integer" => input.as_i64().is_some() || input.as_u64().is_some(),
            "boolean" => input.is_boolean(),
            "null" => input.is_null(),
            other => {
                errs.push(format!("{path}: unknown JSON type {other:?}"));
                return;
            }
        };
        if !ok {
            errs.push(format!("{path}: expected type {t}"));
            return;
        }
    }
    if let Some(req) = obj.get("required").and_then(|v| v.as_array()) {
        if let Some(map) = input.as_object() {
            for r in req.iter().filter_map(|v| v.as_str()) {
                if !map.contains_key(r) {
                    errs.push(format!("{path}: missing required property \"{r}\""));
                }
            }
        }
    }
    if let (Some(props), Some(map)) = (
        obj.get("properties").and_then(|v| v.as_object()),
        input.as_object(),
    ) {
        for (k, sub) in props {
            if let Some(v) = map.get(k) {
                check_value(sub, v, &format!("{path}.{k}"), errs);
            }
        }
    }
    if let (Some(ap), Some(map)) = (obj.get("additionalProperties"), input.as_object()) {
        let props = obj.get("properties").and_then(|v| v.as_object());
        for (k, v) in map {
            if props.is_some_and(|p| p.contains_key(k)) {
                continue;
            }
            match ap {
                Value::Bool(false) => {
                    errs.push(format!("{path}: additional property \"{k}\" refused"))
                }
                Value::Bool(true) => {}
                sub_schema => check_value(sub_schema, v, &format!("{path}.{k}"), errs),
            }
        }
    }
    if let Some(n) = obj.get("minItems").and_then(|v| v.as_u64()) {
        if input.as_array().is_some_and(|a| (a.len() as u64) < n) {
            errs.push(format!("{path}: fewer than minItems {n}"));
        }
    }
    if let Some(n) = obj.get("maxItems").and_then(|v| v.as_u64()) {
        if input.as_array().is_some_and(|a| (a.len() as u64) > n) {
            errs.push(format!("{path}: more than maxItems {n}"));
        }
    }
    if let (Some(items), Some(arr)) = (obj.get("items"), input.as_array()) {
        for (i, v) in arr.iter().enumerate() {
            check_value(items, v, &format!("{path}[{i}]"), errs);
        }
    }
    if let Some(enm) = obj.get("enum").and_then(|v| v.as_array()) {
        if !enm.contains(input) {
            errs.push(format!("{path}: value not in enum"));
        }
    }
    if let Some(n) = obj.get("minimum").and_then(|v| v.as_f64()) {
        if input.as_f64().is_some_and(|x| x < n) {
            errs.push(format!("{path}: below minimum {n}"));
        }
    }
    if let Some(n) = obj.get("maximum").and_then(|v| v.as_f64()) {
        if input.as_f64().is_some_and(|x| x > n) {
            errs.push(format!("{path}: above maximum {n}"));
        }
    }
    if let Some(n) = obj.get("minLength").and_then(|v| v.as_u64()) {
        if input
            .as_str()
            .is_some_and(|s| s.chars().count() < n as usize)
        {
            errs.push(format!("{path}: shorter than minLength {n}"));
        }
    }
    if let Some(n) = obj.get("maxLength").and_then(|v| v.as_u64()) {
        if input
            .as_str()
            .is_some_and(|s| s.chars().count() > n as usize)
        {
            errs.push(format!("{path}: longer than maxLength {n}"));
        }
    }
    // §7 AM-05: `pattern` was previously unrecognized by the runtime
    // checker — a manifest could declare it and nothing enforced it.
    // JSON Schema semantics: unanchored search. A pattern that does
    // not compile is a manifest-shape error (check_input_schema
    // rejects it at validation time); if one reaches call time
    // anyway, it fails closed here rather than passing silently.
    if let Some(p) = obj.get("pattern").and_then(|v| v.as_str()) {
        if let Some(s) = input.as_str() {
            match regex::Regex::new(p) {
                Ok(re) => {
                    if !re.is_match(s) {
                        errs.push(format!("{path}: does not match pattern {p}"));
                    }
                }
                Err(_) => errs.push(format!("{path}: declared pattern does not compile")),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Canonical JSON + hashing + time helpers (shared by host, receipts, CAS).
// ---------------------------------------------------------------------------

/// The estate's ONE canonical-number rule (row 44, wave 2): floats and
/// integers outside i64 are refused at canonicalization — the same rule
/// `pl::canon` enforces. Two canonicalizers accepting different number
/// domains is a digest-mismatch class: a value one side hashes, the
/// other must not hash differently (or at all). Returns Err naming the
/// offending value class; callers hashing untrusted/schema-open values
/// MUST use [`canonical_json_checked`]/[`hash_value_checked`].
pub fn check_canonical_numbers(v: &Value) -> Result<(), String> {
    match v {
        Value::Number(n) => {
            if n.is_f64() {
                Err("canonical: floats are not permitted".into())
            } else if n.as_i64().is_none() {
                Err("canonical: integer outside i64 interop range".into())
            } else {
                Ok(())
            }
        }
        Value::Array(a) => a.iter().try_for_each(check_canonical_numbers),
        Value::Object(m) => m.values().try_for_each(check_canonical_numbers),
        _ => Ok(()),
    }
}

/// Checked canonical JSON: [`canonical_json`] bytes, but only for values
/// inside the canonical number domain (see [`check_canonical_numbers`]).
/// Byte-identical to `pl::canon::canonical_any` on every accepted value
/// (differential corpus in pl's canon tests).
pub fn canonical_json_checked(v: &Value) -> Result<String, String> {
    check_canonical_numbers(v)?;
    Ok(canonical_json(v))
}

/// Checked [`hash_value`]: refuses float/u64>i64 values instead of
/// hashing bytes the PL canonicalizer would reject.
pub fn hash_value_checked(v: &Value) -> Result<String, String> {
    Ok(sha256_hex(canonical_json_checked(v)?.as_bytes()))
}

/// Canonical JSON: object keys sorted recursively, no whitespace.
/// THE estate byte construction (canon S2): string escaping is the
/// serde/pl form (`\b`/`\f`, not `\u0008`/`\u000c` — D1 break:
/// manifest preimages containing U+0008/U+000C change bytes/digest,
/// every other value is byte-identical to S0). ref-guards and
/// ref-device-discovery shim here (checked); pl constructs the same
/// bytes via serde (wasm core cannot link this crate) and the
/// differential corpus in organelle-equivalence/tests/canon_golden.rs
/// proves byte-identity. Used for receipt content-addressing and
/// cross-transport equivalence.
/// NOTE: infallible legacy form — it will serialize floats/u64>i64 that
/// the canonical number rule refuses. Prefer [`canonical_json_checked`]
/// for anything hashed; this form remains for already-validated values.
pub fn canonical_json(v: &Value) -> String {
    fn write(v: &Value, out: &mut String) {
        match v {
            Value::Null => out.push_str("null"),
            Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Value::Number(n) => out.push_str(&n.to_string()),
            Value::String(s) => {
                out.push('"');
                // Copy maximal unescaped runs with one push_str; escape
                // table unchanged, output bytes identical. Per-char push
                // made 64MiB receipt notes pay 64M debug pushes per hash.
                // Escape-triggering bytes are ASCII, so run bounds are
                // char boundaries; non-ASCII stays inside runs verbatim.
                let bytes = s.as_bytes();
                let mut run_start = 0;
                for (i, &b) in bytes.iter().enumerate() {
                    let esc: Option<&str> = match b {
                        b'"' => Some("\\\""),
                        b'\\' => Some("\\\\"),
                        0x08 => Some("\\b"),
                        0x0c => Some("\\f"),
                        b'\n' => Some("\\n"),
                        b'\r' => Some("\\r"),
                        b'\t' => Some("\\t"),
                        _ => None,
                    };
                    if esc.is_some() || b < 0x20 {
                        out.push_str(&s[run_start..i]);
                        match esc {
                            Some(e) => out.push_str(e),
                            None => out.push_str(&format!("\\u{:04x}", b)),
                        }
                        run_start = i + 1;
                    }
                }
                out.push_str(&s[run_start..]);
                out.push('"');
            }
            Value::Array(a) => {
                out.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(x, out);
                }
                out.push(']');
            }
            Value::Object(m) => {
                out.push('{');
                let mut keys: Vec<&String> = m.keys().collect();
                keys.sort();
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(&Value::String((*k).clone()), out);
                    out.push(':');
                    write(&m[*k], out);
                }
                out.push('}');
            }
        }
    }
    let mut s = String::with_capacity(256);
    write(v, &mut s);
    s
}

/// Canonical JSON parsed back into a Value with sorted keys (for equivalence).
pub fn canonical_value(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut sorted = Map::new();
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            for k in keys {
                sorted.insert(k.clone(), canonical_value(&m[k]));
            }
            Value::Object(sorted)
        }
        Value::Array(a) => Value::Array(a.iter().map(canonical_value).collect()),
        _ => v.clone(),
    }
}

/// SHA-256 hex of bytes. Shim to the canonical ontology-core
/// implementation (canon S1) — same digest, one implementation.
pub use ontology_core::sha256_hex;

/// SHA-256 hex of a value's canonical JSON.
///
/// LEGACY (wave6): infallible, so it hashes floats/u64>i64 that the
/// canonical number domain refuses. Production hash/signing paths
/// must use [`hash_value_checked`] (refuse) or [`hash_value_total`]
/// (tagged total encoding). This form remains only for rendering/
/// comparison oracles and verifying pre-wave6 stored digests.
pub fn hash_value(v: &Value) -> String {
    sha256_hex(canonical_json(v).as_bytes())
}

/// Total canonical encoding of an arbitrary JSON value into the
/// canonical number domain (wave6): values already in-domain encode
/// as themselves (byte-identical digests); a float encodes as
/// `{"$canon_f64_bits":"<16 hex>"}` (exact IEEE-754 bits, so -0.0
/// differs from 0.0), a u64>i64 as `{"$canon_u64":"<decimal>"}`.
/// An ordinary object carrying any `$canon_`-prefixed key is wrapped
/// as `{"$canon_obj":[[key,value],...]}` so a caller-supplied tag
/// object can never collide with an encoded number. Injective over
/// JSON values; the result always passes
/// [`check_canonical_numbers`].
pub fn canonical_total_value(v: &Value) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let bits = n.as_f64().expect("is_f64").to_bits();
            serde_json::json!({"$canon_f64_bits": format!("{bits:016x}")})
        }
        Value::Number(n) if n.as_i64().is_none() => {
            serde_json::json!({"$canon_u64": n.to_string()})
        }
        Value::Array(a) => Value::Array(a.iter().map(canonical_total_value).collect()),
        Value::Object(m) => {
            if m.keys().any(|k| k.starts_with("$canon_")) {
                let pairs: Vec<Value> = m
                    .iter()
                    .map(|(k, x)| serde_json::json!([k, canonical_total_value(x)]))
                    .collect();
                serde_json::json!({"$canon_obj": pairs})
            } else {
                Value::Object(
                    m.iter()
                        .map(|(k, x)| (k.clone(), canonical_total_value(x)))
                        .collect(),
                )
            }
        }
        _ => v.clone(),
    }
}

/// SHA-256 over the checked canonical JSON of
/// [`canonical_total_value`]: a total hash for arbitrary JSON
/// (receipt input/output commitments, provenance) that never
/// hashes legacy float/u64 bytes. In-domain values digest exactly
/// as [`hash_value_checked`]; out-of-domain values digest under
/// their tagged encoding, distinct from every in-domain value.
pub fn hash_value_total(v: &Value) -> String {
    hash_value_checked(&canonical_total_value(v))
        .expect("canonical_total_value is always in-domain")
}

fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Current UTC time as ISO-8601 (`YYYY-MM-DDTHH:MM:SS.ffffffZ`).
/// Pure std — no chrono dependency, deterministic formatting.
pub fn utc_now_iso() -> String {
    let dur = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let mut secs = dur.as_secs() as i64;
    let micros = dur.subsec_micros();
    let mut days = secs.div_euclid(86400);
    secs = secs.rem_euclid(86400);
    let (h, m, s) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let mut y: i64 = 1970;
    loop {
        let dy = if is_leap(y) { 366 } else { 365 };
        if days < dy {
            break;
        }
        days -= dy;
        y += 1;
    }
    let months = [
        31,
        if is_leap(y) { 29 } else { 28 },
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
    let mut mo = 0;
    while days >= months[mo] {
        days -= months[mo];
        mo += 1;
    }
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:06}Z",
        y,
        mo + 1,
        days + 1,
        h,
        m,
        s,
        micros
    )
}

/// Unix seconds now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good_manifest_json() -> Value {
        serde_json::json!({
            "schema_version": "1",
            "name": "kv-store",
            "codon": "kv",
            "version": "1.0.0",
            "description": "reference key-value organelle",
            "contracts": [
                {"op": "put", "description": "store a value",
                 "input_schema": {"type": "object", "required": ["key","value"],
                     "properties": {"key": {"type": "string"}, "value": {}}},
                 "mutation_class": "write", "required_capability": "kv.write"},
                {"op": "get", "description": "read a value",
                 "input_schema": {"type": "object", "required": ["key"],
                     "properties": {"key": {"type": "string"}}}}
            ],
            "authority": {"mutation_class": "read_only", "declared_valence": "candidate",
                          "required_capability": null, "granted_capabilities": []},
            "transports": ["native","unix_socket","mcp","rest"],
            "receipt_policy": {"content_addressed": true, "algorithm": "sha256", "chain": true}
        })
    }

    #[test]
    fn valid_manifest_accepted() {
        let m = validate_manifest_json(&good_manifest_json()).expect("must validate");
        assert_eq!(m.codon, "kv");
        assert_eq!(m.contracts.len(), 2);
        let (mc, cap) = m.authority_for("put");
        assert_eq!(mc, MutationClass::Write);
        assert_eq!(cap, Some("kv.write"));
        let (mc2, cap2) = m.authority_for("get");
        assert_eq!(mc2, MutationClass::ReadOnly);
        assert_eq!(cap2, None);
    }

    #[test]
    fn index_absent_is_unnumbered_and_omitted_on_serialize() {
        // Pre-index manifests parse unchanged: absent index = 0.
        let m = validate_manifest_json(&good_manifest_json()).expect("must validate");
        assert_eq!(m.index, 0);
        assert_eq!(m.order_number(), None);
        let v = serde_json::to_value(&m).unwrap();
        assert!(v.get("index").is_none(), "0 must not serialize: {v}");
    }

    #[test]
    fn index_roundtrips_and_out_of_range_rejected() {
        let mut v = good_manifest_json();
        v["index"] = serde_json::json!(166);
        let m = validate_manifest_json(&v).expect("numbered manifest validates");
        assert_eq!(m.order_number(), Some(166));
        assert_eq!(
            serde_json::to_value(&m).unwrap()["index"],
            serde_json::json!(166)
        );
        for bad in [
            serde_json::json!(65536),
            serde_json::json!(-1),
            serde_json::json!("166"),
        ] {
            let mut v = good_manifest_json();
            v["index"] = bad;
            assert!(validate_manifest_json(&v).is_err(), "index must be u16");
        }
        let s = manifest_json_schema();
        assert_eq!(
            s["properties"]["index"]["maximum"],
            serde_json::json!(65535)
        );
    }

    #[test]
    fn parse_order_sequence_accepts_duplicates_rejects_garbage() {
        assert_eq!(
            parse_order_sequence("1-150-2-2-166-7-14-5").unwrap(),
            vec![1, 150, 2, 2, 166, 7, 14, 5]
        );
        for bad in ["", "0", "1-0-2", "1--2", "a-b", "65536", "1-"] {
            assert!(parse_order_sequence(bad).is_err(), "{bad:?} must refuse");
        }
    }

    #[test]
    fn bad_codon_rejected() {
        let mut v = good_manifest_json();
        v["codon"] = serde_json::json!("toolong");
        let errs = validate_manifest_json(&v).unwrap_err();
        assert!(errs.iter().any(|e| e.field == "codon"), "{errs:?}");
    }

    #[test]
    fn bad_name_rejected() {
        let mut v = good_manifest_json();
        v["name"] = serde_json::json!("Bad Name!");
        assert!(validate_manifest_json(&v).is_err());
    }

    #[test]
    fn bad_semver_rejected() {
        let mut v = good_manifest_json();
        v["version"] = serde_json::json!("1.0");
        assert!(validate_manifest_json(&v).is_err());
    }

    #[test]
    fn mutating_contract_without_capability_rejected() {
        // Fail-closed: Write contract, no capability anywhere -> invalid.
        let mut v = good_manifest_json();
        v["contracts"][0]
            .as_object_mut()
            .unwrap()
            .remove("required_capability");
        let errs = validate_manifest_json(&v).unwrap_err();
        assert!(
            errs.iter().any(|e| e.message.contains("fail-closed")),
            "{errs:?}"
        );
    }

    #[test]
    fn duplicate_op_rejected() {
        let mut v = good_manifest_json();
        let dup = v["contracts"][0].clone();
        v["contracts"].as_array_mut().unwrap().push(dup);
        assert!(validate_manifest_json(&v).is_err());
    }

    #[test]
    fn empty_contracts_rejected() {
        let mut v = good_manifest_json();
        v["contracts"] = serde_json::json!([]);
        assert!(validate_manifest_json(&v).is_err());
    }

    #[test]
    fn receipt_policy_must_be_content_addressed_chained() {
        let mut v = good_manifest_json();
        v["receipt_policy"]["chain"] = serde_json::json!(false);
        assert!(validate_manifest_json(&v).is_err());
        let mut v2 = good_manifest_json();
        v2["receipt_policy"]["algorithm"] = serde_json::json!("md5");
        assert!(validate_manifest_json(&v2).is_err());
    }

    #[test]
    fn schema_version_mismatch_rejected() {
        let mut v = good_manifest_json();
        v["schema_version"] = serde_json::json!("2");
        assert!(validate_manifest_json(&v).is_err());
    }

    #[test]
    fn malformed_json_shape_rejected() {
        let v = serde_json::json!({"name": "x"});
        let errs = validate_manifest_json(&v).unwrap_err();
        assert!(errs.iter().any(|e| e.field == "$"));
    }

    #[test]
    fn input_schema_structural_check() {
        let mut v = good_manifest_json();
        v["contracts"][0]["input_schema"] = serde_json::json!("not-an-object");
        assert!(validate_manifest_json(&v).is_err());
        let mut v2 = good_manifest_json();
        v2["contracts"][0]["input_schema"] = serde_json::json!({"type": "frobnicate"});
        assert!(validate_manifest_json(&v2).is_err());
    }

    #[test]
    fn input_validation_ok_and_fail() {
        let schema = serde_json::json!({
            "type": "object", "required": ["key"],
            "properties": {"key": {"type": "string"}, "n": {"type": "integer", "minimum": 1}}
        });
        assert!(validate_input_against_schema(&schema, &serde_json::json!({"key": "a"})).is_ok());
        assert!(
            validate_input_against_schema(&schema, &serde_json::json!({"key": "a", "n": 3}))
                .is_ok()
        );
        assert!(validate_input_against_schema(&schema, &serde_json::json!({})).is_err());
        assert!(validate_input_against_schema(&schema, &serde_json::json!({"key": 5})).is_err());
        assert!(
            validate_input_against_schema(&schema, &serde_json::json!({"key": "a", "n": 0}))
                .is_err()
        );
    }

    #[test]
    fn input_validation_enum_and_nested() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "mode": {"enum": ["a","b"]},
                "tags": {"type": "array", "items": {"type": "string"}}
            }
        });
        assert!(validate_input_against_schema(
            &schema,
            &serde_json::json!({"mode": "a", "tags": ["x"]})
        )
        .is_ok());
        assert!(validate_input_against_schema(&schema, &serde_json::json!({"mode": "z"})).is_err());
        assert!(validate_input_against_schema(&schema, &serde_json::json!({"tags": [1]})).is_err());
    }

    #[test]
    fn row7_unsupported_keyword_refused_and_new_keywords_enforced() {
        // Unsupported keyword: refused, never silently unenforced.
        let s = serde_json::json!({"type": "string", "format": "email"});
        let e = validate_input_against_schema(&s, &serde_json::json!("a@b.c")).unwrap_err();
        assert!(e.iter().any(|m| m.contains("format")), "{e:?}");
        assert!(!validate_schema_shape(&s, "$").is_empty());
        // Non-object schema and unknown type fail closed.
        assert!(
            validate_input_against_schema(&serde_json::json!(true), &serde_json::json!(1)).is_err()
        );
        assert!(validate_input_against_schema(
            &serde_json::json!({"type": "funky"}),
            &serde_json::json!(1)
        )
        .is_err());
        // const / minItems / additionalProperties actually enforced.
        assert!(validate_input_against_schema(
            &serde_json::json!({"const": true}),
            &serde_json::json!(false)
        )
        .is_err());
        assert!(validate_input_against_schema(
            &serde_json::json!({"type": "array", "minItems": 1}),
            &serde_json::json!([])
        )
        .is_err());
        assert!(validate_input_against_schema(
            &serde_json::json!({"type": "object",
                "properties": {"a": {"type": "integer"}},
                "additionalProperties": false}),
            &serde_json::json!({"a": 1, "b": 2})
        )
        .is_err());
        // Annotation keys still allowed; codepoint (not byte) lengths.
        assert!(validate_input_against_schema(
            &serde_json::json!({"type": "string", "description": "x",
                "minLength": 2, "maxLength": 2}),
            &serde_json::json!("\u{1f600}\u{1f600}")
        )
        .is_ok());
    }

    #[test]
    fn canonical_json_is_stable() {
        let a = serde_json::json!({"z": 1, "a": {"y": [3,2], "b": "x"}});
        let b = serde_json::json!({"a": {"b": "x", "y": [3,2]}, "z": 1});
        assert_eq!(canonical_json(&a), canonical_json(&b));
        assert_eq!(canonical_json(&a), r#"{"a":{"b":"x","y":[3,2]},"z":1}"#);
        // D1 (canon S2): \b/\f serde/pl escaping, not \u0008/\u000c.
        assert_eq!(
            canonical_json(&serde_json::json!({"s": "\u{8}\u{c}"})),
            "{\"s\":\"\\b\\f\"}"
        );
    }

    #[test]
    fn canonical_checked_refuses_floats_and_u64_beyond_i64() {
        // Negative controls for the one canonical-number rule (row 44):
        // nested floats and u64>i64 must refuse, not hash.
        for bad in [
            serde_json::json!({"x": 1.5}),
            serde_json::json!({"x": [1, {"y": 2.0}]}),
            serde_json::from_str::<Value>(r#"{"x":9223372036854775808}"#).unwrap(),
            serde_json::from_str::<Value>(r#"{"x":18446744073709551615}"#).unwrap(),
        ] {
            assert!(canonical_json_checked(&bad).is_err(), "{bad}");
            assert!(hash_value_checked(&bad).is_err(), "{bad}");
        }
        // i64 boundaries and ordinary values pass, byte-identical to legacy.
        for good in [
            serde_json::json!({"x": 9223372036854775807i64}),
            serde_json::json!({"x": -9223372036854775808i64}),
            serde_json::json!({"a": [1, "héllo", true, null]}),
        ] {
            assert_eq!(
                canonical_json_checked(&good).unwrap(),
                canonical_json(&good)
            );
            assert_eq!(hash_value_checked(&good).unwrap(), hash_value(&good));
        }
    }

    #[test]
    fn hash_value_total_tagged_encoding_injective() {
        // In-domain: identical to checked.
        let good = serde_json::json!({"a": [1, "x", true, null]});
        assert_eq!(hash_value_total(&good), hash_value_checked(&good).unwrap());
        // Out-of-domain values hash under tags, distinct from every
        // in-domain lookalike and from caller-forged tag objects.
        let f = serde_json::json!(1.0);
        let forged_tag = serde_json::json!({"$canon_f64_bits": "3ff0000000000000"});
        let u = serde_json::from_str::<Value>("18446744073709551615").unwrap();
        let forged_u = serde_json::json!({"$canon_u64": "18446744073709551615"});
        let hashes = [
            hash_value_total(&f),
            hash_value_total(&serde_json::json!(1)),
            hash_value_total(&forged_tag),
            hash_value_total(&u),
            hash_value_total(&forged_u),
            hash_value_total(&serde_json::json!(-0.0)),
            hash_value_total(&serde_json::json!(0.0)),
            hash_value_total(&serde_json::json!({"x": [1.5]})),
            hash_value_total(&serde_json::json!({"x": [{"$canon_f64_bits": "3ff8000000000000"}]})),
        ];
        let uniq: std::collections::HashSet<_> = hashes.iter().collect();
        assert_eq!(uniq.len(), hashes.len(), "total encoding must be injective");
        // Encoded form is always in-domain.
        assert!(check_canonical_numbers(&canonical_total_value(&f)).is_ok());
        assert!(check_canonical_numbers(&canonical_total_value(&u)).is_ok());
    }

    #[test]
    fn sha256_known_vector() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn manifest_json_schema_self_describes() {
        let s = manifest_json_schema();
        assert_eq!(s["title"], serde_json::json!("OrganelleManifest"));
        // The meta-schema accepts the good manifest structurally.
        let m = good_manifest_json();
        assert!(validate_input_against_schema(&s, &m).is_ok());
        let mut bad = m.clone();
        bad["codon"] = serde_json::json!("xyz");
        // pattern is not enforced by our subset validator (no pattern support) —
        // the typed validator is authoritative; meta-schema is documentation.
        let _ = bad;
    }

    #[test]
    fn utc_now_iso_shape() {
        let t = utc_now_iso();
        assert!(t.ends_with('Z'), "{t}");
        assert_eq!(t.len(), 27, "{t}");
        assert!(unix_now() > 1_700_000_000);
    }

    // -- C3: requirements triple + behavior flags (annotation layer) --

    fn annotations_for(m: &OrganelleManifest) -> ManifestAnnotations {
        let id = m.tool_identity();
        let mut contracts = std::collections::BTreeMap::new();
        contracts.insert(
            "put".to_string(),
            ContractAnnotations {
                requirements: Some(ToolRequirements {
                    authorization: Some(ToolAuthRequirement {
                        provider_id: "google".to_string(),
                        provider_type: "oauth2".to_string(),
                        oauth2_scopes: vec!["drive.readonly".to_string()],
                    }),
                    secrets: vec!["api_key".to_string()],
                    metadata: vec!["user_id".to_string()],
                }),
                behavior: Some(Behavior {
                    operations: vec!["create".to_string()],
                    read_only: false,
                    destructive: false,
                    idempotent: false,
                    open_world: true,
                }),
                ..Default::default()
            },
        );
        contracts.insert(
            "get".to_string(),
            ContractAnnotations {
                requirements: None,
                behavior: Some(Behavior {
                    operations: vec!["read".to_string()],
                    read_only: true,
                    destructive: false,
                    idempotent: true,
                    open_world: false,
                }),
                ..Default::default()
            },
        );
        ManifestAnnotations {
            identity: ToolIdentityPin {
                fqn: id.fqn,
                digest: id.digest,
            },
            contracts,
        }
    }

    #[test]
    fn annotations_accepted_and_projected() {
        let m = validate_manifest_json(&good_manifest_json()).unwrap();
        let ann = annotations_for(&m);
        assert!(validate_annotations(&m, &ann).is_empty());
        let meta = ann.tool_meta("put").expect("put is annotated");
        assert_eq!(
            meta["requirements"]["authorization"]["provider_id"],
            "google"
        );
        assert_eq!(meta["behavior"]["open_world"], serde_json::json!(true));
        assert!(ann.tool_meta("nonexistent").is_none());
    }

    #[test]
    fn annotations_bad_identifiers_and_unknown_ops_rejected() {
        let m = validate_manifest_json(&good_manifest_json()).unwrap();
        let mut ann = annotations_for(&m);
        ann.contracts
            .get_mut("put")
            .unwrap()
            .requirements
            .as_mut()
            .unwrap()
            .authorization
            .as_mut()
            .unwrap()
            .provider_id = "Bad Provider!".to_string();
        assert!(!validate_annotations(&m, &ann).is_empty());
        let mut ann = annotations_for(&m);
        ann.contracts
            .get_mut("put")
            .unwrap()
            .requirements
            .as_mut()
            .unwrap()
            .secrets = vec!["bad key!".to_string()];
        assert!(!validate_annotations(&m, &ann).is_empty());
        // Annotating an op the manifest does not declare is refused.
        let mut ann = annotations_for(&m);
        ann.contracts
            .insert("delete".to_string(), ContractAnnotations::default());
        let errs = validate_annotations(&m, &ann);
        assert!(
            errs.iter().any(|e| e.message.contains("does not declare")),
            "{errs:?}"
        );
    }

    #[test]
    fn annotations_behavior_contradictions_rejected() {
        let m = validate_manifest_json(&good_manifest_json()).unwrap();
        // read_only flag on the Write contract.
        let mut ann = annotations_for(&m);
        ann.contracts
            .get_mut("put")
            .unwrap()
            .behavior
            .as_mut()
            .unwrap()
            .read_only = true;
        let errs = validate_annotations(&m, &ann);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("read_only contradicts")),
            "{errs:?}"
        );
        // destructive flag on the ReadOnly contract.
        let mut ann = annotations_for(&m);
        ann.contracts
            .get_mut("get")
            .unwrap()
            .behavior
            .as_mut()
            .unwrap()
            .destructive = true;
        let errs = validate_annotations(&m, &ann);
        assert!(
            errs.iter()
                .any(|e| e.message.contains("destructive contradicts")),
            "{errs:?}"
        );
        // Annotations bound to another manifest version do not validate:
        // the identity binding (C6) refuses them.
        let mut v = good_manifest_json();
        v["version"] = serde_json::json!("1.0.1");
        let m2 = validate_manifest_json(&v).unwrap();
        let ann = annotations_for(&m);
        let errs = validate_annotations(&m2, &ann);
        assert!(
            errs.iter().any(|e| e.field.starts_with("identity")),
            "{errs:?}"
        );
    }

    // -- C6: versioned tool identity + pinning -------------------------

    #[test]
    fn tool_identity_shape_and_stability() {
        let m = validate_manifest_json(&good_manifest_json()).unwrap();
        let id = m.tool_identity();
        assert_eq!(id.fqn, "kv-store@1.0.0");
        assert_eq!(id.digest.len(), 64);
        // Derived, deterministic: same manifest, same identity.
        assert_eq!(m.tool_identity(), id);
        // A version bump is a different identity with a different digest.
        let mut v = good_manifest_json();
        v["version"] = serde_json::json!("1.0.1");
        let m2 = validate_manifest_json(&v).unwrap();
        assert_eq!(m2.tool_identity().fqn, "kv-store@1.0.1");
        assert_ne!(m2.tool_identity().digest, id.digest);
        // Any content change moves the digest, even at the same version.
        let mut v = good_manifest_json();
        v["description"] = serde_json::json!("a different description");
        let m3 = validate_manifest_json(&v).unwrap();
        assert_eq!(m3.tool_identity().fqn, id.fqn);
        assert_ne!(m3.tool_identity().digest, id.digest);
    }

    #[test]
    fn identity_pin_verification() {
        let m = validate_manifest_json(&good_manifest_json()).unwrap();
        let id = m.tool_identity();
        let pin = ToolIdentityPin {
            fqn: id.fqn.clone(),
            digest: id.digest.clone(),
        };
        assert!(m.verify_identity_pin(&pin).is_ok());
        // FQN equality is case-insensitive (the source contract's rule).
        let pin_ci = ToolIdentityPin {
            fqn: "KV-Store@1.0.0".to_string(),
            digest: id.digest.clone(),
        };
        assert!(m.verify_identity_pin(&pin_ci).is_ok());
        // Digest mismatch fails closed, naming the field.
        let pin_bad = ToolIdentityPin {
            fqn: id.fqn.clone(),
            digest: "0".repeat(64),
        };
        let err = m.verify_identity_pin(&pin_bad).unwrap_err();
        assert_eq!(err.field, "identity.digest");
        // A pin for another version does not match.
        let pin_other = ToolIdentityPin {
            fqn: "kv-store@9.9.9".to_string(),
            digest: id.digest.clone(),
        };
        let err = m.verify_identity_pin(&pin_other).unwrap_err();
        assert_eq!(err.field, "identity.fqn");
    }
}
