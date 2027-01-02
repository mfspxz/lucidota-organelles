//! Layer 3: Default-Deny Capability Policy, Scoped Auth Lease Broker,
//! and the Mutation Approval hook into the core gate.
//!
//! Zero OS syscalls — compiles identically to native Linux/Android and WASM/WASMI.
//!
//! Integration Wave 1 (Lane D deletions D1/D2): this layer's own
//! unauthenticated `VerificationReceipt` struct and its `MutationGate`
//! fold are DELETED. Layer 3 no longer holds verdict authority: a
//! mutation is approved only by presenting a lifecycle state whose
//! `Done` was minted by `luci2ota_core::gate::Gate::complete` and whose
//! proof re-verifies at approval time ([`approve_mutation`]).

/// Membrane adapter (feature `membrane`): registry-row wiring over this library.
#[cfg(feature = "membrane")]
pub mod organelle;
use luci2ota_core::{
    ContentDigest, Gate, LifecycleState, ObligationSet, PrincipalKind, TernaryVerdict,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

/// Fixed allowlisted MCP tool operations exposed to delegated agents and external clients.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AllowlistedMcpTool {
    DropEvidence,
    SearchPartition,
    LookupEntity,
    WorkflowStatus,
    QueueForOperator,
    VerifyReceipt,
    DocsLookup,
    GraphAnalyze,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PolicyError {
    #[error("forbidden privilege on `{subject}`: {reason}")]
    ForbiddenPrivilege { subject: String, reason: String },
    #[error("lease `{0}` expired or revoked")]
    InvalidLease(String),
    #[error("lease `{lease_id}` does not authorize scope `{scope}`")]
    ScopeDenied { lease_id: String, scope: String },
    #[error("mutation gate denied `{target}`: verdict is {verdict} (PROVEN required)")]
    MutationDenied {
        target: String,
        verdict: TernaryVerdict,
    },
}

/// Zero-trust, deny-by-default capability policy for any principal or runtime module.
///
/// `DefaultDenyPolicy::default()` grants ZERO permissions. Hard security invariants
/// (no operator private key access, no raw credentials, no raw shell, no Cold CAS
/// mutation) fail closed in `validate()`.
/// Wave157: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) leaked through error echoes / identity checks;
/// truncation is marked with U+2026.
pub(crate) fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
            | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
pub(crate) fn echo(s: &str) -> String {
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
pub(crate) fn canonical_id(v: &str) -> bool {
    // Wave88: control chars beyond NUL (newline/ESC/DEL) were accepted
    // in subjects, partitions, lease subjects and scopes. Wave122:
    // bidi/invisible lookalikes are distinct identities too.
    !v.is_empty() && v.trim() == v && !v.chars().any(invisible) && v.len() <= 256
}
fn de_unique_partitions<'de, D>(d: D) -> Result<BTreeSet<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    // Wave88: duplicate entries were silently deduped by BTreeSet.
    // Wave122: cap before collecting the set; validate()'s 1024
    // cap only ran after the whole Vec was materialized.
    let v = Vec::<String>::deserialize(d)?;
    if v.len() > 1024 {
        return Err(serde::de::Error::custom(
            "readable_partitions exceeds 1024 entries",
        ));
    }
    let set: BTreeSet<String> = v.iter().cloned().collect();
    if set.len() != v.len() {
        return Err(serde::de::Error::custom(
            "duplicate readable_partitions entry",
        ));
    }
    Ok(set)
}
fn de_unique_tools<'de, D>(d: D) -> Result<BTreeSet<AllowlistedMcpTool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let v = Vec::<AllowlistedMcpTool>::deserialize(d)?;
    // Wave122: only 8 tool variants exist; more entries are
    // necessarily duplicates/invalid and are refused at the cap
    // rather than materialized whole.
    if v.len() > 8 {
        return Err(serde::de::Error::custom(
            "allowlisted_tools exceeds 8 entries",
        ));
    }
    let set: BTreeSet<AllowlistedMcpTool> = v.iter().copied().collect();
    if set.len() != v.len() {
        return Err(serde::de::Error::custom(
            "duplicate allowlisted_tools entry",
        ));
    }
    Ok(set)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DefaultDenyPolicy {
    pub subject: String,
    pub principal: PrincipalKind,
    pub allow_raw_shell: bool,
    pub allow_raw_credentials: bool,
    pub allow_operator_key_access: bool,
    pub allow_cas_mutation: bool,
    pub allow_network_egress: bool,
    #[serde(deserialize_with = "de_unique_partitions")]
    pub readable_partitions: BTreeSet<String>,
    #[serde(deserialize_with = "de_unique_tools")]
    pub allowlisted_tools: BTreeSet<AllowlistedMcpTool>,
    /// Deterministic WASMI instruction fuel budget per invocation (0 = execution denied).
    pub wasmi_fuel_limit: u64,
}

impl Default for DefaultDenyPolicy {
    fn default() -> Self {
        Self::deny_all("unassigned-agent", PrincipalKind::DelegatedAgent)
    }
}

impl DefaultDenyPolicy {
    pub fn deny_all(subject: impl Into<String>, principal: PrincipalKind) -> Self {
        Self {
            subject: subject.into(),
            principal,
            allow_raw_shell: false,
            allow_raw_credentials: false,
            allow_operator_key_access: false,
            allow_cas_mutation: false,
            allow_network_egress: false,
            readable_partitions: BTreeSet::new(),
            allowlisted_tools: BTreeSet::new(),
            wasmi_fuel_limit: 0,
        }
    }

    /// Fail-closed policy invariant verification.
    pub fn validate(&self) -> Result<(), PolicyError> {
        // Wave56: canonical identities — empty/padded/NUL subjects and
        // partitions (incl. a "*" wildcard partition) validated fine.
        let canonical = canonical_id;
        if self.readable_partitions.len() > 1024 {
            return Err(PolicyError::ForbiddenPrivilege {
                subject: echo(&self.subject),
                reason: "readable_partitions exceeds 1024 entries".into(),
            });
        }
        if !canonical(&self.subject) {
            return Err(PolicyError::ForbiddenPrivilege {
                subject: echo(&self.subject),
                reason:
                    "subject must be a non-empty canonical identity (<=256 bytes, unpadded, invisible-free)"
                        .into(),
            });
        }
        for partition in &self.readable_partitions {
            if !canonical(partition) || partition == "*" {
                return Err(PolicyError::ForbiddenPrivilege {
                    subject: echo(&self.subject),
                    reason: format!(
                        "readable partition {:?} is not a canonical partition name",
                        echo(partition)
                    ),
                });
            }
        }
        // Wave56: unbounded fuel defeats fuel metering.
        if self.wasmi_fuel_limit > 1_000_000_000_000 {
            return Err(PolicyError::ForbiddenPrivilege {
                subject: echo(&self.subject),
                reason: "wasmi_fuel_limit exceeds the metering cap".into(),
            });
        }
        if self.allow_cas_mutation {
            return Err(PolicyError::ForbiddenPrivilege {
                subject: echo(&self.subject),
                reason: "Cold CAS is strictly immutable".into(),
            });
        }
        if self.allow_raw_credentials {
            return Err(PolicyError::ForbiddenPrivilege {
                subject: echo(&self.subject),
                reason: "Principals must use scoped CapabilityLease tokens, never raw credentials"
                    .into(),
            });
        }
        if self.allow_raw_shell {
            return Err(PolicyError::ForbiddenPrivilege {
                subject: echo(&self.subject),
                reason: "Direct shell access is denied; expose allowlisted MCP tools or fuel-metered WASMI plugins".into(),
            });
        }
        // Wave56: operator key access is operator-only; a system
        // service is not the operator either.
        if self.principal != PrincipalKind::Operator && self.allow_operator_key_access {
            return Err(PolicyError::ForbiddenPrivilege {
                subject: echo(&self.subject),
                reason: "Only the operator principal may hold Operator signing keys".into(),
            });
        }
        Ok(())
    }

    pub fn permits_tool(&self, tool: AllowlistedMcpTool) -> bool {
        // Wave56: fail closed — a policy carrying a forbidden
        // privilege permits nothing even if validate() was skipped.
        self.validate().is_ok() && self.allowlisted_tools.contains(&tool)
    }

    pub fn permits_partition(&self, partition: &str) -> bool {
        self.validate().is_ok() && self.readable_partitions.contains(partition)
    }
}

/// Short-lived, domain-scoped capability lease issued by the Auth Broker.
/// Callers present this lease instead of raw API keys or passwords.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityLease {
    pub lease_id: String,
    pub subject: String,
    pub scope: String,
    pub expires_at_ms: u64,
    pub mac: ContentDigest,
}

