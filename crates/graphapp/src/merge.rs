//! Merge selection for the self-correcting graph — the
//! WRECK-MERGE slice (design: `~/workspace/polymath-factory/
//! WRECK-MERGE-DESIGN.md` Part 2; addendum: `WRECK-MERGE-ADDENDUM-1.md`).
//!
//! The spike's pull-recompute and Wreck's merge-selection operate at
//! different layers, and this module keeps both, each where it is
//! correct (design §2.0): **the governor decides which changes land;
//! recompute is the application semantics of a landed change inside
//! its cone.** A correction to evidence is a [`MergeProposal`]; the
//! [`Governor`] selects among proposals at the commit of a tick over
//! the committed snapshot; a selected merge applies as ordinary
//! message delivery at the next tick, preserving snapshot isolation.
//! Pull-recompute is never replaced *inside* a cone — selection wraps
//! it, and the spike's from-scratch oracle remains the referee
//! (acceptance test T4).
//!
//! # Determinism (design §2.3)
//!
//! Selection is a pure function of four journal-visible inputs: the
//! pending proposal set, the graph state at the selecting tick's
//! commit (values, content versions, dependency sets), the
//! applied-merge set, and the policy data (content-hashed, pinned).
//! Order-independence devices: pending proposals are evaluated in the
//! canonical total order `(base_version, proposal_id)` — never
//! arrival order, never mailbox order; conflicts are sorted and
//! deduplicated before any verdict reads them; no wall clock appears
//! in any branch. This layer's hard dependency — that the journal's
//! state fold commits to the *whole* state, so input 2 is actually
//! journal-committed — was the Wave-2 red team's P1; it landed in
//! the hardening round (GRAPHAPP-HARDEN.md) before this module was
//! built, as the design required.
//!
//! # Contextual identity (Addendum 1)
//!
//! Every proposal carries a [`PropositionContext`] — time window,
//! scope, abstraction level — and the proposition key is
//! `(subject, predicate, context)`. Two value-writes to the same
//! target under *non-equivalent* contexts are not a contention: both
//! may be selected, and each decision records a
//! [`Conflict::ContextDivergent`] note naming the other — context
//! difference is recorded, never silently merged, and never mistaken
//! for contradiction. Contention (and therefore any Both-like state)
//! arises only under equivalent contexts.
//!
//! # Policy data, not policy code (design §2.4, operator §4)
//!
//! The repair preference and the losing-correction disposition are
//! *policy data* ([`GovernorPolicy`]), content-hashed and pinned for
//! the run; changing them changes winners without changing code
//! (acceptance test T7). Working defaults, both flippable without a
//! code change, both still open operator decisions (design §4 #1/#2):
//! repair preference = authority, then evidence count, then
//! base_version (incumbent/arrival spirit, made explicit data);
//! losing corrections default to [`Verdict::NeedsRebase`] rather
//! than terminal `Reject`.
//!
//! # Typed epistemic authority (EPISTEMIC-AUTHORITY.md §4)
//!
//! The permission layer drops into the governor as designed there:
//! proposals declare the [`PermissionClass`] their application
//! exercises and name a [`Grant`] (`grant_ref`); grants and
//! revocations are journal citizens ([`MergeEvent::GrantIssued`] /
//! [`MergeEvent::GrantRevoked`]), so the live grant set is a pure
//! function of the journal prefix; and selection gains one gate,
//! PERMISSION-01, evaluated first when the policy data enforces it
//! ([`GovernorPolicy::enforce_permissions`] — which classes a
//! context requires is policy, spec §5.1). Refusals are sealed
//! decisions carrying the checked grant ([`DecisionRecord::
//! grant_checked`]), so the journal records not just what was
//! decided but under what authority. Promotions are additionally
//! checked against the target's *effective* holding — the
//! meet-inheritance rule of spec §1.3, computed from target-scoped
//! grants over the dependency cone. Acceptance tests EA-T1..EA-T7
//! live in `tests/epistemic_authority_tests.rs`.

use crate::backend::Backend;
use crate::engine::Engine;
use crate::selfcorrect::{ScGraph, ScMsg, SelfCorrect};
use crate::sha256::sha256;
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------
// Canonical encoding
//
// One fixed byte layout per type: fields in declaration order,
// integers little-endian, vectors length-prefixed (u32), options
// tag-prefixed. Proposal ids and decision digests are SHA-256 over
// these encodings (the estate's stable-id rule: content hashes,
// never process-salted hashes). The same encodings serve the merge
// journal's byte form, so a journal reader reconstructs proposals
// byte-for-byte (acceptance test T6).
// ---------------------------------------------------------------------

fn put_u8(buf: &mut Vec<u8>, v: u8) {
    buf.push(v);
}
fn put_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_i64(buf: &mut Vec<u8>, v: i64) {
    buf.extend_from_slice(&v.to_le_bytes());
}
fn put_digest(buf: &mut Vec<u8>, d: &[u8; 32]) {
    buf.extend_from_slice(d);
}
fn put_str(buf: &mut Vec<u8>, s: &str) {
    put_u32(buf, s.len() as u32);
    buf.extend_from_slice(s.as_bytes());
}
fn put_opt_digest(buf: &mut Vec<u8>, d: &Option<[u8; 32]>) {
    match d {
        None => put_u8(buf, 0),
        Some(x) => {
            put_u8(buf, 1);
            put_digest(buf, x);
        }
    }
}
fn put_opt_u64(buf: &mut Vec<u8>, v: &Option<u64>) {
    match v {
        None => put_u8(buf, 0),
        Some(x) => {
            put_u8(buf, 1);
            put_u64(buf, *x);
        }
    }
}

/// A minimal cursor reader over canonical encodings. Every read is
/// bounds-checked; malformed input yields `Err(())`, never a panic —
/// the journal reader of T6 consumes bytes it did not write.
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Reader { buf, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], ()> {
        if self.pos + n > self.buf.len() {
            return Err(());
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, ()> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, ()> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, ()> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, ()> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn digest(&mut self) -> Result<[u8; 32], ()> {
        Ok(self.take(32)?.try_into().unwrap())
    }
    fn opt_digest(&mut self) -> Result<Option<[u8; 32]>, ()> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.digest()?)),
            _ => Err(()),
        }
    }
    fn opt_u64(&mut self) -> Result<Option<u64>, ()> {
        match self.u8()? {
            0 => Ok(None),
            1 => Ok(Some(self.u64()?)),
            _ => Err(()),
        }
    }
    fn string(&mut self) -> Result<String, ()> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| ())
    }
    fn done(&self) -> bool {
        self.pos == self.buf.len()
    }
}

// ---------------------------------------------------------------------
// Proposition context (Addendum 1)
// ---------------------------------------------------------------------

/// The context identity of a proposition: at minimum a time window,
/// a scope, and an abstraction level. Two propositions contend only
/// when their contexts are *equivalent* — identical in this slice's
/// representation. (A richer equivalence relation — overlapping time
/// windows, nested scopes — is policy territory the design leaves
/// open; identity is the conservative equivalence: it never declares
/// two different contexts equivalent.)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct PropositionContext {
    /// Time window the claim is about (an opaque window id in this
    /// slice — the driver assigns one per evidence epoch).
    pub time_window: u64,
    /// Scope id (which corpus / capsule / region the claim covers).
    pub scope: u32,
    /// Abstraction level (0 = raw observation; higher = more derived).
    pub abstraction: u8,
}

impl PropositionContext {
    fn encode(&self, buf: &mut Vec<u8>) {
        put_u64(buf, self.time_window);
        put_u32(buf, self.scope);
        put_u8(buf, self.abstraction);
    }
    fn decode(r: &mut Reader) -> Result<Self, ()> {
        Ok(PropositionContext {
            time_window: r.u64()?,
            scope: r.u32()?,
            abstraction: r.u8()?,
        })
    }
    /// The addendum's equivalence check, step one of seam/proposal
    /// classification: equivalent contexts may proceed to truth
    /// evaluation (contention); non-equivalent contexts are
    /// context-divergent and never contend.
    pub fn equivalent(&self, other: &PropositionContext) -> bool {
        self == other
    }
}

// ---------------------------------------------------------------------
// Typed epistemic authority (EPISTEMIC-AUTHORITY.md §1, §4)
// ---------------------------------------------------------------------

/// One of the five typed permission classes (spec §1.1). The
/// classes are **independent axes**: no class implies another, and
/// the implication graph between distinct classes is empty — that
/// emptiness *is* the non-escalation law (spec §1.3): retrieval
/// relevance never silently becomes inference authority, inference
/// never silently becomes execution or promotion authority. A grant
/// says what material may be *used for*, never whether it is true
/// (spec §5.2: the permission axis and the evidence axis are
/// independent).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PermissionClass {
    QueryExpansion,
    Export,
    LogicalInference,
    Execution,
    CanonicalPromotion,
}

impl PermissionClass {
    fn tag(&self) -> u8 {
        match self {
            PermissionClass::QueryExpansion => 1,
            PermissionClass::Export => 2,
            PermissionClass::LogicalInference => 3,
            PermissionClass::Execution => 4,
            PermissionClass::CanonicalPromotion => 5,
        }
    }
    fn from_tag(t: u8) -> Result<Self, ()> {
        Ok(match t {
            1 => PermissionClass::QueryExpansion,
            2 => PermissionClass::Export,
            3 => PermissionClass::LogicalInference,
            4 => PermissionClass::Execution,
            5 => PermissionClass::CanonicalPromotion,
            _ => return Err(()),
        })
    }
    /// Every class — the neutral element of meet-inheritance: a
    /// node with inputs but no target-scoped restriction of its own
    /// restricts nothing (spec §1.3).
    fn all() -> [PermissionClass; 5] {
        [
            PermissionClass::QueryExpansion,
            PermissionClass::Export,
            PermissionClass::LogicalInference,
            PermissionClass::Execution,
            PermissionClass::CanonicalPromotion,
        ]
    }
    pub fn name(&self) -> &'static str {
        match self {
            PermissionClass::QueryExpansion => "QueryExpansion",
            PermissionClass::Export => "Export",
            PermissionClass::LogicalInference => "LogicalInference",
            PermissionClass::Execution => "Execution",
            PermissionClass::CanonicalPromotion => "CanonicalPromotion",
        }
    }
}

/// What material a grant covers (spec §1.2 `object_scope`), in this
/// slice's representation: either any target in the grant's
/// context, or exactly one target node. Target-scoped grants are
/// also what a node's *holding* is made of for meet-inheritance
/// (spec §1.3): the material at a node holds the classes granted
/// over that node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GrantScope {
    ContextWide,
    Target(u32),
}

impl GrantScope {
    fn encode(&self, buf: &mut Vec<u8>) {
        match self {
            GrantScope::ContextWide => put_u8(buf, 1),
            GrantScope::Target(t) => {
                put_u8(buf, 2);
                put_u32(buf, *t);
            }
        }
    }
    fn decode(r: &mut Reader) -> Result<Self, ()> {
        Ok(match r.u8()? {
            1 => GrantScope::ContextWide,
            2 => GrantScope::Target(r.u32()?),
            _ => return Err(()),
        })
    }
}

/// A typed epistemic-authority grant (spec §1.2): a record, not a
/// flag — it carries subject, class, scope, context, issuer, and
/// validity window, because a boolean cannot carry any of those and
/// unscoped authority is the defect this primitive exists to kill.
/// `grant_id` is the SHA-256 of the canonical encoding of every
/// other field (the estate's stable-id rule). Grants are
/// **non-transferable**: delegation is a new grant, issued and
/// journaled as its own event. Revocation is likewise a journal
/// event, evaluated as-of (§4.2, EA-T4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub grant_id: [u8; 32],
    /// Who holds the grant — an actor id (proposer ids in this
    /// slice's representation).
    pub subject: u32,
    pub permission_class: PermissionClass,
    pub scope: GrantScope,
    /// The context the grant asserts in. A grant in one context
    /// asserts nothing in another (spec §1.2; EA-T7).
    pub context: PropositionContext,
    /// The granting authority for the class (spec §1.4). Recorded,
    /// not evaluated by the governor: issuance authority belongs to
    /// the issuer and the composition; the governor is the record
    /// and the evaluator (spec §5.1).
    pub issuer: u32,
    /// Tick the grant was issued at; it is in force for ticks
    /// `issued_at <= tick < expiry`.
    pub issued_at: u64,
    pub expiry: Option<u64>,
    /// Digest pin of caller-supplied policy data the issuance was
    /// made under (spec §1.2 `conditions`) — carried and hashed,
    /// never evaluated by the gate: evaluators evaluate, they do
    /// not legislate (spec §5.1).
    pub conditions_ref: Option<[u8; 32]>,
}

