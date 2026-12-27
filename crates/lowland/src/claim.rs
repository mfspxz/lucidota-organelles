//! `validate_claim` — evidence inflation, fixed. Source audit:
//! CLASS-TRUST-ANCHOR.md; remediation: CLASS-FIX-1.md (commits
//! ca57174 security-provenance, 2de9bda open-ontology, 2ea6f1b
//! receipt-standard). The defect, in two halves that co-occurred:
//! a verifier whose trust anchor is read from the artifact under
//! verification itself (REP-22: `Chain::from_json` reads
//! `verifying_key` from the JSON; REP-20: the bundle's embedded
//! signer key), and a verifier whose required evidence set can be
//! empty (REP-22: `"events": []` verifies; REP-20: T3 converted the
//! empty-chain error into a passing tier; REP-21: an empty `claim`
//! pushed only a detail, no reason, so `claim: ""` reached
//! Conformant(Rv3)).
//!
//! The fixed semantics, as landed in CLASS-FIX-1 and composed here:
//! 1. The trust anchor is supplied by the CALLER (`pinned_anchor`).
//!    An anchor embedded in the artifact is *compared* against the
//!    pin, never trusted; mismatch fails closed (the
//!    `ProvenanceError::KeyMismatch` shape).
//! 2. An empty evidence set can never produce a positive verdict
//!    (the `EmptyChain` shape; a zero-receipt bundle is "not
//!    proven").
//! 3. An empty or missing claim is unsatisfiable at any level (the
//!    `RV_CLAIM_MISSING` reason, in the blocker set — falsification
//!    attempts against an empty claim are evidence about nothing).
//! 4. Aggregates stay separate (the luci2ota-verifier / ORL1
//!    ReceiptAnchor shape): claim, anchor, evidence, and signature
//!    results are reported individually; the positive verdict
//!    requires all of them.
//!
//! Signature verification itself is the caller's: this crate is
//! std-only and contains no cryptography. `verify_signature` is
//! called with each evidence item and the PINNED anchor — never the
//! artifact's embedded one — so even the signature aggregate cannot
//! be quietly re-anchored by the artifact.
//!
//! Invocation boundary: every claim-verification path, before any
//! verdict is consumed. There is no self-consistency mode here: a
//! caller who wants "consistent with some embedded key" wants a
//! different, weaker statement and must not be able to spell it with
//! this function.

/// One evidence entry: the payload the claim rests on and its
/// signature, in whatever encoding the caller's verifier expects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Evidence<'a> {
    pub payload: &'a [u8],
    pub signature: &'a [u8],
}

/// The artifact under verification, as data — this function reads
/// fields; it does not parse formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimArtifact<'a> {
    /// The claim being made. `None` = the field is absent.
    pub claim: Option<&'a str>,
    /// The anchor (verifying key) the artifact declares for itself.
    /// Compared against the caller's pin, never trusted. `None` =
    /// the artifact declares no anchor.
    pub embedded_anchor: Option<&'a [u8]>,
    /// The evidence the claim rests on.
    pub evidence: &'a [Evidence<'a>],
}

/// Why a claim is not proven. Every variant is a blocker: any one of
/// them, alone, makes the positive verdict unreachable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimReason {
    /// Claim field missing or empty — the `RV_CLAIM_MISSING` shape.
    ClaimMissing,
    /// The artifact declares no anchor to compare against the pin.
    AnchorMissing,
    /// The artifact's embedded anchor differs from the caller's pin —
    /// the `KeyMismatch` shape.
    AnchorMismatch,
    /// The evidence set is empty — the `EmptyChain` shape.
    EmptyEvidence,
    /// An evidence item's signature does not verify under the
    /// PINNED anchor.
    EvidenceSignatureInvalid { index: usize },
}

/// The verification report: aggregates kept separate, plus the
/// positive verdict that requires all of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimReport {
    /// Claim present and non-empty.
    pub claim_present: bool,
    /// Embedded anchor present and equal to the caller's pin.
    pub anchor_matches_pin: bool,
    /// Evidence set non-empty.
    pub evidence_non_empty: bool,
    /// Every evidence signature verifies under the pinned anchor.
    /// Vacuously true on an empty set — which is exactly why it is
    /// only an aggregate and never the verdict (see `proven`).
    pub signatures_valid: bool,
    /// The positive verdict: all gates pass. An empty evidence set,
    /// a missing claim, or an unpinned/mismatched anchor each make
    /// this false regardless of the other aggregates.
    pub proven: bool,
    /// Every blocker found, in gate order.
    pub reasons: Vec<ClaimReason>,
}