/// Deterministic surrogate Auth Broker minting & verifying short-lived capability leases.
#[derive(Debug, Clone)]
pub struct CapabilityLeaseBroker {
    broker_secret: [u8; 32],
    revoked: BTreeSet<String>,
    counter: u64,
}

impl CapabilityLeaseBroker {
    pub fn new(broker_secret: [u8; 32]) -> Self {
        Self {
            broker_secret,
            revoked: BTreeSet::new(),
            counter: 0,
        }
    }

    pub fn issue(
        &mut self,
        subject: impl Into<String>,
        scope: impl Into<String>,
        now_ms: u64,
        ttl_ms: u64,
    ) -> CapabilityLease {
        self.counter = self.counter.saturating_add(1);
        let lease_id = format!("lease-{:08}", self.counter);
        let subject = subject.into();
        let scope = scope.into();
        // Wave56: leases are short-lived; clamp TTL to 24h so an
        // unbounded ttl_ms cannot mint a never-expiring lease.
        let expires_at_ms = now_ms.saturating_add(ttl_ms.min(86_400_000));
        let mac = self.compute_mac(&lease_id, &subject, &scope, expires_at_ms);
        CapabilityLease {
            lease_id,
            subject,
            scope,
            expires_at_ms,
            mac,
        }
    }