impl Grant {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        subject: u32,
        permission_class: PermissionClass,
        scope: GrantScope,
        context: PropositionContext,
        issuer: u32,
        issued_at: u64,
        expiry: Option<u64>,
        conditions_ref: Option<[u8; 32]>,
    ) -> Grant {
        let mut g = Grant {
            grant_id: [0u8; 32],
            subject,
            permission_class,
            scope,
            context,
            issuer,
            issued_at,
            expiry,
            conditions_ref,
        };
        g.grant_id = sha256(&g.encode_body());
        g
    }

    fn encode_body(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        put_u32(&mut buf, self.subject);
        put_u8(&mut buf, self.permission_class.tag());
        self.scope.encode(&mut buf);
        self.context.encode(&mut buf);
        put_u32(&mut buf, self.issuer);
        put_u64(&mut buf, self.issued_at);
        put_opt_u64(&mut buf, &self.expiry);
        put_opt_digest(&mut buf, &self.conditions_ref);
        buf
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        put_digest(&mut buf, &self.grant_id);
        buf.extend_from_slice(&self.encode_body());
        buf
    }
    fn decode(r: &mut Reader) -> Result<Grant, ()> {
        let grant_id = r.digest()?;
        let g = Grant {
            grant_id,
            subject: r.u32()?,
            permission_class: PermissionClass::from_tag(r.u8()?)?,
            scope: GrantScope::decode(r)?,
            context: PropositionContext::decode(r)?,
            issuer: r.u32()?,
            issued_at: r.u64()?,
            expiry: r.opt_u64()?,
            conditions_ref: r.opt_digest()?,
        };
        if sha256(&g.encode_body()) != grant_id {
            return Err(());
        }
        Ok(g)
    }
}

// ---------------------------------------------------------------------
// Proposals
// ---------------------------------------------------------------------

/// What a proposal asks the governor to land (design §2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MergeKind {
    /// Supersede an evidence node's observation with a new value.
    CorrectEvidence,
    /// Set a conclusion node's value directly (a competing
    /// derivation's claim to canonicity, design §2.2 item 2).
    SetConclusion,
    /// Replace a node's dependency set (structural change, §2.2
    /// item 3 — always governed, never a recompute).
    EditDependencies,
    /// Promote a sloppy-tier opinion into the canonical graph.
    /// Part 3 territory: defined here because §2.1 names it, and
    /// rejected by this slice's policy gate — not silently ignored.
    PromoteOpinion,
}

impl MergeKind {
    fn tag(&self) -> u8 {
        match self {
            MergeKind::CorrectEvidence => 1,
            MergeKind::SetConclusion => 2,
            MergeKind::EditDependencies => 3,
            MergeKind::PromoteOpinion => 4,
        }
    }
    fn from_tag(t: u8) -> Result<Self, ()> {
        Ok(match t {
            1 => MergeKind::CorrectEvidence,
            2 => MergeKind::SetConclusion,
            3 => MergeKind::EditDependencies,
            4 => MergeKind::PromoteOpinion,
            _ => return Err(()),
        })
    }
    /// The permission class this kind's *application* exercises
    /// (EPISTEMIC-AUTHORITY.md §4.1): the three merge kinds change
    /// the basis other conclusions derive from (`LogicalInference`);
    /// `PromoteOpinion` writes canonical knowledge
    /// (`CanonicalPromotion`). No merge kind exercises
    /// `QueryExpansion` or `Export` — those gates live at retrieval
    /// and egress, not at merge, and the governor is not their check
    /// site (spec §4.1).
    pub fn permission_class(&self) -> PermissionClass {
        match self {
            MergeKind::CorrectEvidence | MergeKind::SetConclusion | MergeKind::EditDependencies => {
                PermissionClass::LogicalInference
            }
            MergeKind::PromoteOpinion => PermissionClass::CanonicalPromotion,
        }
    }
    /// Value-writing kinds contend over `(target, context)`;
    /// structural edits contend over the target alone (two different
    /// dependency sets for one node cannot both land, whatever the
    /// proposers' contexts — the topology is one graph).
    fn is_value_write(&self) -> bool {
        matches!(self, MergeKind::CorrectEvidence | MergeKind::SetConclusion)
    }
}

/// The proposal's payload (design §2.1: the new value, or the new
/// dependency set, with the proposer's stated derivation carried in
/// the evidence refs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProposalPayload {
    SetValue { new_value: i64 },
    EditDeps { new_deps: Vec<u32> },
}

impl ProposalPayload {
    fn encode(&self, buf: &mut Vec<u8>) {
        match self {
            ProposalPayload::SetValue { new_value } => {
                put_u8(buf, 1);
                put_i64(buf, *new_value);
            }
            ProposalPayload::EditDeps { new_deps } => {
                put_u8(buf, 2);
                put_u32(buf, new_deps.len() as u32);
                for d in new_deps {
                    put_u32(buf, *d);
                }
            }
        }
    }
    fn decode(r: &mut Reader) -> Result<Self, ()> {
        Ok(match r.u8()? {
            1 => ProposalPayload::SetValue {
                new_value: r.i64()?,
            },
            2 => {
                let n = r.u32()? as usize;
                let mut deps = Vec::with_capacity(n);
                for _ in 0..n {
                    deps.push(r.u32()?);
                }
                ProposalPayload::EditDeps { new_deps: deps }
            }
            _ => return Err(()),
        })
    }
}

/// Which class an evidence reference belongs to (design §2.5,
/// misfit 3). The distinction is stated in the proposal, because the
/// governor's power differs by class: a journal-internal ref names a
/// digest of the engine journal the governor already trusts, and is
/// *verified* against it at selection; an external ref pins a digest
/// the governor cannot check — RT-A2-002 applies to it unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvidenceClass {
    JournalInternal,
    External,
}

impl EvidenceClass {
    fn tag(&self) -> u8 {
        match self {
            EvidenceClass::JournalInternal => 1,
            EvidenceClass::External => 2,
        }
    }
    fn from_tag(t: u8) -> Result<Self, ()> {
        Ok(match t {
            1 => EvidenceClass::JournalInternal,
            2 => EvidenceClass::External,
            _ => return Err(()),
        })
    }
}

/// One piece of evidence a proposal rests on: a content digest plus
/// its class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvidenceRef {
    pub digest: [u8; 32],
    pub class: EvidenceClass,
}

impl EvidenceRef {
    fn encode(&self, buf: &mut Vec<u8>) {
        put_digest(buf, &self.digest);
        put_u8(buf, self.class.tag());
    }
    fn decode(r: &mut Reader) -> Result<Self, ()> {
        Ok(EvidenceRef {
            digest: r.digest()?,
            class: EvidenceClass::from_tag(r.u8()?)?,
        })
    }
}

/// A governed change claim (design §2.1). All fields are
/// journal-visible; `proposal_id` is the SHA-256 of the canonical
/// encoding of every other field, so a proposal's identity is its
/// content — resubmitting identical bytes is the same proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeProposal {
    pub proposal_id: [u8; 32],
    /// Actor id, host process, or capsule id of the proposer. The
    /// host driver uses [`HOST_PROPOSER`].
    pub proposer: u32,
    pub kind: MergeKind,
    /// The node the proposal writes.
    pub target: u32,
    /// Context identity of the proposition (Addendum 1).
    pub context: PropositionContext,
    pub payload: ProposalPayload,
    /// The target's content version the proposal was written
    /// against — the pin. Selection checks it against the committed
    /// snapshot; a moved pin is a losing correction, not an error.
    pub base_version: u64,
    /// Optional: the proposal this one replaces (a correction of a
    /// correction).
    pub supersedes: Option<[u8; 32]>,
    pub evidence_refs: Vec<EvidenceRef>,
    /// Proposals that must be applied before this one.
    pub depends_on: Vec<[u8; 32]>,
    /// The permission class the proposer *declares* this proposal's
    /// application exercises (EPISTEMIC-AUTHORITY.md §4.1). Set from
    /// the kind by [`MergeProposal::new`]; re-declarable via
    /// [`MergeProposal::with_permission_class`] (a future
    /// effect-bearing application declares `Execution`). The
    /// PERMISSION-01 gate checks the declaration against what
    /// application would actually exercise: a mismatch is a
    /// refusal, never a silent widening (EA-T5).
    pub permission_class: PermissionClass,
    /// The grant under which the proposer claims `permission_class`
    /// over the target's context (spec §4.1): the `grant_id` of a
    /// journal-issued [`Grant`]. `None` claims no authority — under
    /// an enforcing policy the gate refuses it (EA-T1).
    pub grant_ref: Option<[u8; 32]>,
}

/// Proposer id for host-issued proposals (no actor has this id in
/// any scenario the substrate builds).
pub const HOST_PROPOSER: u32 = u32::MAX;

impl MergeProposal {
    /// Build a proposal and compute its content-hash id. Evidence
    /// refs and dependencies are sorted and deduplicated first, so
    /// the id is a function of the proposal's *content*, not of the
    /// order the proposer happened to list them in.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        proposer: u32,
        kind: MergeKind,
        target: u32,
        context: PropositionContext,
        payload: ProposalPayload,
        base_version: u64,
        supersedes: Option<[u8; 32]>,
        mut evidence_refs: Vec<EvidenceRef>,
        mut depends_on: Vec<[u8; 32]>,
    ) -> MergeProposal {
        evidence_refs.sort_by(|a, b| {
            a.digest
                .cmp(&b.digest)
                .then(a.class.tag().cmp(&b.class.tag()))
        });
        evidence_refs.dedup();
        depends_on.sort();
        depends_on.dedup();
        let mut p = MergeProposal {
            proposal_id: [0u8; 32],
            proposer,
            kind,
            target,
            context,
            payload,
            base_version,
            supersedes,
            evidence_refs,
            depends_on,
            permission_class: kind.permission_class(),
            grant_ref: None,
        };
        p.proposal_id = sha256(&p.encode_body());
        p
    }

    /// Re-declare the exercised permission class (spec §4.1) and
    /// recompute the content id — the declaration is part of the
    /// proposal's identity, so a re-declared proposal is a different
    /// proposal, decided on its own record.
    pub fn with_permission_class(mut self, class: PermissionClass) -> MergeProposal {
        self.permission_class = class;
        self.proposal_id = sha256(&self.encode_body());
        self
    }

    /// Attach the grant this proposal claims (spec §4.1) and
    /// recompute the content id. Resubmitting a refused proposal
    /// under a real grant is exactly this: a new proposal, with the
    /// refusal standing in the corpus (spec §4.2).
    pub fn with_grant_ref(mut self, grant_ref: Option<[u8; 32]>) -> MergeProposal {
        self.grant_ref = grant_ref;
        self.proposal_id = sha256(&self.encode_body());
        self
    }

    /// Canonical encoding of every field except the id itself —
    /// the id's preimage.
    fn encode_body(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        put_u32(&mut buf, self.proposer);
        put_u8(&mut buf, self.kind.tag());
        put_u32(&mut buf, self.target);
        self.context.encode(&mut buf);
        self.payload.encode(&mut buf);
        put_u64(&mut buf, self.base_version);
        put_opt_digest(&mut buf, &self.supersedes);
        put_u32(&mut buf, self.evidence_refs.len() as u32);
        for e in &self.evidence_refs {
            e.encode(&mut buf);
        }
        put_u32(&mut buf, self.depends_on.len() as u32);
        for d in &self.depends_on {
            put_digest(&mut buf, d);
        }
        put_u8(&mut buf, self.permission_class.tag());
        put_opt_digest(&mut buf, &self.grant_ref);
        buf
    }

    /// Full canonical encoding, id first — the journal's byte form
    /// of the proposal.
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        put_digest(&mut buf, &self.proposal_id);
        buf.extend_from_slice(&self.encode_body());
        buf
    }

    fn decode(r: &mut Reader) -> Result<MergeProposal, ()> {
        let proposal_id = r.digest()?;
        let proposer = r.u32()?;
        let kind = MergeKind::from_tag(r.u8()?)?;
        let target = r.u32()?;
        let context = PropositionContext::decode(r)?;
        let payload = ProposalPayload::decode(r)?;
        let base_version = r.u64()?;
        let supersedes = r.opt_digest()?;
        let n_ev = r.u32()? as usize;
        let mut evidence_refs = Vec::with_capacity(n_ev);
        for _ in 0..n_ev {
            evidence_refs.push(EvidenceRef::decode(r)?);
        }
        let n_dep = r.u32()? as usize;
        let mut depends_on = Vec::with_capacity(n_dep);
        for _ in 0..n_dep {
            depends_on.push(r.digest()?);
        }
        let permission_class = PermissionClass::from_tag(r.u8()?)?;
        let grant_ref = r.opt_digest()?;
        let p = MergeProposal {
            proposal_id,
            proposer,
            kind,
            target,
            context,
            payload,
            base_version,
            supersedes,
            evidence_refs,
            depends_on,
            permission_class,
            grant_ref,
        };
        // The id must be the content hash of the body — a decoded
        // proposal whose id does not match its bytes is not the
        // proposal it claims to be.
        if sha256(&p.encode_body()) != proposal_id {
            return Err(());
        }
        Ok(p)
    }

    /// The canonical evaluation order of design §2.3.
    fn canonical_key(&self) -> (u64, [u8; 32]) {
        (self.base_version, self.proposal_id)
    }
}

