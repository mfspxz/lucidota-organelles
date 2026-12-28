//! NIM-296 row 32 (C1+C2), ontology-gated: ternary valence never
//! manufactured from no evidence. Ontology content is Zack's.
use ref_epistemic_gate::{Oracle, Valence, VerificationGate};
#[test]
fn c1_r032_real_claim_proven_and_quorum_distinct_witnesses() {
    let mut g = Oracle::new();
    let hash = [7u8; 32];
    let r1 = g.verify(&hash, "w1", b"a real claim", &[]).unwrap();
    assert_eq!(r1.verdict, Valence::Proven);
    let r2 = g.verify(&hash, "w2", b"a real claim", &[]).unwrap();
    assert_eq!(
        g.promote(&hash, &[r1.clone(), r1.clone()], 2).unwrap(),
        Valence::Candidate,
        "same witness replayed is not quorum"
    );
    assert_eq!(g.promote(&hash, &[r1, r2], 2).unwrap(), Valence::Proven);
}
#[test]
fn c2_r032_empty_claim_tainted_and_empty_refutation_refused() {
    let mut g = Oracle::new();
    let hash = [7u8; 32];
    assert_eq!(
        g.verify(&hash, "w1", b"", &[]).unwrap().verdict,
        Valence::Tainted
    );
    assert!(g.demote(&hash, b"").is_err());
    // No receipts -> Candidate, never Proven.
    assert_eq!(g.promote(&hash, &[], 1).unwrap(), Valence::Candidate);
}