    pub fn revoke(&mut self, lease_id: &str) {
        // Wave56: a padded id silently revoked nothing; trim so
        // revocation fails closed.
        // Wave157: invisible padding likewise revoked nothing, and
        // arbitrary oversized ids grew the revoked set unboundedly
        // (a canonical lease id is <=256 bytes, so an oversized id
        // can never match and is not stored).
        let normalized: String = lease_id
            .trim_matches(|c: char| c.is_whitespace() || invisible(c))
            .to_string();
        if normalized.len() <= 256 {
            self.revoked.insert(normalized);
        }
    }

    pub fn verify(
        &self,
        lease: &CapabilityLease,
        required_scope: &str,
        now_ms: u64,
    ) -> Result<(), PolicyError> {
        // Wave56: padded identities are non-canonical and refused,
        // even on a broker-minted lease.
        let canonical = canonical_id;
        if !canonical(&lease.subject)
            || !canonical(&lease.scope)
            || !canonical(&lease.lease_id)
            || !canonical(required_scope)
            || self.revoked.contains(&lease.lease_id)
            || now_ms >= lease.expires_at_ms
        {
            return Err(PolicyError::InvalidLease(echo(&lease.lease_id)));
        }
        let expected = self.compute_mac(
            &lease.lease_id,
            &lease.subject,
            &lease.scope,
            lease.expires_at_ms,
        );
        if !expected.ct_eq(&lease.mac) {
            return Err(PolicyError::InvalidLease(echo(&lease.lease_id)));
        }
        if lease.scope != required_scope {
            return Err(PolicyError::ScopeDenied {
                lease_id: echo(&lease.lease_id),
                scope: echo(required_scope),
            });
        }
        Ok(())
    }

    fn compute_mac(
        &self,
        lease_id: &str,
        subject: &str,
        scope: &str,
        expires_at_ms: u64,
    ) -> ContentDigest {
        let exp = expires_at_ms.to_le_bytes();
        ContentDigest::keyed_mac(
            &self.broker_secret,
            "luci2ota.lease.v2",
            &[
                lease_id.as_bytes(),
                subject.as_bytes(),
                scope.as_bytes(),
                &exp,
            ],
        )
    }
}

