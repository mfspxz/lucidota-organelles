//! THE single enforcement boundary (Red Team Lane D reduction design,
//! Counteroffensive Order 002, Order 004, formal-model findings F-1..F-8).
//!
//! Exactly three privileged operations exist in the estate's completion
//! machinery, and all three live here:
//!
//! - [`ReceiptIssuer::issue`] — the only way a [`SealedReceipt`] is minted.
//! - [`Gate::complete`] — the only way a [`LifecycleState::Done`] is
//!   obtained; `Done` carries a [`DoneProof`] whose only constructor is
//!   this function.
//! - [`Gate::admit_policy`] — the only way a [`WorkflowPolicy`] becomes
//!   authoritative: a governor-signed policy whose identity, version, and
//!   digest are verified against the pinned [`KeyRegistry`] before any
//!   evaluation. It returns an [`AdmittedPolicy`] token — the only value
//!   that can bind an [`ObligationSet`] or be validated against (M-6A):
//!   a bare `WorkflowPolicy` value reaches nothing.
//!
//! Design rules enforced here (Order 002 invariants + model findings):
//!
//! - No proposal controls its acceptance policy: the AI-ratio cap lives
//!   ONLY in the caller-supplied [`WorkflowPolicy`]; `WorkflowSpec` no
//!   longer carries a cap field at all.
//! - No producer certifies its own output, and a signing key never
//!   substitutes for the procedure (Order 004 §2): every obligation names
//!   the exact procedure (`required_check`) that must have run and the
//!   closed set of verifiers authorised to attest it; a receipt must name
//!   that procedure, cite that procedure's evidence, and be signed by one
//!   of those verifiers — verified against keys pinned in the
//!   [`KeyRegistry`], never against a key enclosed in the artifact itself.
//! - Checker classes (Integration Wave 2, battery IV-1/IV-4): naming the
//!   procedure is not executing it, so every obligation declares a
//!   [`CheckerClass`]. A `Reproducible` obligation's procedure is a
//!   deterministic function of its cited evidence: the gate RE-EXECUTES
//!   the checker registered for that procedure over the receipt's bound
//!   evidence content digests, and the claimed verdict must equal the
//!   re-derived verdict — an authorised key attesting an outcome the
//!   procedure does not produce is rejected. An `Attested` obligation is
//!   honestly trust-based: the authorised signer's signature IS the
//!   evidence, and the type says so. A reproducible obligation with no
//!   registered checker fails closed.
//! - Obligation completeness over a CLOSED set (F-8): the gate checks the
//!   presented receipts against the enumerated [`ObligationSet`] — every
//!   obligation discharged, no receipts for unknown obligations, one
//!   receipt never discharging two obligations.
//! - No omissive aggregation (invariant 6): verdicts fold PER OBLIGATION
//!   over every receipt presented for it; a single `Disproven` poisons
//!   that obligation. There is no bare-slice aggregation API left.
//! - The completion claim is pinned in the gate (F-1): receipts attesting
//!   any claim other than [`COMPLETION_CLAIM`] cannot complete a workflow,
//!   regardless of call-site discipline.
//! - Presentation is atomic at this layer (F-6): seals are consumed into
//!   the caller's [`ReplaySet`] only after EVERY check has passed; a
//!   failed presentation consumes nothing. Durable, crash-consistent
//!   consumption is the caller's store transaction (see
//!   `luci2ota-runtime`'s SQLite gate store, Order 004 §1).
//! - Policy consistency (F-7) is BOUND-POLICY-EXACT-MATCH: the policy
//!   bound into an execution's [`ObligationSet`] at assignment governs
//!   that execution's completion end-to-end, and receipts must carry that
//!   exact `(policy_id, version, digest)` — stale AND upgraded receipts
//!   are both refused, symmetrically. A policy admitted mid-flight
//!   governs only executions whose obligation sets are minted afterwards;
//!   no admission ever rebinds an existing set, and the bound-policy
//!   completion path stays open after any number of later admissions (no
//!   in-flight execution is stranded). (Integration Wave 1 called this
//!   rule "START-GOVERNS"; the battery's PM-6 probe measured the triple
//!   (accept, reject, reject), which is exact match, and the name now
//!   says what the code does.)
//! - Registry custody (F-2): the [`Gate`] owns its [`KeyRegistry`].
//!   Registration through the gate is governed — re-registering an
//!   existing identity is rejected, never a silent overwrite. Checker
//!   registration is governed the same way (Integration Wave 3,
//!   RA-06a): a procedure's checker, once registered, is never silently
//!   replaced, because after Wave 2 the checkers are as load-bearing
//!   as the keys.
//! - Belief is re-verification (Integration Wave 3, RA-01): believing a
//!   reloaded `Done` re-runs the checks, it does not re-read the
//!   conclusion. [`Gate::verify_done`] authenticates every receipt,
//!   re-checks every receipt's bindings against the state it is
//!   attached to, recomputes the per-obligation verdict fold from the
//!   receipts themselves (the stored combined verdict is never
//!   trusted), and re-derives any verdict whose procedure has a
//!   registered checker. [`Gate::verify_done_against`] goes further and
//!   re-runs the full discharge checks against a caller-supplied
//!   [`ObligationSet`]. [`recheck_done_structure`] is the
//!   registry-free structural core of that re-verification, shared
//!   with the runtime's gate store so a `Done` that cannot re-verify
//!   is refused at commit time, not merely disbelieved at read time.
//! - Belief at the mutation boundary (Integration Wave 4, R2-01/
//!   R2-02): layer-3's `approve_mutation` consumes ONLY the
//!   against-set form — the approver supplies the obligation set
//!   from its own authority, so the weak form's missing authorisation
//!   check can no longer authorise a mutation. The set-free
//!   [`Gate::verify_done`] remains as the authenticity + structure
//!   floor, with its limits stated on the function itself; it has no
//!   production belief consumer. The gate store's commit likewise
//!   authenticates every receipt against the caller's gate and
//!   derives seal consumption from the proof itself (R2-03/R2-04),
//!   refuses over standing unresolved contests its resolutions do
//!   not cover (R2-05), and derives contest signers from the
//!   authenticated receipts it records (R2-06).
//! - Trust boundary (RA-08): bare `Gate::complete` carries NO contest
//!   memory and NO replay memory of its own — the replay set is a
//!   caller-supplied argument and contests live entirely in the
//!   caller's durable store. Invariants 5/6 (contradictory evidence is
//!   never discarded; receipts are single-use) therefore hold only
//!   when completion flows through the runtime's SQLite gate-store
//!   pipeline — replay ledger, contest recording, verified commit,
//!   verified recovery — which is production's only `complete`
//!   caller. **The runtime store pipeline is part of the trust
//!   boundary.** A composition that calls `complete` directly, with a
//!   fresh replay set and no contest recording, gets exactly the
//!   weaker guarantees stated at this layer, and no more.
//!
//! Receipt format (SOTA Axis 1): the signed payload is an in-toto
//! Statement (`_type`, `subject[{name, digest}]`, `predicateType`,
//! `predicate`) with SLSA-VSA field semantics inside the predicate
//! (verifier id+version, policy uri+digest, materials vs products
//! digests), sealed with DSSE pre-auth encoding — `PAE(type, body)` —
//! rather than ad-hoc field concatenation. Divergence from DSSE wire
//! form, noted per the SOTA steer: the envelope's `payload` is carried
//! as the raw statement JSON string, not base64; the PAE discipline over
//! (payload type, payload bytes) is identical.
//!
//! Honest limit (Lane D): in-process producer/issuer separation is a
//! code-structure boundary, not a cryptographic one. The issuer and the
//! gate are separate types with separate custody, but a process that
//! holds both keys can mint and accept its own receipts. Full separation
//! requires the verifier key in a separate process.

use crate::canon::{to_canonical_bytes, CanonError};
use crate::clock::{DeviceId, EvidenceId};
use crate::hash::ContentDigest;
use crate::identity::{is_canonical_id, IdentityError, KeyRegistry, PrincipalKind};
use crate::lifecycle::LifecycleState;
use crate::ternary::TernaryVerdict;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use thiserror::Error;

/// The exact claim a completion receipt must attest (F-1: pinned here,
/// in the gate — not by call-site discipline).
pub const COMPLETION_CLAIM: &str = "workflow-completed-verified";

/// Identity of the first-party lifecycle completion policy.
pub const COMPLETION_POLICY_ID: &str = "luci2ota-lifecycle-policy";

/// Doctrine default AI-share cap: 500 bps = 5.00% (Louisiana §8).
pub const DOCTRINE_DEFAULT_MAX_AI_BPS: u16 = 500;

const STATEMENT_TYPE: &str = "https://in-toto.io/Statement/v1";
const PREDICATE_TYPE: &str = "https://lucidota.dev/attestation/verification-receipt/v1";
const RECEIPT_PAYLOAD_TYPE: &str = "application/vnd.in-toto+json";
const POLICY_PAYLOAD_TYPE: &str = "application/vnd.lucidota.workflow-policy+json";
const RECEIPT_SEAL_DOMAIN: &[u8] = b"luci2ota.sealed-receipt.v1";

/// DSSE pre-auth encoding: `DSSEv1 SP LEN(type) SP type SP LEN(body) SP body`.
/// Length-prefixing makes the encoding unambiguous — no field-concatenation
/// collision is possible between payload type and payload bytes.
pub fn pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + payload_type.len() + 32);
    out.extend_from_slice(b"DSSEv1 ");
    out.extend_from_slice(payload_type.len().to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload_type.as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload.len().to_string().as_bytes());
    out.push(b' ');
    out.extend_from_slice(payload);
    out
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GateError {
    #[error("state is not InFlight; only an in-flight execution can complete")]
    NotInFlight,
    #[error("obligation set binds a different {field} than the in-flight execution")]
    StateMismatch { field: &'static str },
    #[error("empty completion note is forbidden")]
    EmptyNote,
    #[error("obligation set is empty; a completion with no obligations is vacuous")]
    EmptyObligationSet,
    #[error("no receipts presented")]
    NoReceipts,
    #[error("completion requires claim `{expected}`, found `{found}`")]
    ClaimMismatch { expected: String, found: String },
    #[error("receipt is bound to a different {field} than the obligation set")]
    BindingMismatch { field: &'static str },
    #[error("receipt is not authentic: {0}")]
    Unauthenticated(#[from] IdentityError),
    #[error("malformed attestation statement: {0}")]
    MalformedStatement(String),
    #[error("receipt signer `{signer}` is not the verifier named in the claim `{verifier}`")]
    SignerVerifierMismatch { signer: String, verifier: String },
    #[error("receipt presented for unknown obligation `{id}`")]
    UnknownObligation { id: String },
    #[error("obligation `{id}` has no discharging receipt")]
    MissingObligation { id: String },
    #[error(
        "obligation `{obligation}` requires procedure `{expected}`, receipt attests `{found}`"
    )]
    ProcedureMismatch {
        obligation: String,
        expected: String,
        found: String,
    },
    #[error("verifier `{signer}` is not authorised for obligation `{obligation}`")]
    UnauthorizedVerifier { obligation: String, signer: String },
    #[error("receipt for obligation `{obligation}` cites no evidence")]
    MissingEvidence { obligation: String },
    #[error("receipt for obligation `{obligation}` does not bind the content digests of its cited evidence")]
    EvidenceDigestsUnbound { obligation: String },
    #[error("obligation `{obligation}` is reproducible but no checker is registered for procedure `{check}`")]
    CheckerUnavailable { obligation: String, check: String },
    #[error("a checker is already registered for procedure `{check}`; checker registration is governed (F-2 discipline) and replacement is never silent")]
    CheckerAlreadyRegistered { check: String },
    #[error("obligation `{obligation}` claimed verdict {claimed} disagrees with the re-derived verdict {derived}")]
    ReDerivationMismatch {
        obligation: String,
        claimed: TernaryVerdict,
        derived: TernaryVerdict,
    },
    #[error("obligation `{obligation}` folds to {verdict}, not Proven")]
    ObligationNotProven {
        obligation: String,
        verdict: TernaryVerdict,
    },
    #[error("duplicate receipt seal `{seal}` within one presentation")]
    DuplicateSeal { seal: String },
    #[error("receipt seal `{seal}` was already consumed (replay)")]
    Replay { seal: String },
    #[error("state is not Done")]
    NotDone,
    #[error("done proof is structurally invalid: {0}")]
    ProofInvalid(String),
    #[error("policy carries no governor signature")]
    PolicyUnattested,
    #[error("policy governor `{governor}` attests as {principal:?}, not Operator")]
    PolicyGovernorNotOperator {
        governor: String,
        principal: PrincipalKind,
    },
    #[error("policy is malformed: {0}")]
    PolicyMalformed(String),
    #[error("canonical encoding failed: {0}")]
    CanonFailure(String),
}

impl From<CanonError> for GateError {
    fn from(e: CanonError) -> Self {
        GateError::CanonFailure(e.to_string())
    }
}

// ---------------------------------------------------------------------------
// Policy (moved from luci2ota-layer2: the policy type lives with the gate
// that admits it; layer2 re-exports it for compatibility).
// ---------------------------------------------------------------------------

/// Caller-supplied workflow policy — the ONLY place an AI-ratio cap
/// lives. A policy becomes authoritative exclusively through
/// [`Gate::admit_policy`] (governor-signed, digest-bound).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowPolicy {
    pub policy_id: String,
    pub version: u32,
    pub max_ai_bps: u16,
}

