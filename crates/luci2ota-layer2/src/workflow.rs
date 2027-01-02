//! Deterministic 95/5 Workflow Engine & Pure-Data Persona Profiles.
//!
//! Doctrine: 95% deterministic machinery / <=5% AI proposal points (configurable
//! cap, default 5% or at most 1 proposal step in small workflows with mandatory
//! deterministic verification). Models NEVER execute side-effects directly.

use luci2ota_core::ContentDigest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// The policy type lives in the core gate module now (Integration Wave
/// 1): `WorkflowPolicy` is admitted exclusively through
/// `luci2ota_core::gate::Gate::admit_policy`, so the type moved to live
/// with the gate that admits it. Re-exported here so existing
/// `luci2ota_layer2::WorkflowPolicy` paths keep working. Its digest
/// encoding is byte-identical to the original definition in this module.
pub use luci2ota_core::{AdmittedPolicy, WorkflowPolicy, DOCTRINE_DEFAULT_MAX_AI_BPS};

/// Step category inside a workflow DAG.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    /// Pure deterministic code / algorithm / DB query.
    DeterministicOp,
    /// Mandatory verification check emitting `TernaryVerdict`. Must name the
    /// `ModelProposal` step it verifies via `WorkflowStep::verifies`.
    VerificationCheck,
    /// Bounded AI model proposal (read-only suggestion, NEVER direct mutation).
    ModelProposal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowStep {
    pub id: String,
    pub kind: StepKind,
    pub description: String,
    /// Binding: for a `VerificationCheck` step, the id of the `ModelProposal`
    /// step this check verifies. Mandatory for checks — validation rejects a
    /// check that names nothing, names a nonexistent step, names a
    /// non-proposal step, or names any proposal other than the currently
    /// pending one. Must be `None` on non-check steps. `#[serde(default)]`
    /// keeps pre-binding serialized specs parseable (they then fail
    /// validation fail-closed if they contain checks).
    ///
    /// This binds a check to its target *by name*. Binding a check to the
    /// proposal's actual output digest belongs to the receipt layer and is
    /// deliberately not attempted here.
    #[serde(default)]
    pub verifies: Option<String>,
}

/// NOTE (Integration Wave 1, Lane D deletions D4/D5): the hand-rolled
/// policy-pin API that used to live here (`validate_with_pinned_policy`,
/// `WorkflowError::PolicyDigestMismatch`) is deleted. Policy admission
/// is the gate's job now: a policy becomes authoritative only as a
/// governor-signed `SealedPolicy` admitted by
/// `luci2ota_core::gate::Gate::admit_policy` (identity + version +
/// digest verified against the pinned registry before any evaluation).
///
/// NOTE (Integration Wave 2, battery M-6A): admission now returns an
/// `AdmittedPolicy` token, and this module's policy-taking entry
/// points accept ONLY that token — a bare `WorkflowPolicy` value
/// (e.g. `WorkflowPolicy::with_cap(10_000)`, caller-minted, no governor
/// anywhere) is structurally unable to reach validation. The one
/// exception is [`WorkflowSpec::validate`], which takes no policy at
/// all: it enforces the doctrine-default cap compiled into this code
/// (500 bps), a constant no caller can loosen.

/// Append one length-prefixed field to a digest encoding buffer, so field
/// boundaries are unambiguous (no delimiter collisions).
fn push_digest_field(buf: &mut Vec<u8>, bytes: &[u8]) {
    buf.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    buf.extend_from_slice(bytes);
}

/// Wave125: extended invisible/bidi identity set; bounded error echoes.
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

/// Declarative workflow specification validated against the 95/5 doctrine.
///
/// NOTE (Integration Wave 1, Lane D deletion D5): the spec's former
/// `max_ai_bps` field is DELETED, not merely demoted. The cap is policy,
/// and policy lives only in the caller-supplied [`WorkflowPolicy`] —
/// there is no longer a field in the object under validation that even
/// purports to set its own acceptance criteria (invariant 1). Serde
/// ignores unknown fields, so specs serialized with the old field still
/// parse — and the stale field has no effect whatsoever.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowSpec {
    pub id: String,
    pub steps: Vec<WorkflowStep>,
}

