//! Claim Evidence Gate — the 2026-04-25 standing order, as code.
//!
//! Trinary logic only: [`Verdict::Proven`], [`Verdict::Disproven`], [`Verdict::Unknown`].
//! A claim that cites no evidence is not "probably fine" — it is Unknown and flagged
//! as a claim-laundering suspect. The Sophia invariant holds: adapting the interface
//! never changes what counts as evidence.

use serde::{Deserialize, Serialize};

/// Trinary verdict. There is no "true" or "false" here — only what the evidence holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Proven,
    Disproven,
    Unknown,
}

/// One pointer to evidence behind a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRef {
    /// Where the evidence lives: file path, ledger seq, URL, test name, etc.
    pub pointer: String,
    /// Has a human or a test actually checked it?
    pub verified: bool,
    /// Does it contradict the claim?
    pub contradicts: bool,
}

impl EvidenceRef {
    pub fn verified(pointer: &str) -> Self {
        Self {
            pointer: pointer.into(),
            verified: true,
            contradicts: false,
        }
    }
    pub fn unverified(pointer: &str) -> Self {
        Self {
            pointer: pointer.into(),
            verified: false,
            contradicts: false,
        }
    }
    pub fn contradicting(pointer: &str) -> Self {
        Self {
            pointer: pointer.into(),
            verified: true,
            contradicts: true,
        }
    }
}

/// A claim awaiting judgment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub text: String,
    pub evidence: Vec<EvidenceRef>,
}

impl Claim {
    pub fn new(text: &str) -> Self {
        Self {
            text: text.into(),
            evidence: Vec::new(),
        }
    }
    pub fn with_evidence(mut self, e: EvidenceRef) -> Self {
        self.evidence.push(e);
        self
    }
}

/// The gate's judgment on a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateVerdict {
    pub verdict: Verdict,
    /// True when the claim carries zero evidence — the claim-laundering signature:
    /// performative, fake, did no work at all, tried nothing, gave up, said success.
    pub claim_laundering_suspect: bool,
    pub notes: Vec<String>,
}

/// Host-resolved evidence: dereferenced by the HOST, never asserted by
/// the caller. All four provenance fields must be non-empty or the
/// resolution does not count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedEvidence {
    pub pointer: String,
    /// Revision the host observed (commit, ledger seq, content digest...).
    pub source_revision: String,
    /// Exact locator within the source.
    pub locator: String,
    /// Digest of the observed bytes/record (hex).
    pub digest: String,
    /// Who/what observed it, independent of the claimant.
    pub observer: String,
    /// Stance as determined by the resolver, not the caller.
    pub contradicts: bool,
}

impl ResolvedEvidence {
    fn complete(&self) -> bool {
        [
            &self.source_revision,
            &self.locator,
            &self.digest,
            &self.observer,
        ]
        .iter()
        .all(|f| !f.trim().is_empty())
    }
}

/// Host-side evidence dereference. Implementations must observe the
/// evidence themselves; returning caller-supplied flags defeats the gate.
pub trait EvidenceResolver {
    fn resolve(&self, pointer: &str) -> Option<ResolvedEvidence>;
}

/// Resolver that pins a pointer naming a readable file: locator is the
/// canonical path, digest/revision are the SHA-256 of its exact bytes.
/// Existence+content support only — it never manufactures a contradiction.
pub struct FileEvidenceResolver {
    pub observer: String,
}

impl EvidenceResolver for FileEvidenceResolver {
    fn resolve(&self, pointer: &str) -> Option<ResolvedEvidence> {
        use sha2::{Digest, Sha256};
        let path = std::fs::canonicalize(pointer).ok()?;
        if !path.is_file() {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        let digest = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        Some(ResolvedEvidence {
            pointer: pointer.to_string(),
            source_revision: format!("sha256:{digest}"),
            locator: path.display().to_string(),
            digest,
            observer: self.observer.clone(),
            contradicts: false,
        })
    }
}

/// Structure-only gate. Caller-asserted `verified`/`contradicts` flags
/// are IGNORED for the verdict (wave-2 row 39: they were a trust hole —
/// a caller marking garbage verified got Proven). This can only return
/// Unknown; use [`evaluate_resolved`] for a verdict evidence can move.
pub fn evaluate(claim: &Claim) -> GateVerdict {
    if claim.evidence.is_empty() {
        return GateVerdict {
            verdict: Verdict::Unknown,
            claim_laundering_suspect: true,
            notes: vec!["no evidence cited — claim laundering signature".into()],
        };
    }
    GateVerdict {
        verdict: Verdict::Unknown,
        claim_laundering_suspect: false,
        notes: vec![
            "evidence cited but not host-resolved; caller-asserted verified/contradicts flags do not count"
                .into(),
        ],
    }
}

/// Evidence gate proper: Proven only on complete host-resolved support,
/// Disproven only on complete host-resolved contradiction (contradiction
/// beats support), Unknown otherwise — including verified=true with an
/// unresolvable pointer.
pub fn evaluate_resolved(claim: &Claim, resolver: &dyn EvidenceResolver) -> GateVerdict {
    if claim.evidence.is_empty() {
        return GateVerdict {
            verdict: Verdict::Unknown,
            claim_laundering_suspect: true,
            notes: vec!["no evidence cited — claim laundering signature".into()],
        };
    }
    let mut notes = Vec::new();
    let mut support = 0usize;
    for e in &claim.evidence {
        match resolver.resolve(&e.pointer) {
            Some(r) if r.complete() && r.contradicts => {
                notes.push(format!(
                    "host-resolved contradiction: {} @ {} (observer {})",
                    r.locator, r.source_revision, r.observer
                ));
                return GateVerdict {
                    verdict: Verdict::Disproven,
                    claim_laundering_suspect: false,
                    notes,
                };
            }
            Some(r) if r.complete() => {
                support += 1;
                notes.push(format!(
                    "host-resolved support: {} @ {} digest {} (observer {})",
                    r.locator, r.source_revision, r.digest, r.observer
                ));
            }
            Some(_) => notes.push(format!(
                "resolution of {:?} incomplete (revision/locator/digest/observer required)",
                e.pointer
            )),
            None => notes.push(format!("pointer {:?} not host-resolvable", e.pointer)),
        }
    }
    if support > 0 {
        GateVerdict {
            verdict: Verdict::Proven,
            claim_laundering_suspect: false,
            notes,
        }
    } else {
        GateVerdict {
            verdict: Verdict::Unknown,
            claim_laundering_suspect: false,
            notes,
        }
    }
}

#[cfg(test)]
mod tests {
    // PROPERTY TESTS (R-7) — gate-behavior invariants: no-evidence is
    // Unknown, contradiction beats support, caller flags never move the verdict.
    // Expectations here may never be rewritten to match a behavior change
    // without adversarial sign-off.
    use super::*;

