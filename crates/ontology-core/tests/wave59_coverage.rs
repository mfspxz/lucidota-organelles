use ontology_core::*;

fn h(n: u8) -> ReceiptHash {
    ReceiptHash([n; 32])
}
fn frame(reason: QuarantineReason) -> ForkQuarantineFrame {
    ForkQuarantineFrame {
        epoch: EpochId(1),
        world_hash: WorldHash([9; 32]),
        local_head: h(1),
        remote_head: h(1),
        expected_prev: h(0),
        observed_prev: h(0),
        reason,
        release_requires_quorum: true,
    }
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

#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(hex_decode("00ABff"), Some(vec![0x00, 0xab, 0xff]));
    assert!(go50_contains("ENTITY") && !go50_contains(" entity"));
    // Valid merge: Established -> Proven promotion with chain continuity.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 1);
    let mut inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Proven, 2);
    inc.prev_hash = ex.payload_hash;
    assert!(validate_merge(ex, inc).is_ok());
    // Same-epoch FieldProbe scratch merge stays allowed.
    let scratch_ex = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 3);
    let scratch_inc = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 3);
    assert!(validate_merge(scratch_ex, scratch_inc).is_ok());
    // Reconciliation of a genuinely quarantined hard-reason frame.
    let f = frame(QuarantineReason::LeaseConflict);
    let rec = ReconciliationReceipt {
        epoch: EpochId(2),
        world_hash: f.world_hash,
        prev_hash: f.local_head,
        local_head: f.local_head,
        remote_head: f.remote_head,
        resolution: ForkResolution::SplitBothKept,
        reason: f.reason,
        quorum_met: true,
    };
    assert!(validate_reconciliation(f, rec).is_ok());
}

#[test]
fn fork_reason_names_actual_divergence() {
    // Heads diverge, prev matches, reason field says PrevHashMismatch:
    // the quarantine reason must name the divergence that exists.
    let mut f = frame(QuarantineReason::PrevHashMismatch);
    f.remote_head = h(5);
    assert_eq!(
        check_fork(f),
        Err(ContractError::QuarantineActive(
            QuarantineReason::DivergentMerkleRoot
        ))
    );
    // Prev diverges, heads match, reason says DivergentMerkleRoot.
    let mut f = frame(QuarantineReason::DivergentMerkleRoot);
    f.observed_prev = h(5);
    assert_eq!(
        check_fork(f),
        Err(ContractError::QuarantineActive(
            QuarantineReason::PrevHashMismatch
        ))
    );
}

#[test]
fn merge_proven_to_established_is_downgrade() {
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Proven, 1);
    let mut inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 2);
    inc.prev_hash = ex.payload_hash;
    assert_eq!(
        validate_merge(ex, inc),
        Err(ContractError::DowngradeForbidden)
    );
    // Established -> Established and Proven -> Proven stay allowed.
    let mut same = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Proven, 2);
    same.prev_hash = ex.payload_hash;
    assert!(validate_merge(ex, same).is_ok());
}

#[test]
fn merge_rejects_invalid_incoming_binding() {
    // FieldProbe can never hold Proven (validate_binding), so a merge
    // must not smuggle that state in over an ExhibitAnchor record.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Proven, 1);
    let mut inc = binding(EvidenceClass::FieldProbe, EpistemicState::Proven, 2);
    inc.prev_hash = ex.payload_hash;
    assert_eq!(
        validate_merge(ex, inc),
        Err(ContractError::FieldProbeCannotPromote)
    );
    // An invalid existing record is likewise not mergeable.
    let bad_ex = binding(EvidenceClass::FieldProbe, EpistemicState::Established, 1);
    let mut ok_inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 2);
    ok_inc.prev_hash = bad_ex.payload_hash;
    assert!(validate_merge(bad_ex, ok_inc).is_err());
}

#[test]
fn reconciliation_requires_actual_quarantine() {
    // Hash-class reason with all hashes equal: nothing is quarantined,
    // so there is nothing to reconcile.
    for reason in [
        QuarantineReason::PrevHashMismatch,
        QuarantineReason::DivergentMerkleRoot,
    ] {
        let f = frame(reason);
        assert!(check_fork(f).is_ok());
        let rec = ReconciliationReceipt {
            epoch: EpochId(2),
            world_hash: f.world_hash,
            prev_hash: f.local_head,
            local_head: f.local_head,
            remote_head: f.remote_head,
            resolution: ForkResolution::LocalWins,
            reason,
            quorum_met: true,
        };
        assert!(
            validate_reconciliation(f, rec).is_err(),
            "{reason:?} reconciliation without quarantine accepted"
        );
    }
    // Genuinely diverged hash-class frame still reconciles.
    let mut f = frame(QuarantineReason::PrevHashMismatch);
    f.observed_prev = h(5);
    let rec = ReconciliationReceipt {
        epoch: EpochId(2),
        world_hash: f.world_hash,
        prev_hash: f.local_head,
        local_head: f.local_head,
        remote_head: f.remote_head,
        resolution: ForkResolution::SplitBothKept,
        reason: f.reason,
        quorum_met: true,
    };
    assert!(validate_reconciliation(f, rec).is_ok());
}

#[test]
fn merge_evidence_class_downgrade_rejected() {
    // ExhibitAnchor record merged down to FieldProbe at the same state
    // loses exhibit status; that is a downgrade even below Established.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Claimed, 1);
    let mut inc = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 2);
    inc.prev_hash = ex.payload_hash;
    assert_eq!(
        validate_merge(ex, inc),
        Err(ContractError::DowngradeForbidden)
    );
    // FieldProbe -> ExhibitAnchor upgrade stays allowed.
    let fp = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 1);
    let mut up = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Claimed, 2);
    up.prev_hash = fp.payload_hash;
    assert!(validate_merge(fp, up).is_ok());
}