/// One verification obligation emitted by validation (Lane D R3): the
/// `ModelProposal` step `proposal_step_id` must be verified, and the
/// discharging procedure is the `VerificationCheck` step
/// `check_step_id`. Executors compose these into the gate's closed
/// `ObligationSet` (adding execution bindings and authorised verifiers);
/// the gate then requires a distinct valid receipt per obligation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerificationObligation {
    pub proposal_step_id: String,
    pub check_step_id: String,
}

/// Record of a successful validation: which spec (by digest) was validated
/// under which policy (identity, version, and digest), and the measurements
/// the decision rested on. This is the artifact the receipt layer persists
/// so a validation decision can later be audited against the exact policy
/// that produced it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowValidationRecord {
    /// Id of the validated workflow spec.
    pub workflow_id: String,
    /// Content digest of the exact spec that was validated
    /// ([`WorkflowSpec::digest`]).
    pub spec_digest: ContentDigest,
    /// Identity of the policy that validated the spec.
    pub policy_id: String,
    /// Version of the policy that validated the spec.
    pub policy_version: u32,
    /// Digest of the policy that validated the spec
    /// ([`WorkflowPolicy::digest`]).
    pub policy_digest: ContentDigest,
    /// The cap actually enforced: the policy's cap, verbatim (the spec
    /// no longer carries a cap that could tighten or loosen it).
    pub effective_cap_bps: u16,
    /// Number of `ModelProposal` steps measured.
    pub ai_steps: usize,
    /// Total number of steps measured.
    pub total_steps: usize,
    /// The verification obligations this spec carries, enumerated over
    /// the closed set of its proposal steps (one per proposal, in step
    /// order). This is the manifest the gate's obligation completeness
    /// is checked against at execution time (F-8).
    pub verification_obligations: Vec<VerificationObligation>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WorkflowError {
    #[error("workflow `{0}` has zero steps")]
    EmptyWorkflow(String),
    #[error("workflow `{workflow}` violates 95/5 doctrine: {ai_steps}/{total_steps} ({actual_bps} bps) exceeds cap {max_bps} bps")]
    AiRatioExceeded {
        workflow: String,
        ai_steps: usize,
        total_steps: usize,
        actual_bps: u32,
        max_bps: u16,
    },
    #[error("workflow `{0}` contains a ModelProposal step with no subsequent VerificationCheck")]
    UnverifiedModelProposal(String),
    #[error("workflow/step id `{0}` is blank, padded, oversized, or contains control characters")]
    InvalidId(String),
    #[error("workflow `{workflow}` contains duplicate step id `{step_id}`")]
    DuplicateStepId { workflow: String, step_id: String },
    #[error(
        "workflow `{workflow}` VerificationCheck step `{step_id}` names no proposal to verify"
    )]
    MissingVerificationTarget { workflow: String, step_id: String },
    #[error("workflow `{workflow}` step `{step_id}` names invalid verification target `{target}`")]
    InvalidVerificationTarget {
        workflow: String,
        step_id: String,
        target: String,
    },
}

