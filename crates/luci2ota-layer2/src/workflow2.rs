//! WorkflowSpec v2: the typed port graph (OPERATION LOUISIANA fix 1,
//! implementing `TYPED-DAG-DESIGN.md`).
//!
//! v1 ([`crate::workflow`]) is a flat step list whose verification binding
//! is a name in a `verifies` field, enforced by a sequence scan. v2 makes
//! every dependency a typed data link: an input port's `source` IS the
//! edge. The trust boundary is a type — model output is `Proposal<T>`,
//! consumable only by `Check` subject ports (and `Obligation` subject
//! ports, per the design's §10 worked example); downstream computation
//! consumes `Verified<T>`. Routing raw proposal output into an effect is
//! not a rejected spec, it is an inexpressible one.
//!
//! There is deliberately **no `Any` type** (design §12, permanent
//! reject): an unclassifiable value gets a named record schema.
//!
//! The v1 authority model is preserved: the spec contains no policy
//! material; `WorkflowPolicy` reaches validation only as a caller-side
//! argument (doctrine default, or an [`AdmittedPolicy`] token minted by
//! the core gate). The spec's optional `max_ai_bps` is tighten-only
//! (design §3.4/§8.15): the effective cap is `min(spec, policy)` and can
//! never exceed the policy cap.

use luci2ota_core::{ContentDigest, TernaryVerdict};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use thiserror::Error;

pub use luci2ota_core::{AdmittedPolicy, WorkflowPolicy};

/// The only format tag a v2 spec may carry (check 1).
pub const FORMAT_V2: &str = "luci2ota.workflow/2";

/// Wave125: extended invisible/bidi identity set; bounded error echoes;
/// canonical identity names for spec/node/port/schema/input/output ids.
fn is_invisible(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                    | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                    | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if is_invisible(c) { '?' } else { c })
        .collect();
    if s.chars().nth(64).is_some() {
        out.push('\u{2026}');
    }
    out
}
fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && s.len() <= 256 && !s.chars().any(is_invisible)
}
fn type_depth(ty: &ValueType) -> usize {
    match ty {
        ValueType::Array(t)
        | ValueType::Optional(t)
        | ValueType::Proposal(t)
        | ValueType::Verified(t) => 1 + type_depth(t),
        _ => 1,
    }
}

// ---------------------------------------------------------------------------
// §2: the type system.
// ---------------------------------------------------------------------------

/// A port type. No `Any` variant exists; deserializing one is a format
/// error. `Record` names a schema in the spec's schema block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum ValueType {
    Null,
    Bool,
    Int,
    Float,
    String,
    File,
    Directory,
    Digest,
    Receipt,
    Verdict,
    ErrorRecord,
    Array(Box<ValueType>),
    Optional(Box<ValueType>),
    Record(String),
    /// Untrusted model output wrapping a payload of the inner type.
    Proposal(Box<ValueType>),
    /// A payload that has passed a check node.
    Verified(Box<ValueType>),
}

impl ValueType {
    /// True if this type is `Optional<_>` (the only valueless shape).
    pub fn is_optional(&self) -> bool {
        matches!(self, ValueType::Optional(_))
    }
    /// The payload type inside `Proposal<T>` / `Verified<T>`, if wrapped.
    pub fn taint_inner(&self) -> Option<&ValueType> {
        match self {
            ValueType::Proposal(t) | ValueType::Verified(t) => Some(t),
            _ => None,
        }
    }
}

/// A named schema: a record with typed fields, or an enum of string tags.
/// Matched by name + field-for-field definition (within one spec the
/// schemas block is the single definition, so name matching suffices;
/// schemas are digest-covered, so a silent edit is a different spec).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum SchemaDef {
    Record { fields: Vec<(String, ValueType)> },
    Enum { values: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordSchema {
    pub name: String,
    #[serde(flatten)]
    pub def: SchemaDef,
}

// ---------------------------------------------------------------------------
// §5.1: the closed predicate language.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictLiteral {
    Proven,
    Disproven,
    Unknown,
}

impl From<VerdictLiteral> for TernaryVerdict {
    fn from(v: VerdictLiteral) -> Self {
        match v {
            VerdictLiteral::Proven => TernaryVerdict::Proven,
            VerdictLiteral::Disproven => TernaryVerdict::Disproven,
            VerdictLiteral::Unknown => TernaryVerdict::Unknown,
        }
    }
}

/// A typed predicate over node-local port names. Total: no recursion
/// into calls, no arithmetic, no string matching.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Predicate {
    Eq(String, serde_json::Value),
    Ne(String, serde_json::Value),
    Lt(String, i64),
    Le(String, i64),
    Gt(String, i64),
    Ge(String, i64),
    IsNull(String),
    IsVerdict(String, VerdictLiteral),
    And(Vec<Predicate>),
    Or(Vec<Predicate>),
    Not(Box<Predicate>),
}

// ---------------------------------------------------------------------------
// §3/§4/§5/§6: nodes, ports, budgets, failure wiring.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Op,
    Proposal,
    Check,
    Obligation,
    Gate,
    Loop,
    Exit,
}