// ---------------------------------------------------------------------
// Conflicts, verdicts, decisions
// ---------------------------------------------------------------------

/// The rebuilt conflict taxonomy (design §2.5, misfit 1): Wreck's
/// textual/semantic classes do not transfer to a value graph, so the
/// taxonomy is built around target and version — plus the addendum's
/// context-divergence note, which is recorded alongside decisions
/// but is *not* a conflict in the truth-evaluating sense.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Conflict {
    /// Same target, same base_version, equivalent context,
    /// different payload. Names the winning proposal.
    TargetContention { winner: [u8; 32] },
    /// Two proposals each claiming to supersede the same third.
    /// Names the race winner and the contested predecessor.
    SupersessionRace {
        winner: [u8; 32],
        superseded: [u8; 32],
    },
    /// A structural proposal closing a dependency cycle. Names the
    /// cycle as a node path (first node repeated at the end).
    DependencyCycle { cycle: Vec<u32> },
    /// A rule of the policy data (or a malformed proposal) refused
    /// the proposal. Names the rule.
    PolicyViolation { rule: String },
    /// A same-target proposal under a non-equivalent context was
    /// also in play. Not a contention: both may land. Recorded so
    /// context difference is visible in the corpus, never silently
    /// merged (Addendum 1).
    ContextDivergent { rival: [u8; 32] },
}

impl Conflict {
    fn encode(&self, buf: &mut Vec<u8>) {
        match self {
            Conflict::TargetContention { winner } => {
                put_u8(buf, 1);
                put_digest(buf, winner);
            }
            Conflict::SupersessionRace { winner, superseded } => {
                put_u8(buf, 2);
                put_digest(buf, winner);
                put_digest(buf, superseded);
            }
            Conflict::DependencyCycle { cycle } => {
                put_u8(buf, 3);
                put_u32(buf, cycle.len() as u32);
                for n in cycle {
                    put_u32(buf, *n);
                }
            }
            Conflict::PolicyViolation { rule } => {
                put_u8(buf, 4);
                put_str(buf, rule);
            }
            Conflict::ContextDivergent { rival } => {
                put_u8(buf, 5);
                put_digest(buf, rival);
            }
        }
    }
    fn decode(r: &mut Reader) -> Result<Conflict, ()> {
        Ok(match r.u8()? {
            1 => Conflict::TargetContention {
                winner: r.digest()?,
            },
            2 => Conflict::SupersessionRace {
                winner: r.digest()?,
                superseded: r.digest()?,
            },
            3 => {
                let n = r.u32()? as usize;
                let mut cycle = Vec::with_capacity(n);
                for _ in 0..n {
                    cycle.push(r.u32()?);
                }
                Conflict::DependencyCycle { cycle }
            }
            4 => Conflict::PolicyViolation { rule: r.string()? },
            5 => Conflict::ContextDivergent { rival: r.digest()? },
            _ => return Err(()),
        })
    }
}

/// The governor's verdict on one proposal (design §2.1 — Wreck's
/// `Verdict`, including `NeedsRebase`, which Wreck defines but never
/// emits; this design is where it earns its keep, §2.5 misfit 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Selected: applies as delivery at the next tick.
    Accept,
    /// Terminal refusal: policy violations and malformed proposals.
    /// (Contention losers reach here only when the policy's loser
    /// disposition says so.)
    Reject { reason: String, rule: String },
    /// Non-terminal: dependencies unmet. The proposal stays pending
    /// and is re-evaluated when its dependencies land — Wreck's
    /// cleanest idea, kept verbatim (design §2.5).
    Blocked { by: Vec<[u8; 32]> },
    /// The losing correction's default disposition: re-propose
    /// against the new head version named here. The proposal itself
    /// is terminal — the *correction* survives as a journal record
    /// and an invitation, not as a silent drop.
    NeedsRebase { onto: u64 },
    /// Displaced by a proposal that supersedes it, while still
    /// pending: never applied, never evaluated against state.
    Superseded { by: [u8; 32] },
}

impl Verdict {
    fn encode(&self, buf: &mut Vec<u8>) {
        match self {
            Verdict::Accept => put_u8(buf, 1),
            Verdict::Reject { reason, rule } => {
                put_u8(buf, 2);
                put_str(buf, reason);
                put_str(buf, rule);
            }
            Verdict::Blocked { by } => {
                put_u8(buf, 3);
                put_u32(buf, by.len() as u32);
                for d in by {
                    put_digest(buf, d);
                }
            }
            Verdict::NeedsRebase { onto } => {
                put_u8(buf, 4);
                put_u64(buf, *onto);
            }
            Verdict::Superseded { by } => {
                put_u8(buf, 5);
                put_digest(buf, by);
            }
        }
    }
    fn decode(r: &mut Reader) -> Result<Verdict, ()> {
        Ok(match r.u8()? {
            1 => Verdict::Accept,
            2 => Verdict::Reject {
                reason: r.string()?,
                rule: r.string()?,
            },
            3 => {
                let n = r.u32()? as usize;
                let mut by = Vec::with_capacity(n);
                for _ in 0..n {
                    by.push(r.digest()?);
                }
                Verdict::Blocked { by }
            }
            4 => Verdict::NeedsRebase { onto: r.u64()? },
            5 => Verdict::Superseded { by: r.digest()? },
            _ => return Err(()),
        })
    }
}

/// One entry of the policy's repair-preference list (design §2.4:
/// the JAIR move — preference as declared data, not gate order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreferenceKey {
    /// Higher proposer authority rank wins (rank from the policy's
    /// authority table; unlisted proposers rank 0).
    Authority,
    /// More evidence refs wins.
    EvidenceCount,
    /// Earlier (lower) base_version wins.
    BaseVersion,
}

impl PreferenceKey {
    fn tag(&self) -> u8 {
        match self {
            PreferenceKey::Authority => 1,
            PreferenceKey::EvidenceCount => 2,
            PreferenceKey::BaseVersion => 3,
        }
    }
    fn from_tag(t: u8) -> Result<Self, ()> {
        Ok(match t {
            1 => PreferenceKey::Authority,
            2 => PreferenceKey::EvidenceCount,
            3 => PreferenceKey::BaseVersion,
            _ => return Err(()),
        })
    }
}

/// A sealed decision (design §2.1: Wreck's DecisionRecord, with the
/// decision chain living in the merge journal — each record links to
/// its parent decision by digest, and the journal's event chain
/// commits to the whole sequence).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecisionRecord {
    pub proposal_id: [u8; 32],
    /// The tick at whose commit the selection ran.
    pub tick: u64,
    pub verdict: Verdict,
    /// Conflicts found, sorted and deduplicated before sealing
    /// (design §2.3, Wreck's device).
    pub conflicts: Vec<Conflict>,
    /// The preference entry that decided a contention, when one did
    /// — the decision states which preference fired (design §2.4).
    pub preference_fired: Option<PreferenceKey>,
    /// Set when this proposal superseded a still-pending proposal:
    /// the displaced proposal's id. The decision thereby states that
    /// it was evaluated against the current head, the displaced
    /// proposal never having landed (acceptance test T2).
    pub displaced: Option<[u8; 32]>,
    /// Digest of the policy data the selection ran under.
    pub policy_digest: [u8; 32],
    /// Digest of the previous decision in the chain (the seal
    /// chain); `None` for the first decision of a run.
    pub parent: Option<[u8; 32]>,
    /// The grant the PERMISSION-01 gate evaluated for this decision
    /// (EPISTEMIC-AUTHORITY.md §4.1 item 3): the proposal's
    /// `grant_ref`, recorded at seal time. `None` when the run's
    /// policy does not enforce the gate (no grant chain is claimed),
    /// or when the proposal claimed no grant — in an enforcing run
    /// that absence is itself the record the refusal rests on.
    /// With the verdict, this makes the grant chain replayable from
    /// the journal alone (EA-T2).
    pub grant_checked: Option<[u8; 32]>,
    /// SHA-256 of the canonical encoding of every field above.
    pub digest: [u8; 32],
}

impl DecisionRecord {
    fn encode_body(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        put_digest(&mut buf, &self.proposal_id);
        put_u64(&mut buf, self.tick);
        self.verdict.encode(&mut buf);
        put_u32(&mut buf, self.conflicts.len() as u32);
        for c in &self.conflicts {
            c.encode(&mut buf);
        }
        match self.preference_fired {
            None => put_u8(&mut buf, 0),
            Some(k) => {
                put_u8(&mut buf, 1);
                put_u8(&mut buf, k.tag());
            }
        }
        put_opt_digest(&mut buf, &self.displaced);
        put_digest(&mut buf, &self.policy_digest);
        put_opt_digest(&mut buf, &self.parent);
        put_opt_digest(&mut buf, &self.grant_checked);
        buf
    }
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        put_digest(&mut buf, &self.digest);
        buf.extend_from_slice(&self.encode_body());
        buf
    }
    fn decode(r: &mut Reader) -> Result<DecisionRecord, ()> {
        let digest = r.digest()?;
        let proposal_id = r.digest()?;
        let tick = r.u64()?;
        let verdict = Verdict::decode(r)?;
        let n = r.u32()? as usize;
        let mut conflicts = Vec::with_capacity(n);
        for _ in 0..n {
            conflicts.push(Conflict::decode(r)?);
        }
        let preference_fired = match r.u8()? {
            0 => None,
            1 => Some(PreferenceKey::from_tag(r.u8()?)?),
            _ => return Err(()),
        };
        let displaced = r.opt_digest()?;
        let policy_digest = r.digest()?;
        let parent = r.opt_digest()?;
        let grant_checked = r.opt_digest()?;
        let d = DecisionRecord {
            proposal_id,
            tick,
            verdict,
            conflicts,
            preference_fired,
            displaced,
            policy_digest,
            parent,
            grant_checked,
            digest,
        };
        if sha256(&d.encode_body()) != digest {
            return Err(());
        }
        Ok(d)
    }
}

// ---------------------------------------------------------------------
// Policy data
// ---------------------------------------------------------------------

/// What happens to a correction that loses (contention, stale pin,
/// supersession race). Operator decision §4 #2 — policy data, with
/// `NeedsRebase` the working default per the design's recommendation
/// (§2.5, misfit 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoserDisposition {
    NeedsRebase,
    Reject,
}

impl LoserDisposition {
    fn tag(&self) -> u8 {
        match self {
            LoserDisposition::NeedsRebase => 1,
            LoserDisposition::Reject => 2,
        }
    }
}

/// What happens to a structural proposal that would close a
/// dependency cycle (design §2.2 item 4; operator decision §4 #3).
/// Working default: reject outright — the conservative point; a
/// lattice-semantics admission path is policy the design names but
/// this slice does not implement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CyclePolicy {
    Reject,
    Block,
}

impl CyclePolicy {
    fn tag(&self) -> u8 {
        match self {
            CyclePolicy::Reject => 1,
            CyclePolicy::Block => 2,
        }
    }
}