impl WorkflowSpec {
    /// Content digest of this spec: BLAKE3, domain-separated, over a
    /// length-prefixed encoding of the workflow id and every step's
    /// (id, kind, verifies). Two specs with the same digest are the same
    /// spec for validation purposes; the digest is what a
    /// [`WorkflowValidationRecord`] binds a decision to.
    pub fn digest(&self) -> ContentDigest {
        let mut buf = Vec::new();
        push_digest_field(&mut buf, self.id.as_bytes());
        for step in &self.steps {
            push_digest_field(&mut buf, step.id.as_bytes());
            let kind_tag: u8 = match step.kind {
                StepKind::DeterministicOp => 0,
                StepKind::VerificationCheck => 1,
                StepKind::ModelProposal => 2,
            };
            push_digest_field(&mut buf, &kind_tag.to_le_bytes());
            // Presence byte: None and Some("") encoded identically, so
            // distinct specs shared a digest (wave32). NOTE: this changes
            // every spec digest vs the pre-wave32 encoding.
            match &step.verifies {
                Some(target) => {
                    let mut field = vec![1u8];
                    field.extend_from_slice(target.as_bytes());
                    push_digest_field(&mut buf, &field);
                }
                None => push_digest_field(&mut buf, &[0u8]),
            }
        }
        ContentDigest::hash_domain(b"luci2ota.workflow-spec.v1", &buf)
    }

    /// Fail-closed validation under the doctrine-default policy
    /// ([`WorkflowPolicy::default`], 500 bps) — a cap compiled into
    /// this code, not a caller-supplied value. The spec carries no cap;
    /// the policy is the only authority.
    pub fn validate(&self) -> Result<(), WorkflowError> {
        self.validate_record().map(|_| ())
    }

    /// Like [`WorkflowSpec::validate`], returning the
    /// [`WorkflowValidationRecord`] (which names the doctrine-default
    /// policy's identity, version, and digest).
    pub fn validate_record(&self) -> Result<WorkflowValidationRecord, WorkflowError> {
        self.validate_under(&WorkflowPolicy::default())
    }

    /// Fail-closed validation against an ADMITTED policy (Integration
    /// Wave 2, M-6A): the only policy value that can reach validation
    /// is the [`AdmittedPolicy`] token `Gate::admit_policy` mints.
    /// See [`WorkflowSpec::validate_with_policy_record`] for the
    /// enforced invariants; this entry point discards the record.
    pub fn validate_with_policy(&self, policy: &AdmittedPolicy) -> Result<(), WorkflowError> {
        self.validate_with_policy_record(policy).map(|_| ())
    }

    /// Fail-closed validation against an ADMITTED policy, returning a
    /// [`WorkflowValidationRecord`] on success.
    ///
    /// Enforces, in order:
    /// 1. Non-empty workflow.
    /// 2. Unique step ids (ids are the handle every binding references;
    ///    duplicates make steps indistinguishable).
    /// 3. Verification binding, checked during the step scan: every
    ///    `VerificationCheck` must carry `verifies = Some(target)` where
    ///    `target` is the id of the currently pending `ModelProposal`.
    ///    A check naming nothing ([`WorkflowError::MissingVerificationTarget`]),
    ///    naming a nonexistent step, a non-proposal step, an
    ///    already-discharged proposal, or a proposal that is not the pending
    ///    one ([`WorkflowError::InvalidVerificationTarget`]) is rejected,
    ///    as is a `verifies` field set on a non-check step. One check
    ///    discharges exactly one proposal.
    /// 4. No trailing unverified proposal: the original gate's fail-closed
    ///    condition, reported before the ratio so existing callers see the
    ///    same error for the same defect class.
    /// 5. The 95/5 ratio under the policy's cap (the spec carries no
    ///    cap since Integration Wave 1), compared with exact
    ///    cross-multiplied integer arithmetic — reject iff
    ///    `ai_steps * 10_000 > effective_cap * total_steps`. No division,
    ///    no floor: a true share even fractionally above the cap is
    ///    rejected, and a cap of 0 rejects any proposal at any scale.
    /// 6. No stacked proposals: a `ModelProposal` that arrived while another
    ///    was still pending means the earlier proposal was not followed by
    ///    its own check before the next proposal — rejected.
    pub fn validate_with_policy_record(
        &self,
        policy: &AdmittedPolicy,
    ) -> Result<WorkflowValidationRecord, WorkflowError> {
        self.validate_under(policy.policy())
    }

