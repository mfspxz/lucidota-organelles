//! NIM-296 row 31 (C1+C2): bound evidence gate.
use ref_evidence_gate::gate_bound;
#[test]
fn c1_r031_bound_scoped_verified_claim_admits() {
    let v = gate_bound(
        "c1",
        "golden path",
        "schema/3",
        "golden path regression gate passes",
        "VERIFIED",
        true,
    );
    assert!(v.admitted, "{:?}", v.blockers);
}
#[test]
fn c2_r031_unbound_broad_and_unrecognized_blocked() {
    assert!(
        !gate_bound(
            "",
            "s",
            "schema/3",
            "golden path regression gate passes",
            "VERIFIED",
            true
        )
        .admitted
    );
    assert!(
        !gate_bound(
            "c",
            "",
            "schema/3",
            "golden path regression gate passes",
            "VERIFIED",
            true
        )
        .admitted
    );
    assert!(
        !gate_bound(
            "c",
            "s",
            "",
            "golden path regression gate passes",
            "VERIFIED",
            true
        )
        .admitted
    );
    assert!(
        !gate_bound(
            "c",
            "everything",
            "schema/3",
            "the whole system is 100% production ready",
            "VERIFIED",
            true
        )
        .admitted
    );
    assert!(
        !gate_bound(
            "c",
            "s",
            "schema/3",
            "golden path regression gate passes",
            "VERIFIED",
            false
        )
        .admitted
    );
    assert!(
        !gate_bound(
            "c",
            "s",
            "schema/3",
            "golden path regression gate passes",
            "Verified",
            true
        )
        .admitted
    );
}