/// The governor's policy: pure data, content-hashed and pinned for
/// the run (design §2.3, input 4). Every decision record carries the
/// digest of the policy it was sealed under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GovernorPolicy {
    /// The repair preference: a ranked list, consulted in order;
    /// the first entry on which two contenders differ decides, and
    /// is named in the winner's decision record. The final
    /// tie-break, when every entry ties, is the canonical order
    /// (lowest proposal_id) — deterministic data, never arrival.
    /// Working default (operator decision §4 #1, still open):
    /// authority, then evidence count, then base_version.
    pub preference: Vec<PreferenceKey>,
    pub loser_disposition: LoserDisposition,
    pub cycle_policy: CyclePolicy,
    /// Authority ranks by proposer id; unlisted proposers rank 0.
    pub authority: Vec<(u32, u32)>,
    /// Whether the PERMISSION-01 gate (EPISTEMIC-AUTHORITY.md
    /// §4.2) is enforced in selection. Policy data per spec §5.1:
    /// which classes a context requires is supplied per
    /// composition; the primitive types the questions, policy
    /// supplies the answers. The working default is `false` so the
    /// merge design's T1–T7 runs — which predate the authority
    /// layer and carry no grants — stand unchanged, as spec §4.3
    /// requires. A composition that turns it on gets fail-closed
    /// evaluation: no grant, wrong class, wrong subject, wrong
    /// context, wrong scope, expired, or revoked all refuse, and
    /// the refusal is a sealed decision like any other.
    pub enforce_permissions: bool,
    /// Targets whose application fires an external effect (wired
    /// by the composition/driver to an effect sink). A proposal
    /// landing on one exercises `Execution` whatever its kind
    /// implies (spec §4.2, EA-T5): under an enforcing policy it
    /// must declare `Execution` and hold an `Execution` grant, or
    /// the gate refuses it with the widening named. The governor
    /// cannot see the driver's sink; the composition declares the
    /// wiring as policy data, which is where §5.1 puts it.
    pub effect_wired_targets: Vec<u32>,
}

impl Default for GovernorPolicy {
    fn default() -> Self {
        GovernorPolicy {
            preference: vec![
                PreferenceKey::Authority,
                PreferenceKey::EvidenceCount,
                PreferenceKey::BaseVersion,
            ],
            loser_disposition: LoserDisposition::NeedsRebase,
            cycle_policy: CyclePolicy::Reject,
            authority: Vec::new(),
            enforce_permissions: false,
            effect_wired_targets: Vec::new(),
        }
    }
}

impl GovernorPolicy {
    /// Content hash of the policy data — pinned for the run and
    /// carried by every decision sealed under it.
    pub fn digest(&self) -> [u8; 32] {
        let mut buf = Vec::new();
        put_u32(&mut buf, self.preference.len() as u32);
        for k in &self.preference {
            put_u8(&mut buf, k.tag());
        }
        put_u8(&mut buf, self.loser_disposition.tag());
        put_u8(&mut buf, self.cycle_policy.tag());
        let mut auth = self.authority.clone();
        auth.sort();
        auth.dedup();
        put_u32(&mut buf, auth.len() as u32);
        for (p, r) in auth {
            put_u32(&mut buf, p);
            put_u32(&mut buf, r);
        }
        put_u8(&mut buf, self.enforce_permissions as u8);
        let mut wired = self.effect_wired_targets.clone();
        wired.sort();
        wired.dedup();
        put_u32(&mut buf, wired.len() as u32);
        for t in wired {
            put_u32(&mut buf, t);
        }
        sha256(&buf)
    }

    fn rank_of(&self, proposer: u32) -> u32 {
        self.authority
            .iter()
            .find(|&&(p, _)| p == proposer)
            .map(|&(_, r)| r)
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------------
// Graph snapshot — governor input 2 (design §2.3)
// ---------------------------------------------------------------------

/// One node's committed state as the governor sees it: value,
/// content version, dependency set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeSnapshot {
    pub value: i64,
    pub version: u64,
    pub deps: Vec<u32>,
}

/// The graph state at a selecting tick's commit. Built from the
/// committed engine state (never from live mid-tick actor state), so
/// sequential and parallel backends present the governor with
/// identical input and select identically.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphSnapshot {
    pub nodes: Vec<NodeSnapshot>,
}

impl GraphSnapshot {
    /// Snapshot of a bare topology (initial values, version 0) —
    /// for governor-level scenarios that run no engine.
    pub fn from_sc_graph(g: &ScGraph) -> GraphSnapshot {
        GraphSnapshot {
            nodes: (0..g.n as usize)
                .map(|i| NodeSnapshot {
                    value: if g.is_evidence[i] {
                        g.evidence_value[i]
                    } else {
                        0
                    },
                    version: 0,
                    deps: g.deps[i].clone(),
                })
                .collect(),
        }
    }

    /// Snapshot of a live engine: values and content versions from
    /// the committed actor states, dependency sets from the class
    /// topology overlaid with the governor's applied dependency
    /// edits (topology is class data in the substrate; applied
    /// `EditDependencies` merges are recorded by the governor and
    /// take effect in its view — see the module docs of
    /// [`Governor::mark_applied`] for the honest boundary).
    pub fn from_engine<B: Backend, const C: usize>(
        eng: &Engine<SelfCorrect, B, C>,
        dep_overrides: &BTreeMap<u32, Vec<u32>>,
    ) -> GraphSnapshot {
        let g = eng.class().graph();
        GraphSnapshot {
            nodes: (0..g.n as usize)
                .map(|i| {
                    let st = &eng.states()[i];
                    NodeSnapshot {
                        value: st.value,
                        version: st.version,
                        deps: dep_overrides
                            .get(&(i as u32))
                            .cloned()
                            .unwrap_or_else(|| g.deps[i].clone()),
                    }
                })
                .collect(),
        }
    }
}

// ---------------------------------------------------------------------
// The merge journal — proposals, decisions, applications
//
// The Subtle Knife corpus as a data structure: every proposal
// received (full bytes), every decision sealed, every application
// outcome, in one hash-chained append-only event log. The chain is
// the same unkeyed construction as the engine journal (each event's
// digest commits to its predecessor), with the same honest bound:
// it detects edits that do not recompute the chain; completeness
// against a recomputing adversary is a matter for an out-of-band
// anchor over `head_digest`, exactly as with `JournalAnchor`.
// ---------------------------------------------------------------------

/// One event of the merge journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeEvent {
    /// A proposal entered the pending set (full proposal bytes are
    /// in the event — the corpus is retrievable from the journal
    /// alone, acceptance test T6).
    ProposalReceived { tick: u64, proposal: MergeProposal },
    /// A decision was sealed at this tick's selection.
    DecisionSealed { tick: u64, decision: DecisionRecord },
    /// A selected merge's application was confirmed (the driver
    /// observed the delivery land).
    MergeApplied { tick: u64, proposal_id: [u8; 32] },
    /// A selected merge's application failed (delivery dropped) —
    /// design §2.5, misfit 4: selection ≠ application, and the
    /// failure is a first-class journal-recorded outcome. The
    /// proposal returns to pending.
    MergeFailed { tick: u64, proposal_id: [u8; 32] },
    /// A typed epistemic-authority grant was issued
    /// (EPISTEMIC-AUTHORITY.md §4.1 item 2). Grants are journal
    /// citizens: the live grant set at any tick is a pure function
    /// of the journal prefix, which keeps selection a deterministic
    /// function of journal-visible inputs (design §2.3) with no new
    /// machinery — grants join the same determinism discipline as
    /// everything else the governor reads.
    GrantIssued { tick: u64, grant: Grant },
    /// A grant was revoked (spec §1.2). Revocation is prospective:
    /// decisions sealed under the grant before this event stand;
    /// proposals evaluated after it are refused (EA-T4).
    GrantRevoked { tick: u64, grant_id: [u8; 32] },
}

impl MergeEvent {
    pub fn tick(&self) -> u64 {
        match self {
            MergeEvent::ProposalReceived { tick, .. } => *tick,
            MergeEvent::DecisionSealed { tick, .. } => *tick,
            MergeEvent::MergeApplied { tick, .. } => *tick,
            MergeEvent::MergeFailed { tick, .. } => *tick,
            MergeEvent::GrantIssued { tick, .. } => *tick,
            MergeEvent::GrantRevoked { tick, .. } => *tick,
        }
    }
    fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        match self {
            MergeEvent::ProposalReceived { tick, proposal } => {
                put_u8(&mut buf, 1);
                put_u64(&mut buf, *tick);
                buf.extend_from_slice(&proposal.encode());
            }
            MergeEvent::DecisionSealed { tick, decision } => {
                put_u8(&mut buf, 2);
                put_u64(&mut buf, *tick);
                buf.extend_from_slice(&decision.encode());
            }
            MergeEvent::MergeApplied { tick, proposal_id } => {
                put_u8(&mut buf, 3);
                put_u64(&mut buf, *tick);
                put_digest(&mut buf, proposal_id);
            }
            MergeEvent::MergeFailed { tick, proposal_id } => {
                put_u8(&mut buf, 4);
                put_u64(&mut buf, *tick);
                put_digest(&mut buf, proposal_id);
            }
            MergeEvent::GrantIssued { tick, grant } => {
                put_u8(&mut buf, 5);
                put_u64(&mut buf, *tick);
                buf.extend_from_slice(&grant.encode());
            }
            MergeEvent::GrantRevoked { tick, grant_id } => {
                put_u8(&mut buf, 6);
                put_u64(&mut buf, *tick);
                put_digest(&mut buf, grant_id);
            }
        }
        buf
    }
    fn decode(r: &mut Reader) -> Result<MergeEvent, ()> {
        Ok(match r.u8()? {
            1 => MergeEvent::ProposalReceived {
                tick: r.u64()?,
                proposal: MergeProposal::decode(r)?,
            },
            2 => MergeEvent::DecisionSealed {
                tick: r.u64()?,
                decision: DecisionRecord::decode(r)?,
            },
            3 => MergeEvent::MergeApplied {
                tick: r.u64()?,
                proposal_id: r.digest()?,
            },
            4 => MergeEvent::MergeFailed {
                tick: r.u64()?,
                proposal_id: r.digest()?,
            },
            5 => MergeEvent::GrantIssued {
                tick: r.u64()?,
                grant: Grant::decode(r)?,
            },
            6 => MergeEvent::GrantRevoked {
                tick: r.u64()?,
                grant_id: r.digest()?,
            },
            _ => return Err(()),
        })
    }
}

/// The append-only merge journal: events plus the running chain
/// head. `digests[i]` is the chain digest of event `i`
/// (`sha256(prev_digest ‖ event_bytes)`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeJournal {
    events: Vec<MergeEvent>,
    digests: Vec<[u8; 32]>,
}

impl MergeJournal {
    pub fn new() -> MergeJournal {
        MergeJournal::default()
    }

    /// Append an event and extend the chain. Returns the event's
    /// chain digest.
    pub fn append(&mut self, ev: MergeEvent) -> [u8; 32] {
        let prev = self.head_digest();
        let mut pre = Vec::with_capacity(32 + 64);
        pre.extend_from_slice(&prev);
        pre.extend_from_slice(&ev.encode());
        let d = sha256(&pre);
        self.events.push(ev);
        self.digests.push(d);
        d
    }

    pub fn events(&self) -> &[MergeEvent] {
        &self.events
    }
    pub fn digests(&self) -> &[[u8; 32]] {
        &self.digests
    }
    /// Chain head digest ([0; 32] for an empty journal).
    pub fn head_digest(&self) -> [u8; 32] {
        self.digests.last().copied().unwrap_or([0u8; 32])
    }
    pub fn len(&self) -> usize {
        self.events.len()
    }
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Every proposal ever received, in receipt order.
    pub fn proposals(&self) -> Vec<&MergeProposal> {
        self.events
            .iter()
            .filter_map(|e| match e {
                MergeEvent::ProposalReceived { proposal, .. } => Some(proposal),
                _ => None,
            })
            .collect()
    }
    /// The proposal with this id, if it was ever received.
    pub fn proposal(&self, id: &[u8; 32]) -> Option<&MergeProposal> {
        self.proposals().into_iter().find(|p| &p.proposal_id == id)
    }
    /// Every decision sealed, in seal order — the decision chain.
    pub fn decisions(&self) -> Vec<&DecisionRecord> {
        self.events
            .iter()
            .filter_map(|e| match e {
                MergeEvent::DecisionSealed { decision, .. } => Some(decision),
                _ => None,
            })
            .collect()
    }
    /// The latest decision for one proposal, if any.
    pub fn decision_for(&self, id: &[u8; 32]) -> Option<&DecisionRecord> {
        self.decisions()
            .into_iter()
            .rev()
            .find(|d| &d.proposal_id == id)
    }
    /// The Subtle Knife corpus proper: every proposal whose latest
    /// decision is not `Accept`, with its full bytes and its
    /// decision — the losing, blocked, rebased, and superseded
    /// record, retrievable from the journal alone.
    pub fn losing_corpus(&self) -> Vec<(&MergeProposal, &DecisionRecord)> {
        let mut out = Vec::new();
        for p in self.proposals() {
            if let Some(d) = self.decision_for(&p.proposal_id) {
                if !matches!(d.verdict, Verdict::Accept) {
                    out.push((p, d));
                }
            }
        }
        out
    }

