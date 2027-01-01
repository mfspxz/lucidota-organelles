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
fn merge(
    ex: ReceiptBinding,
    ev: EvidenceClass,
    st: EpistemicState,
    epoch: u64,
) -> Result<(), ContractError> {
    let mut inc = binding(ev, st, epoch);
    inc.prev_hash = ex.payload_hash;
    inc.payload_hash = h(2);
    validate_merge(ex, inc)
}

#[test]
fn valid_semantics_preserved_wave126() {
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Claimed, 1);
    assert!(
        merge(
            ex,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Authorized,
            2
        )
        .is_ok()
    );
    assert!(
        merge(
            ex,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Disproven,
            2
        )
        .is_ok()
    );
    let dis = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Disproven, 1);
    assert!(
        merge(
            dis,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Disproven,
            2
        )
        .is_ok()
    );
    assert_eq!(unhex(&"ab".repeat(32)), Some([0xab; 32]));
    assert!(go50_contains("ENTITY") && !go50_contains("entity"));
}

#[test]
fn disproven_cannot_be_resurrected_by_merge() {
    // Rank collapsed Disproven/Claimed/Unknown to 0, so a Disproven
    // ExhibitAnchor record merged back to Claimed/Unknown/Proven.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Disproven, 1);
    for st in [
        EpistemicState::Claimed,
        EpistemicState::Unknown,
        EpistemicState::Authorized,
        EpistemicState::Established,
        EpistemicState::Proven,
    ] {
        assert_eq!(
            merge(ex, EvidenceClass::ExhibitAnchor, st, 2),
            Err(ContractError::DowngradeForbidden),
            "{st:?}"
        );
    }
    // Claimed -> Unknown loses the claim: also a downgrade, in
    // ExhibitAnchor and in same-epoch FieldProbe scratch alike.
    let claimed = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Claimed, 1);
    assert_eq!(
        merge(
            claimed,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Unknown,
            2
        ),
        Err(ContractError::DowngradeForbidden)
    );
    let scratch = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 3);
    let mut inc = binding(EvidenceClass::FieldProbe, EpistemicState::Unknown, 3);
    inc.payload_hash = h(2);
    assert_eq!(
        validate_merge(scratch, inc),
        Err(ContractError::DowngradeForbidden)
    );
}

#[test]
fn merge_epoch_must_advance_outside_scratch() {
    // Same-epoch ExhibitAnchor merge with chain continuity was a
    // silent branch: two receipts claiming one epoch.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 5);
    assert!(
        merge(
            ex,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Established,
            5
        )
        .is_err(),
        "same-epoch exhibit merge accepted"
    );
    assert!(
        merge(
            ex,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Established,
            6
        )
        .is_ok()
    );
    // Same-epoch FieldProbe scratch stays allowed (pinned).
    let scratch = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 3);
    let inc = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 3);
    assert!(validate_merge(scratch, inc).is_ok());
}

#[test]
fn reconciliation_accepts_either_actual_divergence_and_needs_later_epoch() {
    // Both prev and heads diverged: reconciliation naming the head
    // divergence was rejected because the code picked prev first.
    // A reconciliation in the fork's own epoch also passed.
    let frame = ForkQuarantineFrame {
        epoch: EpochId(5),
        world_hash: WorldHash([9; 32]),
        local_head: h(1),
        remote_head: h(2),
        expected_prev: h(0),
        observed_prev: h(3),
        reason: QuarantineReason::PrevHashMismatch,
        release_requires_quorum: false,
    };
    let rec = |epoch: u64, reason: QuarantineReason| ReconciliationReceipt {
        epoch: EpochId(epoch),
        world_hash: frame.world_hash,
        prev_hash: frame.local_head,
        local_head: frame.local_head,
        remote_head: frame.remote_head,
        resolution: ForkResolution::SplitBothKept,
        reason,
        quorum_met: false,
    };
    assert!(validate_reconciliation(frame, rec(6, QuarantineReason::PrevHashMismatch)).is_ok());
    assert!(
        validate_reconciliation(frame, rec(6, QuarantineReason::DivergentMerkleRoot)).is_ok(),
        "head-divergence reconciliation rejected when both diverged"
    );
    assert!(
        validate_reconciliation(frame, rec(5, QuarantineReason::PrevHashMismatch)).is_err(),
        "same-epoch reconciliation accepted"
    );
    assert!(validate_reconciliation(frame, rec(6, QuarantineReason::LeaseConflict)).is_err());
}

#[test]
fn contract_error_messages_name_full_barred_sets() {
    // Display text predated wave91: synthetic barred only from
    // "Authorized" in the message while Established/Proven are also
    // barred; FieldProbe message omitted Authorized.
    let s = ContractError::SyntheticCannotBeAuthorized.to_string();
    assert!(
        s.contains("Established") && s.contains("Proven"),
        "stale synthetic message: {s}"
    );
    let f = ContractError::FieldProbeCannotPromote.to_string();
    assert!(f.contains("Authorized"), "stale fieldprobe message: {f}");
}

#[test]
fn hex_and_state_names_guard() {
    assert_eq!(hex_encode(&[0x00, 0xab, 0xff]), "00abff");
    assert_eq!(hex_decode(""), Some(vec![]));
    assert_eq!(hex_decode("abc"), None);
    assert_eq!(hex_decode("zz"), None);
    assert_eq!(unhex(&"ab".repeat(31)), None);
    assert_eq!(unhex(&"ab".repeat(33)), None);
    let names: Vec<&str> = [
        EpistemicState::Proven,
        EpistemicState::Established,
        EpistemicState::Authorized,
        EpistemicState::Claimed,
        EpistemicState::Disproven,
        EpistemicState::Unknown,
    ]
    .iter()
    .map(|s| s.as_str())
    .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 6, "state names not distinct: {names:?}");
}