impl WorkflowPolicy {
    pub fn new(policy_id: impl Into<String>, version: u32, max_ai_bps: u16) -> Self {
        Self {
            policy_id: policy_id.into(),
            version,
            max_ai_bps,
        }
    }

    /// An ad-hoc caller policy carrying only a cap
    /// (identity `"caller-policy"`, version 1). Byte-identical to the
    /// Fix Lane 2 original this type was moved from.
    pub fn with_cap(max_ai_bps: u16) -> Self {
        Self::new("caller-policy", 1, max_ai_bps)
    }

    /// Content digest of the policy (domain-separated BLAKE3 over its
    /// length-prefixed fields). This is a binding primitive used by
    /// receipts and records; ADMISSION is [`Gate::admit_policy`] only.
    /// The encoding is byte-identical to Fix Lane 2's original
    /// (little-endian length prefixes and fields) so digests computed
    /// before this move remain valid.
    pub fn digest(&self) -> ContentDigest {
        let mut buf = Vec::with_capacity(self.policy_id.len() + 16);
        for f in [
            self.policy_id.as_bytes(),
            &self.version.to_le_bytes(),
            &self.max_ai_bps.to_le_bytes(),
        ] {
            buf.extend_from_slice(&(f.len() as u64).to_le_bytes());
            buf.extend_from_slice(f);
        }
        ContentDigest::hash_domain(b"luci2ota.workflow-policy.v1", &buf)
    }
}

/// An ADMITTED policy: the token [`Gate::admit_policy`] returns after
/// schema validation and governor-signature verification. This is the
/// only value that can bind an [`ObligationSet`] or be validated
/// against (battery M-6A): the field is private and there is no other
/// constructor, so a caller-minted [`WorkflowPolicy`] — e.g.
/// `WorkflowPolicy::with_cap(10_000)` — is structurally unable to
/// compose into a completion or a validation, however it is signed or
/// unsigned elsewhere. The token is a construction-path discipline,
/// like [`DoneProof`]: it proves the value passed through admission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdmittedPolicy {
    policy: WorkflowPolicy,
}

impl AdmittedPolicy {
    /// Gate-internal constructor: only `admit_policy` mints these.
    pub(crate) fn from_gate(policy: WorkflowPolicy) -> Self {
        Self { policy }
    }

    /// The admitted policy value (identity, version, cap).
    pub fn policy(&self) -> &WorkflowPolicy {
        &self.policy
    }

    pub fn policy_id(&self) -> &str {
        &self.policy.policy_id
    }

    pub fn version(&self) -> u32 {
        self.policy.version
    }

    pub fn max_ai_bps(&self) -> u16 {
        self.policy.max_ai_bps
    }

    /// Content digest of the admitted policy (see [`WorkflowPolicy::digest`]).
    pub fn digest(&self) -> ContentDigest {
        self.policy.digest()
    }
}

impl Default for WorkflowPolicy {
    /// The doctrine default: identity `doctrine-default`, version 1,
    /// cap 500 bps (5.00%).
    fn default() -> Self {
        Self::new("doctrine-default", 1, DOCTRINE_DEFAULT_MAX_AI_BPS)
    }
}

/// A policy as presented for admission: the policy plus its governor's
/// signature over `PAE(policy payload type, canonical policy bytes)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedPolicy {
    pub policy: WorkflowPolicy,
    pub governor_id: String,
    pub signature_hex: Option<String>,
}

impl SealedPolicy {
    pub fn new(policy: WorkflowPolicy, governor_id: impl Into<String>) -> Self {
        Self {
            policy,
            governor_id: governor_id.into(),
            signature_hex: None,
        }
    }

    fn signed_bytes(&self) -> Result<Vec<u8>, GateError> {
        Ok(pae(POLICY_PAYLOAD_TYPE, &to_canonical_bytes(&self.policy)?))
    }

    /// Governor-side helper: sign this policy for admission.
    pub fn sign(&mut self, governor_key: &SigningKey) -> Result<(), GateError> {
        let bytes = self.signed_bytes()?;
        let sig = governor_key.sign(&bytes);
        self.signature_hex = Some(hex::encode(sig.to_bytes()));
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Receipts: claim, sealed receipt, wire form, issuer.
// ---------------------------------------------------------------------------

/// The typed content of a verification attestation, before sealing.
/// Shaped onto the in-toto Statement layout by [`ReceiptClaim::statement_bytes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptClaim {
    /// The obligation this receipt discharges. One receipt discharges
    /// exactly one obligation.
    pub obligation_id: String,
    /// Identity of the verification procedure that ran (Order 004 §2:
    /// the gate checks this against the obligation's required procedure;
    /// a signature alone never substitutes for the procedure).
    pub check_name: String,
    /// The exact claim attested (for completion: [`COMPLETION_CLAIM`]).
    pub claim: String,
    /// The workflow id this receipt attests for.
    pub target: String,
    pub verdict: TernaryVerdict,
    /// Evidence produced/cited by the procedure. Must be non-empty.
    pub evidence_ids: Vec<EvidenceId>,
    /// Content digests of the cited evidence, parallel to
    /// `evidence_ids` (Integration Wave 2). For a
    /// [`CheckerClass::Reproducible`] obligation the gate requires this
    /// to be non-empty and parallel: re-derivation runs over the bound
    /// digests, so a receipt that cites evidence it does not bind
    /// cannot discharge a reproducible obligation. For `Attested`
    /// obligations it is carried but not required.
    #[serde(default)]
    pub evidence_digests: Vec<ContentDigest>,
    /// Materials digest: the execution's input.
    pub input_digest: ContentDigest,
    /// Products digest: the execution's output (the Statement subject).
    pub output_digest: ContentDigest,
    /// Verifier identity — stamped by the [`ReceiptIssuer`], never
    /// caller-chosen.
    pub verifier_id: String,
    /// Verifier implementation version — stamped by the issuer.
    pub verifier_version: String,
    /// Policy binding: identity, version, and digest of the policy the
    /// verification ran under (BOUND-POLICY-EXACT-MATCH, F-7).
    pub policy_id: String,
    pub policy_version: u32,
    pub policy_digest: ContentDigest,
    /// The execution this receipt is single-use for.
    pub execution_id: String,
    /// Optional: seal of a previously contested (Disproven) receipt for
    /// the same obligation that this receipt explicitly resolves (F-5).
    pub resolves: Option<String>,
    /// Human-readable detail (e.g., "17/17 pass").
    pub detail: String,
}

fn verdict_str(v: TernaryVerdict) -> &'static str {
    match v {
        TernaryVerdict::Proven => "proven",
        TernaryVerdict::Disproven => "disproven",
        TernaryVerdict::Unknown => "unknown",
    }
}

fn parse_verdict(s: &str) -> Result<TernaryVerdict, GateError> {
    match s {
        "proven" => Ok(TernaryVerdict::Proven),
        "disproven" => Ok(TernaryVerdict::Disproven),
        "unknown" => Ok(TernaryVerdict::Unknown),
        other => Err(GateError::MalformedStatement(format!(
            "unknown verdict `{other}`"
        ))),
    }
}

impl ReceiptClaim {
    /// The in-toto Statement form of this claim (canonical JSON bytes).
    /// `subject` is the product (output digest); `materials` inside the
    /// predicate carry the input and spec-side digests (SLSA VSA field
    /// semantics).
    pub fn statement_bytes(&self) -> Result<Vec<u8>, GateError> {
        let mut predicate = serde_json::json!({
            "obligationId": self.obligation_id,
            "checkName": self.check_name,
            "claim": self.claim,
            "verdict": verdict_str(self.verdict),
            "evidence": self.evidence_ids.iter().map(|e| e.to_string()).collect::<Vec<_>>(),
            "evidenceDigests": self.evidence_digests.iter().map(|d| d.to_hex()).collect::<Vec<_>>(),
            "materials": [
                { "name": "execution-input", "digest": { "blake3": self.input_digest.to_hex() } },
            ],
            "verifier": { "id": self.verifier_id, "version": self.verifier_version },
            "policy": {
                "uri": self.policy_id,
                "version": self.policy_version,
                "digest": { "blake3": self.policy_digest.to_hex() },
            },
            "executionId": self.execution_id,
            "detail": self.detail,
        });
        if let Some(resolves) = &self.resolves {
            predicate["resolves"] = serde_json::Value::String(resolves.clone());
        }
        let statement = serde_json::json!({
            "_type": STATEMENT_TYPE,
            "subject": [
                { "name": self.target, "digest": { "blake3": self.output_digest.to_hex() } },
            ],
            "predicateType": PREDICATE_TYPE,
            "predicate": predicate,
        });
        Ok(to_canonical_bytes(&statement)?)
    }