    /// Canonical byte form: per event, `u32 length ‖ chain digest ‖
    /// event bytes`. A reader that never saw the run reconstructs
    /// the journal from these bytes alone (T6).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        for (ev, d) in self.events.iter().zip(self.digests.iter()) {
            let bytes = ev.encode();
            put_u32(&mut buf, bytes.len() as u32);
            put_digest(&mut buf, d);
            buf.extend_from_slice(&bytes);
        }
        buf
    }

    /// Rebuild a journal from its byte form, verifying the chain as
    /// it goes: every event's digest is recomputed and compared, and
    /// every proposal/decision body must hash to the id/digest it
    /// carries. Any mismatch is `Err(())` — a corrupted corpus is
    /// refused, not partially read.
    #[allow(clippy::result_unit_err)]
    pub fn from_bytes(bytes: &[u8]) -> Result<MergeJournal, ()> {
        let mut r = Reader::new(bytes);
        let mut j = MergeJournal::new();
        let mut prev = [0u8; 32];
        while !r.done() {
            let n = r.u32()? as usize;
            let recorded = r.digest()?;
            let raw = r.take(n)?;
            let mut er = Reader::new(raw);
            let ev = MergeEvent::decode(&mut er)?;
            if !er.done() {
                return Err(());
            }
            let mut pre = Vec::with_capacity(32 + raw.len());
            pre.extend_from_slice(&prev);
            pre.extend_from_slice(raw);
            if sha256(&pre) != recorded {
                return Err(());
            }
            prev = recorded;
            j.events.push(ev);
            j.digests.push(recorded);
        }
        Ok(j)
    }
}

// ---------------------------------------------------------------------
// The governor
// ---------------------------------------------------------------------

/// The merge-selection governor. Holds the pending set, the
/// in-flight (selected, awaiting application outcome) set, the
/// applied set, and the merge journal. Selection is
/// [`Governor::select`]: a deterministic function of the pending set,
/// a [`GraphSnapshot`], the engine journal's digest set (for
/// journal-internal evidence verification), and the pinned policy.
pub struct Governor {
    policy: GovernorPolicy,
    policy_digest: [u8; 32],
    pending: BTreeMap<[u8; 32], MergeProposal>,
    inflight: BTreeMap<[u8; 32], MergeProposal>,
    applied: BTreeSet<[u8; 32]>,
    /// Last `Blocked` dependency set sealed per pending proposal —
    /// a still-blocked proposal is not re-sealed every round for an
    /// unchanged reason (the journal records verdict *changes*).
    blocked_by: BTreeMap<[u8; 32], Vec<[u8; 32]>>,
    /// Dependency sets in force from applied `EditDependencies`
    /// merges, by target — the governor's topology overlay.
    dep_overrides: BTreeMap<u32, Vec<u32>>,
    /// Live grants by id — issued and not revoked — folded from
    /// the journal's `GrantIssued` / `GrantRevoked` events as they
    /// are appended through [`Governor::issue_grant`] /
    /// [`Governor::revoke_grant`]. This map is a cache of a journal
    /// fold, never a second source of truth: a reader holding only
    /// the journal reconstructs the same set (EA-T2).
    grants: BTreeMap<[u8; 32], Grant>,
    /// Ids of grants that were issued and later revoked — kept so
    /// a refusal can name revocation rather than absence, and so a
    /// revoked id re-issued is a fresh issuance event.
    revoked_grants: BTreeSet<[u8; 32]>,
    journal: MergeJournal,
    last_decision: Option<[u8; 32]>,
}

impl Governor {
    pub fn new(policy: GovernorPolicy) -> Governor {
        let policy_digest = policy.digest();
        Governor {
            policy,
            policy_digest,
            pending: BTreeMap::new(),
            inflight: BTreeMap::new(),
            applied: BTreeSet::new(),
            blocked_by: BTreeMap::new(),
            dep_overrides: BTreeMap::new(),
            grants: BTreeMap::new(),
            revoked_grants: BTreeSet::new(),
            journal: MergeJournal::new(),
            last_decision: None,
        }
    }