/// Validate a claim against caller-pinned trust.
///
/// `pinned_anchor` is the anchor the CALLER trusts, obtained outside
/// the artifact. `verify_signature(evidence, anchor)` must return
/// true iff the item's signature verifies under `anchor`; it is only
/// ever called with the pinned anchor.
pub fn validate_claim(
    artifact: &ClaimArtifact,
    pinned_anchor: &[u8],
    verify_signature: &dyn Fn(&Evidence, &[u8]) -> bool,
) -> ClaimReport {
    let mut reasons = Vec::new();

    // Gate 3 (checked first, as in the receipt-standard blocker
    // set): an empty, whitespace-only, or missing claim is unsatisfiable.
    let claim_present = matches!(artifact.claim, Some(c) if !c.trim().is_empty());
    if !claim_present {
        reasons.push(ClaimReason::ClaimMissing);
    }

    // Gate 1: the anchor comes from the caller and must be non-empty.
    // The artifact's embedded anchor is compared, never read as the anchor.
    let anchor_matches_pin = if pinned_anchor.is_empty() {
        reasons.push(ClaimReason::AnchorMissing);
        false
    } else {
        match artifact.embedded_anchor {
            None => {
                reasons.push(ClaimReason::AnchorMissing);
                false
            }
            Some(embedded) if embedded == pinned_anchor => true,
            Some(_) => {
                reasons.push(ClaimReason::AnchorMismatch);
                false
            }
        }
    };

    // Gate 2: empty evidence is never a positive verdict.
    let evidence_non_empty = !artifact.evidence.is_empty();
    if !evidence_non_empty {
        reasons.push(ClaimReason::EmptyEvidence);
    }

    // Signature aggregate, under the pinned anchor only (never invoke verifier on an empty pin).
    let mut signatures_valid = !pinned_anchor.is_empty();
    if signatures_valid {
        for (i, ev) in artifact.evidence.iter().enumerate() {
            if !verify_signature(ev, pinned_anchor) {
                signatures_valid = false;
                reasons.push(ClaimReason::EvidenceSignatureInvalid { index: i });
            }
        }
    }

    let proven = claim_present && anchor_matches_pin && evidence_non_empty && signatures_valid;
    ClaimReport {
        claim_present,
        anchor_matches_pin,
        evidence_non_empty,
        signatures_valid,
        proven,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test scaffolding only: a toy "signature" = FNV-1a over
    // anchor||payload, standing in for the caller's real verifier.
    // The gates under test are structural; no cryptography is
    // claimed here.
    fn toy_sign(payload: &[u8], anchor: &[u8]) -> [u8; 8] {
        let mut h: u64 = 0xcbf29ce484222325;
        for &b in anchor.iter().chain(payload.iter()) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h.to_le_bytes()
    }

    fn toy_verify(ev: &Evidence, anchor: &[u8]) -> bool {
        ev.signature == toy_sign(ev.payload, anchor)
    }

    const REAL_KEY: &[u8] = b"the genuine signer key";
    const ATTACKER_KEY: &[u8] = b"an attacker keypair";

    fn evidence_for(payloads: &[&[u8]], key: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
        payloads
            .iter()
            .map(|p| (p.to_vec(), toy_sign(p, key).to_vec()))
            .collect()
    }

    fn as_evidence<'a>(store: &'a [(Vec<u8>, Vec<u8>)]) -> Vec<Evidence<'a>> {
        store
            .iter()
            .map(|(p, s)| Evidence {
                payload: p,
                signature: s,
            })
            .collect()
    }

    // Positive control (CLASS-FIX-1: `pinned_load_accepts_matching_key`,
    // `valid_rv3_bundle_passes`): genuine claim, pin matches, evidence
    // non-empty and signed under the pinned key -> proven.
    #[test]
    fn genuine_claim_is_proven() {
        let store = evidence_for(&[b"event-1", b"event-2"], REAL_KEY);
        let ev = as_evidence(&store);
        let artifact = ClaimArtifact {
            claim: Some("the receipts are authentic"),
            embedded_anchor: Some(REAL_KEY),
            evidence: &ev,
        };
        let report = validate_claim(&artifact, REAL_KEY, &toy_verify);
        assert!(report.proven, "reasons: {:?}", report.reasons);
        assert!(report.reasons.is_empty());
    }

    // Regression fixture — attack shape 1: the SELF-SIGNED EMPTY
    // BUNDLE (REP-20 T3 conversion + REP-22 `"events": []`). The
    // bundle is perfectly self-consistent — its embedded key matches
    // the pin it supplies for itself, and the signature aggregate is
    // vacuously true — and it must still not be proven: there is no
    // evidence.
    #[test]
    fn self_signed_empty_bundle_is_not_proven() {
        let artifact = ClaimArtifact {
            claim: Some("trust me"),
            embedded_anchor: Some(ATTACKER_KEY),
            evidence: &[],
        };
        // Even pinning the attacker's own key (maximally generous
        // caller) cannot rescue an empty evidence set.
        let report = validate_claim(&artifact, ATTACKER_KEY, &toy_verify);
        assert!(!report.proven);
        assert!(report.signatures_valid, "vacuous truth is the trap");
        assert_eq!(report.reasons, vec![ClaimReason::EmptyEvidence]);
    }

    // Regression fixture — attack shape 2: the ARTIFACT-EMBEDDED KEY
    // (REP-22 `pinned_load_rejects_attacker_embedded_key`). A
    // fabricated history signed under an attacker key embedded in
    // the artifact verifies fine against that embedded key; against
    // the caller's pin for the real key it must fail closed, and the
    // signature aggregate must be computed under the PIN, so it
    // fails too.
    #[test]
    fn artifact_embedded_key_fails_against_caller_pin() {
        let store = evidence_for(&[b"fabricated event"], ATTACKER_KEY);
        let ev = as_evidence(&store);
        let artifact = ClaimArtifact {
            claim: Some("a fabricated history"),
            embedded_anchor: Some(ATTACKER_KEY),
            evidence: &ev,
        };
        let report = validate_claim(&artifact, REAL_KEY, &toy_verify);
        assert!(!report.proven);
        assert!(!report.anchor_matches_pin);
        assert!(!report.signatures_valid);
        assert_eq!(
            report.reasons,
            vec![
                ClaimReason::AnchorMismatch,
                ClaimReason::EvidenceSignatureInvalid { index: 0 }
            ]
        );
        // And the same artifact against its OWN embedded key is
        // self-consistent — which is precisely the statement this
        // function refuses to upgrade to provenance. (Asserted here
        // so the distinction stays tested, as in CLASS-FIX-1.)
        let self_report = validate_claim(&artifact, ATTACKER_KEY, &toy_verify);
        assert!(self_report.proven);
    }

    // Regression fixture — attack shape 3: `claim: ""` (REP-21). An
    // otherwise complete, genuinely signed bundle with an empty
    // claim reached Conformant(Rv3) pre-fix. Here the missing-claim
    // reason is a blocker: unsatisfiable at any level.
    #[test]
    fn empty_claim_is_unsatisfiable() {
        let store = evidence_for(&[b"event-1"], REAL_KEY);
        let ev = as_evidence(&store);
        for claim in [Some(""), None] {
            let artifact = ClaimArtifact {
                claim,
                embedded_anchor: Some(REAL_KEY),
                evidence: &ev,
            };
            let report = validate_claim(&artifact, REAL_KEY, &toy_verify);
            assert!(!report.proven, "claim: {:?}", claim);
            assert_eq!(report.reasons, vec![ClaimReason::ClaimMissing]);
            // Every other aggregate passes — the claim gate alone
            // blocks, which is the RV_CLAIM_MISSING semantics.
            assert!(report.anchor_matches_pin);
            assert!(report.evidence_non_empty);
            assert!(report.signatures_valid);
        }
    }

    #[test]
    fn missing_anchor_and_bad_signature_block() {
        let store = evidence_for(&[b"event-1"], REAL_KEY);
        let mut ev = as_evidence(&store);
        let artifact = ClaimArtifact {
            claim: Some("c"),
            embedded_anchor: None,
            evidence: &ev,
        };
        let report = validate_claim(&artifact, REAL_KEY, &toy_verify);
        assert!(!report.proven);
        assert_eq!(report.reasons, vec![ClaimReason::AnchorMissing]);

        ev[0].signature = b"forged!!";
        let artifact2 = ClaimArtifact {
            claim: Some("c"),
            embedded_anchor: Some(REAL_KEY),
            evidence: &ev,
        };
        let report2 = validate_claim(&artifact2, REAL_KEY, &toy_verify);
        assert!(!report2.proven);
        assert_eq!(
            report2.reasons,
            vec![ClaimReason::EvidenceSignatureInvalid { index: 0 }]
        );
    }

    #[test]
    fn regression_adv_lowland_01_rejects_whitespace_claim_and_empty_pin() {
        let store = evidence_for(&[b"event-1"], REAL_KEY);
        let ev = as_evidence(&store);
        let ws = ClaimArtifact {
            claim: Some("   \t\n  "),
            embedded_anchor: Some(REAL_KEY),
            evidence: &ev,
        };
        let r1 = validate_claim(&ws, REAL_KEY, &toy_verify);
        assert!(!r1.proven);
        assert!(r1.reasons.contains(&ClaimReason::ClaimMissing));

        let empty_pin = ClaimArtifact {
            claim: Some("valid claim"),
            embedded_anchor: Some(&[]),
            evidence: &ev,
        };
        let r2 = validate_claim(&empty_pin, &[], &|_, _| true);
        assert!(!r2.proven);
        assert!(r2.reasons.contains(&ClaimReason::AnchorMissing));
    }
}