    /// Parse a claim back out of a Statement's bytes. Every field is
    /// required; anything missing or mistyped is malformed, never defaulted.
    pub fn from_statement(bytes: &[u8]) -> Result<Self, GateError> {
        let malformed = |m: &str| GateError::MalformedStatement(m.to_string());
        let v: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|e| malformed(&e.to_string()))?;
        if v.get("_type").and_then(|t| t.as_str()) != Some(STATEMENT_TYPE) {
            return Err(malformed("statement _type is not the in-toto v1 type"));
        }
        if v.get("predicateType").and_then(|t| t.as_str()) != Some(PREDICATE_TYPE) {
            return Err(malformed(
                "predicateType is not the verification-receipt type",
            ));
        }
        let subject = v
            .get("subject")
            .and_then(|s| s.as_array())
            .filter(|a| a.len() == 1)
            .ok_or_else(|| malformed("subject must have exactly one entry"))?;
        let target = subject[0]
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| malformed("subject name missing"))?
            .to_string();
        let digest_of = |holder: &serde_json::Value| -> Result<ContentDigest, GateError> {
            let hex = holder
                .get("digest")
                .and_then(|d| d.get("blake3"))
                .and_then(|h| h.as_str())
                .ok_or_else(|| malformed("blake3 digest missing"))?;
            ContentDigest::from_hex(hex).map_err(|e| malformed(&e.to_string()))
        };
        let output_digest = digest_of(&subject[0])?;
        let p = v
            .get("predicate")
            .ok_or_else(|| malformed("predicate missing"))?;
        let get_str = |key: &str| -> Result<String, GateError> {
            p.get(key)
                .and_then(|x| x.as_str())
                .map(str::to_string)
                .ok_or_else(|| malformed("predicate field missing"))
        };
        let materials = p
            .get("materials")
            .and_then(|m| m.as_array())
            .filter(|a| a.len() == 1)
            .ok_or_else(|| malformed("materials must have exactly one entry"))?;
        let input_digest = digest_of(&materials[0])?;
        let evidence_ids = p
            .get("evidence")
            .and_then(|e| e.as_array())
            .ok_or_else(|| malformed("evidence missing"))?
            .iter()
            .map(|e| {
                let s = e
                    .as_str()
                    .ok_or_else(|| malformed("evidence id not a string"))?;
                let (device, seq) = s
                    .rsplit_once(':')
                    .ok_or_else(|| malformed("evidence id not device:seq"))?;
                let seq: u64 = seq
                    .parse()
                    .map_err(|_| malformed("evidence seq not a number"))?;
                Ok(EvidenceId::new(DeviceId::new(device), seq))
            })
            .collect::<Result<Vec<_>, GateError>>()?;
        // Bound evidence content digests (Integration Wave 2). Absent in
        // pre-Wave-2 statements: parses as empty, which reproducible
        // obligations then reject as unbound — fail-closed.
        let evidence_digests = match p.get("evidenceDigests") {
            Some(arr) => arr
                .as_array()
                .ok_or_else(|| malformed("evidenceDigests not an array"))?
                .iter()
                .map(|d| {
                    let hex = d
                        .as_str()
                        .ok_or_else(|| malformed("evidence digest not a string"))?;
                    ContentDigest::from_hex(hex).map_err(|e| malformed(&e.to_string()))
                })
                .collect::<Result<Vec<_>, GateError>>()?,
            None => Vec::new(),
        };
        let verifier = p
            .get("verifier")
            .ok_or_else(|| malformed("verifier missing"))?;
        let policy = p.get("policy").ok_or_else(|| malformed("policy missing"))?;
        Ok(ReceiptClaim {
            obligation_id: get_str("obligationId")?,
            check_name: get_str("checkName")?,
            claim: get_str("claim")?,
            target,
            verdict: parse_verdict(&get_str("verdict")?)?,
            evidence_ids,
            evidence_digests,
            input_digest,
            output_digest,
            verifier_id: verifier
                .get("id")
                .and_then(|x| x.as_str())
                .ok_or_else(|| malformed("verifier id missing"))?
                .to_string(),
            verifier_version: verifier
                .get("version")
                .and_then(|x| x.as_str())
                .ok_or_else(|| malformed("verifier version missing"))?
                .to_string(),
            policy_id: policy
                .get("uri")
                .and_then(|x| x.as_str())
                .ok_or_else(|| malformed("policy uri missing"))?
                .to_string(),
            policy_version: policy
                .get("version")
                .and_then(|x| x.as_u64())
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| malformed("policy version missing"))?,
            policy_digest: digest_of(policy)?,
            execution_id: get_str("executionId")?,
            resolves: p
                .get("resolves")
                .and_then(|r| r.as_str())
                .map(str::to_string),
            detail: get_str("detail")?,
        })
    }

    /// Bytes actually signed: the DSSE pre-auth encoding of the Statement.
    fn signed_bytes(&self) -> Result<Vec<u8>, GateError> {
        Ok(pae(RECEIPT_PAYLOAD_TYPE, &self.statement_bytes()?))
    }

    /// Replay seal: domain-separated digest of the signed bytes. The
    /// same receipt always yields the same seal — that is what makes
    /// replay detectable.
    pub fn seal(&self) -> Result<String, GateError> {
        Ok(ContentDigest::hash_domain(RECEIPT_SEAL_DOMAIN, &self.signed_bytes()?).to_hex())
    }
}

/// A verified attestation. Fields are private: the only constructors are
/// [`ReceiptIssuer::issue`] (the verifier of record minting its own
/// attestation) and [`SealedReceipt::verify_wire`] (parsing IS
/// verification). Deserialization exists for persistence only — a
/// deserialized receipt is data, and [`Gate::complete`] /
/// [`Gate::verify_done`] re-verify its signature before believing it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SealedReceipt {
    claim: ReceiptClaim,
    signer_id: String,
    signature_hex: String,
}

#[derive(Deserialize)]
struct SealedReceiptData {
    claim: ReceiptClaim,
    signer_id: String,
    signature_hex: String,
}

impl<'de> Deserialize<'de> for SealedReceipt {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let data = SealedReceiptData::deserialize(deserializer)?;
        if data.signature_hex.is_empty() {
            return Err(serde::de::Error::custom(
                "sealed receipt without a signature is not a sealed receipt",
            ));
        }
        if data.signer_id != data.claim.verifier_id {
            return Err(serde::de::Error::custom(
                "sealed receipt signer does not match the claimed verifier",
            ));
        }
        Ok(SealedReceipt {
            claim: data.claim,
            signer_id: data.signer_id,
            signature_hex: data.signature_hex,
        })
    }
}

/// The untrusted transport form of a receipt (DSSE-envelope-shaped).
/// Its only conversion into a trusted [`SealedReceipt`] is
/// [`SealedReceipt::verify_wire`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptWire {
    pub payload_type: String,
    /// The in-toto Statement as raw JSON (see module docs for the noted
    /// divergence from DSSE's base64 payload encoding).
    pub payload: String,
    pub signer_id: String,
    pub signature_hex: String,
}

impl SealedReceipt {
    pub fn claim(&self) -> &ReceiptClaim {
        &self.claim
    }

    pub fn signer_id(&self) -> &str {
        &self.signer_id
    }

    /// The replay seal of this receipt.
    pub fn seal(&self) -> Result<String, GateError> {
        self.claim.seal()
    }

    pub fn to_wire(&self) -> Result<ReceiptWire, GateError> {
        Ok(ReceiptWire {
            payload_type: RECEIPT_PAYLOAD_TYPE.to_string(),
            payload: String::from_utf8(self.claim.statement_bytes()?)
                .map_err(|e| GateError::MalformedStatement(e.to_string()))?,
            signer_id: self.signer_id.clone(),
            signature_hex: self.signature_hex.clone(),
        })
    }

    /// Parse AND verify a wire receipt against the pinned registry.
    /// Returns the receipt and the signer's registry-attested principal.
    /// The registry key — never a key enclosed in the artifact — is the
    /// trust anchor; the DSSE `keyid`-equivalent (`signer_id`) is only a
    /// lookup hint and is additionally required to equal the verifier
    /// named inside the signed claim.
    pub fn verify_wire(
        wire: &ReceiptWire,
        registry: &KeyRegistry,
    ) -> Result<(Self, PrincipalKind), GateError> {
        if wire.payload_type != RECEIPT_PAYLOAD_TYPE {
            return Err(GateError::MalformedStatement(format!(
                "payload type `{}` is not the receipt payload type",
                wire.payload_type
            )));
        }
        let payload_bytes = wire.payload.as_bytes();
        let signed = pae(RECEIPT_PAYLOAD_TYPE, payload_bytes);
        let principal = registry.verify_device(
            &DeviceId::new(wire.signer_id.clone()),
            &signed,
            Some(&wire.signature_hex),
        )?;
        let claim = ReceiptClaim::from_statement(payload_bytes)?;
        if claim.verifier_id != wire.signer_id {
            return Err(GateError::SignerVerifierMismatch {
                signer: wire.signer_id.clone(),
                verifier: claim.verifier_id.clone(),
            });
        }
        Ok((
            SealedReceipt {
                claim,
                signer_id: wire.signer_id.clone(),
                signature_hex: wire.signature_hex.clone(),
            },
            principal,
        ))
    }
}

/// The verifier of record. Holds the verifier's own signing key and
/// stamps its identity + version into every claim it issues — a caller
/// cannot mint a receipt in another verifier's name through this type.
#[derive(Debug, Clone)]
pub struct ReceiptIssuer {
    device: DeviceId,
    key: SigningKey,
    verifier_version: String,
}

impl ReceiptIssuer {
    pub fn new(device: DeviceId, key: SigningKey, verifier_version: impl Into<String>) -> Self {
        Self {
            device,
            key,
            verifier_version: verifier_version.into(),
        }
    }

    pub fn device_id(&self) -> &DeviceId {
        &self.device
    }

    /// Mint a sealed receipt. The claim's `verifier_id` and
    /// `verifier_version` are overwritten with the issuer's own — the
    /// issuer attests only as itself.
    pub fn issue(&self, mut claim: ReceiptClaim) -> Result<SealedReceipt, GateError> {
        claim.verifier_id = self.device.to_string();
        claim.verifier_version = self.verifier_version.clone();
        let signed = claim.signed_bytes()?;
        let sig = self.key.sign(&signed);
        Ok(SealedReceipt {
            signer_id: self.device.to_string(),
            signature_hex: hex::encode(sig.to_bytes()),
            claim,
        })
    }
}

// ---------------------------------------------------------------------------
// Obligations: the closed set a completion must discharge (F-8).
// ---------------------------------------------------------------------------

/// How an obligation's claimed outcome is established (Integration
/// Wave 2, battery IV-1/IV-4). The class is part of the obligation, so
/// the trust basis of every discharge is explicit in the type — never
/// implied by which code path happened to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckerClass {
    /// The procedure is a deterministic function of the cited evidence.
    /// Completion RE-DERIVES the outcome: the gate re-executes the
    /// checker registered under the procedure's name (see
    /// [`Gate::register_checker`]) over the receipt's bound evidence
    /// content digests, and the claimed verdict must equal the
    /// re-derived verdict. A signature — even an authorised one —
    /// cannot substitute for the procedure's actual output.
    Reproducible,
    /// The authorised verifier's signature IS the attestation. This
    /// class is trust-based by definition: it is for procedures whose
    /// outcome is not a deterministic function of citable evidence
    /// (human judgment, external observation). Naming it `Attested`
    /// keeps that trust visible rather than laundering it through a
    /// procedure name.
    Attested,
}

/// A registered deterministic checker: recomputes a procedure's verdict
/// from the receipt that claims it (its bound evidence content digests
/// and digests of record). The gate re-executes this at completion for
/// [`CheckerClass::Reproducible`] obligations.
pub type Checker = Box<dyn Fn(&ReceiptClaim) -> TernaryVerdict + Send + Sync>;

/// One verification obligation: a named procedure that must have run,
/// attested by one of a closed set of authorised verifiers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Obligation {
    pub id: String,
    /// The procedure identity a discharging receipt must name.
    pub required_check: String,
    /// Verifier device ids authorised to attest this obligation.
    pub authorized_verifiers: BTreeSet<String>,
    /// How a discharging receipt's claimed outcome is established:
    /// re-derived by the gate, or attested by the signer.
    #[serde(default = "default_checker_class")]
    pub checker_class: CheckerClass,
}

fn default_checker_class() -> CheckerClass {
    // Pre-Wave-2 serialized obligation sets carry no class; they load
    // as Attested, which is exactly the (weaker) semantics they were
    // completed under — never silently upgraded to re-derived.
    CheckerClass::Attested
}

impl Obligation {
    pub fn attested(
        id: impl Into<String>,
        required_check: impl Into<String>,
        authorized_verifiers: BTreeSet<String>,
    ) -> Self {
        Self {
            id: id.into(),
            required_check: required_check.into(),
            authorized_verifiers,
            checker_class: CheckerClass::Attested,
        }
    }

    pub fn reproducible(
        id: impl Into<String>,
        required_check: impl Into<String>,
        authorized_verifiers: BTreeSet<String>,
    ) -> Self {
        Self {
            id: id.into(),
            required_check: required_check.into(),
            authorized_verifiers,
            checker_class: CheckerClass::Reproducible,
        }
    }
}