    pub fn policy(&self) -> &GovernorPolicy {
        &self.policy
    }
    pub fn policy_digest(&self) -> [u8; 32] {
        self.policy_digest
    }
    pub fn journal(&self) -> &MergeJournal {
        &self.journal
    }
    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }
    pub fn is_applied(&self, id: &[u8; 32]) -> bool {
        self.applied.contains(id)
    }
    pub fn is_pending(&self, id: &[u8; 32]) -> bool {
        self.pending.contains_key(id)
    }
    /// The governor's dependency overlay (applied structural edits).
    pub fn dep_overrides(&self) -> &BTreeMap<u32, Vec<u32>> {
        &self.dep_overrides
    }

    /// Issue a grant into the journal (EPISTEMIC-AUTHORITY.md
    /// §4.1 item 2). The governor is the record and the evaluator;
    /// issuance authority itself belongs to the class's issuer
    /// (spec §1.4) and to the composition — what the governor
    /// guarantees is that every grant selection can see is
    /// journal-visible. Idempotent by content: re-issuing a live
    /// grant is a no-op (it is the same grant). Re-issuing a
    /// *revoked* grant is a fresh issuance event.
    pub fn issue_grant(&mut self, tick: u64, grant: Grant) {
        if self.grants.contains_key(&grant.grant_id) {
            return;
        }
        self.revoked_grants.remove(&grant.grant_id);
        self.grants.insert(grant.grant_id, grant.clone());
        self.journal.append(MergeEvent::GrantIssued { tick, grant });
    }

    /// Revoke a live grant (spec §1.2): a journal event, evaluated
    /// as-of — proposals evaluated after this tick are refused
    /// under it; decisions already sealed stand, because history is
    /// not rewritten (EA-T4). Revoking an unknown or
    /// already-revoked grant is a no-op.
    pub fn revoke_grant(&mut self, tick: u64, grant_id: &[u8; 32]) {
        if self.grants.remove(grant_id).is_none() {
            return;
        }
        self.revoked_grants.insert(*grant_id);
        self.journal.append(MergeEvent::GrantRevoked {
            tick,
            grant_id: *grant_id,
        });
    }

    /// Whether this id names a currently live (issued, unrevoked)
    /// grant.
    pub fn grant_live(&self, grant_id: &[u8; 32]) -> bool {
        self.grants.contains_key(grant_id)
    }

    /// Receive a proposal into the pending set and journal it.
    /// Idempotent by content: resubmitting the same proposal bytes
    /// (same id) is a no-op — identity is content (design §2.1).
    pub fn submit(&mut self, tick: u64, proposal: MergeProposal) {
        let id = proposal.proposal_id;
        if self.pending.contains_key(&id)
            || self.inflight.contains_key(&id)
            || self.applied.contains(&id)
        {
            return;
        }
        self.journal.append(MergeEvent::ProposalReceived {
            tick,
            proposal: proposal.clone(),
        });
        self.pending.insert(id, proposal);
    }

    /// Seal one decision: parent-link it, digest it, journal it,
    /// and move the proposal out of pending when the verdict is
    /// terminal or an acceptance (acceptance moves it to in-flight).
    fn seal(&mut self, tick: u64, mut d: DecisionRecord) -> DecisionRecord {
        d.parent = self.last_decision;
        // The grant chain is part of the sealed record (spec §4.1
        // item 3): when the run's policy enforces PERMISSION-01,
        // every decision states the grant it was checked against —
        // the proposal's claimed grant, read from the journal (the
        // proposal was journaled at submit, so this consults only
        // journal-visible state). When the gate is not enforced, no
        // grant chain is claimed and the field stays `None`.
        d.grant_checked = if self.policy.enforce_permissions {
            self.journal
                .proposal(&d.proposal_id)
                .and_then(|p| p.grant_ref)
        } else {
            None
        };
        d.digest = sha256(&d.encode_body());
        self.last_decision = Some(d.digest);
        let id = d.proposal_id;
        match &d.verdict {
            Verdict::Accept => {
                if let Some(p) = self.pending.remove(&id) {
                    self.inflight.insert(id, p);
                }
                self.blocked_by.remove(&id);
            }
            Verdict::Blocked { by } => {
                self.blocked_by.insert(id, by.clone());
            }
            _ => {
                self.pending.remove(&id);
                self.blocked_by.remove(&id);
            }
        }
        self.journal.append(MergeEvent::DecisionSealed {
            tick,
            decision: d.clone(),
        });
        d
    }

    fn decision(
        &self,
        tick: u64,
        proposal_id: [u8; 32],
        verdict: Verdict,
        conflicts: Vec<Conflict>,
        preference_fired: Option<PreferenceKey>,
        displaced: Option<[u8; 32]>,
    ) -> DecisionRecord {
        let mut conflicts = conflicts;
        // Sorted, deduplicated conflicts before any verdict is read
        // off them (design §2.3 — Wreck's device, lib.rs:380–394 in
        // the recovered governor).
        conflicts.sort_by(|a, b| {
            let (mut x, mut y) = (Vec::new(), Vec::new());
            a.encode(&mut x);
            b.encode(&mut y);
            x.cmp(&y)
        });
        conflicts.dedup();
        DecisionRecord {
            proposal_id,
            tick,
            verdict,
            conflicts,
            preference_fired,
            displaced,
            policy_digest: self.policy_digest,
            parent: None,        // set by seal()
            grant_checked: None, // set by seal()
            digest: [0u8; 32],
        }
    }

    /// The verdict a losing correction receives under the policy's
    /// loser disposition (design §2.5, misfit 2).
    fn loser_verdict(&self, onto: u64, what: &str) -> Verdict {
        match self.policy.loser_disposition {
            LoserDisposition::NeedsRebase => Verdict::NeedsRebase { onto },
            LoserDisposition::Reject => Verdict::Reject {
                reason: format!(
                    "losing correction ({what}) rejected under the policy's loser disposition"
                ),
                rule: "loser-disposition".to_string(),
            },
        }
    }

    /// Compare two contenders under the policy's preference list.
    /// Returns (winner, preference entry that fired) — the first
    /// entry on which they differ decides; a full tie falls to the
    /// canonical order (lower proposal_id) with no entry fired.
    fn prefer<'a>(
        &self,
        a: &'a MergeProposal,
        b: &'a MergeProposal,
    ) -> (&'a MergeProposal, Option<PreferenceKey>) {
        for key in &self.policy.preference {
            let (x, y) = match key {
                PreferenceKey::Authority => (
                    u64::from(self.policy.rank_of(a.proposer)),
                    u64::from(self.policy.rank_of(b.proposer)),
                ),
                PreferenceKey::EvidenceCount => {
                    (a.evidence_refs.len() as u64, b.evidence_refs.len() as u64)
                }
                PreferenceKey::BaseVersion => {
                    // Earlier pin wins: compare reversed.
                    (u64::MAX - a.base_version, u64::MAX - b.base_version)
                }
            };
            if x != y {
                return if x > y {
                    (a, Some(*key))
                } else {
                    (b, Some(*key))
                };
            }
        }
        if a.proposal_id <= b.proposal_id {
            (a, None)
        } else {
            (b, None)
        }
    }

    /// The permission class a proposal's application would
    /// actually exercise: `Execution` for an effect-wired target
    /// (policy data — the composition declares which targets fire
    /// an external effect), else the class its kind implies
    /// (EPISTEMIC-AUTHORITY.md §4.1).
    fn exercised_class(&self, p: &MergeProposal) -> PermissionClass {
        if self.policy.effect_wired_targets.contains(&p.target) {
            PermissionClass::Execution
        } else {
            p.kind.permission_class()
        }
    }

    /// Whether a live grant is in force at `tick` (its validity
    /// window covers the tick). Revocation is handled by removal
    /// from the live map, so this checks only the window.
    fn grant_in_force(g: &Grant, tick: u64) -> bool {
        g.issued_at <= tick && g.expiry.map(|e| tick < e).unwrap_or(true)
    }

    /// PERMISSION-01 (EPISTEMIC-AUTHORITY.md §4.2) — the authority
    /// gate. Evaluated **first**, before supersession and
    /// classification, mirroring Wreck's gate order (EVIDENCE-01
    /// precedes classify). Returns `Err(reason)` on refusal; the
    /// caller seals `Reject { rule: "PERMISSION-01" }`. Fail-closed
    /// throughout: every failure to *prove* authority refuses, and
    /// the refusal is a decision, journaled with the same
    /// permanence as an acceptance.
    fn permission_gate(
        &self,
        tick: u64,
        p: &MergeProposal,
        snap: &GraphSnapshot,
    ) -> Result<(), String> {
        let exercised = self.exercised_class(p);
        // No silent widening (EA-T5): the declaration must match
        // what application would exercise. The named case is a
        // LogicalInference declaration on an effect-wired target —
        // inference authority silently becoming execution authority
        // is exactly the crossing the operator's law forbids.
        if p.permission_class != exercised {
            return Err(format!(
                "no-silent-widening: proposal declares {} but its application on target {} exercises {}",
                p.permission_class.name(),
                p.target,
                exercised.name()
            ));
        }
        let Some(grant_id) = p.grant_ref else {
            return Err(format!(
                "no grant claimed: the proposal exercises {} over target {} but names no grant (born-candidate default is the empty grant set)",
                exercised.name(),
                p.target
            ));
        };
        if self.revoked_grants.contains(&grant_id) {
            return Err(
                "grant revoked before this tick (revocation is evaluated as-of; earlier decisions under it stand)"
                    .to_string(),
            );
        }
        let Some(grant) = self.grants.get(&grant_id) else {
            return Err("grant_ref names no grant issued in this journal".to_string());
        };
        if grant.permission_class != exercised {
            return Err(format!(
                "grant class {} does not cover the exercised class {} (the classes are independent axes; one never implies another)",
                grant.permission_class.name(),
                exercised.name()
            ));
        }
        if grant.subject != p.proposer {
            return Err(format!(
                "grant subject {} is not the proposer {} (grants are non-transferable; delegation is a new grant)",
                grant.subject, p.proposer
            ));
        }
        if !grant.context.equivalent(&p.context) {
            return Err(format!(
                "context mismatch: grant context (time_window {}, scope {}, abstraction {}) is not equivalent to the proposal's context (time_window {}, scope {}, abstraction {}) — a grant in one context asserts nothing in another",
                grant.context.time_window,
                grant.context.scope,
                grant.context.abstraction,
                p.context.time_window,
                p.context.scope,
                p.context.abstraction
            ));
        }
        if let GrantScope::Target(t) = grant.scope {
            if t != p.target {
                return Err(format!(
                    "grant scope is target {t}; the proposal targets {}",
                    p.target
                ));
            }
        }
        if tick < grant.issued_at {
            return Err(format!(
                "grant issued at tick {} is not yet in force at tick {tick}",
                grant.issued_at
            ));
        }
        if let Some(expiry) = grant.expiry {
            if tick >= expiry {
                return Err(format!("grant expired at tick {expiry}"));
            }
        }
        // Meet-inheritance (spec §1.3, §4.2): a promotion is
        // checked against the target's *effective* holding — the
        // meet of its inputs' holdings — not merely against the
        // proposer's own grant. A conclusion derived from
        // promotion-restricted inputs is promotion-restricted,
        // automatically, whatever its proposer's authority.
        if exercised == PermissionClass::CanonicalPromotion {
            let holding = self.effective_holding(p.target, &p.context, tick, snap);
            if !holding.contains(&PermissionClass::CanonicalPromotion) {
                let binder = self.binding_input(p.target, &p.context, tick, snap);
                return Err(format!(
                    "meet-inheritance: input {binder} does not hold CanonicalPromotion, so the target's effective holding (the meet of its inputs' holdings) lacks it — derivation can only lose permissions, never gain them"
                ));
            }
        }
        Ok(())
    }

    /// The classes held *by the material at `node`* under live
    /// target-scoped grants in `context` — any subject: a holding
    /// is a property of the material, not of a holder (spec §1.3).
    /// A node with inputs but no target-scoped grants of its own
    /// restricts nothing (the full class set, the meet's neutral
    /// element); a leaf with no grants holds nothing.
    fn own_holding(
        &self,
        node: u32,
        context: &PropositionContext,
        tick: u64,
        snap: &GraphSnapshot,
    ) -> BTreeSet<PermissionClass> {
        let mut held: BTreeSet<PermissionClass> = BTreeSet::new();
        for g in self.grants.values() {
            if g.scope == GrantScope::Target(node)
                && g.context.equivalent(context)
                && Self::grant_in_force(g, tick)
            {
                held.insert(g.permission_class);
            }
        }
        if held.is_empty() {
            let has_deps = snap
                .nodes
                .get(node as usize)
                .map(|n| !n.deps.is_empty())
                .unwrap_or(false);
            if has_deps {
                return PermissionClass::all().iter().copied().collect();
            }
        }
        held
    }

    /// A node's effective holding (spec §1.3): its own holding met
    /// with the effective holdings of its inputs, recursively over
    /// the snapshot's dependency cone. Fail-closed on cyclic
    /// topology (a snapshot carrying a cycle is constructible —
    /// REDTEAM-WAVE3 B7): a re-entered node contributes the empty
    /// set, and a value memoized under a cycle may be smaller than
    /// the acyclic meet — every error is toward refusal, never
    /// toward a wider holding.
    fn effective_holding(
        &self,
        node: u32,
        context: &PropositionContext,
        tick: u64,
        snap: &GraphSnapshot,
    ) -> BTreeSet<PermissionClass> {
        let mut memo: BTreeMap<u32, BTreeSet<PermissionClass>> = BTreeMap::new();
        let mut visiting: BTreeSet<u32> = BTreeSet::new();
        self.holding_rec(node, context, tick, snap, &mut memo, &mut visiting)
    }

    fn holding_rec(
        &self,
        node: u32,
        context: &PropositionContext,
        tick: u64,
        snap: &GraphSnapshot,
        memo: &mut BTreeMap<u32, BTreeSet<PermissionClass>>,
        visiting: &mut BTreeSet<u32>,
    ) -> BTreeSet<PermissionClass> {
        if let Some(h) = memo.get(&node) {
            return h.clone();
        }
        if !visiting.insert(node) {
            return BTreeSet::new(); // cycle: fail closed
        }
        let mut held = self.own_holding(node, context, tick, snap);
        if let Some(n) = snap.nodes.get(node as usize) {
            for dep in &n.deps {
                let dh = self.holding_rec(*dep, context, tick, snap, memo, visiting);
                held = held.intersection(&dh).copied().collect();
            }
        }
        visiting.remove(&node);
        memo.insert(node, held.clone());
        held
    }

    /// The input that binds a failed promotion check (EA-T3: "the
    /// refusal names the binding input"): the first direct input,
    /// in ascending id order, whose effective holding lacks
    /// `CanonicalPromotion`; if every input holds it, the target's
    /// own restriction binds and the target itself is named.
    fn binding_input(
        &self,
        target: u32,
        context: &PropositionContext,
        tick: u64,
        snap: &GraphSnapshot,
    ) -> u32 {
        if let Some(n) = snap.nodes.get(target as usize) {
            let mut deps = n.deps.clone();
            deps.sort();
            deps.dedup();
            for dep in deps {
                if !self
                    .effective_holding(dep, context, tick, snap)
                    .contains(&PermissionClass::CanonicalPromotion)
                {
                    return dep;
                }
            }
        }
        target
    }

    /// Run one selection round at the commit of `tick` over the
    /// committed snapshot. `journal_digests` is the set of the
    /// engine journal's record digests — the governor's trusted
    /// journal, against which journal-internal evidence refs are
    /// verified (design §2.5, misfit 3). Returns the decisions
    /// sealed this round, in seal order.
    ///
    /// Gate order: PERMISSION-01 (when the policy enforces it —
    /// EPISTEMIC-AUTHORITY.md §4.2, evaluated first, before
    /// classification, mirroring Wreck's EVIDENCE-01) → supersession
    /// → dependency → kind/payload well-formedness → evidence →
    /// version pin → contention → cycle (Wreck's, design §2.5).
    /// Policy violations outrank everything within a proposal's own
    /// evaluation; contention is resolved only among proposals that
    /// pass every individual gate.
    pub fn select(
        &mut self,
        tick: u64,
        snap: &GraphSnapshot,
        journal_digests: &BTreeSet<[u8; 32]>,
    ) -> Vec<DecisionRecord> {
        let mut sealed: Vec<DecisionRecord> = Vec::new();
        // Canonical evaluation order: (base_version, proposal_id).
        let mut order: Vec<MergeProposal> = self.pending.values().cloned().collect();
        order.sort_by_key(|p| p.canonical_key());

        // -- PERMISSION-01 -----------------------------------------
        // The authority gate runs before every other pass when the
        // run's policy enforces it (GovernorPolicy::
        // enforce_permissions — spec §5.1: which classes a context
        // requires is policy data). Refusals are terminal decisions
        // sealed in canonical order; a refused proposal takes no
        // part in any later pass — it cannot displace, contend, or
        // be displaced, and its `supersedes` claim displaces
        // nothing. When the policy does not enforce the gate,
        // selection is exactly the merge slice's: the design's
        // T1–T7 stand unchanged (spec §4.3).
        let mut refused: BTreeSet<[u8; 32]> = BTreeSet::new();
        if self.policy.enforce_permissions {
            for p in &order {
                if let Err(reason) = self.permission_gate(tick, p, snap) {
                    refused.insert(p.proposal_id);
                    let d = self.decision(
                        tick,
                        p.proposal_id,
                        Verdict::Reject {
                            reason,
                            rule: "PERMISSION-01".to_string(),
                        },
                        vec![Conflict::PolicyViolation {
                            rule: "PERMISSION-01".to_string(),
                        }],
                        None,
                        None,
                    );
                    sealed.push(self.seal(tick, d));
                }
            }
        }

        // -- Supersession pass -------------------------------------
        // A proposal that supersedes a still-pending proposal
        // displaces it: the displaced one is decided Superseded and
        // never evaluated. Two proposals superseding the same
        // pending proposal race: the preference decides whose claim
        // stands; the race loser gets the loser disposition with a
        // SupersessionRace conflict.
        let mut displaced_by: BTreeMap<[u8; 32], [u8; 32]> = BTreeMap::new();
        let mut race_losers: BTreeMap<[u8; 32], ([u8; 32], [u8; 32])> = BTreeMap::new();
        {
            let mut claimant: BTreeMap<[u8; 32], MergeProposal> = BTreeMap::new();
            for p in &order {
                let Some(x) = p.supersedes else { continue };
                if refused.contains(&p.proposal_id) {
                    continue; // refused at PERMISSION-01: its claim displaces nothing
                }
                if !self.pending.contains_key(&x) || x == p.proposal_id {
                    continue; // supersedes an applied/unknown proposal: metadata only
                }
                match claimant.get(&x) {
                    None => {
                        claimant.insert(x, p.clone());
                    }
                    Some(cur) => {
                        let (winner, _) = self.prefer(cur, p);
                        let winner = winner.clone();
                        let loser = if winner.proposal_id == cur.proposal_id {
                            p.clone()
                        } else {
                            cur.clone()
                        };
                        race_losers.insert(loser.proposal_id, (winner.proposal_id, x));
                        claimant.insert(x, winner);
                    }
                }
            }
            for (x, w) in &claimant {
                displaced_by.insert(*x, w.proposal_id);
            }
        }
        // Seal superseded decisions first (canonical order), then
        // race losers.
        for p in &order {
            if let Some(by) = displaced_by.get(&p.proposal_id) {
                let d = self.decision(
                    tick,
                    p.proposal_id,
                    Verdict::Superseded { by: *by },
                    Vec::new(),
                    None,
                    None,
                );
                sealed.push(self.seal(tick, d));
            }
        }
        for p in &order {
            if let Some((winner, x)) = race_losers.get(&p.proposal_id) {
                let onto = snap
                    .nodes
                    .get(p.target as usize)
                    .map(|n| n.version)
                    .unwrap_or(0);
                let d = self.decision(
                    tick,
                    p.proposal_id,
                    self.loser_verdict(onto, "supersession race"),
                    vec![Conflict::SupersessionRace {
                        winner: *winner,
                        superseded: *x,
                    }],
                    None,
                    None,
                );
                sealed.push(self.seal(tick, d));
            }
        }
        let gone = |id: &[u8; 32]| {
            refused.contains(id) || displaced_by.contains_key(id) || race_losers.contains_key(id)
        };

        // -- Individual gates --------------------------------------
        // Survivors of supersession, in canonical order, each
        // collecting either a terminal decision or a place in a
        // contention group.
        struct Candidate {
            p: MergeProposal,
            notes: Vec<Conflict>,
        }
        let mut candidates: Vec<Candidate> = Vec::new();
        for p in order.iter().filter(|p| !gone(&p.proposal_id)) {
            // Dependency gate: every depends_on must be applied, or
            // in-flight from an earlier round (selected, application
            // pending confirmation). A dependency selected in *this*
            // round unblocks the dependent at the next round —
            // selection rounds are the unit of dependency, which
            // keeps the gate a pure function of the round's inputs.
            let missing: Vec<[u8; 32]> = p
                .depends_on
                .iter()
                .filter(|d| !self.applied.contains(*d) && !self.inflight.contains_key(*d))
                .copied()
                .collect();
            if !missing.is_empty() {
                // Re-seal only when the blocked-by set changed.
                if self.blocked_by.get(&p.proposal_id) != Some(&missing) {
                    let d = self.decision(
                        tick,
                        p.proposal_id,
                        Verdict::Blocked { by: missing },
                        Vec::new(),
                        None,
                        None,
                    );
                    sealed.push(self.seal(tick, d));
                }
                continue;
            }
            // Kind gate: Part 3 kinds are refused by this slice's
            // policy — terminally, and on the record.
            if p.kind == MergeKind::PromoteOpinion {
                let d = self.decision(
                    tick,
                    p.proposal_id,
                    Verdict::Reject {
                        reason: "PromoteOpinion belongs to Part 3 (opinions/capsules); this slice's policy admits no such proposals".to_string(),
                        rule: "kind-not-admitted".to_string(),
                    },
                    vec![Conflict::PolicyViolation {
                        rule: "kind-not-admitted".to_string(),
                    }],
                    None,
                    None,
                );
                sealed.push(self.seal(tick, d));
                continue;
            }
            // Well-formedness: payload must match kind; target must
            // exist.
            let malformed: Option<String> = match (&p.kind, &p.payload) {
                (
                    MergeKind::CorrectEvidence | MergeKind::SetConclusion,
                    ProposalPayload::SetValue { .. },
                ) => None,
                (MergeKind::EditDependencies, ProposalPayload::EditDeps { .. }) => None,
                _ => Some("payload-kind-mismatch".to_string()),
            }
            .or_else(|| {
                if (p.target as usize) >= snap.nodes.len() {
                    Some("unknown-target".to_string())
                } else if let ProposalPayload::EditDeps { new_deps } = &p.payload {
                    if new_deps.iter().any(|&d| (d as usize) >= snap.nodes.len()) {
                        Some("unknown-dependency".to_string())
                    } else {
                        None
                    }
                } else {
                    None
                }
            });
            if let Some(rule) = malformed {
                let d = self.decision(
                    tick,
                    p.proposal_id,
                    Verdict::Reject {
                        reason: format!("malformed proposal: {rule}"),
                        rule: rule.clone(),
                    },
                    vec![Conflict::PolicyViolation { rule }],
                    None,
                    None,
                );
                sealed.push(self.seal(tick, d));
                continue;
            }
            // Evidence gate (misfit 3): journal-internal refs are
            // verified against the trusted journal; external refs
            // are pinned but unverifiable — RT-A2-002, stated not
            // solved.
            let bad_ref = p.evidence_refs.iter().find(|e| {
                e.class == EvidenceClass::JournalInternal && !journal_digests.contains(&e.digest)
            });
            if bad_ref.is_some() {
                let d = self.decision(
                    tick,
                    p.proposal_id,
                    Verdict::Reject {
                        reason: "journal-internal evidence ref does not name a digest of the engine journal".to_string(),
                        rule: "evidence-unverifiable".to_string(),
                    },
                    vec![Conflict::PolicyViolation {
                        rule: "evidence-unverifiable".to_string(),
                    }],
                    None,
                    None,
                );
                sealed.push(self.seal(tick, d));
                continue;
            }
            // Version pin gate: a pin ahead of the head claims a
            // state that does not exist (malformed); a pin behind
            // the head is a losing correction (disposition).
            let head = snap.nodes[p.target as usize].version;
            if p.base_version > head {
                let d = self.decision(
                    tick,
                    p.proposal_id,
                    Verdict::Reject {
                        reason: format!(
                            "base_version {} is ahead of the target's head version {head}",
                            p.base_version
                        ),
                        rule: "base-version-ahead".to_string(),
                    },
                    vec![Conflict::PolicyViolation {
                        rule: "base-version-ahead".to_string(),
                    }],
                    None,
                    None,
                );
                sealed.push(self.seal(tick, d));
                continue;
            }
            if p.base_version < head {
                let d = self.decision(
                    tick,
                    p.proposal_id,
                    self.loser_verdict(head, "stale base_version pin"),
                    Vec::new(),
                    None,
                    p.supersedes.filter(|x| displaced_by.contains_key(x)),
                );
                sealed.push(self.seal(tick, d));
                continue;
            }
            // Admissible. Record context-divergence notes against
            // every other admissible same-target proposal (decided
            // below, once the candidate set is complete).
            candidates.push(Candidate {
                p: p.clone(),
                notes: Vec::new(),
            });
        }

        // Context-divergence notes (Addendum 1): among admissible
        // candidates, same target + non-equivalent context is not a
        // contention — but it is recorded on both decisions.
        {
            let mut notes: Vec<Vec<Conflict>> = vec![Vec::new(); candidates.len()];
            for i in 0..candidates.len() {
                for j in 0..candidates.len() {
                    if i == j {
                        continue;
                    }
                    let (a, b) = (&candidates[i].p, &candidates[j].p);
                    if a.target == b.target && !a.context.equivalent(&b.context) {
                        notes[i].push(Conflict::ContextDivergent {
                            rival: b.proposal_id,
                        });
                    }
                }
            }
            for (c, mut n) in candidates.iter_mut().zip(notes) {
                c.notes.append(&mut n);
            }
        }

        // -- Contention --------------------------------------------
        // Group admissible candidates by contention key. Value
        // writes contend per (target, context); structural edits
        // contend per target. One winner per group, by preference;
        // losers take the disposition with a TargetContention
        // naming the winner.
        let mut groups: BTreeMap<(u32, Option<PropositionContext>), Vec<usize>> = BTreeMap::new();
        for (i, c) in candidates.iter().enumerate() {
            let key = if c.p.kind.is_value_write() {
                (c.p.target, Some(c.p.context))
            } else {
                (c.p.target, None)
            };
            groups.entry(key).or_default().push(i);
        }
        let mut winner_idx: Vec<usize> = Vec::new();
        let mut winner_fired: Vec<(usize, Option<PreferenceKey>)> = Vec::new();
        let mut loser_decisions: Vec<DecisionRecord> = Vec::new();
        for idxs in groups.values() {
            let mut best = idxs[0];
            let mut fired: Option<PreferenceKey> = None;
            for &i in &idxs[1..] {
                let (w, f) = self.prefer(&candidates[best].p, &candidates[i].p);
                if w.proposal_id == candidates[i].p.proposal_id {
                    best = i;
                    fired = f;
                } else if f.is_some() {
                    fired = f;
                }
            }
            winner_idx.push(best);
            for &i in idxs {
                if i == best {
                    continue;
                }
                let c = &candidates[i];
                // The head version the loser should rebase onto:
                // a winning value write moves the target's content
                // version by one (the substrate bumps version iff
                // the value changes; the test scenarios' payloads
                // always change it — where a payload would not, the
                // rebased proposal simply re-evaluates against the
                // unchanged head and no-ops).
                let head = snap.nodes[c.p.target as usize].version;
                let onto = if candidates[best].p.kind.is_value_write() {
                    head + 1
                } else {
                    head
                };
                loser_decisions.push(self.decision(
                    tick,
                    c.p.proposal_id,
                    self.loser_verdict(onto, "target contention"),
                    vec![Conflict::TargetContention {
                        winner: candidates[best].p.proposal_id,
                    }],
                    None,
                    c.p.supersedes.filter(|x| displaced_by.contains_key(x)),
                ));
            }
            winner_fired.push((best, fired));
        }

        // -- Cycle gate + acceptance --------------------------------
        // Structural winners are admitted one at a time, in
        // canonical order, against a working topology: an edit that
        // closes a cycle is refused per the cycle policy, naming
        // the cycle; value-write winners are accepted directly.
        let mut working_deps: Vec<Vec<u32>> = snap.nodes.iter().map(|n| n.deps.clone()).collect();
        let mut ordered_winners = winner_idx.clone();
        ordered_winners.sort_by_key(|&i| candidates[i].p.canonical_key());
        for &i in &ordered_winners {
            let c = &candidates[i];
            if let ProposalPayload::EditDeps { new_deps } = &c.p.payload {
                let t = c.p.target as usize;
                let saved = working_deps[t].clone();
                working_deps[t] = new_deps.clone();
                if let Some(cycle) = find_cycle_through(&working_deps, c.p.target) {
                    working_deps[t] = saved;
                    let verdict = match self.policy.cycle_policy {
                        CyclePolicy::Reject => Verdict::Reject {
                            reason: "structural proposal closes a dependency cycle".to_string(),
                            rule: "dependency-cycle".to_string(),
                        },
                        CyclePolicy::Block => Verdict::Blocked {
                            by: Vec::new(), // blocked by the topology, not by a proposal
                        },
                    };
                    let d = self.decision(
                        tick,
                        c.p.proposal_id,
                        verdict,
                        vec![Conflict::DependencyCycle { cycle }],
                        None,
                        c.p.supersedes.filter(|x| displaced_by.contains_key(x)),
                    );
                    sealed.push(self.seal(tick, d));
                    continue;
                }
            }
            let fired = winner_fired
                .iter()
                .find(|(wi, _)| *wi == i)
                .map(|(_, f)| *f)
                .unwrap_or(None);
            let d = self.decision(
                tick,
                c.p.proposal_id,
                Verdict::Accept,
                c.notes.clone(),
                fired,
                c.p.supersedes.filter(|x| displaced_by.contains_key(x)),
            );
            sealed.push(self.seal(tick, d));
        }
        // Seal contention losers after winners, so a loser's record
        // never precedes the winner it names.
        for d in loser_decisions {
            sealed.push(self.seal(tick, d));
        }
        sealed
    }

    /// Confirm a selected merge's application (the driver observed
    /// the delivery land and the target's version move). The
    /// proposal leaves in-flight for the applied set; an applied
    /// `EditDependencies` merge updates the governor's topology
    /// overlay.
    ///
    /// **Honest boundary:** in this substrate, topology is class
    /// data (`ScGraph` inside the `SelfCorrect` handler), so an
    /// applied dependency edit changes the governor's *view* — the
    /// snapshot overlay, cycle checks, and every later selection —
    /// but not the engine's live recompute topology, which has no
    /// mutation seam. Wiring applied edits into the engine awaits a
    /// substrate seam for topology mutation; the governor's record
    /// is complete either way, and no acceptance test in the design
    /// depends on engine-side dep-edit application (T5's cycle edits
    /// never apply at all).
    pub fn mark_applied(&mut self, tick: u64, id: &[u8; 32]) {
        if let Some(p) = self.inflight.remove(id) {
            if let ProposalPayload::EditDeps { new_deps } = &p.payload {
                self.dep_overrides.insert(p.target, new_deps.clone());
            }
            self.applied.insert(*id);
            self.journal.append(MergeEvent::MergeApplied {
                tick,
                proposal_id: *id,
            });
        }
    }

    /// Record a selected merge's application failure (delivery
    /// dropped — design §2.5, misfit 4). The proposal returns to
    /// pending and will be re-evaluated at the next selection round
    /// against the then-current head.
    pub fn mark_failed(&mut self, tick: u64, id: &[u8; 32]) {
        if let Some(p) = self.inflight.remove(id) {
            self.pending.insert(*id, p);
            self.journal.append(MergeEvent::MergeFailed {
                tick,
                proposal_id: *id,
            });
        }
    }
}