    /// The validation engine, over a policy VALUE. Private: every
    /// public path into it either passes the compiled-in doctrine
    /// default or an [`AdmittedPolicy`]'s value — a caller-minted
    /// `WorkflowPolicy` has no route here (M-6A).
    fn validate_under(
        &self,
        policy: &WorkflowPolicy,
    ) -> Result<WorkflowValidationRecord, WorkflowError> {
        if self.steps.is_empty() || self.id.trim().is_empty() {
            return Err(WorkflowError::EmptyWorkflow(bounded(&self.id)));
        }
        // wave86: padded/control/oversized workflow and step ids accepted.
        let valid_id = |s: &str| {
            !s.is_empty() && s.trim() == s && s.len() <= 4096 && !s.chars().any(is_invisible)
        };
        if !valid_id(&self.id) {
            return Err(WorkflowError::InvalidId(bounded(&self.id)));
        }
        if let Some(s) = self.steps.iter().find(|s| !valid_id(&s.id)) {
            return Err(WorkflowError::InvalidId(bounded(&s.id)));
        }
        // Wave125: step descriptions were unvalidated (blank/control/
        // unbounded prose rode into records and converter docs).
        for s in &self.steps {
            let d = &s.description;
            if d.trim().is_empty()
                || d.chars().count() > 4096
                || d.chars().any(|c| {
                    is_invisible(c)
                        && !matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}' | '\n' | '\t')
                })
            {
                return Err(WorkflowError::InvalidId(bounded(&s.id)));
            }
        }

        // Step ids must be unique.
        let mut seen_ids = std::collections::HashSet::with_capacity(self.steps.len());
        for step in &self.steps {
            if !seen_ids.insert(step.id.as_str()) {
                return Err(WorkflowError::DuplicateStepId {
                    workflow: bounded(&self.id),
                    step_id: bounded(&step.id),
                });
            }
        }

        // Single scan enforcing verification binding by name:
        // `pending_proposal` — the proposal awaiting its own check;
        // `stacked_proposals` — a proposal arrived while another was pending.
        let mut pending_proposal: Option<&WorkflowStep> = None;
        let mut stacked_proposals = false;
        let mut verification_obligations: Vec<VerificationObligation> = Vec::new();
        for step in &self.steps {
            match step.kind {
                StepKind::ModelProposal => {
                    if step.verifies.is_some() {
                        return Err(WorkflowError::InvalidVerificationTarget {
                            workflow: bounded(&self.id),
                            step_id: bounded(&step.id),
                            target: bounded(step.verifies.as_deref().unwrap_or_default()),
                        });
                    }
                    if pending_proposal.is_some() {
                        stacked_proposals = true;
                    }
                    pending_proposal = Some(step);
                }
                StepKind::VerificationCheck => {
                    let target = match &step.verifies {
                        Some(target) => target,
                        None => {
                            return Err(WorkflowError::MissingVerificationTarget {
                                workflow: bounded(&self.id),
                                step_id: bounded(&step.id),
                            })
                        }
                    };
                    match pending_proposal {
                        Some(proposal) if proposal.id == *target => {
                            verification_obligations.push(VerificationObligation {
                                proposal_step_id: proposal.id.clone(),
                                check_step_id: bounded(&step.id),
                            });
                            pending_proposal = None;
                        }
                        _ => {
                            return Err(WorkflowError::InvalidVerificationTarget {
                                workflow: bounded(&self.id),
                                step_id: bounded(&step.id),
                                target: bounded(target),
                            })
                        }
                    }
                }
                StepKind::DeterministicOp => {
                    if step.verifies.is_some() {
                        return Err(WorkflowError::InvalidVerificationTarget {
                            workflow: bounded(&self.id),
                            step_id: bounded(&step.id),
                            target: bounded(step.verifies.as_deref().unwrap_or_default()),
                        });
                    }
                }
            }
        }
        if pending_proposal.is_some() {
            return Err(WorkflowError::UnverifiedModelProposal(bounded(&self.id)));
        }