/// The closed obligation set for one execution, with every binding a
/// discharging receipt must match. The policy triple is bound at
/// assignment time and governs completion end-to-end under
/// BOUND-POLICY-EXACT-MATCH. Construction requires an
/// [`AdmittedPolicy`] token (M-6A): a bare [`WorkflowPolicy`] value
/// cannot bind an obligation set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObligationSet {
    pub workflow_id: String,
    pub execution_id: String,
    pub claim: String,
    pub input_digest: ContentDigest,
    pub output_digest: ContentDigest,
    pub policy_id: String,
    pub policy_version: u32,
    pub policy_digest: ContentDigest,
    pub obligations: BTreeMap<String, Obligation>,
}

impl ObligationSet {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workflow_id: impl Into<String>,
        execution_id: impl Into<String>,
        input_digest: ContentDigest,
        output_digest: ContentDigest,
        policy: &AdmittedPolicy,
        obligations: Vec<Obligation>,
    ) -> Self {
        Self {
            workflow_id: workflow_id.into(),
            execution_id: execution_id.into(),
            claim: COMPLETION_CLAIM.to_string(),
            input_digest,
            output_digest,
            policy_id: policy.policy_id().to_string(),
            policy_version: policy.version(),
            policy_digest: policy.digest(),
            obligations: obligations.into_iter().map(|o| (o.id.clone(), o)).collect(),
        }
    }

    /// Convenience: a single-obligation set (the lifecycle completion
    /// obligation used by first-party deterministic completions). The
    /// obligation's [`CheckerClass`] is explicit at this call site —
    /// there is no default trust basis.
    #[allow(clippy::too_many_arguments)]
    pub fn single(
        workflow_id: impl Into<String>,
        execution_id: impl Into<String>,
        input_digest: ContentDigest,
        output_digest: ContentDigest,
        policy: &AdmittedPolicy,
        obligation_id: impl Into<String>,
        required_check: impl Into<String>,
        authorized_verifiers: BTreeSet<String>,
        checker_class: CheckerClass,
    ) -> Self {
        let obligation = Obligation {
            id: obligation_id.into(),
            required_check: required_check.into(),
            authorized_verifiers,
            checker_class,
        };
        Self::new(
            workflow_id,
            execution_id,
            input_digest,
            output_digest,
            policy,
            vec![obligation],
        )
    }
}

// ---------------------------------------------------------------------------
// DoneProof: capability token carried by LifecycleState::Done.
// ---------------------------------------------------------------------------

/// A verdict that is `Proven` by construction. The only constructor is
/// the Kleene fold inside [`Gate::complete`]; deserialization likewise
/// rejects any other verdict (a persisted proof claiming completion on a
/// non-Proven fold does not load).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProvenOnly {
    verdict: TernaryVerdict,
}

#[derive(Deserialize)]
struct ProvenOnlyData {
    verdict: TernaryVerdict,
}

impl<'de> Deserialize<'de> for ProvenOnly {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let data = ProvenOnlyData::deserialize(deserializer)?;
        if !data.verdict.is_proven() {
            return Err(serde::de::Error::custom(
                "a done proof's combined verdict must be Proven",
            ));
        }
        Ok(ProvenOnly {
            verdict: data.verdict,
        })
    }
}

impl ProvenOnly {
    pub fn verdict(&self) -> TernaryVerdict {
        self.verdict
    }
}

/// Proof that a completion passed the gate: the discharging receipts and
/// their combined verdict. Fields are private and the only constructor
/// is [`Gate::complete`] — a `Done` state cannot be fabricated by
/// assembling this type elsewhere IN PROCESS. The persisted form is
/// data, and deserializing it proves nothing: a serialized proof can
/// be assembled by anyone, from receipts anyone issued. Before a
/// reloaded `Done` is believed, re-verify it:
/// [`Gate::verify_done_against`] re-runs the full discharge checks
/// against an obligation set from the believer's own authority;
/// [`Gate::verify_done`] checks only authenticity and the proof's
/// internal structure (bindings among its own receipts, the
/// recomputed fold, re-derivation where a checker is registered) —
/// it cannot check authorised verifiers, required procedures, or
/// completeness, and a fresh fabrication by any registered principal
/// passes it (REATTACK-002, R2-01).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoneProof {
    receipts: Vec<SealedReceipt>,
    combined: ProvenOnly,
}

#[derive(Deserialize)]
struct DoneProofData {
    receipts: Vec<SealedReceipt>,
    combined: ProvenOnly,
}

impl<'de> Deserialize<'de> for DoneProof {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let data = DoneProofData::deserialize(deserializer)?;
        if data.receipts.is_empty() {
            return Err(serde::de::Error::custom(
                "a done proof without receipts is not a proof",
            ));
        }
        Ok(DoneProof {
            receipts: data.receipts,
            combined: data.combined,
        })
    }
}

impl DoneProof {
    /// Gate-internal constructor. `pub(crate)` by design: no code
    /// outside this crate's gate module can assemble a proof.
    pub(crate) fn from_gate(receipts: Vec<SealedReceipt>) -> Self {
        Self {
            receipts,
            combined: ProvenOnly {
                verdict: TernaryVerdict::Proven,
            },
        }
    }

    pub fn receipts(&self) -> &[SealedReceipt] {
        &self.receipts
    }

    pub fn combined(&self) -> TernaryVerdict {
        self.combined.verdict()
    }
}

// ---------------------------------------------------------------------------
// ReplaySet: the gate-scope consumed-seal set.
// ---------------------------------------------------------------------------

/// Seals consumed within the gate's scope. The gate inserts into this
/// set ONLY on a fully successful completion (atomic presentation, F-6).
/// Durable cross-restart consumption is the caller's store transaction;
/// this set is the in-process scope (batch-internal duplicates and, for
/// callers that keep one, process-lifetime replay).
#[derive(Debug, Default, Clone)]
pub struct ReplaySet {
    consumed: HashSet<String>,
}

impl ReplaySet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, seal: &str) -> bool {
        self.consumed.contains(seal)
    }

    pub fn len(&self) -> usize {
        self.consumed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.consumed.is_empty()
    }

    fn insert(&mut self, seal: String) {
        self.consumed.insert(seal);
    }
}

// ---------------------------------------------------------------------------
// The Gate.
// ---------------------------------------------------------------------------

/// The enforcement boundary. Owns its [`KeyRegistry`] (F-2 custody):
/// production code constructs one gate at composition time and routes
/// every completion through it; there is no per-call registry argument
/// for a caller to substitute. It also owns the checker registry used
/// to re-derive [`CheckerClass::Reproducible`] outcomes at completion.
///
/// Not `Clone`: a gate is a custodial object (registry + checkers),
/// constructed once at composition time.
pub struct Gate {
    registry: KeyRegistry,
    checkers: HashMap<String, Checker>,
}

impl Gate {
    pub fn new(registry: KeyRegistry) -> Self {
        Self {
            registry,
            checkers: HashMap::new(),
        }
    }

    pub fn registry(&self) -> &KeyRegistry {
        &self.registry
    }

    /// Register the deterministic checker for a procedure name. At
    /// completion, a [`CheckerClass::Reproducible`] obligation naming
    /// this procedure is discharged only if re-executing the checker
    /// over the discharging receipt reproduces its claimed verdict.
    ///
    /// Governed registration (F-2 discipline, extended to checkers by
    /// Integration Wave 3 / RA-06a): registering a checker under a name
    /// that already has one is an ERROR, never a silent replacement —
    /// after Wave 2 a checker is as load-bearing as a pinned key, and
    /// swapping one silently swaps what "verified" means. The
    /// composition root is the only intended caller, at wiring time.
    /// A caller that legitimately re-registers the SAME checker (the
    /// engine's watcher path, once per ingest) must check
    /// [`Gate::has_checker`] first and skip when the name is taken;
    /// the registered checker itself is expected to consult current
    /// evidence state at call time rather than capture a snapshot.
    pub fn register_checker(
        &mut self,
        check_name: impl Into<String>,
        checker: Checker,
    ) -> Result<(), GateError> {
        let check_name = check_name.into();
        // Wave164: padded/invisible procedure names are lookalikes.
        if !is_canonical_id(&check_name) {
            return Err(GateError::PolicyMalformed(
                "checker name not canonical".to_string(),
            ));
        }
        if self.checkers.contains_key(&check_name) {
            return Err(GateError::CheckerAlreadyRegistered { check: check_name });
        }
        self.checkers.insert(check_name, checker);
        Ok(())
    }

    /// Whether a checker is registered for a procedure name.
    pub fn has_checker(&self, check_name: &str) -> bool {
        self.checkers.contains_key(check_name)
    }

    /// Governed registration (F-2): pinning a NEW identity is allowed;
    /// re-registering an existing identity is rejected — a pinned key is
    /// never silently overwritten and a revocation is never silently
    /// cleared. Key rotation is a deliberate revoke-then-register under
    /// a new identity, or an operator ceremony outside this type.
    pub fn register_key(
        &mut self,
        device_id: DeviceId,
        verifying_key: ed25519_dalek::VerifyingKey,
        principal: PrincipalKind,
    ) -> Result<(), IdentityError> {
        self.registry.register(device_id, verifying_key, principal)
    }

    pub fn revoke_key(&mut self, device_id: &DeviceId) -> bool {
        self.registry.revoke(device_id)
    }

    /// Re-verify a receipt's signature against the pinned registry.
    /// Called by `complete`/`verify_done` for every receipt, including
    /// receipts that arrived via deserialization.
    pub fn authenticate(&self, receipt: &SealedReceipt) -> Result<PrincipalKind, GateError> {
        let signed = receipt.claim.signed_bytes()?;
        let principal = self.registry.verify_device(
            &DeviceId::new(receipt.signer_id.clone()),
            &signed,
            Some(&receipt.signature_hex),
        )?;
        if receipt.claim.verifier_id != receipt.signer_id {
            return Err(GateError::SignerVerifierMismatch {
                signer: receipt.signer_id.clone(),
                verifier: receipt.claim.verifier_id.clone(),
            });
        }
        Ok(principal)
    }

    /// Admit a governor-signed policy (the Cedar pattern: gate data is
    /// schema-validated first, then its authenticated identity + version
    /// + digest are checked against the pin — here the pin is the
    /// governor's signature itself over the canonical policy bytes).
    /// Only an Operator-attested governor key admits policy.
    pub fn admit_policy(&self, sealed: &SealedPolicy) -> Result<AdmittedPolicy, GateError> {
        // Schema validation before any evaluation.
        if !is_canonical_id(&sealed.policy.policy_id) {
            return Err(GateError::PolicyMalformed(
                "policy_id not canonical".to_string(),
            ));
        }
        // Wave164: a bps cap above 10000 is not a share of anything.
        if sealed.policy.max_ai_bps > 10_000 {
            return Err(GateError::PolicyMalformed(
                "max_ai_bps must be <= 10000".to_string(),
            ));
        }
        if sealed.policy.version == 0 {
            return Err(GateError::PolicyMalformed(
                "policy version must be >= 1".to_string(),
            ));
        }
        if !is_canonical_id(&sealed.governor_id) {
            return Err(GateError::PolicyMalformed(
                "governor_id not canonical".to_string(),
            ));
        }
        let signature = sealed
            .signature_hex
            .as_deref()
            .ok_or(GateError::PolicyUnattested)?;
        let signed = sealed.signed_bytes()?;
        let principal = self.registry.verify_device(
            &DeviceId::new(sealed.governor_id.clone()),
            &signed,
            Some(signature),
        )?;
        if principal != PrincipalKind::Operator {
            return Err(GateError::PolicyGovernorNotOperator {
                governor: sealed.governor_id.clone(),
                principal,
            });
        }
        Ok(AdmittedPolicy::from_gate(sealed.policy.clone()))
    }