/// Approve a state mutation for the workflow whose lifecycle is
/// `state`. Approval requires verified success, re-verified NOW
/// against authority the APPROVER supplies: the caller passes the
/// obligation set the completion was supposed to satisfy — built
/// from the approver's own authority, never parsed out of the
/// artifact — and the state's proof must pass
/// `Gate::verify_done_against`: the full discharge checks
/// (authentication, bindings, authorised verifiers, required
/// procedures, closed-set completeness, checker re-derivation)
/// re-run against that set. `ConcludedUnverified`, in-flight, and
/// unassigned states are denied, as is any `Done` whose proof does
/// not discharge the supplied set — including a `Done` fabricated in
/// storage: a deserialized artifact is data, its self-consistency is
/// not discharge, and only a proof that `Gate::complete` could have
/// minted against THIS set approves. Layer 3 folds nothing and
/// trusts no receipt struct of its own — there is none left.
///
/// Integration Wave 3 (RA-01): approval inherited `verify_done`'s
/// re-verification (bindings + recomputed fold), so the transplant
/// fabrications were denied here too.
///
/// Integration Wave 4 (R2-01/R2-02): approval previously consulted
/// the set-free `Gate::verify_done` — this function's only
/// production caller was wired to the one belief form that cannot
/// check WHO was authorised to attest. A registered DelegatedAgent's
/// fresh self-issued fabrication (own receipt, invented policy and
/// obligations, workflow that never ran) was approved, as was an
/// authority-blind re-derivation over a genuine digest. Approval
/// now has no set-free path: no set, no approval.
pub fn approve_mutation(
    state: &LifecycleState,
    gate: &Gate,
    obligations: &ObligationSet,
) -> Result<TernaryVerdict, PolicyError> {
    match state {
        LifecycleState::Done { workflow_id, .. } => {
            match gate.verify_done_against(state, obligations) {
                Ok(()) => Ok(TernaryVerdict::Proven),
                Err(_) => Err(PolicyError::MutationDenied {
                    target: echo(workflow_id),
                    verdict: TernaryVerdict::Unknown,
                }),
            }
        }
        LifecycleState::ConcludedUnverified { workflow_id, .. } => {
            // Wave122: this arm cloned the target whole while the
            // Done/other arms bounded it.
            Err(PolicyError::MutationDenied {
                target: echo(workflow_id),
                verdict: TernaryVerdict::Unknown,
            })
        }
        other => Err(PolicyError::MutationDenied {
            target: echo(&format!("{other:?}")),
            verdict: TernaryVerdict::Unknown,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_deny_policy_rejects_all_forbidden_privileges() {
        let p = DefaultDenyPolicy::default();
        assert!(p.validate().is_ok());
        assert!(!p.permits_tool(AllowlistedMcpTool::DropEvidence));

        let bad = DefaultDenyPolicy {
            allow_operator_key_access: true,
            ..Default::default()
        };
        assert!(matches!(
            bad.validate(),
            Err(PolicyError::ForbiddenPrivilege { .. })
        ));

        let bad2 = DefaultDenyPolicy {
            allow_raw_credentials: true,
            ..Default::default()
        };
        assert!(matches!(
            bad2.validate(),
            Err(PolicyError::ForbiddenPrivilege { .. })
        ));

        let bad3 = DefaultDenyPolicy {
            allow_raw_shell: true,
            ..Default::default()
        };
        assert!(matches!(
            bad3.validate(),
            Err(PolicyError::ForbiddenPrivilege { .. })
        ));

        let mut bad4 = DefaultDenyPolicy::deny_all("op", PrincipalKind::Operator);
        bad4.allow_cas_mutation = true;
        assert!(matches!(
            bad4.validate(),
            Err(PolicyError::ForbiddenPrivilege { .. })
        ));
    }

    #[test]
    fn capability_lease_enforces_scope_expiry_tamper_and_revocation() {
        let mut broker = CapabilityLeaseBroker::new([42u8; 32]);
        let lease = broker.issue("agent-1", "read:matter-19", 1000, 500);
        assert!(broker.verify(&lease, "read:matter-19", 1200).is_ok());
        assert!(matches!(
            broker.verify(&lease, "write:matter-19", 1200),
            Err(PolicyError::ScopeDenied { .. })
        ));
        assert!(matches!(
            broker.verify(&lease, "read:matter-19", 1600),
            Err(PolicyError::InvalidLease(_))
        ));

        let mut forged = lease.clone();
        forged.scope = "write:all".into();
        assert!(matches!(
            broker.verify(&forged, "write:all", 1200),
            Err(PolicyError::InvalidLease(_))
        ));

        broker.revoke(&lease.lease_id);
        assert!(matches!(
            broker.verify(&lease, "read:matter-19", 1200),
            Err(PolicyError::InvalidLease(_))
        ));

        // Regression test (ADV-L3-01): embedded NUL bytes must never allow
        // moving bytes between subject and scope across length-prefixed MAC.
        let nul_legit = broker.issue("agent\0write:all", "x", 1000, 5000);
        let mut nul_forged = nul_legit.clone();
        nul_forged.subject = "agent".into();
        nul_forged.scope = "write:all\0x".into();
        assert!(matches!(
            broker.verify(&nul_forged, "write:all\0x", 1200),
            Err(PolicyError::InvalidLease(_))
        ));
    }

    #[test]
    fn mutation_approval_requires_a_gate_minted_done() {
        use ed25519_dalek::SigningKey;
        use luci2ota_core::{
            CheckerClass, DeviceId, EvidenceId, KeyRegistry, ObligationSet, ReceiptClaim,
            ReceiptIssuer, ReceiptWire, ReplaySet, SealedPolicy, SealedReceipt, WorkflowPolicy,
            COMPLETION_CLAIM,
        };

        // LB-05 VERBATIM REGRESSION: the original attack minted this
        // exact receipt as a plain struct (check "unit-tests", target
        // "pr-1", verdict Proven, evidence [op:1], detail "17/17 pass")
        // and MutationGate::evaluate approved the mutation. The struct
        // type is deleted; the same content arriving on the wire —
        // unsigned, signer "op" unregistered — fails verification, and
        // there is no layer-3 fold left to approve anything.
        let lb05 = ReceiptClaim {
            obligation_id: "completion".into(),
            check_name: "unit-tests".into(),
            claim: COMPLETION_CLAIM.into(),
            target: "pr-1".into(),
            verdict: TernaryVerdict::Proven,
            evidence_ids: vec![EvidenceId::new(DeviceId::new("op"), 1)],
            evidence_digests: vec![],
            input_digest: ContentDigest::hash_bytes(b"in"),
            output_digest: ContentDigest::hash_bytes(b"out"),
            verifier_id: "op".into(),
            verifier_version: "minted/0".into(),
            policy_id: "policy".into(),
            policy_version: 1,
            policy_digest: WorkflowPolicy::default().digest(),
            execution_id: "exec-1".into(),
            resolves: None,
            detail: "17/17 pass".into(),
        };
        let wire = ReceiptWire {
            payload_type: "application/vnd.in-toto+json".into(),
            payload: String::from_utf8(lb05.statement_bytes().unwrap()).unwrap(),
            signer_id: "op".into(),
            signature_hex: String::new(),
        };
        let mut registry = KeyRegistry::new();
        assert!(SealedReceipt::verify_wire(&wire, &registry).is_err());

        // Build a real gate with a pinned verifier and complete pr-1
        // honestly; only that Done approves the mutation.
        let verifier_key = SigningKey::from_bytes(&[7u8; 32]);
        let governor_key = SigningKey::from_bytes(&[1u8; 32]);
        registry
            .register(
                DeviceId::new("verifier-1"),
                verifier_key.verifying_key(),
                PrincipalKind::SystemService,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("governor"),
                governor_key.verifying_key(),
                PrincipalKind::Operator,
            )
            .unwrap();
        let gate = Gate::new(registry);
        let policy = WorkflowPolicy::default();
        // M-6A: the obligation set binds the ADMITTED policy token.
        let mut sealed = SealedPolicy::new(policy.clone(), "governor");
        sealed.sign(&governor_key).unwrap();
        let admitted = gate.admit_policy(&sealed).unwrap();
        let obligations = ObligationSet::single(
            "pr-1",
            "exec-1",
            ContentDigest::hash_bytes(b"in"),
            ContentDigest::hash_bytes(b"out"),
            &admitted,
            "completion",
            "unit-tests",
            std::collections::BTreeSet::from(["verifier-1".to_string()]),
            CheckerClass::Attested,
        );
        let mut receipt_claim = lb05.clone();
        receipt_claim.verifier_id = String::new();
        receipt_claim.policy_id = policy.policy_id.clone();
        receipt_claim.policy_version = policy.version;
        receipt_claim.policy_digest = policy.digest();
        let receipt =
            ReceiptIssuer::new(DeviceId::new("verifier-1"), verifier_key, "verifier/1.0.0")
                .issue(receipt_claim)
                .unwrap();
        let in_flight = LifecycleState::InFlight {
            workflow_id: "pr-1".into(),
            execution_id: "exec-1".into(),
        };
        // In-flight is not approval.
        assert!(approve_mutation(&in_flight, &gate, &obligations).is_err());
        let done = gate
            .complete(
                in_flight,
                &obligations,
                "verified",
                vec![receipt],
                &mut ReplaySet::new(),
            )
            .unwrap();
        assert_eq!(
            approve_mutation(&done, &gate, &obligations).unwrap(),
            TernaryVerdict::Proven
        );

        // ConcludedUnverified is honest non-success: denied.
        let unverified = LifecycleState::ConcludedUnverified {
            workflow_id: "pr-1".into(),
            note: "ran, unverified".into(),
        };
        assert!(matches!(
            approve_mutation(&unverified, &gate, &obligations),
            Err(PolicyError::MutationDenied { .. })
        ));

        // A Done whose proof was tampered with in storage: denied.
        let mut value: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&done).unwrap()).unwrap();
        value["proof"]["receipts"][0]["signature_hex"] = serde_json::Value::String("00".repeat(64));
        let tampered: LifecycleState = serde_json::from_value(value).unwrap();
        assert!(matches!(
            approve_mutation(&tampered, &gate, &obligations),
            Err(PolicyError::MutationDenied { .. })
        ));

        // DS-06 (kept from the deleted test): even Operator policy
        // forbids allow_raw_shell and allow_raw_credentials.
        let mut op_shell = DefaultDenyPolicy::deny_all("op", PrincipalKind::Operator);
        op_shell.allow_raw_shell = true;
        assert!(op_shell.validate().is_err());
    }

    /// RA-01 (Integration Wave 3): layer-3 approval inherits the
    /// repaired belief path. Pre-wave-3, `verify_done` authenticated
    /// signatures and trusted the stored combined verdict, so a Done
    /// fabricated in storage — genuine receipts transplanted, stored
    /// verdict claiming Proven — was APPROVED here. Both fabrication
    /// arms (genuine Disproven receipt; genuine non-completion-claim
    /// receipt) must now be denied, and the honest Done must still
    /// approve.
    #[test]
    fn ra01_transplanted_done_does_not_approve_mutation() {
        use ed25519_dalek::SigningKey;
        use luci2ota_core::{
            CheckerClass, DeviceId, EvidenceId, KeyRegistry, ObligationSet, ReceiptClaim,
            ReceiptIssuer, ReplaySet, SealedPolicy, WorkflowPolicy, COMPLETION_CLAIM,
        };

        let verifier_key = SigningKey::from_bytes(&[7u8; 32]);
        let governor_key = SigningKey::from_bytes(&[1u8; 32]);
        let mut registry = KeyRegistry::new();
        registry
            .register(
                DeviceId::new("verifier-1"),
                verifier_key.verifying_key(),
                PrincipalKind::SystemService,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("governor"),
                governor_key.verifying_key(),
                PrincipalKind::Operator,
            )
            .unwrap();
        let gate = Gate::new(registry);
        let policy = WorkflowPolicy::default();
        let mut sealed = SealedPolicy::new(policy.clone(), "governor");
        sealed.sign(&governor_key).unwrap();
        let admitted = gate.admit_policy(&sealed).unwrap();
        let input = ContentDigest::hash_bytes(b"in");
        let output = ContentDigest::hash_bytes(b"out");
        let obligations = ObligationSet::single(
            "pr-1",
            "exec-1",
            input,
            output,
            &admitted,
            "completion",
            "unit-tests",
            std::collections::BTreeSet::from(["verifier-1".to_string()]),
            CheckerClass::Attested,
        );
        let issue = |verdict: TernaryVerdict, claim_text: &str, detail: &str| {
            ReceiptIssuer::new(
                DeviceId::new("verifier-1"),
                verifier_key.clone(),
                "verifier/1.0.0",
            )
            .issue(ReceiptClaim {
                obligation_id: "completion".into(),
                check_name: "unit-tests".into(),
                claim: claim_text.into(),
                target: "pr-1".into(),
                verdict,
                evidence_ids: vec![EvidenceId::new(DeviceId::new("op"), 1)],
                evidence_digests: vec![],
                input_digest: input,
                output_digest: output,
                verifier_id: String::new(),
                verifier_version: String::new(),
                policy_id: policy.policy_id.clone(),
                policy_version: policy.version,
                policy_digest: policy.digest(),
                execution_id: "exec-1".into(),
                resolves: None,
                detail: detail.into(),
            })
            .unwrap()
        };
        let done = gate
            .complete(
                LifecycleState::InFlight {
                    workflow_id: "pr-1".into(),
                    execution_id: "exec-1".into(),
                },
                &obligations,
                "verified",
                vec![issue(TernaryVerdict::Proven, COMPLETION_CLAIM, "ok")],
                &mut ReplaySet::new(),
            )
            .unwrap();
        // Honest control approves.
        assert_eq!(
            approve_mutation(&done, &gate, &obligations).unwrap(),
            TernaryVerdict::Proven
        );

        // Fabrications: swap the proof's receipt in the serialized
        // Done; the stored combined verdict keeps claiming Proven.
        let fabricate = |receipt: luci2ota_core::SealedReceipt| -> LifecycleState {
            let mut value: serde_json::Value =
                serde_json::from_str(&serde_json::to_string(&done).unwrap()).unwrap();
            value["proof"]["receipts"] = serde_json::to_value(vec![receipt]).unwrap();
            serde_json::from_value(value).unwrap()
        };
        // Arm 1: genuine Disproven receipt.
        let arm1 = fabricate(issue(
            TernaryVerdict::Disproven,
            COMPLETION_CLAIM,
            "actually refuted",
        ));
        assert!(
            matches!(
                approve_mutation(&arm1, &gate, &obligations),
                Err(PolicyError::MutationDenied { .. })
            ),
            "RA-01 arm 1: transplanted Disproven must not approve a mutation"
        );
        // Arm 2: genuine receipt attesting a non-completion claim.
        let arm2 = fabricate(issue(
            TernaryVerdict::Proven,
            "quarterly-report-filed",
            "the report exists",
        ));
        assert!(
            matches!(
                approve_mutation(&arm2, &gate, &obligations),
                Err(PolicyError::MutationDenied { .. })
            ),
            "RA-01 arm 2: transplanted non-completion claim must not approve a mutation"
        );
    }

    /// R2-01 (Integration Wave 4): a FRESH fabrication — a registered
    /// DelegatedAgent issuing its OWN Proven receipt for a workflow
    /// that never ran, under a policy and obligations of its own
    /// invention — was APPROVED pre-wave-4, because approval consulted
    /// the set-free `Gate::verify_done`, which cannot check authorised
    /// verifiers. Approval now runs `verify_done_against` against the
    /// set the APPROVER supplies: the fabrication is denied, and an
    /// honest Done discharging that same set still approves.
    #[test]
    fn r201_fresh_fabrication_does_not_approve_mutation() {
        use ed25519_dalek::SigningKey;
        use luci2ota_core::{
            DeviceId, EvidenceId, KeyRegistry, Obligation, ObligationSet, ReceiptClaim,
            ReceiptIssuer, ReplaySet, SealedPolicy, WorkflowPolicy, COMPLETION_CLAIM,
        };

        let governor_key = SigningKey::from_bytes(&[1u8; 32]);
        let verifier_key = SigningKey::from_bytes(&[7u8; 32]);
        let attacker_key = SigningKey::from_bytes(&[9u8; 32]);
        let mut registry = KeyRegistry::new();
        registry
            .register(
                DeviceId::new("governor"),
                governor_key.verifying_key(),
                PrincipalKind::Operator,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("verifier-1"),
                verifier_key.verifying_key(),
                PrincipalKind::SystemService,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("attacker"),
                attacker_key.verifying_key(),
                PrincipalKind::DelegatedAgent,
            )
            .unwrap();
        let gate = Gate::new(registry);

        let policy = WorkflowPolicy::default();
        let mut sealed = SealedPolicy::new(policy.clone(), "governor");
        sealed.sign(&governor_key).unwrap();
        let admitted = gate.admit_policy(&sealed).unwrap();
        let input = ContentDigest::hash_bytes(b"in");
        let output = ContentDigest::hash_bytes(b"out");
        // The approver's set, from the approver's own authority.
        let obligations = ObligationSet::new(
            "wf-never",
            "exec-never",
            input.clone(),
            output.clone(),
            &admitted,
            vec![Obligation::attested(
                "obl-a",
                "check-a",
                BTreeSet::from(["verifier-1".to_string()]),
            )],
        );

        // The fabrication: attacker's own key, invented policy,
        // invented obligation, unregistered procedure, workflow that
        // never ran. No gate completion ever occurred.
        let atk_policy = WorkflowPolicy::new("attacker-policy", 1, 10_000);
        let forged = ReceiptIssuer::new(DeviceId::new("attacker"), attacker_key, "verifier/1.0.0")
            .issue(ReceiptClaim {
                obligation_id: "completion".into(),
                check_name: "attest-anything".into(),
                claim: COMPLETION_CLAIM.into(),
                target: "wf-never".into(),
                verdict: TernaryVerdict::Proven,
                evidence_ids: vec![EvidenceId::new(DeviceId::new("op"), 1)],
                evidence_digests: vec![],
                input_digest: input.clone(),
                output_digest: output.clone(),
                verifier_id: String::new(),
                verifier_version: String::new(),
                policy_id: atk_policy.policy_id.clone(),
                policy_version: atk_policy.version,
                policy_digest: atk_policy.digest(),
                execution_id: "exec-never".into(),
                resolves: None,
                detail: "self-certified".into(),
            })
            .unwrap();
        let crafted: LifecycleState = serde_json::from_value(serde_json::json!({
            "state": "done",
            "workflow_id": "wf-never",
            "completion_note": "verified",
            "proof": {
                "receipts": [serde_json::to_value(&forged).unwrap()],
                "combined": { "verdict": "proven" }
            }
        }))
        .unwrap();

        assert!(
            matches!(
                approve_mutation(&crafted, &gate, &obligations),
                Err(PolicyError::MutationDenied { .. })
            ),
            "R2-01: a fresh self-issued fabrication must not approve a mutation"
        );

        // Legitimate flow intact: an honest Done discharging the
        // supplied set approves.
        let honest =
            ReceiptIssuer::new(DeviceId::new("verifier-1"), verifier_key, "verifier/1.0.0")
                .issue(ReceiptClaim {
                    obligation_id: "obl-a".into(),
                    check_name: "check-a".into(),
                    claim: COMPLETION_CLAIM.into(),
                    target: "wf-never".into(),
                    verdict: TernaryVerdict::Proven,
                    evidence_ids: vec![EvidenceId::new(DeviceId::new("op"), 1)],
                    evidence_digests: vec![],
                    input_digest: input,
                    output_digest: output,
                    verifier_id: String::new(),
                    verifier_version: String::new(),
                    policy_id: policy.policy_id.clone(),
                    policy_version: policy.version,
                    policy_digest: policy.digest(),
                    execution_id: "exec-never".into(),
                    resolves: None,
                    detail: "honest discharge".into(),
                })
                .unwrap();
        let done = gate
            .complete(
                LifecycleState::InFlight {
                    workflow_id: "wf-never".into(),
                    execution_id: "exec-never".into(),
                },
                &obligations,
                "verified",
                vec![honest],
                &mut ReplaySet::new(),
            )
            .unwrap();
        assert_eq!(
            approve_mutation(&done, &gate, &obligations).unwrap(),
            TernaryVerdict::Proven
        );
    }

    /// R2-02 (Integration Wave 4): the authority-blind re-derivation
    /// arm. An honest digest checker is registered; the attacker's
    /// receipt names the checked procedure and binds the GENUINE
    /// digest, so re-derivation itself passes — but the signer is not
    /// the authorised verifier for the obligation, and approval
    /// against the approver's set denies on authorisation.
    #[test]
    fn r202_authority_blind_rederivation_does_not_approve_mutation() {
        use ed25519_dalek::SigningKey;
        use luci2ota_core::{
            DeviceId, EvidenceId, KeyRegistry, Obligation, ObligationSet, ReceiptClaim,
            ReceiptIssuer, ReplaySet, SealedPolicy, WorkflowPolicy, COMPLETION_CLAIM,
        };

        let governor_key = SigningKey::from_bytes(&[1u8; 32]);
        let verifier_key = SigningKey::from_bytes(&[7u8; 32]);
        let attacker_key = SigningKey::from_bytes(&[9u8; 32]);
        let mut registry = KeyRegistry::new();
        registry
            .register(
                DeviceId::new("governor"),
                governor_key.verifying_key(),
                PrincipalKind::Operator,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("verifier-1"),
                verifier_key.verifying_key(),
                PrincipalKind::SystemService,
            )
            .unwrap();
        registry
            .register(
                DeviceId::new("attacker"),
                attacker_key.verifying_key(),
                PrincipalKind::DelegatedAgent,
            )
            .unwrap();
        let mut gate = Gate::new(registry);
        let transcript = ContentDigest::hash_bytes(b"the genuine transcript");
        gate.register_checker(
            "check-a",
            Box::new(move |c: &ReceiptClaim| {
                if c.evidence_digests == [transcript] {
                    TernaryVerdict::Proven
                } else {
                    TernaryVerdict::Unknown
                }
            }),
        )
        .unwrap();

        // The approver's set binds the SAME policy the attacker's
        // receipt cites (admitted through the governor), so no
        // binding mismatch can fire first: the denial below is the
        // authorisation check itself.
        let atk_policy = WorkflowPolicy::new("attacker-policy", 1, 10_000);
        let mut sealed = SealedPolicy::new(atk_policy.clone(), "governor");
        sealed.sign(&governor_key).unwrap();
        let admitted = gate.admit_policy(&sealed).unwrap();
        let input = ContentDigest::hash_bytes(b"in");
        let output = ContentDigest::hash_bytes(b"out");
        let obligations = ObligationSet::new(
            "wf-never2",
            "exec-never2",
            input.clone(),
            output.clone(),
            &admitted,
            vec![Obligation::reproducible(
                "obl-invented",
                "check-a",
                BTreeSet::from(["verifier-1".to_string()]),
            )],
        );

        // Attacker receipt: right obligation, right procedure,
        // genuine digest, policy bound — wrong signer.
        let transcript2 = ContentDigest::hash_bytes(b"the genuine transcript");
        let forged = ReceiptIssuer::new(DeviceId::new("attacker"), attacker_key, "verifier/1.0.0")
            .issue(ReceiptClaim {
                obligation_id: "obl-invented".into(),
                check_name: "check-a".into(),
                claim: COMPLETION_CLAIM.into(),
                target: "wf-never2".into(),
                verdict: TernaryVerdict::Proven,
                evidence_ids: vec![EvidenceId::new(DeviceId::new("op"), 1)],
                evidence_digests: vec![transcript2],
                input_digest: input.clone(),
                output_digest: output.clone(),
                verifier_id: String::new(),
                verifier_version: String::new(),
                policy_id: atk_policy.policy_id.clone(),
                policy_version: atk_policy.version,
                policy_digest: atk_policy.digest(),
                execution_id: "exec-never2".into(),
                resolves: None,
                detail: "re-derivation passes; authority does not".into(),
            })
            .unwrap();
        let crafted: LifecycleState = serde_json::from_value(serde_json::json!({
            "state": "done",
            "workflow_id": "wf-never2",
            "completion_note": "verified",
            "proof": {
                "receipts": [serde_json::to_value(&forged).unwrap()],
                "combined": { "verdict": "proven" }
            }
        }))
        .unwrap();

        assert!(
            matches!(
                approve_mutation(&crafted, &gate, &obligations),
                Err(PolicyError::MutationDenied { .. })
            ),
            "R2-02: genuine-digest re-derivation by an unauthorised signer must not approve"
        );

        // Legitimate flow intact: the authorised verifier's identical
        // discharge approves.
        let transcript3 = ContentDigest::hash_bytes(b"the genuine transcript");
        let honest =
            ReceiptIssuer::new(DeviceId::new("verifier-1"), verifier_key, "verifier/1.0.0")
                .issue(ReceiptClaim {
                    obligation_id: "obl-invented".into(),
                    check_name: "check-a".into(),
                    claim: COMPLETION_CLAIM.into(),
                    target: "wf-never2".into(),
                    verdict: TernaryVerdict::Proven,
                    evidence_ids: vec![EvidenceId::new(DeviceId::new("op"), 1)],
                    evidence_digests: vec![transcript3],
                    input_digest: input,
                    output_digest: output,
                    verifier_id: String::new(),
                    verifier_version: String::new(),
                    policy_id: atk_policy.policy_id.clone(),
                    policy_version: atk_policy.version,
                    policy_digest: atk_policy.digest(),
                    execution_id: "exec-never2".into(),
                    resolves: None,
                    detail: "honest discharge".into(),
                })
                .unwrap();
        let done = gate
            .complete(
                LifecycleState::InFlight {
                    workflow_id: "wf-never2".into(),
                    execution_id: "exec-never2".into(),
                },
                &obligations,
                "verified",
                vec![honest],
                &mut ReplaySet::new(),
            )
            .unwrap();
        assert_eq!(
            approve_mutation(&done, &gate, &obligations).unwrap(),
            TernaryVerdict::Proven
        );
    }
}