        // 95/5 ratio with exact cross-multiplied integer comparison.
        let total = self.steps.len();
        let ai_steps = self
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::ModelProposal)
            .count();
        let effective_cap = policy.max_ai_bps;
        if (ai_steps as u64) * 10_000 > u64::from(effective_cap) * (total as u64) {
            // Reported value is the exact share rounded UP (ceiling), so the
            // error never displays a bps at or below the cap it exceeded.
            let actual_bps = ((ai_steps as u64 * 10_000 + total as u64 - 1) / total as u64) as u32;
            return Err(WorkflowError::AiRatioExceeded {
                workflow: bounded(&self.id),
                ai_steps,
                total_steps: total,
                actual_bps,
                max_bps: effective_cap,
            });
        }

        if stacked_proposals {
            return Err(WorkflowError::UnverifiedModelProposal(bounded(&self.id)));
        }

        Ok(WorkflowValidationRecord {
            workflow_id: self.id.clone(),
            spec_digest: self.digest(),
            policy_id: policy.policy_id.clone(),
            policy_version: policy.version,
            policy_digest: policy.digest(),
            effective_cap_bps: effective_cap,
            ai_steps,
            total_steps: total,
            verification_obligations,
        })
    }

    // NOTE (Integration Wave 1, Lane D deletion D6): `aggregate_verdicts`
    // is DELETED. A fold over a bare verdict slice cannot detect omitted
    // verdicts (Lane A charge 6d / Lane C invariant 6), so the API itself
    // was the defect. Verdict aggregation now happens only inside
    // `luci2ota_core::gate::Gate::complete`, keyed by the closed
    // obligation set this validation emits — omission is inexpressible
    // there.
}

/// Pure-data Persona Profile (read-only behavioral lens; NEVER bypasses Layer 3 policy).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PersonaProfileRaw")]
pub struct PersonaProfile {
    pub id: String,
    pub display_name: String,
    pub domain_lens: String,
    pub tone: String,
    /// Higher values require stricter citation density (0..=100).
    pub skepticism: u8,
    pub allowed_capabilities: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PersonaProfileRaw {
    id: String,
    display_name: String,
    domain_lens: String,
    tone: String,
    skepticism: u8,
    allowed_capabilities: Vec<String>,
}

impl TryFrom<PersonaProfileRaw> for PersonaProfile {
    type Error = String;
    fn try_from(r: PersonaProfileRaw) -> Result<Self, String> {
        let p = PersonaProfile {
            id: r.id,
            display_name: r.display_name,
            domain_lens: r.domain_lens,
            tone: r.tone,
            skepticism: r.skepticism,
            allowed_capabilities: r.allowed_capabilities,
        };
        p.validate().map_err(|e| e.to_string())?;
        Ok(p)
    }
}

impl PersonaProfile {
    /// Wave125: persona profiles had no validation at all — skepticism
    /// beyond the documented 0..=100, blank/padded identity, and
    /// duplicate/blank capabilities were accepted verbatim.
    pub fn validate(&self) -> Result<(), WorkflowError> {
        let bad = |s: &str| WorkflowError::InvalidId(bounded(s));
        if self.skepticism > 100 {
            return Err(bad(&self.id));
        }
        for s in [&self.id, &self.display_name, &self.domain_lens, &self.tone] {
            if s.trim().is_empty()
                || s.trim() != s.as_str()
                || s.len() > 4096
                || s.chars()
                    .any(|c| is_invisible(c) && !matches!(c, '\u{200c}' | '\u{200d}' | '\u{fe0f}'))
            {
                return Err(bad(s));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for cap in &self.allowed_capabilities {
            if cap.trim().is_empty()
                || cap.trim() != cap.as_str()
                || cap.len() > 256
                || cap.chars().any(is_invisible)
                || !seen.insert(cap.as_str())
            {
                return Err(bad(cap));
            }
        }
        Ok(())
    }
}