    /// THE completion path — the only way to obtain
    /// [`LifecycleState::Done`]. See the module docs for every rule
    /// enforced here. On any error, NOTHING is consumed into `replay`
    /// and no state is produced (atomic presentation, F-6).
    pub fn complete(
        &self,
        state: LifecycleState,
        obligations: &ObligationSet,
        note: &str,
        receipts: Vec<SealedReceipt>,
        replay: &mut ReplaySet,
    ) -> Result<LifecycleState, GateError> {
        let (workflow_id, execution_id) = match &state {
            LifecycleState::InFlight {
                workflow_id,
                execution_id,
            } => (workflow_id.clone(), execution_id.clone()),
            _ => return Err(GateError::NotInFlight),
        };
        if obligations.workflow_id != workflow_id {
            return Err(GateError::StateMismatch { field: "workflow" });
        }
        if obligations.execution_id != execution_id {
            return Err(GateError::StateMismatch { field: "execution" });
        }
        if note.trim().is_empty() {
            return Err(GateError::EmptyNote);
        }
        if obligations.obligations.is_empty() {
            return Err(GateError::EmptyObligationSet);
        }
        if receipts.is_empty() {
            return Err(GateError::NoReceipts);
        }
        // F-1: the completion claim is pinned HERE, not by callers.
        if obligations.claim != COMPLETION_CLAIM {
            return Err(GateError::ClaimMismatch {
                expected: COMPLETION_CLAIM.to_string(),
                found: obligations.claim.clone(),
            });
        }

        // Authenticate, bind, and discharge every receipt against the
        // obligation set. This is the same verification
        // `verify_done_against` re-runs when a reloaded `Done` is
        // believed against a known set (Integration Wave 3, RA-01):
        // one implementation, so the belief path cannot drift weaker
        // than the completion path.
        self.verify_discharge(obligations, &receipts)?;

        // Replay: seals are consumed into the caller's set only after
        // EVERY discharge check has passed (F-6 atomicity).
        let mut seals: Vec<String> = Vec::with_capacity(receipts.len());
        for receipt in &receipts {
            let seal = receipt.seal()?;
            if replay.contains(&seal) {
                return Err(GateError::Replay { seal });
            }
            seals.push(seal);
        }
        for seal in seals {
            replay.insert(seal);
        }
        Ok(LifecycleState::Done {
            workflow_id,
            completion_note: note.to_string(),
            proof: DoneProof::from_gate(receipts),
        })
    }

    /// The discharge verification shared by [`Gate::complete`] and
    /// [`Gate::verify_done_against`]: authenticate every receipt, bind
    /// it to the obligation set (target, completion claim, execution,
    /// input/output digests, policy triple), reject receipts for
    /// unknown obligations and duplicate seals within the set, then
    /// check closed-set completeness and the per-obligation discharge
    /// rules (procedure, authorised verifier, cited evidence, checker
    /// class — re-derivation for `Reproducible`, signature-as-evidence
    /// for `Attested` — and a per-obligation fold that must reach
    /// `Proven`). Pure verification: consumes nothing, mutates nothing.
    fn verify_discharge(
        &self,
        obligations: &ObligationSet,
        receipts: &[SealedReceipt],
    ) -> Result<(), GateError> {
        // Authenticate and bind every receipt before any grouping, so
        // verification fails as a whole.
        let mut seals: Vec<String> = Vec::with_capacity(receipts.len());
        let mut by_obligation: HashMap<&str, Vec<&SealedReceipt>> = HashMap::new();
        for receipt in receipts {
            self.authenticate(receipt)?;
            let claim = receipt.claim();
            if claim.target != obligations.workflow_id {
                return Err(GateError::BindingMismatch { field: "target" });
            }
            if claim.claim != COMPLETION_CLAIM {
                return Err(GateError::ClaimMismatch {
                    expected: COMPLETION_CLAIM.to_string(),
                    found: claim.claim.clone(),
                });
            }
            if claim.execution_id != obligations.execution_id {
                return Err(GateError::BindingMismatch { field: "execution" });
            }
            if claim.input_digest != obligations.input_digest {
                return Err(GateError::BindingMismatch { field: "input" });
            }
            if claim.output_digest != obligations.output_digest {
                return Err(GateError::BindingMismatch { field: "output" });
            }
            if claim.policy_id != obligations.policy_id
                || claim.policy_version != obligations.policy_version
                || claim.policy_digest != obligations.policy_digest
            {
                return Err(GateError::BindingMismatch { field: "policy" });
            }
            if !obligations.obligations.contains_key(&claim.obligation_id) {
                return Err(GateError::UnknownObligation {
                    id: claim.obligation_id.clone(),
                });
            }
            let seal = receipt.seal()?;
            if seals.contains(&seal) {
                return Err(GateError::DuplicateSeal { seal });
            }
            seals.push(seal);
            by_obligation
                .entry(claim.obligation_id.as_str())
                .or_default()
                .push(receipt);
        }

        // Closed-set completeness + per-obligation discharge rules.
        for (id, obligation) in &obligations.obligations {
            let discharging = by_obligation
                .get(id.as_str())
                .ok_or_else(|| GateError::MissingObligation { id: id.clone() })?;
            let mut fold = TernaryVerdict::Proven;
            for receipt in discharging {
                let claim = receipt.claim();
                if claim.check_name != obligation.required_check {
                    return Err(GateError::ProcedureMismatch {
                        obligation: id.clone(),
                        expected: obligation.required_check.clone(),
                        found: claim.check_name.clone(),
                    });
                }
                if !obligation
                    .authorized_verifiers
                    .contains(receipt.signer_id())
                {
                    return Err(GateError::UnauthorizedVerifier {
                        obligation: id.clone(),
                        signer: receipt.signer_id().to_string(),
                    });
                }
                if claim.evidence_ids.is_empty() {
                    return Err(GateError::MissingEvidence {
                        obligation: id.clone(),
                    });
                }
                // Checker class decides what the claimed verdict is
                // worth (Integration Wave 2, IV-1/IV-4):
                // - Attested: the authorised signature is the evidence;
                //   the claimed verdict folds as-is.
                // - Reproducible: the signature is NOT the evidence.
                //   The gate re-executes the registered checker over
                //   the receipt's bound evidence content digests; the
                //   claimed verdict must equal the re-derived one, and
                //   the re-derived verdict is what folds.
                let verdict = match obligation.checker_class {
                    CheckerClass::Attested => claim.verdict,
                    CheckerClass::Reproducible => {
                        if claim.evidence_digests.is_empty()
                            || claim.evidence_digests.len() != claim.evidence_ids.len()
                        {
                            return Err(GateError::EvidenceDigestsUnbound {
                                obligation: id.clone(),
                            });
                        }
                        let checker =
                            self.checkers
                                .get(&obligation.required_check)
                                .ok_or_else(|| GateError::CheckerUnavailable {
                                    obligation: id.clone(),
                                    check: obligation.required_check.clone(),
                                })?;
                        let derived = checker(claim);
                        if derived != claim.verdict {
                            return Err(GateError::ReDerivationMismatch {
                                obligation: id.clone(),
                                claimed: claim.verdict,
                                derived,
                            });
                        }
                        derived
                    }
                };
                fold = fold.and(verdict);
            }
            if !fold.is_proven() {
                return Err(GateError::ObligationNotProven {
                    obligation: id.clone(),
                    verdict: fold,
                });
            }
        }
        Ok(())
    }

    /// Re-verify a (possibly reloaded) `Done` state before believing
    /// it. Belief is re-verification, not re-reading the conclusion
    /// (Integration Wave 3, RA-01 — the pre-wave-3 implementation
    /// authenticated the signatures and trusted the proof's
    /// self-asserted combined verdict, so a storage artifact could
    /// transplant genuine receipts onto a workflow that never
    /// completed and be believed). This path now:
    ///
    /// 1. authenticates every receipt against the pinned registry;
    /// 2. re-checks the proof's structure against the state it is
    ///    attached to ([`recheck_done_structure`]): every receipt
    ///    bound to THIS workflow, attesting the pinned completion
    ///    claim, mutually consistent on execution/input/output/policy,
    ///    citing evidence, no duplicate seals, and a per-obligation
    ///    verdict fold RECOMPUTED from the receipts that must equal
    ///    the stored combined verdict and reach `Proven` on every
    ///    obligation;
    /// 3. re-derives the verdict of any receipt whose procedure has a
    ///    checker registered in this gate (the same re-execution
    ///    `complete` performs for `Reproducible` obligations).
    ///
    /// What this path cannot know is the obligation set the proof
    /// claims to satisfy — authorised verifiers, required procedures,
    /// and checker classes live in the set, not the artifact. Exactly
    /// which fabrications fail here: tampered signatures, transplants
    /// and retargets (bindings are checked against the state),
    /// wrong-claim receipts, and stored verdicts the recomputed fold
    /// disagrees with. Exactly which do NOT: a FRESH fabrication — a
    /// registered principal issuing its own receipt for a workflow
    /// that never ran, under a policy and obligations of its own
    /// invention — is authentic and internally consistent, and passes
    /// (REATTACK-002, R2-01/R2-02; the `PrincipalKind` returned by
    /// authentication is discarded here, and no principal-kind check
    /// can substitute for the set — a SystemService signer is still
    /// not necessarily the AUTHORISED verifier for the obligation).
    /// Callers whose belief authorises anything (the runtime
    /// recovering its own completions; layer-3 approving a mutation)
    /// must use [`Gate::verify_done_against`], which re-runs the
    /// full discharge checks against a set from their own authority.
    pub fn verify_done(&self, state: &LifecycleState) -> Result<(), GateError> {
        let proof = match state {
            LifecycleState::Done { proof, .. } => proof,
            _ => return Err(GateError::NotDone),
        };
        if proof.receipts.is_empty() {
            return Err(GateError::ProofInvalid(
                "done proof carries no receipts".to_string(),
            ));
        }
        for receipt in proof.receipts() {
            self.authenticate(receipt)?;
        }
        recheck_done_structure(state)?;
        for receipt in proof.receipts() {
            let claim = receipt.claim();
            if let Some(checker) = self.checkers.get(&claim.check_name) {
                if claim.evidence_digests.is_empty()
                    || claim.evidence_digests.len() != claim.evidence_ids.len()
                {
                    return Err(GateError::EvidenceDigestsUnbound {
                        obligation: claim.obligation_id.clone(),
                    });
                }
                let derived = checker(claim);
                if derived != claim.verdict {
                    return Err(GateError::ReDerivationMismatch {
                        obligation: claim.obligation_id.clone(),
                        claimed: claim.verdict,
                        derived,
                    });
                }
            }
        }
        Ok(())
    }

    /// The strongest belief path (Integration Wave 3, RA-01): re-run
    /// the FULL discharge verification — the identical checks
    /// [`Gate::complete`] ran — for a reloaded `Done` against the
    /// obligation set it claims to satisfy. The set is supplied by the
    /// caller from its own authority (never parsed out of the
    /// artifact), so authorised verifiers, required procedures,
    /// checker classes, and the bound policy are all re-enforced:
    /// a transplanted, retargeted, or under-discharged proof fails
    /// exactly the check it would have failed at completion time.
    pub fn verify_done_against(
        &self,
        state: &LifecycleState,
        obligations: &ObligationSet,
    ) -> Result<(), GateError> {
        let (workflow_id, proof) = match state {
            LifecycleState::Done {
                workflow_id, proof, ..
            } => (workflow_id, proof),
            _ => return Err(GateError::NotDone),
        };
        if obligations.workflow_id != *workflow_id {
            return Err(GateError::StateMismatch { field: "workflow" });
        }
        if obligations.obligations.is_empty() {
            return Err(GateError::EmptyObligationSet);
        }
        if obligations.claim != COMPLETION_CLAIM {
            return Err(GateError::ClaimMismatch {
                expected: COMPLETION_CLAIM.to_string(),
                found: obligations.claim.clone(),
            });
        }
        if proof.receipts().is_empty() {
            return Err(GateError::ProofInvalid(
                "done proof carries no receipts".to_string(),
            ));
        }
        self.verify_discharge(obligations, proof.receipts())
    }
}

