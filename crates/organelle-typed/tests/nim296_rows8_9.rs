//! NIM-296 rows 8/9 (C1+C2): GO-50 lock integrity, DO/CO refusal,
//! truth/provenance separation. Ontology semantics are Zack's; no lock
//! content is authored here — GO-50 terms are read from the pinned lock.
use organelle_typed::*;

#[test]
fn c1_r008_go50_lock_present_and_closed() {
    let locks = LockRegistry::with_go50();
    assert_eq!(locks.lock_ids(), vec![GO50_LOCK_ID.to_string()]);
    let go = locks.get(GO50_LOCK_ID).unwrap();
    assert_eq!(go.term_count(), 50);
    assert_eq!(go.source_sha256, GO50_LOCK_SHA256);
    for t in GO50_TERMS {
        assert!(go.contains(t), "pinned term {t}");
    }
    assert!(!go.contains("NOT_A_GO50_TERM_XYZ"));
    // DO-25 / CO-25 absent by construction: bindings refused, not invented.
    assert!(locks.get(DO25_LOCK_ID).is_none());
    assert!(locks.get(CO25_LOCK_ID).is_none());
}

#[test]
fn c2_r008_rogue_go50_lock_refused_despite_correct_sha() {
    let mut locks = LockRegistry::with_go50();
    let mut rogue = OntologyLock::go50();
    rogue.terms.insert("ROGUE_TERM".to_string());
    // source_sha256 still the pinned value — sha self-report is not proof.
    assert!(locks.insert(rogue).is_err());
    assert!(!locks.get(GO50_LOCK_ID).unwrap().contains("ROGUE_TERM"));
    let mut rogue2 = OntologyLock::go50();
    rogue2.terms.clear();
    assert!(locks.insert(rogue2).is_err());
    assert_eq!(locks.get(GO50_LOCK_ID).unwrap().term_count(), 50);
}

#[test]
fn c1_r009_truth_and_provenance_are_separate_fields() {
    let input = serde_json::json!({"x": 1});
    let outcome = TypedOutcome {
        output: 42,
        truth: ClaimTruth::candidate("not yet verified"),
        provenance: PayloadProvenance::computed_locally(&input, "probe@1.0.0"),
    };
    assert_eq!(outcome.truth.status, TruthStatus::Candidate);
    assert_eq!(outcome.provenance.source, ProvenanceSource::ComputedLocally);
    assert!(!outcome.provenance.input_hash.is_empty());
    // Different input -> different provenance hash, truth unchanged.
    let p2 = PayloadProvenance::computed_locally(&serde_json::json!({"x": 2}), "probe@1.0.0");
    assert_ne!(outcome.provenance.input_hash, p2.input_hash);
}

#[test]
fn c2_r009_truth_statuses_never_collapse() {
    assert_ne!(
        ClaimTruth::proven("b").status,
        ClaimTruth::candidate("b").status
    );
    assert_ne!(
        ClaimTruth::candidate("b").status,
        ClaimTruth::disproven("b").status
    );
    // Serialized forms are distinct ternary values.
    let p = serde_json::to_value(ClaimTruth::proven("b")).unwrap();
    let c = serde_json::to_value(ClaimTruth::candidate("b")).unwrap();
    assert_ne!(p["status"], c["status"]);
}