/// Find a dependency cycle through `start` in the given topology,
/// returning it as a node path with `start` repeated at the end —
/// or `None`. The pre-edit graph is a DAG by construction
/// (selfcorrect layers), so any cycle an edit creates passes
/// through an edited node; checking through the edited target is
/// sufficient and keeps the check O(V + E) per edit.
fn find_cycle_through(deps: &[Vec<u32>], start: u32) -> Option<Vec<u32>> {
    // Iterative DFS from start, tracking the path; a cycle exists
    // iff start is reachable from itself via >= 1 edge.
    let mut path: Vec<u32> = vec![start];
    let mut on_path: BTreeSet<u32> = BTreeSet::new();
    on_path.insert(start);
    let mut stack: Vec<(u32, usize)> = vec![(start, 0)];
    while let Some(&(node, ci)) = stack.last() {
        let children = &deps[node as usize];
        if ci >= children.len() {
            stack.pop();
            path.pop();
            on_path.remove(&node);
            continue;
        }
        stack.last_mut().unwrap().1 += 1;
        let next = children[ci];
        if next == start {
            let mut cycle = path.clone();
            cycle.push(start);
            return Some(cycle);
        }
        if !on_path.contains(&next) && (next as usize) < deps.len() {
            on_path.insert(next);
            path.push(next);
            stack.push((next, 0));
        }
    }
    None
}

