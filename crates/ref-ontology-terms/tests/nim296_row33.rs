//! NIM-296 row 33 (C1+C2), ontology-gated: GO-50 term set integrity.
//! Term content is Zack's; this only checks the shipped set's shape.
use ref_ontology_terms::{InMemoryOntology, OntologyStore, TernaryValence};
#[test]
fn c1_r033_go50_bootstrap_has_50_resolvable_terms() {
    let o = InMemoryOntology::bootstrap_core();
    assert_eq!(o.all_terms().len(), 50);
    for t in o.all_terms() {
        assert!(o.resolve(&t.term).is_some(), "{}", t.term);
        assert!(!t.definition.trim().is_empty(), "{}", t.term);
    }
}
#[test]
fn c2_r033_unknown_term_and_ternary_values() {
    let o = InMemoryOntology::bootstrap_core();
    assert!(o.resolve("NOT_A_TERM_XYZ").is_none());
    assert!(!o.is_a("NOT_A_TERM_XYZ", "RECEIPT"));
    // Ternary valence is exactly -1/0/+1.
    assert_eq!(TernaryValence::Tainted as i8, -1);
    assert_eq!(TernaryValence::Candidate as i8, 0);
    assert_eq!(TernaryValence::Proven as i8, 1);
}