/// Registry-free structural re-verification of a `Done` proof against
/// the state it is attached to (Integration Wave 3, RA-01/RA-10b).
/// This is the part of belief that needs no keys and no checkers, so
/// it is shared by [`Gate::verify_done`] and by the runtime's gate
/// store, which refuses to COMMIT a `Done` that fails it:
///
/// - the proof carries at least one receipt;
/// - every receipt is bound to the state's workflow (`target`) and
///   attests the pinned [`COMPLETION_CLAIM`] — a genuine receipt for
///   any other claim, or for any other workflow, proves nothing here;
/// - all receipts mutually agree on execution id, input digest,
///   output digest, and the policy triple (id, version, digest);
/// - every receipt cites at least one evidence id, and no seal
///   appears twice;
/// - the per-obligation verdict fold is RECOMPUTED from the receipts
///   themselves (Kleene AND per obligation); every obligation's fold
///   must be `Proven`, and the recomputed combined verdict must equal
///   the proof's stored combined verdict — the stored verdict is a
///   claim, never an input.
///
/// Authenticity (signatures) and discharge authority (who may attest
/// what, under which procedure) are NOT checked here; they are the
/// gate's job in `verify_done`/`verify_done_against`.
pub fn recheck_done_structure(state: &LifecycleState) -> Result<(), GateError> {
    let (workflow_id, proof) = match state {
        LifecycleState::Done {
            workflow_id, proof, ..
        } => (workflow_id, proof),
        _ => return Err(GateError::NotDone),
    };
    if proof.receipts().is_empty() {
        return Err(GateError::ProofInvalid(
            "done proof carries no receipts".to_string(),
        ));
    }
    let mut seals: HashSet<String> = HashSet::new();
    let mut first: Option<&ReceiptClaim> = None;
    let mut folds: HashMap<&str, TernaryVerdict> = HashMap::new();
    for receipt in proof.receipts() {
        let claim = receipt.claim();
        if claim.target != *workflow_id {
            return Err(GateError::BindingMismatch { field: "target" });
        }
        if claim.claim != COMPLETION_CLAIM {
            return Err(GateError::ClaimMismatch {
                expected: COMPLETION_CLAIM.to_string(),
                found: claim.claim.clone(),
            });
        }
        match first {
            None => first = Some(claim),
            Some(f) => {
                if claim.execution_id != f.execution_id {
                    return Err(GateError::BindingMismatch { field: "execution" });
                }
                if claim.input_digest != f.input_digest {
                    return Err(GateError::BindingMismatch { field: "input" });
                }
                if claim.output_digest != f.output_digest {
                    return Err(GateError::BindingMismatch { field: "output" });
                }
                if claim.policy_id != f.policy_id
                    || claim.policy_version != f.policy_version
                    || claim.policy_digest != f.policy_digest
                {
                    return Err(GateError::BindingMismatch { field: "policy" });
                }
            }
        }
        if claim.evidence_ids.is_empty() {
            return Err(GateError::MissingEvidence {
                obligation: claim.obligation_id.clone(),
            });
        }
        let seal = receipt.seal()?;
        if !seals.insert(seal.clone()) {
            return Err(GateError::DuplicateSeal { seal });
        }
        let fold = folds
            .entry(claim.obligation_id.as_str())
            .or_insert(TernaryVerdict::Proven);
        *fold = fold.and(claim.verdict);
    }
    let mut combined = TernaryVerdict::Proven;
    for (obligation, fold) in &folds {
        if !fold.is_proven() {
            return Err(GateError::ObligationNotProven {
                obligation: (*obligation).to_string(),
                verdict: *fold,
            });
        }
        combined = combined.and(*fold);
    }
    if proof.combined() != combined {
        return Err(GateError::ProofInvalid(
            "stored combined verdict disagrees with the fold recomputed from the proof's receipts"
                .to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    const WF: &str = "wf-1";
    const EXEC: &str = "exec-1";

    fn input() -> ContentDigest {
        ContentDigest::hash_bytes(b"gate-input")
    }
    fn output() -> ContentDigest {
        ContentDigest::hash_bytes(b"gate-output")
    }
    fn policy_v1() -> WorkflowPolicy {
        WorkflowPolicy::new("policy-x", 1, 500)
    }
    fn policy_v2() -> WorkflowPolicy {
        WorkflowPolicy::new("policy-x", 2, 500)
    }

    /// Gate with governor (Operator), verifier-a, verifier-b
    /// (SystemService), and an attacker (DelegatedAgent, registered but
    /// authorised for nothing).
    fn gate() -> Gate {
        let mut registry = KeyRegistry::new();
        registry
            .register(
                DeviceId::new("governor"),
                key(1).verifying_key(),
                PrincipalKind::Operator,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("verifier-a"),
                key(7).verifying_key(),
                PrincipalKind::SystemService,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("verifier-b"),
                key(8).verifying_key(),
                PrincipalKind::SystemService,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("attacker"),
                key(9).verifying_key(),
                PrincipalKind::DelegatedAgent,
            )
            .unwrap();
        Gate::new(registry)
    }

    fn issuer(device: &str, seed: u8) -> ReceiptIssuer {
        ReceiptIssuer::new(DeviceId::new(device), key(seed), "verifier/1.0.0")
    }

    /// Admit a policy through the test gate's governor (M-6A:
    /// obligation sets bind only admitted policies now).
    fn admitted(policy: &WorkflowPolicy) -> AdmittedPolicy {
        let g = gate();
        let mut sealed = SealedPolicy::new(policy.clone(), "governor");
        sealed.sign(&key(1)).unwrap();
        g.admit_policy(&sealed).unwrap()
    }

    fn obligations(policy: &WorkflowPolicy) -> ObligationSet {
        ObligationSet::new(
            WF,
            EXEC,
            input(),
            output(),
            &admitted(policy),
            vec![
                Obligation::attested(
                    "obl-a",
                    "check-a",
                    BTreeSet::from(["verifier-a".to_string()]),
                ),
                Obligation::attested(
                    "obl-b",
                    "check-b",
                    BTreeSet::from(["verifier-b".to_string()]),
                ),
            ],
        )
    }

    fn claim(
        obligation: &str,
        check: &str,
        verdict: TernaryVerdict,
        policy: &WorkflowPolicy,
    ) -> ReceiptClaim {
        ReceiptClaim {
            obligation_id: obligation.into(),
            check_name: check.into(),
            claim: COMPLETION_CLAIM.into(),
            target: WF.into(),
            verdict,
            evidence_ids: vec![EvidenceId::new(DeviceId::new("phone-1"), 1)],
            evidence_digests: vec![],
            input_digest: input(),
            output_digest: output(),
            verifier_id: String::new(), // stamped by the issuer
            verifier_version: String::new(),
            policy_id: policy.policy_id.clone(),
            policy_version: policy.version,
            policy_digest: policy.digest(),
            execution_id: EXEC.into(),
            resolves: None,
            detail: "test".into(),
        }
    }

    fn in_flight() -> LifecycleState {
        LifecycleState::InFlight {
            workflow_id: WF.into(),
            execution_id: EXEC.into(),
        }
    }

    fn good_receipts(policy: &WorkflowPolicy) -> Vec<SealedReceipt> {
        vec![
            issuer("verifier-a", 7)
                .issue(claim("obl-a", "check-a", TernaryVerdict::Proven, policy))
                .unwrap(),
            issuer("verifier-b", 8)
                .issue(claim("obl-b", "check-b", TernaryVerdict::Proven, policy))
                .unwrap(),
        ]
    }

    #[test]
    fn legitimate_multi_obligation_completion_succeeds() {
        let g = gate();
        let mut replay = ReplaySet::new();
        let done = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "both checks passed",
                good_receipts(&policy_v1()),
                &mut replay,
            )
            .unwrap();
        assert!(done.is_verified_done());
        assert_eq!(replay.len(), 2);
        g.verify_done(&done).unwrap();
        let LifecycleState::Done { proof, .. } = &done else {
            panic!("expected Done");
        };
        assert_eq!(proof.receipts().len(), 2);
        assert_eq!(proof.combined(), TernaryVerdict::Proven);
    }

    /// LB-05 VERBATIM: the original attack receipt — a struct minted from
    /// thin air (check "anything", target "pr-1", verdict Proven, one
    /// evidence id, empty detail, NO signature) — must fail. Today the
    /// type cannot even be constructed unauthenticated: as a wire
    /// artifact it fails verification; as an issued artifact it cannot
    /// exist without the issuer's key.
    #[test]
    fn lb05_minted_from_thin_air_receipt_fails_at_the_gate() {
        let g = gate();
        // The LB-05 claim content, carried on the wire with no signature.
        let lb05_claim = ReceiptClaim {
            obligation_id: "obl-a".into(),
            check_name: "anything".into(),
            claim: COMPLETION_CLAIM.into(),
            target: "pr-1".into(),
            verdict: TernaryVerdict::Proven,
            evidence_ids: vec![EvidenceId::new(DeviceId::new("op"), 1)],
            evidence_digests: vec![],
            input_digest: input(),
            output_digest: output(),
            verifier_id: "op".into(),
            verifier_version: "minted/0".into(),
            policy_id: "policy-x".into(),
            policy_version: 1,
            policy_digest: policy_v1().digest(),
            execution_id: EXEC.into(),
            resolves: None,
            detail: String::new(),
        };
        let wire = ReceiptWire {
            payload_type: RECEIPT_PAYLOAD_TYPE.into(),
            payload: String::from_utf8(lb05_claim.statement_bytes().unwrap()).unwrap(),
            signer_id: "op".into(),
            signature_hex: String::new(),
        };
        let err = SealedReceipt::verify_wire(&wire, g.registry()).unwrap_err();
        assert!(
            matches!(err, GateError::Unauthenticated(_)),
            "LB-05 wire artifact must be unauthenticated, got {err:?}"
        );

        // Variant: the attacker signs the LB-05 content with THEIR OWN
        // registered key and presents it for obl-a. Authentic, but the
        // attacker is not an authorised verifier for the obligation.
        let forged = issuer("attacker", 9).issue(lb05_claim).unwrap();
        let mut set = obligations(&policy_v1());
        set.workflow_id = "pr-1".into();
        let mut replay = ReplaySet::new();
        let state = LifecycleState::InFlight {
            workflow_id: "pr-1".into(),
            execution_id: EXEC.into(),
        };
        // Rebind the rest of the set to the LB-05 target so the ONLY
        // failing rule is authorisation.
        let mut receipts = vec![forged];
        receipts.push(
            issuer("verifier-b", 8)
                .issue({
                    let mut c = claim("obl-b", "check-b", TernaryVerdict::Proven, &policy_v1());
                    c.target = "pr-1".into();
                    c
                })
                .unwrap(),
        );
        let err = g
            .complete(state, &set, "lb-05 attempt", receipts, &mut replay)
            .unwrap_err();
        assert!(
            matches!(
                err,
                GateError::BindingMismatch { field: "target" }
                    | GateError::UnauthorizedVerifier { .. }
                    | GateError::ProcedureMismatch { .. }
            ),
            "LB-05 content must fail at the gate, got {err:?}"
        );
        assert!(replay.is_empty(), "failed presentation consumes nothing");
    }

    #[test]
    fn obligation_omission_fails() {
        let g = gate();
        let mut replay = ReplaySet::new();
        let only_a = vec![good_receipts(&policy_v1()).remove(0)];
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "missing one",
                only_a,
                &mut replay,
            )
            .unwrap_err();
        assert_eq!(err, GateError::MissingObligation { id: "obl-b".into() });
        assert!(replay.is_empty());
    }

    #[test]
    fn duplicate_receipt_cannot_discharge_two_obligations() {
        let g = gate();
        let mut replay = ReplaySet::new();
        let r_a = good_receipts(&policy_v1()).remove(0);
        // The exact same receipt twice: batch-internal duplicate seal.
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "dup",
                vec![r_a.clone(), r_a],
                &mut replay,
            )
            .unwrap_err();
        assert!(
            matches!(err, GateError::DuplicateSeal { .. }),
            "got {err:?}"
        );
        assert!(replay.is_empty());
    }

    #[test]
    fn replay_across_executions_fails() {
        let g = gate();
        let mut replay = ReplaySet::new();
        let receipts = good_receipts(&policy_v1());
        g.complete(
            in_flight(),
            &obligations(&policy_v1()),
            "first",
            receipts.clone(),
            &mut replay,
        )
        .unwrap();
        // A fresh instance reusing the same execution id (the F-3 shape
        // at gate scope): the same receipts are replays now.
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "second",
                receipts,
                &mut replay,
            )
            .unwrap_err();
        assert!(matches!(err, GateError::Replay { .. }), "got {err:?}");
        // And a receipt bound to exec-1 presented for exec-2 fails binding.
        let mut set2 = obligations(&policy_v1());
        set2.execution_id = "exec-2".into();
        let state2 = LifecycleState::InFlight {
            workflow_id: WF.into(),
            execution_id: "exec-2".into(),
        };
        let err2 = g
            .complete(
                state2,
                &set2,
                "cross-exec",
                good_receipts(&policy_v1()),
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert_eq!(err2, GateError::BindingMismatch { field: "execution" });
    }

    #[test]
    fn conflicting_evidence_poisons_the_obligation() {
        let g = gate();
        let mut replay = ReplaySet::new();
        let mut receipts = good_receipts(&policy_v1());
        // A second, Disproven receipt for obl-a from its authorised
        // verifier (different detail -> different seal).
        let mut disproof = claim("obl-a", "check-a", TernaryVerdict::Disproven, &policy_v1());
        disproof.detail = "check-a rerun: FAILED".into();
        receipts.push(issuer("verifier-a", 7).issue(disproof).unwrap());
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "contested",
                receipts,
                &mut replay,
            )
            .unwrap_err();
        assert_eq!(
            err,
            GateError::ObligationNotProven {
                obligation: "obl-a".into(),
                verdict: TernaryVerdict::Disproven,
            }
        );
        assert!(replay.is_empty(), "contested presentation consumes nothing");
    }

    #[test]
    fn authorized_key_with_wrong_procedure_fails() {
        // Order 004 §2: possessing the authorised key does not substitute
        // for running the required procedure.
        let g = gate();
        let mut replay = ReplaySet::new();
        let mut receipts = good_receipts(&policy_v1());
        receipts[0] = issuer("verifier-a", 7)
            .issue(claim(
                "obl-a",
                "some-other-check",
                TernaryVerdict::Proven,
                &policy_v1(),
            ))
            .unwrap();
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "wrong procedure",
                receipts,
                &mut replay,
            )
            .unwrap_err();
        assert_eq!(
            err,
            GateError::ProcedureMismatch {
                obligation: "obl-a".into(),
                expected: "check-a".into(),
                found: "some-other-check".into(),
            }
        );
    }

    #[test]
    fn claim_is_pinned_in_the_gate_f1() {
        let g = gate();
        let mut replay = ReplaySet::new();
        // Receipts attesting claim "other" (obligation set still states
        // the completion claim): rejected by the gate itself.
        let mut receipts = good_receipts(&policy_v1());
        let mut c = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy_v1());
        c.claim = "other".into();
        receipts[0] = issuer("verifier-a", 7).issue(c).unwrap();
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "wrong claim",
                receipts,
                &mut replay,
            )
            .unwrap_err();
        assert!(
            matches!(err, GateError::ClaimMismatch { .. }),
            "got {err:?}"
        );
        // An obligation set stating claim "other" is rejected even with
        // matching receipts: the gate pins the claim, not the caller.
        let mut set = obligations(&policy_v1());
        set.claim = "other".into();
        let err2 = g
            .complete(
                in_flight(),
                &set,
                "wrong claim set",
                good_receipts(&policy_v1()),
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert!(
            matches!(err2, GateError::ClaimMismatch { .. }),
            "got {err2:?}"
        );
    }

    /// F-7 / battery PM-6: the implemented rule is BOUND-POLICY-EXACT-
    /// MATCH — receipts must carry the exact (policy_id, version,
    /// digest) bound into the obligation set; stale and upgraded
    /// receipts are both refused, and later admissions never rebind an
    /// in-flight set (the bound-policy path below stays open).
    #[test]
    fn policy_rule_is_bound_policy_exact_match_f7() {
        let g = gate();
        // Governor admits v2 mid-flight: admission succeeds...
        let mut sealed_v2 = SealedPolicy::new(policy_v2(), "governor");
        sealed_v2.sign(&key(1)).unwrap();
        assert_eq!(g.admit_policy(&sealed_v2).unwrap().policy(), &policy_v2());
        // ...but the in-flight execution is bound to v1. Receipts under
        // v2 do NOT complete it.
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "v2 receipts, v1 execution",
                good_receipts(&policy_v2()),
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert_eq!(err, GateError::BindingMismatch { field: "policy" });
        // Receipts under the bound v1 policy still complete it.
        let done = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "v1 receipts, v1 execution",
                good_receipts(&policy_v1()),
                &mut ReplaySet::new(),
            )
            .unwrap();
        assert!(done.is_verified_done());
    }

    #[test]
    fn admit_policy_requires_governor_signature() {
        let g = gate();
        // Unsigned policy: unattested.
        let unsigned = SealedPolicy::new(policy_v1(), "governor");
        assert_eq!(
            g.admit_policy(&unsigned).unwrap_err(),
            GateError::PolicyUnattested
        );
        // Signed by a non-Operator principal: rejected.
        let mut by_agent = SealedPolicy::new(policy_v1(), "attacker");
        by_agent.sign(&key(9)).unwrap();
        assert!(matches!(
            g.admit_policy(&by_agent).unwrap_err(),
            GateError::PolicyGovernorNotOperator { .. }
        ));
        // Governor-signed, then tampered (cap loosened): signature dies.
        let mut tampered = SealedPolicy::new(policy_v1(), "governor");
        tampered.sign(&key(1)).unwrap();
        tampered.policy.max_ai_bps = 10_000;
        assert!(matches!(
            g.admit_policy(&tampered).unwrap_err(),
            GateError::Unauthenticated(_)
        ));
        // Malformed policy is rejected before evaluation.
        let mut malformed = SealedPolicy::new(WorkflowPolicy::new("", 1, 500), "governor");
        malformed.sign(&key(1)).unwrap();
        assert!(matches!(
            g.admit_policy(&malformed).unwrap_err(),
            GateError::PolicyMalformed(_)
        ));
    }

    #[test]
    fn key_registration_is_governed_f2() {
        let mut g = gate();
        // Re-registering an existing identity (key substitution) is
        // rejected: the pinned key can never be silently overwritten.
        let err = g
            .register_key(
                DeviceId::new("verifier-a"),
                key(42).verifying_key(),
                PrincipalKind::SystemService,
            )
            .unwrap_err();
        assert_eq!(
            err,
            IdentityError::AlreadyRegistered(DeviceId::new("verifier-a"))
        );
        // The original key still verifies (no substitution happened).
        let mut replay = ReplaySet::new();
        let done = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "original key still pinned",
                good_receipts(&policy_v1()),
                &mut replay,
            )
            .unwrap();
        assert!(done.is_verified_done());
    }

    #[test]
    fn failed_presentation_consumes_nothing_f6() {
        let g = gate();
        let mut replay = ReplaySet::new();
        let receipts = good_receipts(&policy_v1());
        // Burn the second receipt's seal in a prior successful completion
        // of a DIFFERENT workflow instance with the same execution id.
        g.complete(
            in_flight(),
            &obligations(&policy_v1()),
            "first completion",
            receipts.clone(),
            &mut replay,
        )
        .unwrap();
        let consumed_before = replay.len();
        // Present [fresh_a, replayed_b]: whole presentation must fail and
        // the FRESH seal must NOT be burned (CP-2 shape at gate scope).
        let mut fresh = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy_v1());
        fresh.detail = "fresh attempt".into();
        let fresh_a = issuer("verifier-a", 7).issue(fresh).unwrap();
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "prefix burn attempt",
                vec![fresh_a.clone(), receipts[1].clone()],
                &mut replay,
            )
            .unwrap_err();
        assert!(matches!(err, GateError::Replay { .. }), "got {err:?}");
        assert_eq!(replay.len(), consumed_before, "no seal may be burned");
        assert!(!replay.contains(&fresh_a.seal().unwrap()));
    }

    #[test]
    fn done_without_proof_does_not_deserialize() {
        // Out-of-model hole: a persisted Done lacking its DoneProof must
        // fail to load at all; a tampered proof must fail verify_done.
        let g = gate();
        let done = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "persisted",
                good_receipts(&policy_v1()),
                &mut ReplaySet::new(),
            )
            .unwrap();
        let json = serde_json::to_string(&done).unwrap();
        let reloaded: LifecycleState = serde_json::from_str(&json).unwrap();
        g.verify_done(&reloaded).unwrap();

        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("proof")
            .expect("proof present in serialized Done");
        assert!(
            serde_json::from_value::<LifecycleState>(value.clone()).is_err(),
            "Done without a DoneProof must not deserialize"
        );
        // Tamper with a receipt signature inside the proof: loads as
        // data, but the gate refuses to believe it.
        let mut value2: serde_json::Value = serde_json::from_str(&json).unwrap();
        value2["proof"]["receipts"][0]["signature_hex"] =
            serde_json::Value::String("00".repeat(64));
        let tampered: LifecycleState = serde_json::from_value(value2).unwrap();
        assert!(matches!(
            g.verify_done(&tampered).unwrap_err(),
            GateError::Unauthenticated(_)
        ));
    }

    #[test]
    fn wire_roundtrip_and_unknown_obligation() {
        let g = gate();
        let issued = good_receipts(&policy_v1()).remove(0);
        let wire = issued.to_wire().unwrap();
        let (verified, principal) = SealedReceipt::verify_wire(&wire, g.registry()).unwrap();
        assert_eq!(principal, PrincipalKind::SystemService);
        assert_eq!(verified, issued);

        // A receipt for an obligation outside the closed set is rejected.
        let mut alien = claim("obl-x", "check-a", TernaryVerdict::Proven, &policy_v1());
        alien.detail = "alien".into();
        let alien = issuer("verifier-a", 7).issue(alien).unwrap();
        let mut receipts = good_receipts(&policy_v1());
        receipts.push(alien);
        let err = g
            .complete(
                in_flight(),
                &obligations(&policy_v1()),
                "alien receipt",
                receipts,
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert_eq!(err, GateError::UnknownObligation { id: "obl-x".into() });
    }

    // -----------------------------------------------------------------
    // Integration Wave 2 — checker classes (battery IV-1 / IV-4 core arm).
    // -----------------------------------------------------------------

    /// The real "check-a" procedure, modelled as a checker: it
    /// recomputes the verdict from the receipt's bound evidence content
    /// digest. The procedure actually ran over a transcript whose
    /// digest is `real_transcript()`; its true outcome over that
    /// transcript is Proven. Over anything else it re-derives Disproven.
    fn real_transcript() -> ContentDigest {
        ContentDigest::hash_bytes(b"check-a transcript: 17/17 pass")
    }

    fn check_a_checker(claim: &ReceiptClaim) -> TernaryVerdict {
        if claim.evidence_digests == [real_transcript()] {
            TernaryVerdict::Proven
        } else {
            TernaryVerdict::Disproven
        }
    }

    fn obligations_with_reproducible_a(policy: &WorkflowPolicy) -> ObligationSet {
        ObligationSet::new(
            WF,
            EXEC,
            input(),
            output(),
            &admitted(policy),
            vec![
                Obligation::reproducible(
                    "obl-a",
                    "check-a",
                    BTreeSet::from(["verifier-a".to_string()]),
                ),
                Obligation::attested(
                    "obl-b",
                    "check-b",
                    BTreeSet::from(["verifier-b".to_string()]),
                ),
            ],
        )
    }

    /// IV-1 VERBATIM SHAPE: the AUTHORISED verifier, holding its pinned
    /// key, signs a receipt naming the CORRECT required procedure,
    /// fully bound, verdict Proven, detail "17/17 pass" — for a
    /// procedure that never ran (the bound evidence digest is not the
    /// transcript the procedure produces). Wave 1 accepted this; the
    /// reproducible checker class re-derives the outcome and rejects.
    #[test]
    fn iv1_fabricated_procedure_outcome_fails_rederivation() {
        let mut g = gate();
        g.register_checker("check-a", Box::new(check_a_checker))
            .unwrap();
        let policy = policy_v1();
        let mut fabricated = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy);
        fabricated.detail = "17/17 pass".into();
        fabricated.evidence_digests = vec![ContentDigest::hash_bytes(b"never ran")];
        let receipts = vec![
            issuer("verifier-a", 7).issue(fabricated).unwrap(),
            issuer("verifier-b", 8)
                .issue(claim("obl-b", "check-b", TernaryVerdict::Proven, &policy))
                .unwrap(),
        ];
        let err = g
            .complete(
                in_flight(),
                &obligations_with_reproducible_a(&policy),
                "iv-1",
                receipts,
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert_eq!(
            err,
            GateError::ReDerivationMismatch {
                obligation: "obl-a".into(),
                claimed: TernaryVerdict::Proven,
                derived: TernaryVerdict::Disproven,
            }
        );

        // Control: a receipt binding the real transcript digest — the
        // procedure's actual output — completes.
        let mut honest = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy);
        honest.detail = "17/17 pass".into();
        honest.evidence_digests = vec![real_transcript()];
        let receipts = vec![
            issuer("verifier-a", 7).issue(honest).unwrap(),
            issuer("verifier-b", 8)
                .issue(claim("obl-b", "check-b", TernaryVerdict::Proven, &policy))
                .unwrap(),
        ];
        let done = g
            .complete(
                in_flight(),
                &obligations_with_reproducible_a(&policy),
                "iv-1 control",
                receipts,
                &mut ReplaySet::new(),
            )
            .unwrap();
        assert!(done.is_verified_done());
    }

    /// A reproducible obligation whose procedure has no registered
    /// checker cannot be discharged at all — fail closed, never
    /// silently downgrade to attested.
    #[test]
    fn reproducible_obligation_without_registered_checker_fails_closed() {
        let g = gate(); // no checker registered for check-a
        let policy = policy_v1();
        let mut c = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy);
        c.evidence_digests = vec![real_transcript()];
        let receipts = vec![
            issuer("verifier-a", 7).issue(c).unwrap(),
            issuer("verifier-b", 8)
                .issue(claim("obl-b", "check-b", TernaryVerdict::Proven, &policy))
                .unwrap(),
        ];
        let err = g
            .complete(
                in_flight(),
                &obligations_with_reproducible_a(&policy),
                "no checker",
                receipts,
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert_eq!(
            err,
            GateError::CheckerUnavailable {
                obligation: "obl-a".into(),
                check: "check-a".into(),
            }
        );
    }

    /// A reproducible receipt that cites evidence without binding its
    /// content digests gives re-derivation nothing to run over.
    #[test]
    fn reproducible_receipt_must_bind_evidence_digests() {
        let mut g = gate();
        g.register_checker("check-a", Box::new(check_a_checker))
            .unwrap();
        let policy = policy_v1();
        // claim() leaves evidence_digests empty.
        let receipts = vec![
            issuer("verifier-a", 7)
                .issue(claim("obl-a", "check-a", TernaryVerdict::Proven, &policy))
                .unwrap(),
            issuer("verifier-b", 8)
                .issue(claim("obl-b", "check-b", TernaryVerdict::Proven, &policy))
                .unwrap(),
        ];
        let err = g
            .complete(
                in_flight(),
                &obligations_with_reproducible_a(&policy),
                "unbound digests",
                receipts,
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert_eq!(
            err,
            GateError::EvidenceDigestsUnbound {
                obligation: "obl-a".into(),
            }
        );
    }

    // -----------------------------------------------------------------
    // Integration Wave 3 — re-attack repairs (RA-01 / RA-06a).
    // -----------------------------------------------------------------

    /// RA-01: a `Done` fabricated in storage — an honest wf-A proof
    /// JSON-retargeted onto never-completed wf-B, carrying only
    /// GENUINE receipts — must not be believed. Pre-wave-3,
    /// `verify_done` authenticated the signatures and trusted the
    /// stored combined verdict, so both arms below verified. Arm 1
    /// carries a genuine DISPROVEN receipt for one obligation; arm 2
    /// carries a genuine receipt attesting a non-completion claim.
    /// The honest wf-A control must still verify on both belief paths.
    #[test]
    fn ra01_transplanted_proof_is_not_believed() {
        let g = gate();
        let policy = policy_v1();
        let done_a = g
            .complete(
                in_flight(),
                &obligations(&policy),
                "wf-A completed honestly",
                good_receipts(&policy),
                &mut ReplaySet::new(),
            )
            .unwrap();
        // Honest control: both belief paths accept the genuine Done.
        g.verify_done(&done_a).unwrap();
        g.verify_done_against(&done_a, &obligations(&policy))
            .unwrap();

        // Proof surgery, exactly the fabricator's capability: swap
        // the receipts inside the serialized Done, keep the stored
        // combined verdict claiming Proven (a non-Proven stored
        // verdict would not even deserialize, per ProvenOnly).
        let swap_proof = |receipts_json: serde_json::Value| -> LifecycleState {
            let mut value = serde_json::to_value(&done_a).unwrap();
            value["proof"]["receipts"] = receipts_json;
            value["proof"]["combined"]["verdict"] =
                serde_json::to_value(TernaryVerdict::Proven).unwrap();
            serde_json::from_value(value).unwrap()
        };
        let disproven_a = || {
            issuer("verifier-a", 7)
                .issue(claim(
                    "obl-a",
                    "check-a",
                    TernaryVerdict::Disproven,
                    &policy,
                ))
                .unwrap()
        };

        // Arm 1: a genuine DISPROVEN receipt for obl-a (plus the
        // honest obl-b receipt). The stored combined verdict lies
        // Proven; the RECOMPUTED fold is what must reject it.
        let arm1 = swap_proof(
            serde_json::to_value(vec![disproven_a(), good_receipts(&policy).remove(1)]).unwrap(),
        );
        let err = g.verify_done(&arm1).unwrap_err();
        assert!(
            matches!(err, GateError::ObligationNotProven { .. }),
            "RA-01 arm 1 (genuine Disproven, stored verdict Proven): recomputed fold must reject, got {err:?}"
        );

        // Arm 2: a genuine receipt attesting a NON-completion claim,
        // verdict Proven — every signature genuine, the stored
        // verdict self-consistent. The claim binding must reject it.
        let mut alien_claim = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy);
        alien_claim.claim = "quarterly-report-filed".into();
        alien_claim.detail = "the report exists".into();
        let alien = issuer("verifier-a", 7).issue(alien_claim).unwrap();
        let arm2 = swap_proof(
            serde_json::to_value(vec![alien, good_receipts(&policy).remove(1)]).unwrap(),
        );
        let err = g.verify_done(&arm2).unwrap_err();
        assert!(
            matches!(err, GateError::ClaimMismatch { .. }),
            "RA-01 arm 2 (genuine non-completion claim): claim binding must reject, got {err:?}"
        );

        // The headline RA-01 shape: the fabricated proof retargeted
        // onto never-completed wf-B (state workflow_id rewritten,
        // receipts untouched) is rejected on the target binding.
        let mut transplanted = serde_json::to_value(&arm1).unwrap();
        transplanted["workflow_id"] = serde_json::Value::String("wf-B".into());
        let transplanted: LifecycleState = serde_json::from_value(transplanted).unwrap();
        let err = g.verify_done(&transplanted).unwrap_err();
        assert!(
            matches!(err, GateError::BindingMismatch { field: "target" }),
            "RA-01 transplant onto wf-B: target binding must reject, got {err:?}"
        );

        // The set-based path re-runs discharge: arm 1 fails wf-A's own
        // set on the fold, the transplant fails wf-B's set on the
        // target binding, and the honest Done fails the WRONG set.
        assert!(matches!(
            g.verify_done_against(&arm1, &obligations(&policy))
                .unwrap_err(),
            GateError::ObligationNotProven { .. }
        ));
        let set_b = ObligationSet::new(
            "wf-B",
            EXEC,
            input(),
            output(),
            &admitted(&policy),
            vec![
                Obligation::attested(
                    "obl-a",
                    "check-a",
                    BTreeSet::from(["verifier-a".to_string()]),
                ),
                Obligation::attested(
                    "obl-b",
                    "check-b",
                    BTreeSet::from(["verifier-b".to_string()]),
                ),
            ],
        );
        assert!(g.verify_done_against(&transplanted, &set_b).is_err());
        assert!(g.verify_done_against(&done_a, &set_b).is_err());
    }

    /// RA-06a: checker registration is governed like key registration.
    /// A second registration under an occupied procedure name errors
    /// and changes nothing: the ORIGINAL checker still governs, so
    /// the fabrication it repelled is still repelled after the
    /// replacement attempt. First registration keeps working.
    #[test]
    fn ra06a_checker_registration_is_governed() {
        let mut g = gate();
        g.register_checker("check-a", Box::new(check_a_checker))
            .unwrap();
        assert!(g.has_checker("check-a"));

        // The RA-06a payload: an always-Proven rubber stamp.
        let err = g
            .register_checker(
                "check-a",
                Box::new(|_claim: &ReceiptClaim| TernaryVerdict::Proven),
            )
            .unwrap_err();
        assert_eq!(
            err,
            GateError::CheckerAlreadyRegistered {
                check: "check-a".into(),
            }
        );

        // The original checker still governs: the IV-1 fabrication
        // (authorised key, correct procedure, invented outcome) is
        // still repelled by re-derivation.
        let policy = policy_v1();
        let mut fabricated = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy);
        fabricated.detail = "17/17 pass".into();
        fabricated.evidence_digests = vec![ContentDigest::hash_bytes(b"never ran")];
        let receipts = vec![
            issuer("verifier-a", 7).issue(fabricated).unwrap(),
            issuer("verifier-b", 8)
                .issue(claim("obl-b", "check-b", TernaryVerdict::Proven, &policy))
                .unwrap(),
        ];
        let err = g
            .complete(
                in_flight(),
                &obligations_with_reproducible_a(&policy),
                "fabricated outcome",
                receipts,
                &mut ReplaySet::new(),
            )
            .unwrap_err();
        assert!(
            matches!(err, GateError::ReDerivationMismatch { .. }),
            "RA-06a: original checker must still govern after a rejected replacement, got {err:?}"
        );

        // Honest completion under the original checker still works.
        let mut honest = claim("obl-a", "check-a", TernaryVerdict::Proven, &policy);
        honest.evidence_digests = vec![real_transcript()];
        let receipts = vec![
            issuer("verifier-a", 7).issue(honest).unwrap(),
            issuer("verifier-b", 8)
                .issue(claim("obl-b", "check-b", TernaryVerdict::Proven, &policy))
                .unwrap(),
        ];
        let done = g
            .complete(
                in_flight(),
                &obligations_with_reproducible_a(&policy),
                "honest reproducible completion",
                receipts,
                &mut ReplaySet::new(),
            )
            .unwrap();
        assert!(done.is_verified_done());
    }
}