/// The substrate message a selected proposal applies as, where the
/// substrate has one. `CorrectEvidence` applies as the spike's
/// `Correct` message — the governed path lands exactly where the
/// raw injection landed, which is what makes T4's oracle comparison
/// meaningful. `SetConclusion` has no substrate message in this
/// slice (conclusions are derived, never set — a conclusion override
/// message kind is future substrate work, named in the report);
/// `EditDependencies` applies to the governor's topology overlay
/// via [`Governor::mark_applied`].
pub fn application_message(p: &MergeProposal) -> Option<ScMsg> {
    match (&p.kind, &p.payload) {
        (MergeKind::CorrectEvidence, ProposalPayload::SetValue { new_value }) => {
            Some(ScMsg::Correct {
                new_value: *new_value,
            })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------
// Kernel-law export (feature `governed`; WIRING-DESIGN §2)
//
// The Governor's decision records adopt the ref-guards kernel's law
// for export: the claims state law (`ref_guards::claims`) governs
// what a sealed decision may assert and whether it can ever promote,
// and the records chain law (`ref_guards::records`) governs the
// exported chain — §56 admission (required fields + allowlist),
// seal, and verification. This is transcription, not translation:
// every field of the `DecisionRecord` is copied verbatim (digests as
// the lowercase hex this crate already prints), and the kernel chain
// then commits to the sequence. Nothing here is called from the
// substrate or from selection; export is a read-only projection of
// already-sealed records, so no journal digest, decision digest, or
// selection outcome can change with the feature on or off.
// ---------------------------------------------------------------------

#[cfg(feature = "governed")]
pub mod kernel_export {
    use super::{DecisionRecord, Governor, MergeJournal, Verdict};
    use crate::sha256::sha256;
    use crate::util::hex32;
    use ref_guards::claims::{Claim, ClaimError, ClaimState, EvidenceVerdict};
    use serde_json::{json, Map, Value};

    /// The record kind tag every exported decision carries (§56).
    pub const DECISION_KIND: &str = "decision";
    /// Fields an exported decision must carry, non-empty (§56 admission).
    pub const DECISION_REQUIRED: &[&str] = &[
        "kind",
        "proposal_id",
        "tick",
        "verdict",
        "policy_digest",
        "decision_digest",
    ];
    /// Every field an exported decision may carry — the allowlist.
    /// Anything else is rejected at admission, since unknown fields
    /// can smuggle semantics into a governing record.
    pub const DECISION_ALLOWED: &[&str] = &[
        "kind",
        "proposal_id",
        "tick",
        "verdict",
        "reject_reason",
        "reject_rule",
        "blocked_by",
        "rebase_onto",
        "superseded_by",
        "conflicts_count",
        "conflicts_digest",
        "preference_fired",
        "displaced",
        "policy_digest",
        "parent",
        "grant_checked",
        "decision_digest",
        "prev_hash",
        "hash",
    ];

    fn opt_hex(d: &Option<[u8; 32]>) -> Value {
        match d {
            Some(d) => json!(hex32(d)),
            None => Value::Null,
        }
    }

    /// Transcribe one sealed decision into an (unsealed) kernel
    /// record. The record's `decision_digest` is the Governor's own
    /// seal digest of the source record — the transcription names
    /// exactly the record it transcribes.
    pub fn decision_record(d: &DecisionRecord) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("kind".into(), json!(DECISION_KIND));
        m.insert("proposal_id".into(), json!(hex32(&d.proposal_id)));
        m.insert("tick".into(), json!(d.tick));
        match &d.verdict {
            Verdict::Accept => {
                m.insert("verdict".into(), json!("Accept"));
            }
            Verdict::Reject { reason, rule } => {
                m.insert("verdict".into(), json!("Reject"));
                m.insert("reject_reason".into(), json!(reason));
                m.insert("reject_rule".into(), json!(rule));
            }
            Verdict::Blocked { by } => {
                m.insert("verdict".into(), json!("Blocked"));
                m.insert(
                    "blocked_by".into(),
                    Value::Array(by.iter().map(|d| json!(hex32(d))).collect()),
                );
            }
            Verdict::NeedsRebase { onto } => {
                m.insert("verdict".into(), json!("NeedsRebase"));
                m.insert("rebase_onto".into(), json!(onto));
            }
            Verdict::Superseded { by } => {
                m.insert("verdict".into(), json!("Superseded"));
                m.insert("superseded_by".into(), json!(hex32(by)));
            }
        }
        // Conflicts are committed by count + the SHA-256 of their
        // canonical encodings (the same bytes the seal commits to).
        let mut cbuf = Vec::new();
        for c in &d.conflicts {
            c.encode(&mut cbuf);
        }
        m.insert("conflicts_count".into(), json!(d.conflicts.len() as u64));
        m.insert("conflicts_digest".into(), json!(hex32(&sha256(&cbuf))));
        m.insert(
            "preference_fired".into(),
            match d.preference_fired {
                None => Value::Null,
                Some(k) => json!(format!("{k:?}")),
            },
        );
        m.insert("displaced".into(), opt_hex(&d.displaced));
        m.insert("policy_digest".into(), json!(hex32(&d.policy_digest)));
        m.insert("parent".into(), opt_hex(&d.parent));
        m.insert("grant_checked".into(), opt_hex(&d.grant_checked));
        m.insert("decision_digest".into(), json!(hex32(&d.digest)));
        m
    }

    /// Export a journal's whole decision chain under the kernel's
    /// records law: each record is admitted (§56), sealed onto the
    /// running head, and the finished chain is verified before it
    /// leaves — an export that does not verify is an error, never a
    /// partial result. This is the form Proof Ledger ingestion
    /// (WIRING-DESIGN §3) consumes: a transcription of an
    /// already-canonical chain, not a translation between formats.
    pub fn export_decision_chain(
        journal: &MergeJournal,
    ) -> Result<Vec<Map<String, Value>>, String> {
        let mut out: Vec<Map<String, Value>> = Vec::new();
        let mut head: Option<String> = None;
        for d in journal.decisions() {
            let m = decision_record(d);
            ref_guards::records::validate_record(
                DECISION_KIND,
                &m,
                DECISION_REQUIRED,
                DECISION_ALLOWED,
            )?;
            let sealed = ref_guards::records::seal(m, head.as_deref())?;
            head = sealed
                .get("hash")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            out.push(sealed);
        }
        ref_guards::records::verify_chain(&out)?;
        Ok(out)
    }

    /// Verify an exported decision chain under the kernel's records
    /// law: §56 admission per record, then chain verification.
    /// Returns the number of records verified.
    pub fn verify_decision_chain(entries: &[Map<String, Value>]) -> Result<usize, String> {
        for e in entries {
            ref_guards::records::validate_record(
                DECISION_KIND,
                e,
                DECISION_REQUIRED,
                DECISION_ALLOWED,
            )?;
        }
        ref_guards::records::verify_chain(entries)
    }

    /// The claim a sealed decision asserts, under the kernel's
    /// claims state law. The claim asserts the *decision outcome*
    /// (a fact the decision record itself attests), never the
    /// proposal's merit. Its provenance is the receipts the outcome
    /// rests on: the decision's own seal digest, the policy digest
    /// the selection ran under, and the grant the PERMISSION-01
    /// gate checked, when one was recorded. Kernel construction law
    /// applies unchanged: a claim with no provenance cannot be
    /// constructed, and state transitions follow the kernel's rules —
    /// an accepted decision is a promotable `Claim`; a rejected,
    /// blocked, or rebased outcome is an `Observation` (attested
    /// fact, promotable only as the fact it is); a superseded
    /// proposal's claim is constructed and then defeated in place,
    /// landing in `SupersededByBypass`, from which it can never
    /// promote again.
    /// The single-record door: a superseded decision's claim is
    /// defeated under the kernel's K14 law, which requires the
    /// superseding reference to resolve Proven. Here the resolver
    /// resolves exactly the digest the sealed decision record itself
    /// attests (`by`), on the trust basis named in the claim's
    /// provenance (`decision:{digest}`): the Governor's sealed journal
    /// is the attesting party, not the exporter. Chain-level
    /// verification — the superseding proposal must itself carry a
    /// decision in the same journal — is [`decision_claims`]' door.
    pub fn decision_claim(d: &DecisionRecord) -> Result<Claim, ClaimError> {
        decision_claim_with(d, &|entry| match &d.verdict {
            Verdict::Superseded { by } if entry == hex32(by) => EvidenceVerdict::Proven,
            _ => EvidenceVerdict::Unknown,
        })
    }

    fn decision_claim_with(
        d: &DecisionRecord,
        resolve: &dyn Fn(&str) -> EvidenceVerdict,
    ) -> Result<Claim, ClaimError> {
        let mut provenance = vec![
            format!("decision:{}", hex32(&d.digest)),
            format!("policy:{}", hex32(&d.policy_digest)),
        ];
        if let Some(g) = &d.grant_checked {
            provenance.push(format!("grant:{}", hex32(g)));
        }
        let verdict_name = match &d.verdict {
            Verdict::Accept => "Accept",
            Verdict::Reject { .. } => "Reject",
            Verdict::Blocked { .. } => "Blocked",
            Verdict::NeedsRebase { .. } => "NeedsRebase",
            Verdict::Superseded { .. } => "Superseded",
        };
        let text = format!(
            "governor decision at tick {}: proposal {} — {}",
            d.tick,
            hex32(&d.proposal_id),
            verdict_name
        );
        match &d.verdict {
            Verdict::Superseded { by } => {
                let mut c = Claim::new(ClaimState::Claim, text, provenance, None)?;
                c.supersede(hex32(by), resolve)?;
                Ok(c)
            }
            Verdict::Accept => Claim::new(ClaimState::Claim, text, provenance, None),
            _ => Claim::new(ClaimState::Observation, text, provenance, None),
        }
    }

    /// The claims of a journal's whole decision chain, in seal order.
    /// The chain door is stricter than the single-record door (K14):
    /// a superseding reference resolves Proven only if the
    /// superseding proposal itself carries a decision in this
    /// journal — a defeat attributed to a proposal the journal never
    /// decided is refused, not exported.
    pub fn decision_claims(journal: &MergeJournal) -> Result<Vec<Claim>, ClaimError> {
        let decided: std::collections::BTreeSet<String> = journal
            .decisions()
            .iter()
            .map(|d| hex32(&d.proposal_id))
            .collect();
        let resolve = |entry: &str| {
            if decided.contains(entry) {
                EvidenceVerdict::Proven
            } else {
                EvidenceVerdict::Unknown
            }
        };
        journal
            .decisions()
            .iter()
            .map(|d| decision_claim_with(d, &resolve))
            .collect()
    }

    impl Governor {
        /// This governor's decision chain exported under the
        /// kernel's records law (see [`export_decision_chain`]).
        pub fn kernel_decision_chain(&self) -> Result<Vec<Map<String, Value>>, String> {
            export_decision_chain(self.journal())
        }

        /// The claims this governor's decisions assert, under the
        /// kernel's claims law (see [`decision_claim`]).
        pub fn kernel_decision_claims(&self) -> Result<Vec<Claim>, ClaimError> {
            decision_claims(self.journal())
        }
    }
}
