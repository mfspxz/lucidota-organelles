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

#[test]
fn valid_semantics_preserved_wave91() {
    // Non-synthetic ExhibitAnchor may hold Proven; synthetic may claim.
    assert!(
        validate_binding(
            binding(EvidenceClass::ExhibitAnchor, EpistemicState::Proven, 1),
            false
        )
        .is_ok()
    );
    assert!(
        validate_binding(
            binding(EvidenceClass::FieldProbe, EpistemicState::Claimed, 1),
            true
        )
        .is_ok()
    );
    // Authorized -> Established promotion merge with continuity is fine.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Authorized, 1);
    let mut inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 2);
    inc.prev_hash = ex.payload_hash;
    assert!(validate_merge(ex, inc).is_ok());
}

#[test]
fn synthetic_cannot_hold_established_or_proven() {
    // Only Authorized was barred for synthetic profiles, so a synthetic
    // profile could hold the stronger Established/Proven states.
    for st in [EpistemicState::Established, EpistemicState::Proven] {
        assert!(
            validate_binding(binding(EvidenceClass::ExhibitAnchor, st, 1), true).is_err(),
            "{st:?}"
        );
    }
}

#[test]
fn merge_authorized_downgrade_rejected() {
    // Rank treated Authorized as 0, so Authorized -> Claimed/Unknown/
    // Disproven merges were not downgrades.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Authorized, 1);
    for st in [
        EpistemicState::Claimed,
        EpistemicState::Unknown,
        EpistemicState::Disproven,
    ] {
        let mut inc = binding(EvidenceClass::ExhibitAnchor, st, 2);
        inc.prev_hash = ex.payload_hash;
        assert_eq!(
            validate_merge(ex, inc),
            Err(ContractError::DowngradeForbidden),
            "{st:?}"
        );
    }
}

#[test]
fn merge_fingerprint_drift_rejected() {
    // Same world/profile but a different fingerprint merged cleanly:
    // identity substitution inside a continuity-checked merge.
    let ex = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 1);
    let mut inc = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 2);
    inc.prev_hash = ex.payload_hash;
    inc.fingerprint_hash = FingerprintHash([4; 32]);
    assert!(validate_merge(ex, inc).is_err());
}

#[test]
fn reconciliation_reason_must_match_actual_divergence() {
    // Frame reason was mislabelled PrevHashMismatch while the heads
    // actually diverged (prev equal); reconciliation bound to the
    // label, not the divergence that exists.
    let frame = ForkQuarantineFrame {
        epoch: EpochId(1),
        world_hash: WorldHash([9; 32]),
        local_head: h(1),
        remote_head: h(2),
        expected_prev: h(0),
        observed_prev: h(0),
        reason: QuarantineReason::PrevHashMismatch,
        release_requires_quorum: false,
    };
    let mut rec = ReconciliationReceipt {
        epoch: EpochId(2),
        world_hash: frame.world_hash,
        prev_hash: frame.local_head,
        local_head: frame.local_head,
        remote_head: frame.remote_head,
        resolution: ForkResolution::SplitBothKept,
        reason: QuarantineReason::PrevHashMismatch,
        quorum_met: false,
    };
    assert!(validate_reconciliation(frame, rec).is_err());
    rec.reason = QuarantineReason::DivergentMerkleRoot;
    assert!(validate_reconciliation(frame, rec).is_ok());
}

#[test]
fn sha256_padding_boundaries_guard() {
    // Guard: FIPS padding boundaries, before and after the no-copy
    // refactor. Expected values from an independent implementation.
    for (n, want) in [
        (
            55usize,
            "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
        ),
        (
            56,
            "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
        ),
        (
            63,
            "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
        ),
        (
            64,
            "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
        ),
        (
            65,
            "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0",
        ),
        (
            119,
            "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb",
        ),
        (
            120,
            "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c",
        ),
        (
            128,
            "6836cf13bac400e9105071cd6af47084dfacad4e5e302c94bfed24e013afb73e",
        ),
        (
            1000,
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3",
        ),
    ] {
        assert_eq!(sha256_hex(&vec![b'a'; n]), want, "len {n}");
    }
}
