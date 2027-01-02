use ontology_core::*;

fn h(n: u8) -> ReceiptHash {
    ReceiptHash([n; 32])
}
fn binding(ev: EvidenceClass, st: EpistemicState, epoch: u64) -> ReceiptBinding {
    ReceiptBinding {
        epoch: EpochId(epoch),
        world_hash: WorldHash([9; 32]),
        profile_id: ProfileId(7),
        fingerprint_hash: FingerprintHash([3; 32]),
        evidence_class: ev,
        epistemic_state: st,
        prev_hash: h(0),
        payload_hash: h(1),
    }
}
fn frame(reason: QuarantineReason) -> ForkQuarantineFrame {
    ForkQuarantineFrame {
        epoch: EpochId(5),
        world_hash: WorldHash([9; 32]),
        local_head: h(1),
        remote_head: h(2),
        expected_prev: h(0),
        observed_prev: h(3),
        reason,
        release_requires_quorum: false,
    }
}

#[test]
fn valid_binding_merge_reconciliation_preserved_wave162() {
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Claimed, 1);
    assert!(validate_binding(ex, false).is_ok());
    let mut inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Authorized, 2);
    inc.prev_hash = ex.payload_hash;
    inc.payload_hash = h(2);
    assert!(validate_merge(ex, inc).is_ok());
    let f = frame(QuarantineReason::PrevHashMismatch);
    let rec = ReconciliationReceipt {
        epoch: EpochId(6),
        world_hash: f.world_hash,
        prev_hash: f.local_head,
        local_head: f.local_head,
        remote_head: f.remote_head,
        resolution: ForkResolution::SplitBothKept,
        reason: f.reason,
        quorum_met: false,
    };
    assert!(validate_reconciliation(f, rec).is_ok());
    assert!(go50_contains("ENTITY") && !go50_contains("ENTITY\u{e0100}"));
    assert_eq!(sha256_hex(b"abc").len(), 64);
}

#[test]
fn binding_zero_payload_rejected() {
    // An all-zero payload hash is the absent identity, not a receipt.
    let mut b = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Claimed, 1);
    b.payload_hash = h(0);
    assert_eq!(
        validate_binding(b, false),
        Err(ContractError::HashMismatch),
        "zero payload binding accepted"
    );
}

#[test]
fn merge_cycle_back_to_existing_prev_rejected() {
    // Incoming payload reuses the existing prev hash: the chain
    // cycles back instead of advancing to a new receipt.
    let mut ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Claimed, 1);
    ex.prev_hash = h(8);
    let mut inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Authorized, 2);
    inc.prev_hash = ex.payload_hash;
    inc.payload_hash = ex.prev_hash;
    assert_eq!(
        validate_merge(ex, inc),
        Err(ContractError::HashMismatch),
        "cycle-back merge accepted"
    );
}

#[test]
fn fork_self_loop_prev_quarantines() {
    // expected_prev == local_head (and observed == remote, heads
    // equal) is a self-loop, not a clean fork frame.
    let mut f = frame(QuarantineReason::PrevHashMismatch);
    f.remote_head = f.local_head;
    f.expected_prev = f.local_head;
    f.observed_prev = f.remote_head;
    assert!(
        check_fork(f).is_err(),
        "self-loop fork frame passed check_fork"
    );
}

#[test]
fn reconciliation_zero_head_rejected() {
    // An all-zero head is the absent identity; a lease frame with
    // zero heads reconciled as if it were a real fork.
    let mut f = frame(QuarantineReason::LeaseConflict);
    f.local_head = h(0);
    f.remote_head = h(0);
    f.expected_prev = h(0);
    f.observed_prev = h(0);
    let rec = ReconciliationReceipt {
        epoch: EpochId(6),
        world_hash: f.world_hash,
        prev_hash: f.local_head,
        local_head: f.local_head,
        remote_head: f.remote_head,
        resolution: ForkResolution::LocalWins,
        reason: f.reason,
        quorum_met: false,
    };
    assert!(
        validate_reconciliation(f, rec).is_err(),
        "zero-head reconciliation accepted"
    );
}

#[test]
fn merge_promotion_cannot_leap_ranks() {
    // Claimed -> Proven (or Unknown -> Established) leapfrogs the
    // intermediate verification states in a single merge.
    for (from, to) in [
        (EpistemicState::Claimed, EpistemicState::Proven),
        (EpistemicState::Unknown, EpistemicState::Established),
        (EpistemicState::Claimed, EpistemicState::Established),
    ] {
        let ex = binding(EvidenceClass::ExhibitAnchor, from, 1);
        let mut inc = binding(EvidenceClass::ExhibitAnchor, to, 2);
        inc.prev_hash = ex.payload_hash;
        inc.payload_hash = h(2);
        let e = validate_merge(ex, inc).unwrap_err();
        assert!(
            e.to_string().contains("leap"),
            "{from:?}->{to:?} leap not named: {e}"
        );
    }
    // One-rank promotion stays allowed.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 1);
    let mut inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Proven, 2);
    inc.prev_hash = ex.payload_hash;
    inc.payload_hash = h(2);
    assert!(validate_merge(ex, inc).is_ok());
}