/// Where an input port's value comes from. This IS the edge (§1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PortSource {
    WorkflowInput(String),
    NodeOutput {
        node: String,
        port: String,
    },
    Literal(serde_json::Value),
    /// A loop-carried port, referenceable from inside a loop body.
    LoopCarried(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    MergeNested,
    MergeFlattened,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PickMethod {
    FirstNonNull,
    OnlyNonNull,
    AllNonNull,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputPort {
    pub name: String,
    pub ty: ValueType,
    #[serde(default)]
    pub default: Option<serde_json::Value>,
    /// The edge(s). Empty = unbound (legal only with a default or an
    /// `Optional` type).
    #[serde(default)]
    pub sources: Vec<PortSource>,
    #[serde(default)]
    pub merge: Option<MergeMethod>,
    #[serde(default)]
    pub pick: Option<PickMethod>,
}

impl InputPort {
    pub fn required(&self) -> bool {
        self.default.is_none() && !self.ty.is_optional()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputPort {
    pub name: String,
    pub ty: ValueType,
    /// Explicitly declared "kept for the record" (check 5's honest
    /// escape hatch): an unconsumed output without this is an error.
    #[serde(default)]
    pub terminal: bool,
}

/// §5.3 per-node budget. All values, where present, must be > 0.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budget {
    #[serde(default)]
    pub max_wall_ms: Option<u64>,
    #[serde(default)]
    pub max_tokens: Option<u64>,
    #[serde(default)]
    pub max_output_bytes: Option<u64>,
}

/// §6.1 error classes a retry/catch rule may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorClass {
    TemporaryFailure,
    PermanentFailure,
    BudgetExhausted,
    PostconditionViolated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Backoff {
    Fixed { ms: u64 },
    Linear { base_ms: u64 },
    Exponential { base_ms: u64, rate: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryRule {
    pub on: Vec<ErrorClass>,
    pub max_attempts: u32,
    pub backoff: Backoff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatchRule {
    /// `None` = catch any class.
    #[serde(default)]
    pub on: Option<Vec<ErrorClass>>,
    pub to: String,
}

/// §6.4: an obligation declaration, carried by an `Obligation` node. The
/// node's input port named `verdict_in` is the verdict wire; its other
/// input ports are the typed subjects under scrutiny.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObligationDecl {
    pub obligation_id: String,
    #[serde(default)]
    pub invariant: Option<u32>,
    /// Human-readable requirement. Documentation only; excluded from
    /// the digest's semantic core (design §9).
    #[serde(default)]
    pub statement: String,
    pub mandatory: bool,
}

/// §5.4: a loop-carried port. `init` is sourced outside the loop;
/// `next` must be a body node's output; types must be identical.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarriedPort {
    pub name: String,
    pub ty: ValueType,
    pub init: PortSource,
    pub next: PortSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum LoopBound {
    Literal(u32),
    /// Name of an `Int`-typed workflow input.
    Input(String),
}

/// The `Loop` node's payload: a bounded iteration over a body subgraph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoopSpec {
    pub body: Vec<Node>,
    pub carried: Vec<CarriedPort>,
    pub max_iterations: LoopBound,
    pub exit_when: Predicate,
}

/// The spec's receipt requirement (the extension's in-toto block,
/// carried over per design §9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptRequirement {
    pub predicate_type: String,
    pub required_fields: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    #[serde(default)]
    pub capability: Option<String>,
    /// Id of another v2 spec this `Op` invokes (§3.3).
    #[serde(default)]
    pub subworkflow: Option<String>,
    #[serde(default)]
    pub inputs: Vec<InputPort>,
    #[serde(default)]
    pub outputs: Vec<OutputPort>,
    /// Control-only ordering (§4.2): participates in the cycle check
    /// and nothing else.
    #[serde(default)]
    pub after: Vec<String>,
    #[serde(default)]
    pub when: Option<Predicate>,
    #[serde(default)]
    pub requires: Vec<Predicate>,
    #[serde(default)]
    pub ensures: Vec<Predicate>,
    #[serde(default)]
    pub budget: Budget,
    #[serde(default)]
    pub retry: Vec<RetryRule>,
    #[serde(default)]
    pub catch: Vec<CatchRule>,
    /// Present iff `kind == Obligation`.
    #[serde(default)]
    pub obligation: Option<ObligationDecl>,
    /// Present iff `kind == Loop`.
    #[serde(default)]
    pub loop_spec: Option<LoopSpec>,
    /// Documentation only; never operative, excluded from the digest.
    #[serde(default)]
    pub doc: String,
}

impl Node {
    pub fn input(&self, name: &str) -> Option<&InputPort> {
        self.inputs.iter().find(|p| p.name == name)
    }
    pub fn output(&self, name: &str) -> Option<&OutputPort> {
        self.outputs.iter().find(|p| p.name == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowInput {
    pub name: String,
    pub ty: ValueType,
    #[serde(default)]
    pub default: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowOutput {
    pub name: String,
    pub ty: ValueType,
    pub output_source: PortSource,
}

/// A v2 workflow specification: a typed port graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSpecV2 {
    pub format: String,
    pub id: String,
    #[serde(default)]
    pub schemas: Vec<RecordSchema>,
    #[serde(default)]
    pub inputs: Vec<WorkflowInput>,
    #[serde(default)]
    pub outputs: Vec<WorkflowOutput>,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub receipt: Option<ReceiptRequirement>,
    /// Tighten-only spec cap (design §3.4): the effective cap is
    /// `min(spec, policy)`; absent = the policy cap verbatim. The spec
    /// can never loosen the caller's cap.
    #[serde(default)]
    pub max_ai_bps: Option<u16>,
    /// Documentation only; excluded from the digest.
    #[serde(default)]
    pub doc: String,
}

/// An index of known v2 specs by id, for subworkflow resolution,
/// ratio flattening, and child-digest binding (§3.3/§8 checks 3, 10).
#[derive(Debug, Default)]
pub struct SpecIndex {
    specs: HashMap<String, WorkflowSpecV2>,
}

impl SpecIndex {
    pub fn new() -> Self {
        Self::default()
    }
    /// Insert a spec; returns false (keeping the first) on duplicate id
    /// (wave86: duplicates silently overwrote the earlier spec).
    pub fn insert(&mut self, spec: WorkflowSpecV2) -> bool {
        if !valid_name(&spec.id) || self.specs.contains_key(&spec.id) {
            return false;
        }
        self.specs.insert(spec.id.clone(), spec);
        true
    }
    pub fn get(&self, id: &str) -> Option<&WorkflowSpecV2> {
        self.specs.get(id)
    }
}

/// Record of a successful v2 validation (design §8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowValidationRecordV2 {
    pub workflow_id: String,
    /// Graph digest (§9): covers every operative field; `doc` and
    /// obligation `statement` prose are excluded.
    pub graph_digest: ContentDigest,
    pub policy_id: String,
    pub policy_version: u32,
    pub policy_digest: ContentDigest,
    pub effective_cap_bps: u16,
    /// Node counts by kind, over this spec's own graph (loop bodies
    /// counted, subworkflows NOT expanded).
    pub node_counts: BTreeMap<String, usize>,
    pub obligation_count: usize,
    /// Proposal count over the FLATTENED graph (subworkflows expanded
    /// by reference, loop bodies counted once) — the ratio's numerator.
    pub flattened_proposals: usize,
    pub flattened_total: usize,
}

// ---------------------------------------------------------------------------
// §8: the v2 validator. Every variant names the check that produced it.
// ---------------------------------------------------------------------------

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorkflowErrorV2 {
    #[error("workflow format `{0}` is not `luci2ota.workflow/2`")]
    BadFormat(String),
    #[error("workflow `{workflow}` has duplicate {what} `{name}`")]
    DuplicateName {
        workflow: String,
        what: &'static str,
        name: String,
    },
    #[error("workflow `{workflow}` node `{node}` references unknown {what} `{reference}`")]
    UnknownReference {
        workflow: String,
        node: String,
        what: &'static str,
        reference: String,
    },
    #[error("workflow `{workflow}` edge into node `{node}` port `{port}`: type {from:?} does not satisfy {to:?}")]
    TypeMismatch {
        workflow: String,
        node: String,
        port: String,
        from: ValueType,
        to: ValueType,
    },
    #[error("workflow `{workflow}` node `{node}` port `{port}`: {detail}")]
    PortError {
        workflow: String,
        node: String,
        port: String,
        detail: String,
    },
    #[error("workflow `{workflow}` node `{node}` output port `{port}` is neither consumed, exported, nor declared terminal")]
    DanglingOutput {
        workflow: String,
        node: String,
        port: String,
    },
    #[error("workflow `{workflow}` graph has a cycle through node `{node}`")]
    Cycle { workflow: String, node: String },
    #[error("workflow `{workflow}` catch edge from `{node}` to `{target}` creates a path back to the catcher or an ancestor")]
    CatchCycle {
        workflow: String,
        node: String,
        target: String,
    },
    #[error("workflow `{workflow}` subworkflow reference graph has a cycle at `{reference}`")]
    SubworkflowCycle { workflow: String, reference: String },
    #[error("workflow `{workflow}` Proposal<T> output of node `{node}` port `{port}` is consumed by an illegal consumer ({detail})")]
    ProposalContainment {
        workflow: String,
        node: String,
        port: String,
        detail: String,
    },
    #[error("workflow `{workflow}` Check node `{node}` is malformed: {detail}")]
    CheckShape {
        workflow: String,
        node: String,
        detail: String,
    },
    #[error("workflow `{workflow}` obligation `{obligation}` is incomplete: {detail}")]
    ObligationIncomplete {
        workflow: String,
        obligation: String,
        detail: String,
    },
    #[error("workflow `{workflow}` violates 95/5 doctrine: {proposals}/{total} flattened nodes exceeds cap {max_bps} bps")]
    AiRatioExceeded {
        workflow: String,
        proposals: usize,
        total: usize,
        max_bps: u16,
    },
    #[error("workflow `{workflow}` node `{node}` predicate is ill-typed: {detail}")]
    PredicateError {
        workflow: String,
        node: String,
        detail: String,
    },
    #[error("workflow `{workflow}` node `{node}` budget is invalid: {detail}")]
    BudgetError {
        workflow: String,
        node: String,
        detail: String,
    },
    #[error("workflow `{workflow}` node `{node}` failure wiring is invalid: {detail}")]
    FailureWiring {
        workflow: String,
        node: String,
        detail: String,
    },
    #[error("workflow `{0}` has no nodes")]
    EmptyGraph(String),
}

type VResult<T> = Result<T, WorkflowErrorV2>;

/// §2.3 edge compatibility: exact, optional widening, Verified→plain
/// unwrapping (a consumer may ignore verification; it may never
/// fabricate it). No numeric promotion, no string coercions, no
/// Proposal unwrapping.
fn compatible(source: &ValueType, target: &ValueType) -> bool {
    if source == target {
        return true;
    }
    match target {
        ValueType::Optional(t) => {
            compatible(source, t) || matches!(source, ValueType::Optional(s) if compatible(s, t))
        }
        _ => match source {
            // Verified<T> may feed a plain T port.
            ValueType::Verified(t) => compatible(t, target),
            _ => false,
        },
    }
}

/// Does a JSON literal value inhabit the given type? Literals exist
/// only for scalar/array/optional shapes — a File, Digest, Receipt or
/// tainted value can never be smuggled in as a literal.
fn literal_matches(value: &serde_json::Value, ty: &ValueType) -> bool {
    use serde_json::Value as V;
    match ty {
        ValueType::Null => value.is_null(),
        ValueType::Bool => value.is_boolean(),
        ValueType::Int => value.is_i64() || value.is_u64(),
        ValueType::Float => value.is_number(),
        ValueType::String => value.is_string(),
        ValueType::Array(t) => match value {
            V::Array(items) => items.iter().all(|i| literal_matches(i, t)),
            _ => false,
        },
        ValueType::Optional(t) => value.is_null() || literal_matches(value, t),
        _ => false,
    }
}

/// The kind tag used in validation-record node counts.
fn kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Op => "op",
        NodeKind::Proposal => "proposal",
        NodeKind::Check => "check",
        NodeKind::Obligation => "obligation",
        NodeKind::Gate => "gate",
        NodeKind::Loop => "loop",
        NodeKind::Exit => "exit",
    }
}

impl WorkflowSpecV2 {
    /// Graph digest (§9): BLAKE3, domain `luci2ota.workflow-spec.v2`,
    /// over the canonical JSON of the spec with `doc` strings and
    /// obligation `statement` prose scrubbed, plus — for each
    /// subworkflow node whose child is in `index` — the child's graph
    /// digest (a parent is a different spec when its child changes).
    pub fn graph_digest(&self, index: Option<&SpecIndex>) -> ContentDigest {
        let mut visiting = std::collections::HashSet::new();
        visiting.insert(self.id.clone());
        self.graph_digest_inner(index, &mut visiting)
    }

    fn graph_digest_inner(
        &self,
        index: Option<&SpecIndex>,
        visiting: &mut std::collections::HashSet<String>,
    ) -> ContentDigest {
        let mut scrubbed = self.clone();
        scrubbed.doc.clear();
        fn scrub_node(n: &mut Node) {
            n.doc.clear();
            if let Some(o) = &mut n.obligation {
                o.statement.clear();
            }
            if let Some(l) = &mut n.loop_spec {
                for b in &mut l.body {
                    scrub_node(b);
                }
            }
        }
        for n in &mut scrubbed.nodes {
            scrub_node(n);
        }
        let mut payload = serde_json::to_vec(&scrubbed).unwrap_or_default();
        if let Some(index) = index {
            let mut refs: Vec<&str> = self
                .nodes
                .iter()
                .filter_map(|n| n.subworkflow.as_deref())
                .collect();
            refs.sort_unstable();
            refs.dedup();
            for r in refs {
                if let Some(child) = index.get(r) {
                    // wave86: subworkflow cycles recursed to stack overflow
                    // in the direct API (validate caught them elsewhere).
                    // A back-edge contributes a fixed cycle marker instead.
                    if visiting.insert(r.to_string()) {
                        payload.extend_from_slice(
                            child.graph_digest_inner(Some(index), visiting).as_bytes(),
                        );
                        visiting.remove(r);
                    } else {
                        payload.extend_from_slice(b"luci2ota.subworkflow-cycle");
                        payload.extend_from_slice(r.as_bytes());
                    }
                }
            }
        }
        ContentDigest::hash_domain(b"luci2ota.workflow-spec.v2", &payload)
    }

    /// Validate under the doctrine-default policy (500 bps), no
    /// subworkflow index (specs referencing subworkflows need
    /// [`WorkflowSpecV2::validate_indexed`]).
    pub fn validate(&self) -> Result<WorkflowValidationRecordV2, WorkflowErrorV2> {
        self.validate_under(&WorkflowPolicy::default(), None)
    }

    /// Validate under the doctrine-default policy with a spec index.
    pub fn validate_indexed(
        &self,
        index: &SpecIndex,
    ) -> Result<WorkflowValidationRecordV2, WorkflowErrorV2> {
        self.validate_under(&WorkflowPolicy::default(), Some(index))
    }

    /// Validate against an ADMITTED policy (the only caller-minted
    /// route, exactly as v1 after battery M-6A).
    pub fn validate_with_policy(
        &self,
        policy: &AdmittedPolicy,
    ) -> Result<WorkflowValidationRecordV2, WorkflowErrorV2> {
        self.validate_under(policy.policy(), None)
    }

    /// Validate against an admitted policy with a spec index.
    pub fn validate_with_policy_indexed(
        &self,
        policy: &AdmittedPolicy,
        index: &SpecIndex,
    ) -> Result<WorkflowValidationRecordV2, WorkflowErrorV2> {
        self.validate_under(policy.policy(), Some(index))
    }

    fn validate_under(
        &self,
        policy: &WorkflowPolicy,
        index: Option<&SpecIndex>,
    ) -> Result<WorkflowValidationRecordV2, WorkflowErrorV2> {
        let wf = bounded(&self.id);
        // Check 1: format.
        if self.format != FORMAT_V2 {
            return Err(WorkflowErrorV2::BadFormat(bounded(&self.format)));
        }
        // Wave125: spec identity, spec cap range, receipt shape.
        if !valid_name(&self.id) {
            return Err(WorkflowErrorV2::PortError {
                workflow: wf.clone(),
                node: String::new(),
                port: String::new(),
                detail: "workflow id must be canonical (non-blank, unpadded, <=256, no control/invisible)".into(),
            });
        }
        if let Some(cap) = self.max_ai_bps {
            if cap > 10_000 {
                return Err(WorkflowErrorV2::PortError {
                    workflow: wf.clone(),
                    node: String::new(),
                    port: String::new(),
                    detail: "max_ai_bps must be <= 10000".into(),
                });
            }
        }
        if let Some(r) = &self.receipt {
            let mut seen = HashSet::new();
            if !valid_name(&r.predicate_type)
                || r.required_fields
                    .iter()
                    .any(|f| !valid_name(f) || !seen.insert(f.as_str()))
            {
                return Err(WorkflowErrorV2::PortError {
                    workflow: wf.clone(),
                    node: String::new(),
                    port: String::new(),
                    detail: "receipt predicate_type/required_fields must be canonical and unique"
                        .into(),
                });
            }
        }
        if self.nodes.is_empty() {
            return Err(WorkflowErrorV2::EmptyGraph(wf));
        }
        let ctx = Ctx {
            spec: self,
            index,
            workflow: &wf,
        };
        ctx.validate_graph(&self.nodes, Scope::Top)?;

        // Check 10: ratio over the flattened graph.
        let (proposals, total) = ctx.flattened_counts(&self.id, &mut HashSet::new())?;
        let effective_cap = match self.max_ai_bps {
            Some(spec_cap) => spec_cap.min(policy.max_ai_bps),
            None => policy.max_ai_bps,
        };
        if (proposals as u64) * 10_000 > u64::from(effective_cap) * (total as u64) {
            return Err(WorkflowErrorV2::AiRatioExceeded {
                workflow: wf.clone(),
                proposals,
                total,
                max_bps: effective_cap,
            });
        }

        // Node counts by kind (own graph; loop bodies included).
        let mut node_counts: BTreeMap<String, usize> = BTreeMap::new();
        fn count(nodes: &[Node], counts: &mut BTreeMap<String, usize>) {
            for n in nodes {
                *counts.entry(kind_name(n.kind).to_string()).or_default() += 1;
                if let Some(l) = &n.loop_spec {
                    count(&l.body, counts);
                }
            }
        }
        count(&self.nodes, &mut node_counts);
        let obligation_count = self
            .nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Obligation)
            .count();

        Ok(WorkflowValidationRecordV2 {
            workflow_id: self.id.clone(),
            graph_digest: self.graph_digest(index),
            policy_id: policy.policy_id.clone(),
            policy_version: policy.version,
            policy_digest: policy.digest(),
            effective_cap_bps: effective_cap,
            node_counts,
            obligation_count,
            flattened_proposals: proposals,
            flattened_total: total,
        })
    }
}

/// Which graph a validation pass is walking: the top-level spec, or a
/// loop body (whose sources may also name loop-carried ports and the
/// enclosing spec's workflow inputs).
enum Scope<'a> {
    Top,
    LoopBody { carried: &'a [CarriedPort] },
}

struct Ctx<'a> {
    spec: &'a WorkflowSpecV2,
    index: Option<&'a SpecIndex>,
    workflow: &'a str,
}

impl<'a> Ctx<'a> {
    fn dup(&self, what: &'static str, name: &str) -> WorkflowErrorV2 {
        WorkflowErrorV2::DuplicateName {
            workflow: bounded(self.workflow),
            what,
            name: bounded(name),
        }
    }
    fn unknown(&self, node: &str, what: &'static str, reference: &str) -> WorkflowErrorV2 {
        WorkflowErrorV2::UnknownReference {
            workflow: bounded(self.workflow),
            node: bounded(node),
            what,
            reference: bounded(reference),
        }
    }

    /// Flattened (proposals, total): subworkflows expanded by child
    /// digest identity (cycle-safe via the visiting set), loop bodies
    /// counted once.
    fn flattened_counts(
        &self,
        spec_id: &str,
        visiting: &mut HashSet<String>,
    ) -> VResult<(usize, usize)> {
        let spec = if spec_id == self.spec.id {
            self.spec
        } else {
            match self.index.and_then(|i| i.get(spec_id)) {
                Some(s) => s,
                None => {
                    return Err(WorkflowErrorV2::UnknownReference {
                        workflow: self.workflow.to_string(),
                        node: String::new(),
                        what: "subworkflow spec",
                        reference: spec_id.to_string(),
                    })
                }
            }
        };
        if !visiting.insert(spec_id.to_string()) {
            return Err(WorkflowErrorV2::SubworkflowCycle {
                workflow: self.workflow.to_string(),
                reference: spec_id.to_string(),
            });
        }
        let mut proposals = 0usize;
        let mut total = 0usize;
        fn walk(
            ctx: &Ctx,
            nodes: &[Node],
            visiting: &mut HashSet<String>,
            proposals: &mut usize,
            total: &mut usize,
        ) -> VResult<()> {
            for n in nodes {
                *total += 1;
                if n.kind == NodeKind::Proposal {
                    *proposals += 1;
                }
                if let Some(child) = &n.subworkflow {
                    let (p, t) = ctx.flattened_counts(child, visiting)?;
                    *proposals += p;
                    *total += t;
                }
                if let Some(l) = &n.loop_spec {
                    walk(ctx, &l.body, visiting, proposals, total)?;
                }
            }
            Ok(())
        }
        walk(self, &spec.nodes, visiting, &mut proposals, &mut total)?;
        visiting.remove(spec_id);
        Ok((proposals, total))
    }

    /// Resolve a source to its type within a node list's scope.
    fn source_type(
        &self,
        nodes: &[Node],
        scope: &Scope,
        source: &PortSource,
        from_node: &str,
    ) -> VResult<ValueType> {
        match source {
            PortSource::WorkflowInput(name) => self
                .spec
                .inputs
                .iter()
                .find(|i| &i.name == name)
                .map(|i| i.ty.clone())
                .ok_or_else(|| self.unknown(from_node, "workflow input", name)),
            PortSource::NodeOutput { node, port } => {
                let n = nodes
                    .iter()
                    .find(|n| &n.id == node)
                    .ok_or_else(|| self.unknown(from_node, "node", node))?;
                n.output(port)
                    .map(|p| p.ty.clone())
                    .ok_or_else(|| self.unknown(from_node, "output port", port))
            }
            PortSource::Literal(v) => Err(WorkflowErrorV2::PortError {
                workflow: self.workflow.to_string(),
                node: from_node.to_string(),
                port: String::new(),
                detail: format!(
                    "literal {v} has no source type; checked against the port directly"
                ),
            }),
            PortSource::LoopCarried(name) => match scope {
                Scope::LoopBody { carried } => carried
                    .iter()
                    .find(|c| &c.name == name)
                    .map(|c| c.ty.clone())
                    .ok_or_else(|| self.unknown(from_node, "loop-carried port", name)),
                Scope::Top => Err(self.unknown(from_node, "loop-carried port", name)),
            },
        }
    }

    /// Check one input port's wiring: existence (3), type compatibility
    /// incl. merge/pick (4), literal/default checks (4).
    fn check_input_port(
        &self,
        nodes: &[Node],
        scope: &Scope,
        node: &Node,
        port: &InputPort,
    ) -> VResult<()> {
        let wf = self.workflow;
        if let Some(d) = &port.default {
            if !literal_matches(d, &port.ty) {
                return Err(WorkflowErrorV2::PortError {
                    workflow: wf.into(),
                    node: node.id.clone(),
                    port: port.name.clone(),
                    detail: "default value does not inhabit the port type".into(),
                });
            }
        }
        if port.sources.is_empty() {
            // Check 5 (input half): a required port must be bound.
            if port.required() {
                return Err(WorkflowErrorV2::PortError {
                    workflow: wf.into(),
                    node: node.id.clone(),
                    port: port.name.clone(),
                    detail: "required input port has no source and no default".into(),
                });
            }
            return Ok(());
        }
        if port.sources.len() > 1 && port.merge.is_none() && port.pick.is_none() {
            return Err(WorkflowErrorV2::PortError {
                workflow: wf.into(),
                node: node.id.clone(),
                port: port.name.clone(),
                detail: "multi-source port carries no merge/pick annotation".into(),
            });
        }
        // Resolve each source's type (literals checked inline).
        let mut source_types: Vec<ValueType> = Vec::new();
        for s in &port.sources {
            match s {
                PortSource::Literal(v) => {
                    let lit_ty = match &port.ty {
                        ValueType::Optional(t) => (**t).clone(),
                        t => t.clone(),
                    };
                    if !literal_matches(v, &lit_ty) {
                        return Err(WorkflowErrorV2::PortError {
                            workflow: wf.into(),
                            node: node.id.clone(),
                            port: port.name.clone(),
                            detail: "literal source does not inhabit the port type".into(),
                        });
                    }
                    source_types.push(lit_ty);
                }
                _ => source_types.push(self.source_type(nodes, scope, s, &node.id)?),
            }
        }
        // Merge/pick combined-type rules (§4.1).
        if let Some(merge) = port.merge {
            let elem = match &port.ty {
                ValueType::Array(t) => (**t).clone(),
                _ => {
                    return Err(WorkflowErrorV2::PortError {
                        workflow: wf.into(),
                        node: node.id.clone(),
                        port: port.name.clone(),
                        detail: "merge-annotated port must be Array<T>-typed".into(),
                    })
                }
            };
            for st in &source_types {
                let ok = match merge {
                    MergeMethod::MergeNested => compatible(st, &elem),
                    MergeMethod::MergeFlattened => {
                        matches!(st, ValueType::Array(t) if compatible(t, &elem))
                    }
                };
                if !ok {
                    return Err(WorkflowErrorV2::TypeMismatch {
                        workflow: wf.into(),
                        node: node.id.clone(),
                        port: port.name.clone(),
                        from: st.clone(),
                        to: port.ty.clone(),
                    });
                }
            }
            return Ok(());
        }
        if let Some(pick) = port.pick {
            for st in &source_types {
                if !matches!(st, ValueType::Optional(_)) {
                    return Err(WorkflowErrorV2::PortError {
                        workflow: wf.into(),
                        node: node.id.clone(),
                        port: port.name.clone(),
                        detail: "pick-annotated port's sources must be Optional<T>".into(),
                    });
                }
            }
            let elem = match &source_types[0] {
                ValueType::Optional(t) => (**t).clone(),
                _ => unreachable!(),
            };
            let want = match pick {
                PickMethod::AllNonNull => ValueType::Array(Box::new(elem)),
                _ => elem,
            };
            if !compatible(&want, &port.ty) {
                return Err(WorkflowErrorV2::TypeMismatch {
                    workflow: wf.into(),
                    node: node.id.clone(),
                    port: port.name.clone(),
                    from: want,
                    to: port.ty.clone(),
                });
            }
            return Ok(());
        }
        // Single source: the plain edge rule (§2.3).
        let st = &source_types[0];
        if !compatible(st, &port.ty) {
            return Err(WorkflowErrorV2::TypeMismatch {
                workflow: wf.into(),
                node: node.id.clone(),
                port: port.name.clone(),
                from: st.clone(),
                to: port.ty.clone(),
            });
        }
        Ok(())
    }

    /// Predicate well-typedness (check 11) against a name→type scope.
    fn check_predicate(
        &self,
        node: &Node,
        pred: &Predicate,
        scope: &HashMap<String, ValueType>,
        what: &str,
    ) -> VResult<()> {
        let err = |detail: String| WorkflowErrorV2::PredicateError {
            workflow: self.workflow.to_string(),
            node: node.id.clone(),
            detail: format!("{what}: {detail}"),
        };
        match pred {
            Predicate::Eq(name, lit) | Predicate::Ne(name, lit) => {
                let ty = scope
                    .get(name)
                    .ok_or_else(|| err(format!("unknown port `{name}`")))?;
                if !literal_matches(lit, ty) {
                    Err(err(format!("literal does not inhabit port `{name}` type")))
                } else {
                    Ok(())
                }
            }
            Predicate::Lt(name, _)
            | Predicate::Le(name, _)
            | Predicate::Gt(name, _)
            | Predicate::Ge(name, _) => {
                let ty = scope
                    .get(name)
                    .ok_or_else(|| err(format!("unknown port `{name}`")))?;
                if matches!(ty, ValueType::Int | ValueType::Float) {
                    Ok(())
                } else {
                    Err(err(format!(
                        "ordering comparison over non-numeric port `{name}`"
                    )))
                }
            }
            Predicate::IsNull(name) => {
                if scope.contains_key(name) {
                    Ok(())
                } else {
                    Err(err(format!("unknown port `{name}`")))
                }
            }
            Predicate::IsVerdict(name, _) => {
                let ty = scope
                    .get(name)
                    .ok_or_else(|| err(format!("unknown port `{name}`")))?;
                if *ty == ValueType::Verdict {
                    Ok(())
                } else {
                    Err(err(format!("IsVerdict over non-Verdict port `{name}`")))
                }
            }
            Predicate::And(ps) | Predicate::Or(ps) => {
                // Wave125: vacuous And([])/Or([]) predicates accepted.
                if ps.is_empty() {
                    return Err(err("empty And/Or predicate".into()));
                }
                for p in ps {
                    self.check_predicate(node, p, scope, what)?;
                }
                Ok(())
            }
            Predicate::Not(p) => self.check_predicate(node, p, scope, what),
        }
    }
}

impl<'a> Ctx<'a> {
    /// Validate one node list (the top graph, or recursively a loop
    /// body). `outer_nodes` for a body = the enclosing spec's nodes,
    /// used only for catch-scope source comparison.
    fn validate_graph(&self, nodes: &[Node], scope: Scope) -> VResult<()> {
        let wf = bounded(self.workflow);
        // Wave125: node/port identity canonical; type nesting bounded
        // (error Debug echoes and recursive checks stay finite).
        for n in nodes {
            let bad_port = n
                .inputs
                .iter()
                .map(|p| (&p.name, &p.ty))
                .chain(n.outputs.iter().map(|p| (&p.name, &p.ty)))
                .any(|(name, ty)| !valid_name(name) || type_depth(ty) > 32);
            if !valid_name(&n.id)
                || bad_port
                || n.capability.as_deref().is_some_and(|c| !valid_name(c))
                || n.subworkflow.as_deref().is_some_and(|c| !valid_name(c))
                || n.obligation
                    .as_ref()
                    .is_some_and(|o| !valid_name(&o.obligation_id))
            {
                return Err(WorkflowErrorV2::PortError {
                    workflow: wf.clone(),
                    node: bounded(&n.id),
                    port: String::new(),
                    detail: "node/port/capability/subworkflow/obligation names must be canonical; type depth <= 32".into(),
                });
            }
            if let Some(l) = &n.loop_spec {
                let mut carried = HashSet::new();
                if l.carried
                    .iter()
                    .any(|c| !valid_name(&c.name) || !carried.insert(c.name.as_str()))
                {
                    return Err(WorkflowErrorV2::PortError {
                        workflow: wf.clone(),
                        node: bounded(&n.id),
                        port: String::new(),
                        detail: "loop carried port names must be canonical and unique".into(),
                    });
                }
            }
        }
        // Check 2 (graph-local part): node ids + port names unique.
        let mut node_ids: HashSet<&str> = HashSet::new();
        for n in nodes {
            if !node_ids.insert(n.id.as_str()) {
                return Err(self.dup("node id", &n.id));
            }
            let mut ports: HashSet<&str> = HashSet::new();
            for p in n
                .inputs
                .iter()
                .map(|p| &p.name)
                .chain(n.outputs.iter().map(|p| &p.name))
            {
                if !ports.insert(p.as_str()) {
                    return Err(self.dup("port name", p));
                }
            }
        }
        if matches!(scope, Scope::Top) {
            // Check 2 (spec-level part).
            let mut names: HashSet<&str> = HashSet::new();
            for i in &self.spec.inputs {
                if !names.insert(i.name.as_str()) {
                    return Err(self.dup("workflow input name", &i.name));
                }
                if let Some(d) = &i.default {
                    if !literal_matches(d, &i.ty) {
                        return Err(WorkflowErrorV2::PortError {
                            workflow: wf.clone(),
                            node: String::new(),
                            port: i.name.clone(),
                            detail: "workflow input default does not inhabit its type".into(),
                        });
                    }
                }
            }
            let mut onames: HashSet<&str> = HashSet::new();
            for o in &self.spec.outputs {
                if !onames.insert(o.name.as_str()) {
                    return Err(self.dup("workflow output name", &o.name));
                }
            }
            // Wave125: spec-level names canonical; enum schemas non-empty,
            // values canonical and unique.
            for name in self
                .spec
                .inputs
                .iter()
                .map(|i| &i.name)
                .chain(self.spec.outputs.iter().map(|o| &o.name))
                .chain(self.spec.schemas.iter().map(|s| &s.name))
            {
                if !valid_name(name) {
                    return Err(WorkflowErrorV2::PortError {
                        workflow: wf.clone(),
                        node: String::new(),
                        port: bounded(name),
                        detail: "workflow input/output/schema names must be canonical".into(),
                    });
                }
            }
            for s in &self.spec.schemas {
                if let SchemaDef::Enum { values } = &s.def {
                    let mut seen = HashSet::new();
                    if values.is_empty()
                        || values
                            .iter()
                            .any(|v| !valid_name(v) || !seen.insert(v.as_str()))
                    {
                        return Err(WorkflowErrorV2::PortError {
                            workflow: wf.clone(),
                            node: String::new(),
                            port: bounded(&s.name),
                            detail: "enum schema values must be non-empty, canonical, unique"
                                .into(),
                        });
                    }
                }
            }
            let mut snames: HashSet<&str> = HashSet::new();
            for s in &self.spec.schemas {
                if !snames.insert(s.name.as_str()) {
                    return Err(self.dup("schema name", &s.name));
                }
                if s.name == "Any" {
                    return Err(WorkflowErrorV2::PortError {
                        workflow: wf.clone(),
                        node: String::new(),
                        port: s.name.clone(),
                        detail: "a schema named `Any` would counterfeit the permanently rejected Any type".into(),
                    });
                }
            }
            // Schema references resolve (check 3, schema half) and
            // record fields are well-formed.
            fn check_ty_refs(ctx: &Ctx, ty: &ValueType, node: &str) -> VResult<()> {
                match ty {
                    ValueType::Record(name) => {
                        if ctx.spec.schemas.iter().any(|s| &s.name == name) {
                            Ok(())
                        } else {
                            Err(ctx.unknown(node, "schema", name))
                        }
                    }
                    ValueType::Array(t)
                    | ValueType::Optional(t)
                    | ValueType::Proposal(t)
                    | ValueType::Verified(t) => check_ty_refs(ctx, t, node),
                    _ => Ok(()),
                }
            }
            for s in &self.spec.schemas {
                if let SchemaDef::Record { fields } = &s.def {
                    let mut fnames: HashSet<&str> = HashSet::new();
                    for (fname, fty) in fields {
                        if !fnames.insert(fname.as_str()) {
                            return Err(self.dup("schema field name", fname));
                        }
                        check_ty_refs(self, fty, "")?;
                    }
                }
            }
            for i in &self.spec.inputs {
                check_ty_refs(self, &i.ty, "")?;
            }
            for o in &self.spec.outputs {
                check_ty_refs(self, &o.ty, "")?;
            }
        }

        let by_id: HashMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();

        // Consumption census for checks 5 (outputs) and 7 (containment):
        // (node, port) -> list of consuming (node, port, consumer kind).
        let mut consumers: HashMap<(&str, &str), Vec<(&str, &str, NodeKind)>> = HashMap::new();
        let mut exported: HashSet<(&str, &str)> = HashSet::new();
        for n in nodes {
            for p in &n.inputs {
                for s in &p.sources {
                    if let PortSource::NodeOutput { node, port } = s {
                        consumers
                            .entry((node.as_str(), port.as_str()))
                            .or_default()
                            .push((n.id.as_str(), p.name.as_str(), n.kind));
                    }
                }
            }
            if let Some(l) = &n.loop_spec {
                for c in &l.carried {
                    if let PortSource::NodeOutput { node, port } = &c.next {
                        consumers
                            .entry((node.as_str(), port.as_str()))
                            .or_default()
                            .push((n.id.as_str(), "next", NodeKind::Loop));
                    }
                }
            }
            for c in &n.catch {
                let _ = c;
            }
        }
        if matches!(scope, Scope::Top) {
            for o in &self.spec.outputs {
                if let PortSource::NodeOutput { node, port } = &o.output_source {
                    exported.insert((node.as_str(), port.as_str()));
                }
            }
        }

        let mut exit_count = 0usize;
        for n in nodes {
            // Check 3: after targets exist.
            for a in &n.after {
                if !by_id.contains_key(a.as_str()) {
                    return Err(self.unknown(&n.id, "after target", a));
                }
            }
            // Check 3: subworkflow references resolve (against the
            // index; a self-reference resolves to this spec).
            if let Some(child) = &n.subworkflow {
                let known = child == &self.spec.id
                    || self.index.map(|i| i.get(child).is_some()).unwrap_or(false);
                if !known {
                    return Err(self.unknown(&n.id, "subworkflow spec", child));
                }
                if n.kind != NodeKind::Op {
                    return Err(WorkflowErrorV2::PortError {
                        workflow: wf.clone(),
                        node: n.id.clone(),
                        port: String::new(),
                        detail: "only Op nodes may invoke a subworkflow".into(),
                    });
                }
            }
            // Schema references on this node's ports resolve.
            for p in n
                .inputs
                .iter()
                .map(|p| &p.ty)
                .chain(n.outputs.iter().map(|p| &p.ty))
            {
                fn refs(ctx: &Ctx, ty: &ValueType, node: &str) -> VResult<()> {
                    match ty {
                        ValueType::Record(name) => {
                            if ctx.spec.schemas.iter().any(|s| &s.name == name) {
                                Ok(())
                            } else {
                                Err(ctx.unknown(node, "schema", name))
                            }
                        }
                        ValueType::Array(t)
                        | ValueType::Optional(t)
                        | ValueType::Proposal(t)
                        | ValueType::Verified(t) => refs(ctx, t, node),
                        _ => Ok(()),
                    }
                }
                refs(self, p, &n.id)?;
            }
            // Checks 3+4+5(inputs): every input port's wiring.
            for p in &n.inputs {
                self.check_input_port(nodes, &scope, n, p)?;
            }
            // Check 12 (budget sanity, non-loop part).
            for (name, v) in [
                ("max_wall_ms", n.budget.max_wall_ms),
                ("max_tokens", n.budget.max_tokens),
                ("max_output_bytes", n.budget.max_output_bytes),
            ] {
                if v == Some(0) {
                    return Err(WorkflowErrorV2::BudgetError {
                        workflow: wf.clone(),
                        node: n.id.clone(),
                        detail: format!("{name} must be > 0 where present"),
                    });
                }
            }
            if n.kind == NodeKind::Proposal && n.budget.max_tokens.is_none() {
                return Err(WorkflowErrorV2::BudgetError {
                    workflow: wf.clone(),
                    node: n.id.clone(),
                    detail: "Proposal node carries no max_tokens budget: unbounded internal inference is unrepresentable".into(),
                });
            }
            // Check 11: predicates.
            let mut in_scope: HashMap<String, ValueType> = n
                .inputs
                .iter()
                .map(|p| (p.name.clone(), p.ty.clone()))
                .collect();
            if let Some(w) = &n.when {
                self.check_predicate(n, w, &in_scope, "when")?;
                // Skip semantics: a conditional node's outputs must
                // all be Optional (they take Null when skipped).
                for o in &n.outputs {
                    if !o.ty.is_optional() {
                        return Err(WorkflowErrorV2::PredicateError {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            detail: format!(
                                "conditional node output `{}` is not Optional-typed (skip yields Null)",
                                o.name
                            ),
                        });
                    }
                }
            }
            for r in &n.requires {
                self.check_predicate(n, r, &in_scope, "requires")?;
            }
            for (name, ty) in n.outputs.iter().map(|o| (o.name.clone(), o.ty.clone())) {
                in_scope.insert(name, ty);
            }
            for e in &n.ensures {
                self.check_predicate(n, e, &in_scope, "ensures")?;
            }
            // Check 13: failure wiring.
            for r in &n.retry {
                // Wave125: empty/duplicate error classes and zero backoff
                // were accepted (a retry rule that matches nothing).
                let mut classes = HashSet::new();
                let backoff_bad = match r.backoff {
                    Backoff::Fixed { ms } => ms == 0,
                    Backoff::Linear { base_ms } => base_ms == 0,
                    Backoff::Exponential { base_ms, rate } => base_ms == 0 || rate == 0,
                };
                if r.on.is_empty() || r.on.iter().any(|c| !classes.insert(*c)) || backoff_bad {
                    return Err(WorkflowErrorV2::FailureWiring {
                        workflow: wf.clone(),
                        node: bounded(&n.id),
                        detail:
                            "retry rule needs unique non-empty error classes and non-zero backoff"
                                .into(),
                    });
                }
                if r.max_attempts == 0 {
                    return Err(WorkflowErrorV2::FailureWiring {
                        workflow: wf.clone(),
                        node: n.id.clone(),
                        detail: "retry rule with max_attempts == 0".into(),
                    });
                }
            }
            for c in &n.catch {
                // Wave125: explicitly empty/duplicate catch classes accepted.
                if let Some(on) = &c.on {
                    let mut classes = HashSet::new();
                    if on.is_empty() || on.iter().any(|x| !classes.insert(*x)) {
                        return Err(WorkflowErrorV2::FailureWiring {
                            workflow: wf.clone(),
                            node: bounded(&n.id),
                            detail:
                                "catch rule classes must be non-empty and unique (None catches any)"
                                    .into(),
                        });
                    }
                }
                let target = by_id
                    .get(c.to.as_str())
                    .ok_or_else(|| self.unknown(&n.id, "catch target", &c.to))?;
                if !target.inputs.iter().any(|p| p.ty == ValueType::ErrorRecord) {
                    return Err(WorkflowErrorV2::FailureWiring {
                        workflow: wf.clone(),
                        node: n.id.clone(),
                        detail: format!(
                            "catch target `{}` declares no ErrorRecord input port",
                            c.to
                        ),
                    });
                }
                // Catch-target scoping (§6.2): its other required
                // inputs bind only from workflow inputs, literals, or
                // the same upstream sources the catching node bound.
                let catcher_sources: Vec<&PortSource> =
                    n.inputs.iter().flat_map(|p| p.sources.iter()).collect();
                for p in &target.inputs {
                    if p.ty == ValueType::ErrorRecord || !p.required() {
                        continue;
                    }
                    for s in &p.sources {
                        let ok = match s {
                            PortSource::WorkflowInput(_) | PortSource::Literal(_) => true,
                            PortSource::NodeOutput { .. } => {
                                catcher_sources.iter().any(|cs| *cs == s)
                            }
                            PortSource::LoopCarried(_) => false,
                        };
                        if !ok {
                            return Err(WorkflowErrorV2::FailureWiring {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                detail: format!(
                                    "catch target `{}` port `{}` binds outside the permitted scope",
                                    c.to, p.name
                                ),
                            });
                        }
                    }
                }
            }
            if n.kind == NodeKind::Exit {
                exit_count += 1;
                if exit_count > 1 {
                    return Err(WorkflowErrorV2::FailureWiring {
                        workflow: wf.clone(),
                        node: n.id.clone(),
                        detail: "more than one Exit node in the graph".into(),
                    });
                }
                for p in &n.inputs {
                    for s in &p.sources {
                        if let PortSource::NodeOutput { node, port } = s {
                            let sty = self.source_type(nodes, &scope, s, &n.id)?;
                            let _ = (node, port);
                            if !matches!(sty, ValueType::ErrorRecord | ValueType::Record(_)) {
                                return Err(WorkflowErrorV2::FailureWiring {
                                    workflow: wf.clone(),
                                    node: n.id.clone(),
                                    detail: "Exit inputs are limited to the outcome record and workflow inputs".into(),
                                });
                            }
                        }
                    }
                }
            }
            // Kind-specific shapes.
            match n.kind {
                NodeKind::Proposal => {
                    for o in &n.outputs {
                        if !matches!(o.ty, ValueType::Proposal(_)) {
                            return Err(WorkflowErrorV2::CheckShape {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                detail: format!(
                                    "Proposal node output `{}` is not Proposal<T>-typed",
                                    o.name
                                ),
                            });
                        }
                    }
                }
                NodeKind::Check => {
                    // §7: exactly one subject input, Proposal<T>; outputs
                    // verdict: Verdict and verified: Verified<T>, same T.
                    let subject =
                        n.input("subject")
                            .ok_or_else(|| WorkflowErrorV2::CheckShape {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                detail: "Check node has no `subject` input port".into(),
                            })?;
                    let inner = match &subject.ty {
                        ValueType::Proposal(t) => (**t).clone(),
                        _ => {
                            return Err(WorkflowErrorV2::CheckShape {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                detail: "`subject` port is not Proposal<T>-typed".into(),
                            })
                        }
                    };
                    if subject.sources.len() != 1 {
                        return Err(WorkflowErrorV2::CheckShape {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            detail: "`subject` must be fed by exactly one proposal output".into(),
                        });
                    }
                    match &subject.sources[0] {
                        PortSource::NodeOutput { node, port } => {
                            let src = by_id
                                .get(node.as_str())
                                .ok_or_else(|| self.unknown(&n.id, "node", node))?;
                            if src.kind != NodeKind::Proposal {
                                return Err(WorkflowErrorV2::CheckShape {
                                    workflow: wf.clone(),
                                    node: n.id.clone(),
                                    detail: format!(
                                        "`subject` is fed by `{node}/{port}`, which is not a Proposal node's output"
                                    ),
                                });
                            }
                        }
                        _ => {
                            return Err(WorkflowErrorV2::CheckShape {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                detail: "`subject` is not fed by a node output".into(),
                            })
                        }
                    }
                    let verdict =
                        n.output("verdict")
                            .ok_or_else(|| WorkflowErrorV2::CheckShape {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                detail: "Check node has no `verdict` output port".into(),
                            })?;
                    if verdict.ty != ValueType::Verdict {
                        return Err(WorkflowErrorV2::CheckShape {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            detail: "`verdict` output is not Verdict-typed".into(),
                        });
                    }
                    let verified_ok = n
                        .outputs
                        .iter()
                        .any(|o| o.ty == ValueType::Verified(Box::new(inner.clone())));
                    if !verified_ok {
                        return Err(WorkflowErrorV2::CheckShape {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            detail: "Check node has no Verified<T> output for the subject's payload type".into(),
                        });
                    }
                }
                NodeKind::Gate => {
                    if !n.inputs.iter().any(|p| p.ty == ValueType::Verdict) {
                        return Err(WorkflowErrorV2::CheckShape {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            detail: "Gate node consumes no Verdict input".into(),
                        });
                    }
                    for name in ["on_proven", "on_disproven", "on_unknown"] {
                        if n.output(name).is_none() {
                            return Err(WorkflowErrorV2::CheckShape {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                detail: format!("Gate node lacks the `{name}` output port"),
                            });
                        }
                    }
                }
                NodeKind::Obligation => {
                    let decl = n.obligation.as_ref().ok_or_else(|| {
                        WorkflowErrorV2::ObligationIncomplete {
                            workflow: wf.clone(),
                            obligation: n.id.clone(),
                            detail: "Obligation node carries no obligation declaration".into(),
                        }
                    })?;
                    // Check 9: completeness.
                    let verdict_in = n.input("verdict_in");
                    match verdict_in {
                        None => {
                            if decl.mandatory {
                                return Err(WorkflowErrorV2::ObligationIncomplete {
                                    workflow: wf.clone(),
                                    obligation: decl.obligation_id.clone(),
                                    detail: "mandatory obligation has no `verdict_in` port".into(),
                                });
                            }
                            if n.when.is_none() {
                                return Err(WorkflowErrorV2::ObligationIncomplete {
                                    workflow: wf.clone(),
                                    obligation: decl.obligation_id.clone(),
                                    detail: "non-mandatory obligation is unwired and carries no applicability `when`".into(),
                                });
                            }
                        }
                        Some(p) => {
                            if p.ty != ValueType::Verdict {
                                return Err(WorkflowErrorV2::ObligationIncomplete {
                                    workflow: wf.clone(),
                                    obligation: decl.obligation_id.clone(),
                                    detail: "`verdict_in` port is not Verdict-typed".into(),
                                });
                            }
                            if decl.mandatory && p.sources.is_empty() {
                                return Err(WorkflowErrorV2::ObligationIncomplete {
                                    workflow: wf.clone(),
                                    obligation: decl.obligation_id.clone(),
                                    detail: "mandatory obligation's `verdict_in` is unwired".into(),
                                });
                            }
                            if p.sources.len() > 1 {
                                return Err(WorkflowErrorV2::ObligationIncomplete {
                                    workflow: wf.clone(),
                                    obligation: decl.obligation_id.clone(),
                                    detail:
                                        "`verdict_in` must be wired from exactly one Verdict output"
                                            .into(),
                                });
                            }
                            if let Some(s) = p.sources.first() {
                                let sty = self.source_type(nodes, &scope, s, &n.id)?;
                                if sty != ValueType::Verdict {
                                    return Err(WorkflowErrorV2::ObligationIncomplete {
                                        workflow: wf.clone(),
                                        obligation: decl.obligation_id.clone(),
                                        detail: "`verdict_in` source is not a Verdict output"
                                            .into(),
                                    });
                                }
                            }
                            // Subject ports (all inputs other than
                            // verdict_in) must be wired if mandatory.
                            if decl.mandatory {
                                for p in &n.inputs {
                                    if p.name != "verdict_in"
                                        && p.sources.is_empty()
                                        && p.default.is_none()
                                    {
                                        return Err(WorkflowErrorV2::ObligationIncomplete {
                                            workflow: wf.clone(),
                                            obligation: decl.obligation_id.clone(),
                                            detail: format!(
                                                "mandatory obligation subject port `{}` is unwired",
                                                p.name
                                            ),
                                        });
                                    }
                                }
                            }
                        }
                    }
                    if n.output("verdict").map(|o| &o.ty) != Some(&ValueType::Verdict) {
                        return Err(WorkflowErrorV2::ObligationIncomplete {
                            workflow: wf.clone(),
                            obligation: decl.obligation_id.clone(),
                            detail: "Obligation node lacks a Verdict-typed `verdict` output".into(),
                        });
                    }
                }
                NodeKind::Loop => {
                    let l = n
                        .loop_spec
                        .as_ref()
                        .ok_or_else(|| WorkflowErrorV2::BudgetError {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            detail: "Loop node carries no loop_spec".into(),
                        })?;
                    // Check 12 (loop part).
                    match &l.max_iterations {
                        LoopBound::Literal(v) => {
                            if *v == 0 {
                                return Err(WorkflowErrorV2::BudgetError {
                                    workflow: wf.clone(),
                                    node: n.id.clone(),
                                    detail: "loop max_iterations must be >= 1".into(),
                                });
                            }
                        }
                        LoopBound::Input(name) => {
                            let ty = self
                                .spec
                                .inputs
                                .iter()
                                .find(|i| &i.name == name)
                                .map(|i| &i.ty)
                                .ok_or_else(|| self.unknown(&n.id, "workflow input", name))?;
                            if *ty != ValueType::Int {
                                return Err(WorkflowErrorV2::BudgetError {
                                    workflow: wf.clone(),
                                    node: n.id.clone(),
                                    detail: "loop max_iterations input is not Int-typed".into(),
                                });
                            }
                        }
                    }
                    for c in &l.carried {
                        // `init` may be a literal (§3.2 defaults are
                        // literals too); literals check against the
                        // carried type directly, never via source_type.
                        if let PortSource::Literal(v) = &c.init {
                            if !literal_matches(v, &c.ty) {
                                return Err(WorkflowErrorV2::PortError {
                                    workflow: wf.clone(),
                                    node: n.id.clone(),
                                    port: c.name.clone(),
                                    detail: "literal `init` does not match the carried port's type"
                                        .into(),
                                });
                            }
                        } else {
                            let init_ty = self.source_type(nodes, &scope, &c.init, &n.id)?;
                            if init_ty != c.ty {
                                return Err(WorkflowErrorV2::TypeMismatch {
                                    workflow: wf.clone(),
                                    node: n.id.clone(),
                                    port: c.name.clone(),
                                    from: init_ty,
                                    to: c.ty.clone(),
                                });
                            }
                        }
                        match &c.next {
                            PortSource::NodeOutput { node, port } => {
                                let bn =
                                    l.body.iter().find(|b| &b.id == node).ok_or_else(|| {
                                        self.unknown(&n.id, "loop body node", node)
                                    })?;
                                let bt =
                                    bn.output(port).map(|p| p.ty.clone()).ok_or_else(|| {
                                        self.unknown(&n.id, "loop body output port", port)
                                    })?;
                                if bt != c.ty {
                                    return Err(WorkflowErrorV2::TypeMismatch {
                                        workflow: wf.clone(),
                                        node: n.id.clone(),
                                        port: c.name.clone(),
                                        from: bt,
                                        to: c.ty.clone(),
                                    });
                                }
                            }
                            _ => {
                                return Err(WorkflowErrorV2::PortError {
                                    workflow: wf.clone(),
                                    node: n.id.clone(),
                                    port: c.name.clone(),
                                    detail: "carried port `next` must be a loop body node's output"
                                        .into(),
                                })
                            }
                        }
                        // The loop must emit the carried port and the
                        // exhaustion-distinguishing outcome port.
                        if n.output(&c.name).map(|o| &o.ty) != Some(&c.ty) {
                            return Err(WorkflowErrorV2::PortError {
                                workflow: wf.clone(),
                                node: n.id.clone(),
                                port: c.name.clone(),
                                detail:
                                    "Loop node does not emit its carried port with the carried type"
                                        .into(),
                            });
                        }
                    }
                    if n.output("outcome").map(|o| &o.ty) != Some(&ValueType::Verdict) {
                        return Err(WorkflowErrorV2::PortError {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            port: "outcome".into(),
                            detail: "Loop node lacks the Verdict `outcome` port distinguishing exit-by-condition from bound-exhausted".into(),
                        });
                    }
                    // exit_when scope: carried ports + body verdict
                    // outputs (addressed by port name).
                    let mut exit_scope: HashMap<String, ValueType> = HashMap::new();
                    for c in &l.carried {
                        exit_scope.insert(c.name.clone(), c.ty.clone());
                    }
                    for b in &l.body {
                        for o in &b.outputs {
                            if o.ty == ValueType::Verdict {
                                exit_scope.insert(o.name.clone(), o.ty.clone());
                            }
                        }
                    }
                    self.check_predicate(n, &l.exit_when, &exit_scope, "loop exit_when")?;
                    // Recurse: the body is a graph of its own.
                    self.validate_graph(
                        &l.body,
                        Scope::LoopBody {
                            carried: &l.carried,
                        },
                    )?;
                }
                NodeKind::Op | NodeKind::Exit => {}
            }
            // Obligation declarations only on Obligation nodes, loop
            // specs only on Loop nodes.
            if n.kind != NodeKind::Obligation && n.obligation.is_some() {
                return Err(WorkflowErrorV2::ObligationIncomplete {
                    workflow: wf.clone(),
                    obligation: n.id.clone(),
                    detail: "obligation declaration on a non-Obligation node".into(),
                });
            }
            if n.kind != NodeKind::Loop && n.loop_spec.is_some() {
                return Err(WorkflowErrorV2::PortError {
                    workflow: wf.clone(),
                    node: n.id.clone(),
                    port: String::new(),
                    detail: "loop_spec on a non-Loop node".into(),
                });
            }
        }
        // Check 2 (obligation ids unique, spec level).
        if matches!(scope, Scope::Top) {
            let mut oids: HashSet<&str> = HashSet::new();
            for n in nodes {
                if let Some(o) = &n.obligation {
                    if !oids.insert(o.obligation_id.as_str()) {
                        return Err(self.dup("obligation id", &o.obligation_id));
                    }
                }
            }
        }
        // Check 5 (outputs): every node output consumed, exported, or
        // terminal. In a loop body, an output feeding a carried port's
        // `next` counts as consumed (the loop emits its final value).
        let carried_next: HashSet<(&str, &str)> = match &scope {
            Scope::LoopBody { carried } => carried
                .iter()
                .filter_map(|c| match &c.next {
                    PortSource::NodeOutput { node, port } => Some((node.as_str(), port.as_str())),
                    _ => None,
                })
                .collect(),
            Scope::Top => HashSet::new(),
        };
        for n in nodes {
            for o in &n.outputs {
                if o.terminal {
                    continue;
                }
                let key = (n.id.as_str(), o.name.as_str());
                if consumers.contains_key(&key)
                    || exported.contains(&key)
                    || carried_next.contains(&key)
                {
                    continue;
                }
                return Err(WorkflowErrorV2::DanglingOutput {
                    workflow: wf.clone(),
                    node: n.id.clone(),
                    port: o.name.clone(),
                });
            }
        }
        // Check 7: proposal containment. A Proposal<T> output may be
        // consumed ONLY by Check subject ports and Obligation subject
        // ports (design §7 + §10); it must be consumed by at least one
        // Check subject.
        for n in nodes {
            if n.kind != NodeKind::Proposal {
                continue;
            }
            for o in &n.outputs {
                if !matches!(o.ty, ValueType::Proposal(_)) {
                    continue;
                }
                let key = (n.id.as_str(), o.name.as_str());
                let cons = consumers.get(&key).cloned().unwrap_or_default();
                let mut has_check_subject = false;
                for (consumer_node, consumer_port, consumer_kind) in &cons {
                    let legal = (*consumer_kind == NodeKind::Check && *consumer_port == "subject")
                        || *consumer_kind == NodeKind::Obligation;
                    if !legal {
                        return Err(WorkflowErrorV2::ProposalContainment {
                            workflow: wf.clone(),
                            node: n.id.clone(),
                            port: o.name.clone(),
                            detail: format!(
                                "consumed by {consumer_kind:?} node `{consumer_node}` port `{consumer_port}`"
                            ),
                        });
                    }
                    if *consumer_kind == NodeKind::Check && *consumer_port == "subject" {
                        has_check_subject = true;
                    }
                }
                if !has_check_subject {
                    return Err(WorkflowErrorV2::ProposalContainment {
                        workflow: wf.clone(),
                        node: n.id.clone(),
                        port: o.name.clone(),
                        detail: "no Check subject port consumes this proposal output".into(),
                    });
                }
            }
        }
        // Check 6: acyclicity of data + after edges (topological).
        let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
        for n in nodes {
            for p in &n.inputs {
                for s in &p.sources {
                    if let PortSource::NodeOutput { node, .. } = s {
                        adj.entry(node.as_str()).or_default().push(n.id.as_str());
                    }
                }
            }
            for a in &n.after {
                adj.entry(a.as_str()).or_default().push(n.id.as_str());
            }
        }
        // Kahn's algorithm; leftover nodes form a cycle.
        let mut indeg: HashMap<&str, usize> = nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
        for vs in adj.values() {
            for v in vs {
                *indeg.get_mut(v).unwrap() += 1;
            }
        }
        let mut queue: Vec<&str> = indeg
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(k, _)| *k)
            .collect();
        let mut seen = 0usize;
        while let Some(u) = queue.pop() {
            seen += 1;
            if let Some(vs) = adj.get(u) {
                for v in vs {
                    let d = indeg.get_mut(v).unwrap();
                    *d -= 1;
                    if *d == 0 {
                        queue.push(v);
                    }
                }
            }
        }
        if seen < nodes.len() {
            let cyc = indeg
                .iter()
                .find(|(_, d)| **d > 0)
                .map(|(k, _)| k.to_string())
                .unwrap_or_default();
            return Err(WorkflowErrorV2::Cycle {
                workflow: wf.clone(),
                node: cyc,
            });
        }
        // Check 6 (catch half): a catch edge must not create a path
        // from the target back to the catcher or its ancestors.
        // Ancestors of X = nodes that can reach X via data/after edges.
        fn reachable<'x>(adj: &HashMap<&'x str, Vec<&'x str>>, from: &'x str) -> HashSet<&'x str> {
            let mut out = HashSet::new();
            let mut stack = vec![from];
            while let Some(u) = stack.pop() {
                if out.insert(u) {
                    if let Some(vs) = adj.get(u) {
                        stack.extend(vs.iter().copied());
                    }
                }
            }
            out
        }
        // Reverse adjacency for ancestor computation.
        let mut radj: HashMap<&str, Vec<&str>> = HashMap::new();
        for (u, vs) in &adj {
            for v in vs {
                radj.entry(v).or_default().push(u);
            }
        }
        for n in nodes {
            if n.catch.is_empty() {
                continue;
            }
            let mut ancestors = reachable(&radj, &n.id);
            ancestors.insert(n.id.as_str());
            for c in &n.catch {
                let from_target = reachable(&adj, &c.to);
                if from_target.iter().any(|x| ancestors.contains(x)) {
                    return Err(WorkflowErrorV2::CatchCycle {
                        workflow: wf.clone(),
                        node: n.id.clone(),
                        target: c.to.clone(),
                    });
                }
            }
        }
        // Check 14 (top level): workflow outputs — source exists
        // (source_type errors otherwise), type matches, and an output
        // sourced from a conditional node is Optional-typed.
        if matches!(scope, Scope::Top) {
            for o in &self.spec.outputs {
                match &o.output_source {
                    PortSource::Literal(v) => {
                        if !literal_matches(v, &o.ty) {
                            return Err(WorkflowErrorV2::TypeMismatch {
                                workflow: wf.clone(),
                                node: String::new(),
                                port: o.name.clone(),
                                from: ValueType::Null,
                                to: o.ty.clone(),
                            });
                        }
                    }
                    src => {
                        let sty = self.source_type(nodes, &scope, src, "")?;
                        if !compatible(&sty, &o.ty) {
                            return Err(WorkflowErrorV2::TypeMismatch {
                                workflow: wf.clone(),
                                node: String::new(),
                                port: o.name.clone(),
                                from: sty,
                                to: o.ty.clone(),
                            });
                        }
                        if let PortSource::NodeOutput { node, .. } = src {
                            if let Some(sn) = by_id.get(node.as_str()) {
                                if sn.when.is_some() && !o.ty.is_optional() {
                                    return Err(WorkflowErrorV2::PortError {
                                        workflow: wf.clone(),
                                        node: String::new(),
                                        port: o.name.clone(),
                                        detail: "workflow output sourced from a conditional (skippable) node must be Optional-typed".into(),
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