    #[test]
    fn no_evidence_is_unknown_and_laundering_suspect() {
        let v = evaluate(&Claim::new("it works"));
        assert_eq!(v.verdict, Verdict::Unknown);
        assert!(v.claim_laundering_suspect);
    }

    #[test]
    fn caller_asserted_verified_never_proves() {
        // Negative control (row 39): verified=true is an assertion, not evidence.
        let c =
            Claim::new("172 tests green").with_evidence(EvidenceRef::verified("cargo test log"));
        let v = evaluate(&c);
        assert_eq!(v.verdict, Verdict::Unknown);
        assert!(!v.claim_laundering_suspect);
    }

    #[test]
    fn unverified_evidence_stays_unknown() {
        let c =
            Claim::new("probably fine").with_evidence(EvidenceRef::unverified("some guy said so"));
        let v = evaluate(&c);
        assert_eq!(v.verdict, Verdict::Unknown);
        assert!(!v.claim_laundering_suspect);
    }

    #[test]
    fn caller_asserted_contradiction_never_disproves() {
        let c = Claim::new("all green")
            .with_evidence(EvidenceRef::verified("pass log"))
            .with_evidence(EvidenceRef::contradicting(
                "failing test: token_count_snapshot",
            ));
        assert_eq!(evaluate(&c).verdict, Verdict::Unknown);
    }

    struct FakeResolver(Option<ResolvedEvidence>);
    impl EvidenceResolver for FakeResolver {
        fn resolve(&self, _pointer: &str) -> Option<ResolvedEvidence> {
            self.0.clone()
        }
    }
    fn resolved(contradicts: bool) -> ResolvedEvidence {
        ResolvedEvidence {
            pointer: "p".into(),
            source_revision: "rev1".into(),
            locator: "src/lib.rs:1".into(),
            digest: "ab".repeat(32),
            observer: "host-checker".into(),
            contradicts,
        }
    }

    #[test]
    fn host_resolved_support_proves_and_contradiction_disproves() {
        let c = Claim::new("x").with_evidence(EvidenceRef::unverified("p"));
        assert_eq!(
            evaluate_resolved(&c, &FakeResolver(Some(resolved(false)))).verdict,
            Verdict::Proven
        );
        assert_eq!(
            evaluate_resolved(&c, &FakeResolver(Some(resolved(true)))).verdict,
            Verdict::Disproven
        );
    }

    #[test]
    fn verified_true_unresolvable_pointer_stays_unknown() {
        let c = Claim::new("x").with_evidence(EvidenceRef::verified("nowhere"));
        assert_eq!(
            evaluate_resolved(&c, &FakeResolver(None)).verdict,
            Verdict::Unknown
        );
    }

    #[test]
    fn incomplete_resolution_stays_unknown() {
        let mut r = resolved(false);
        r.digest = String::new();
        let c = Claim::new("x").with_evidence(EvidenceRef::verified("p"));
        assert_eq!(
            evaluate_resolved(&c, &FakeResolver(Some(r))).verdict,
            Verdict::Unknown
        );
    }

    #[test]
    fn file_resolver_pins_real_file_only() {
        let dir = std::env::temp_dir().join(format!("gate-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("evidence.txt");
        std::fs::write(&f, b"observed bytes").unwrap();
        let resolver = FileEvidenceResolver {
            observer: "test-host".into(),
        };
        let c =
            Claim::new("file exists").with_evidence(EvidenceRef::unverified(f.to_str().unwrap()));
        assert_eq!(evaluate_resolved(&c, &resolver).verdict, Verdict::Proven);
        let missing =
            Claim::new("ghost").with_evidence(EvidenceRef::verified("/nonexistent/evidence-xyz"));
        assert_eq!(
            evaluate_resolved(&missing, &resolver).verdict,
            Verdict::Unknown
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_claim_text_still_judged_on_evidence() {
        let v = evaluate(&Claim::new(""));
        assert_eq!(v.verdict, Verdict::Unknown);
        assert!(v.claim_laundering_suspect);
    }

    #[test]
    fn deterministic_same_claim_same_verdict() {
        let c = Claim::new("x").with_evidence(EvidenceRef::verified("y"));
        assert_eq!(evaluate(&c), evaluate(&c));
    }
}
