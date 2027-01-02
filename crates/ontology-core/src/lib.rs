//! Unified ontology-core: single source of truth for IDs, epistemic states,
//! control verdicts, fork quarantine, receipt binding, reconciliation.
//! Std-only, zero dependencies.
//! Ontology: GO-50 general, D-25 domain, CO-25 client, C-25 = Cypher (Zack 2026-12-10).
//! Supersedes case-routing ontology-core EpistemicState (adds Proven).
//! Wiring: percyphon-roster/cohort-engine mint ProfileId/WorldHash, no local
//! EpistemicState/Verdict; style-mirror/percy-style compute FingerprintHash,
//! emit FieldProbe on non-neutral framing; rhetoric-control returns
//! ControlVerdict, Commit gates egress only, never mutates EpistemicState.

use std::fmt;

pub type Digest32 = [u8; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorldHash(pub Digest32);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProfileId(pub u64);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FingerprintHash(pub Digest32);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReceiptHash(pub Digest32);
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EpochId(pub u64);

// ---- GO-50 lock identity: THE single source (canon S3, 2026-12-24) ----
// Transcribed verbatim from GO_ONTOLOGY_v1_LOCK.md §1 rows 1-50, pinned
// to that file's sha256. Labels/order unchanged; no ontology semantics
// decided here. organelle-typed re-exports these names; no second copy
// may land. ref-ontology-terms bootstrap definitions are a DIFFERENT
// legacy term set (4/50 overlap) and are NOT this lock.
pub const GO50_LOCK_ID: &str = "GO-50";
pub const GO50_LOCK_VERSION: &str = "v1";
pub const GO50_LOCK_SOURCE: &str = "GO_ONTOLOGY_v1_LOCK.md";
pub const GO50_LOCK_SHA256: &str =
    "d8210a4c569a069be2daf383ff6fcd88bcbf95d447199b2882660f79f07f84c1";
#[rustfmt::skip]
pub const GO50_TERMS: [&str; 50] = [
    "ENTITY", "ATTRIBUTE", "RELATIONSHIP", "FRICTION", "LEVERAGE",
    "VISIBILITY", "ACTION", "EVENT", "TIME", "PATTERN",
    "HYPOTHESIS", "CLAIM", "EVIDENCE", "IDENTITY", "SIGNAL",
    "GLOW", "KIND", "TOOL", "PROCESS", "NAUGHTY",
    "NICE", "GROUP", "OPERATOR", "MODE", "COMMENT",
    "REALITY", "WORKING_REALITY", "CONTRADICTION", "ANCHOR", "NARRATIVE",
    "CONTEXT", "FRAME", "LOVE", "BOUNDARY", "THRESHOLD",
    "TRIGGER", "CONSEQUENCE", "DEPENDENCY", "CONSTRAINT", "CAPACITY",
    "RESOURCE", "TENSION", "INFLUENCE", "TRANSITION", "STATE",
    "PHASE", "VECTOR", "DIMENSION", "TERNARY_STATE", "ATTUNEMENT",
];
pub fn go50_contains(term: &str) -> bool {
    GO50_TERMS.contains(&term)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EpistemicState {
    Proven,
    Established,
    Authorized,
    Claimed,
    Disproven,
    Unknown,
}
impl EpistemicState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Proven => "proven",
            Self::Established => "established",
            Self::Authorized => "authorized",
            Self::Claimed => "claimed",
            Self::Disproven => "disproven",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EvidenceClass {
    /// Unfiltered or perturbed elicitation; never eligible for Established/Proven.
    FieldProbe,
    /// Independent, unmodified artifact/record eligible for verification.
    ExhibitAnchor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlVerdict {
    Commit,
    HoldHysteresis,
    Reject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuarantineReason {
    PrevHashMismatch,
    DivergentMerkleRoot,
    LeaseConflict,
    UnverifiedSeal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ForkQuarantineFrame {
    pub epoch: EpochId,
    pub world_hash: WorldHash,
    pub local_head: ReceiptHash,
    pub remote_head: ReceiptHash,
    pub expected_prev: ReceiptHash,
    pub observed_prev: ReceiptHash,
    pub reason: QuarantineReason,
    pub release_requires_quorum: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReceiptBinding {
    pub epoch: EpochId,
    pub world_hash: WorldHash,
    pub profile_id: ProfileId,
    pub fingerprint_hash: FingerprintHash,
    pub evidence_class: EvidenceClass,
    pub epistemic_state: EpistemicState,
    pub prev_hash: ReceiptHash,
    pub payload_hash: ReceiptHash,
}

/// Reconciliation is a new receipt, never a rewrite. prev_hash points to the
/// active local head; payload records both heads and the resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ForkResolution {
    LocalWins,
    RemoteWins,
    SplitBothKept,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ReconciliationReceipt {
    pub epoch: EpochId,
    pub world_hash: WorldHash,
    pub prev_hash: ReceiptHash, // active local head
    pub local_head: ReceiptHash,
    pub remote_head: ReceiptHash,
    pub resolution: ForkResolution,
    pub reason: QuarantineReason,
    pub quorum_met: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractError {
    SyntheticCannotBeAuthorized,
    FieldProbeCannotPromote,
    QuarantineActive(QuarantineReason),
    HashMismatch,
    QuorumRequired,
    DowngradeForbidden,
    PromotionLeapForbidden,
}
impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SyntheticCannotBeAuthorized => {
                write!(
                    f,
                    "synthetic profile cannot hold Authorized/Established/Proven"
                )
            }
            Self::FieldProbeCannotPromote => {
                write!(
                    f,
                    "FieldProbe cannot promote to Authorized/Established/Proven"
                )
            }
            Self::QuarantineActive(r) => write!(f, "fork quarantined: {:?}", r),
            Self::HashMismatch => write!(f, "receipt or fork hash mismatch"),
            Self::QuorumRequired => write!(f, "reconciliation requires quorum"),
            Self::DowngradeForbidden => {
                write!(f, "merge would downgrade ExhibitAnchor/Established record")
            }
            Self::PromotionLeapForbidden => {
                write!(f, "epistemic promotion cannot leap ranks in one merge")
            }
        }
    }
}
impl std::error::Error for ContractError {}

pub fn validate_binding(
    b: ReceiptBinding,
    is_synthetic_profile: bool,
) -> Result<(), ContractError> {
    // Wave162: an all-zero payload hash is the absent identity,
    // not a receipt. (prev == payload stays accepted: pinned
    // merge fixtures carry it as an un-updated payload hash.)
    if b.payload_hash.0 == [0; 32] {
        return Err(ContractError::HashMismatch);
    }
    // Wave91: synthetic profiles were barred only from Authorized,
    // so they could hold the stronger Established/Proven states.
    if is_synthetic_profile
        && matches!(
            b.epistemic_state,
            EpistemicState::Authorized | EpistemicState::Established | EpistemicState::Proven
        )
    {
        return Err(ContractError::SyntheticCannotBeAuthorized);
    }
    if b.evidence_class == EvidenceClass::FieldProbe
        && matches!(
            b.epistemic_state,
            EpistemicState::Established | EpistemicState::Proven | EpistemicState::Authorized
        )
    {
        return Err(ContractError::FieldProbeCannotPromote);
    }
    Ok(())
}

/// FIXED vs paste: LeaseConflict/UnverifiedSeal quarantine even when all
/// hashes match. Paste check_fork only compared hashes, repeating the
/// evaluate_fork bug fixed in control-plane. Reason is authoritative:
/// a frame carrying a hard reason is quarantined regardless of hash equality.
pub fn check_fork(frame: ForkQuarantineFrame) -> Result<(), ContractError> {
    // Wave162: prev pointing at the head itself on both sides is a
    // self-loop, not a clean frame.
    if frame.local_head == frame.remote_head
        && frame.expected_prev == frame.local_head
        && frame.observed_prev == frame.remote_head
    {
        return Err(ContractError::QuarantineActive(
            QuarantineReason::PrevHashMismatch,
        ));
    }
    match frame.reason {
        QuarantineReason::LeaseConflict | QuarantineReason::UnverifiedSeal => {
            return Err(ContractError::QuarantineActive(frame.reason));
        }
        QuarantineReason::PrevHashMismatch => {
            if frame.expected_prev != frame.observed_prev {
                return Err(ContractError::QuarantineActive(
                    QuarantineReason::PrevHashMismatch,
                ));
            }
        }
        QuarantineReason::DivergentMerkleRoot => {
            if frame.local_head != frame.remote_head {
                return Err(ContractError::QuarantineActive(
                    QuarantineReason::DivergentMerkleRoot,
                ));
            }
        }
    }
    // Hash divergence quarantines even if reason field was mislabelled benign.
    if frame.expected_prev != frame.observed_prev {
        return Err(ContractError::QuarantineActive(
            QuarantineReason::PrevHashMismatch,
        ));
    }
    if frame.local_head != frame.remote_head {
        // Wave59: name the divergence that exists, not the (possibly
        // mislabelled) reason field.
        return Err(ContractError::QuarantineActive(
            QuarantineReason::DivergentMerkleRoot,
        ));
    }
    Ok(())
}

/// Validate a reconciliation receipt against the quarantined frame.
/// No LWW: prev_hash must be local head, both heads recorded, quorum if required.
pub fn validate_reconciliation(
    frame: ForkQuarantineFrame,
    rec: ReconciliationReceipt,
) -> Result<(), ContractError> {
    // Wave59: a frame that is not actually quarantined (hash-class
    // reason, all hashes equal) has nothing to reconcile.
    if check_fork(frame).is_ok() {
        return Err(ContractError::HashMismatch);
    }
    // Wave91: bind to the divergence that actually exists, not a
    // possibly mislabelled hash-class reason field. Hard reasons
    // (lease/seal) remain authoritative as labelled.
    // Wave126: when both divergences exist either names a real
    // divergence; reconciliation must land in a later epoch than
    // the fork it resolves.
    let reason_ok = match frame.reason {
        QuarantineReason::LeaseConflict | QuarantineReason::UnverifiedSeal => {
            rec.reason == frame.reason
        }
        _ => {
            (rec.reason == QuarantineReason::PrevHashMismatch
                && frame.expected_prev != frame.observed_prev)
                || (rec.reason == QuarantineReason::DivergentMerkleRoot
                    && frame.local_head != frame.remote_head)
        }
    };
    if rec.epoch.0 <= frame.epoch.0 || !reason_ok {
        return Err(ContractError::HashMismatch);
    }
    if rec.prev_hash != frame.local_head
        || rec.local_head != frame.local_head
        || rec.remote_head != frame.remote_head
        || rec.world_hash != frame.world_hash
    {
        return Err(ContractError::HashMismatch);
    }
    if frame.release_requires_quorum && !rec.quorum_met {
        return Err(ContractError::QuorumRequired);
    }
    // Wave162: an all-zero head is the absent identity; a lease
    // frame with zero heads reconciled as if real. (SplitBothKept
    // with identical nonzero heads stays accepted, pinned.)
    if frame.local_head.0 == [0; 32] || frame.remote_head.0 == [0; 32] {
        return Err(ContractError::HashMismatch);
    }
    Ok(())
}

/// CRDT/LWW merge guard: reject any merge downgrading an ExhibitAnchor
/// Established/Proven record, or dropping prev_hash continuity.
/// CRDTs belong in FieldProbe/UI scratch only; seal at epoch boundaries.
pub fn validate_merge(
    existing: ReceiptBinding,
    incoming: ReceiptBinding,
) -> Result<(), ContractError> {
    // Wave59: neither side of a merge may itself be an invalid
    // binding (e.g. FieldProbe holding Proven smuggled in by merge).
    validate_binding(existing, false)?;
    validate_binding(incoming, false)?;
    // Wave59: Proven -> Established is a downgrade, and losing
    // ExhibitAnchor class at any state is a downgrade.
    // Wave91: Authorized ranked 0, so Authorized -> Claimed/Unknown/
    // Disproven merges escaped the downgrade guard.
    // Wave126: Claimed/Unknown/Disproven also collapsed to 0, so a
    // Disproven record merged back to Claimed/Unknown/Proven
    // (resurrection) and Claimed -> Unknown lost the claim silently.
    // Disproven is terminal: only Disproven may follow it. Moving
    // TO Disproven from a live state remains allowed (adjudication).
    fn rank(s: EpistemicState) -> u8 {
        match s {
            EpistemicState::Proven => 4,
            EpistemicState::Established => 3,
            EpistemicState::Authorized => 2,
            EpistemicState::Claimed => 1,
            EpistemicState::Unknown => 0,
            EpistemicState::Disproven => 0,
        }
    }
    if existing.epistemic_state == EpistemicState::Disproven
        && incoming.epistemic_state != EpistemicState::Disproven
    {
        return Err(ContractError::DowngradeForbidden);
    }
    if (existing.evidence_class == EvidenceClass::ExhibitAnchor
        && incoming.evidence_class == EvidenceClass::FieldProbe)
        // Adjudication to Disproven is allowed from Claimed/Unknown;
        // from Authorized and above it is a downgrade (wave91 pin).
        || (incoming.epistemic_state == EpistemicState::Disproven
            && rank(existing.epistemic_state) > rank(EpistemicState::Claimed))
        || (incoming.epistemic_state != EpistemicState::Disproven
            && rank(incoming.epistemic_state) < rank(existing.epistemic_state))
    {
        return Err(ContractError::DowngradeForbidden);
    }
    if incoming.world_hash != existing.world_hash || incoming.profile_id != existing.profile_id {
        return Err(ContractError::HashMismatch); // cross-world/profile merge
    }
    // Wave91: fingerprint drift inside a continuity-checked merge is
    // identity substitution for the same world/profile.
    if incoming.fingerprint_hash != existing.fingerprint_hash {
        return Err(ContractError::HashMismatch);
    }
    if incoming.epoch.0 < existing.epoch.0 {
        return Err(ContractError::HashMismatch); // epoch rollback
    }
    // Chain continuity required, except same-epoch FieldProbe scratch.
    let scratch = incoming.epoch.0 == existing.epoch.0
        && incoming.evidence_class == EvidenceClass::FieldProbe
        && existing.evidence_class == EvidenceClass::FieldProbe;
    // Wave126: same-epoch non-scratch merge is a silent branch —
    // two receipts claiming one epoch. Epoch must advance.
    if incoming.epoch.0 == existing.epoch.0 && !scratch {
        return Err(ContractError::HashMismatch);
    }
    if incoming.prev_hash != existing.payload_hash && !scratch {
        return Err(ContractError::HashMismatch);
    }
    // Wave162: payload cycling back to the existing prev hash, and
    // promotion leaping intermediate verification ranks, both
    // passed as ordinary advancing merges.
    if !scratch && incoming.payload_hash == existing.prev_hash {
        return Err(ContractError::HashMismatch);
    }
    if incoming.epistemic_state != EpistemicState::Disproven
        && rank(incoming.epistemic_state) > rank(existing.epistemic_state) + 1
    {
        return Err(ContractError::PromotionLeapForbidden);
    }
    Ok(())
}

// ---- single canonical SHA-256 (FIPS 180-4) + hex (canon S1, 2026-12-24) ----
// THE workspace implementation: std-only, zero dependencies, so every
// crate (incl. wasm cores) can shim to it without importing a transport
// or host. Other crates keep their public names as re-export shims;
// no second hand-rolled copy may land (differential corpus:
// organelle-equivalence/tests/canon_golden.rs). Direct `sha2`-crate
// call sites elsewhere compute the same specified digest; the named
// sha256_hex/hex helpers all resolve here.
/// Lowercase hex of arbitrary bytes.
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
/// Hex decode; `None` on odd length, non-hex, or non-ASCII input
/// (byte-slicing non-ASCII would panic). Uppercase accepted, matching
/// the `hex` crate and prior local helpers.
pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
pub fn hex(d: &Digest32) -> String {
    hex_encode(d)
}
pub fn unhex(s: &str) -> Option<Digest32> {
    hex_decode(s)?.try_into().ok()
}
/// SHA-256 of `data`, lowercase hex.
pub fn sha256_hex(data: &[u8]) -> String {
    hex_encode(&sha256(data))
}

// SHA-256 FIPS 180-4, same algorithm as case-routing ontology-core.
const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
pub fn sha256(data: &[u8]) -> Digest32 {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    // Wave91: process the message in place — the previous form copied
    // the whole input (plus padding) before hashing. Only the final
    // one or two padding blocks are materialized.
    fn compress(h: &mut [u32; 8], chunk: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (i, v) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    let bitlen = (data.len() as u64).wrapping_mul(8);
    let (blocks, tail) = data.as_chunks::<64>();
    for chunk in blocks {
        compress(&mut h, chunk);
    }
    // Padding: 0x80, zeros to offset 56, then the 64-bit bit length;
    // a tail of 56..=63 bytes needs a second block.
    let mut pad = [0u8; 128];
    pad[..tail.len()].copy_from_slice(tail);
    pad[tail.len()] = 0x80;
    let pad_len = if tail.len() < 56 { 64 } else { 128 };
    pad[pad_len - 8..pad_len].copy_from_slice(&bitlen.to_be_bytes());
    let (pad_blocks, _) = pad[..pad_len].as_chunks::<64>();
    for chunk in pad_blocks {
        compress(&mut h, chunk);
    }
    let mut out = [0u8; 32];
    for i in 0..8 {
        out[4 * i..4 * i + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn binding(ev: EvidenceClass, st: EpistemicState) -> ReceiptBinding {
        ReceiptBinding {
            epoch: EpochId(1),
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
    fn synthetic_never_authorized() {
        assert_eq!(
            validate_binding(
                binding(EvidenceClass::ExhibitAnchor, EpistemicState::Authorized),
                true
            ),
            Err(ContractError::SyntheticCannotBeAuthorized)
        );
        assert!(
            validate_binding(
                binding(EvidenceClass::ExhibitAnchor, EpistemicState::Authorized),
                false
            )
            .is_ok()
        );
        assert!(
            validate_binding(
                binding(EvidenceClass::FieldProbe, EpistemicState::Claimed),
                true
            )
            .is_ok()
        );
    }
    #[test]
    fn fieldprobe_never_promotes() {
        for st in [EpistemicState::Established, EpistemicState::Proven] {
            assert_eq!(
                validate_binding(binding(EvidenceClass::FieldProbe, st), false),
                Err(ContractError::FieldProbeCannotPromote)
            );
            assert!(validate_binding(binding(EvidenceClass::ExhibitAnchor, st), false).is_ok());
        }
    }
    #[test]
    fn lease_and_seal_quarantine_even_hashes_match() {
        // Paste bug regression: identical hashes, hard reason.
        for r in [
            QuarantineReason::LeaseConflict,
            QuarantineReason::UnverifiedSeal,
        ] {
            assert_eq!(
                check_fork(frame(r)),
                Err(ContractError::QuarantineActive(r))
            );
        }
    }
    #[test]
    fn hash_divergence_quarantines() {
        let mut f = frame(QuarantineReason::PrevHashMismatch);
        f.observed_prev = h(5);
        assert!(check_fork(f).is_err());
        let mut f = frame(QuarantineReason::DivergentMerkleRoot);
        f.remote_head = h(5);
        assert!(check_fork(f).is_err());
        // Mislabelled reason, divergent hashes: still quarantine.
        let mut f = frame(QuarantineReason::PrevHashMismatch);
        f.remote_head = h(5);
        assert!(check_fork(f).is_err());
        assert!(check_fork(frame(QuarantineReason::PrevHashMismatch)).is_ok());
        assert!(check_fork(frame(QuarantineReason::DivergentMerkleRoot)).is_ok());
    }
    #[test]
    fn reconciliation_rules() {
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
        let mut no_quorum = rec;
        no_quorum.quorum_met = false;
        assert_eq!(
            validate_reconciliation(f, no_quorum),
            Err(ContractError::QuorumRequired)
        );
        let mut bad_prev = rec;
        bad_prev.prev_hash = h(8);
        assert_eq!(
            validate_reconciliation(f, bad_prev),
            Err(ContractError::HashMismatch)
        );
    }
    #[test]
    fn merge_no_downgrade_no_chain_break() {
        let existing = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established);
        let mut incoming = binding(EvidenceClass::FieldProbe, EpistemicState::Claimed);
        incoming.epoch = EpochId(2);
        incoming.prev_hash = existing.payload_hash;
        assert_eq!(
            validate_merge(existing, incoming),
            Err(ContractError::DowngradeForbidden)
        );
        let mut ok = binding(EvidenceClass::ExhibitAnchor, EpistemicState::Established);
        ok.epoch = EpochId(2);
        ok.prev_hash = h(8);
        assert_eq!(
            validate_merge(existing, ok),
            Err(ContractError::HashMismatch)
        );
        ok.prev_hash = existing.payload_hash;
        assert!(validate_merge(existing, ok).is_ok());
    }
    #[test]
    fn go50_lock_single_source_frozen() {
        assert_eq!(GO50_TERMS.len(), 50);
        assert_eq!(GO50_TERMS[0], "ENTITY");
        assert_eq!(GO50_TERMS[49], "ATTUNEMENT");
        assert_eq!(
            sha256_hex(GO50_TERMS.join("\n").as_bytes()),
            "44cf9af5a13d3873ba5a4eccd48f05715a1bdee19381031d9e4861c58de1d1e8"
        );
        assert!(go50_contains("TERNARY_STATE") && !go50_contains("OBJECT"));
        let mut sorted = GO50_TERMS;
        sorted.sort_unstable();
        assert!(sorted.windows(2).all(|w| w[0] != w[1]), "duplicate seat");
    }
    #[test]
    fn fuzz_fork() {
        // Deterministic LCG fuzz: hard reasons always quarantine; ok only if
        // hashes equal AND reason is hash-class.
        let mut s: u64 = 0x2545F4914F6CDD1D;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let reasons = [
            QuarantineReason::PrevHashMismatch,
            QuarantineReason::DivergentMerkleRoot,
            QuarantineReason::LeaseConflict,
            QuarantineReason::UnverifiedSeal,
        ];
        for _ in 0..20_000 {
            let r = reasons[(next() % 4) as usize];
            let mut f = frame(r);
            if next() % 2 == 0 {
                f.remote_head = h((next() % 256) as u8);
            }
            if next() % 2 == 0 {
                f.observed_prev = h((next() % 256) as u8);
            }
            let hard = matches!(
                r,
                QuarantineReason::LeaseConflict | QuarantineReason::UnverifiedSeal
            );
            let diverged = f.local_head != f.remote_head || f.expected_prev != f.observed_prev;
            match check_fork(f) {
                Ok(()) => assert!(!hard && !diverged, "ok despite hard/diverged {:?}", f),
                Err(_) => assert!(hard || diverged, "quarantine without cause {:?}", f),
            }
        }
    }
}

#[cfg(test)]
mod lane1_regressions {
    use super::*;
    fn h(n: u8) -> ReceiptHash {
        ReceiptHash([n; 32])
    }
    fn b(ev: EvidenceClass, st: EpistemicState, epoch: u64) -> ReceiptBinding {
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
    fn fieldprobe_authorized_and_merge_rollback_rejected() {
        assert!(
            validate_binding(
                b(EvidenceClass::FieldProbe, EpistemicState::Authorized, 1),
                false
            )
            .is_err()
        );
        let ex = b(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 5);
        let mut inc = b(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 1);
        inc.prev_hash = ex.payload_hash;
        assert!(validate_merge(ex, inc).is_err(), "epoch rollback");
        let mut splice = b(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 5);
        splice.prev_hash = h(8);
        assert!(
            validate_merge(ex, splice).is_err(),
            "same-epoch exhibit splice"
        );
        let mut cross = b(EvidenceClass::ExhibitAnchor, EpistemicState::Established, 6);
        cross.prev_hash = ex.payload_hash;
        cross.profile_id = ProfileId(8);
        assert!(validate_merge(ex, cross).is_err(), "cross-profile");
    }
    #[test]
    fn reconciliation_epoch_reason_bound() {
        let f = ForkQuarantineFrame {
            epoch: EpochId(5),
            world_hash: WorldHash([9; 32]),
            local_head: h(1),
            remote_head: h(2),
            expected_prev: h(0),
            observed_prev: h(3),
            reason: QuarantineReason::PrevHashMismatch,
            release_requires_quorum: false,
        };
        let mut rec = ReconciliationReceipt {
            epoch: EpochId(1),
            world_hash: f.world_hash,
            prev_hash: h(1),
            local_head: h(1),
            remote_head: h(2),
            resolution: ForkResolution::SplitBothKept,
            reason: f.reason,
            quorum_met: true,
        };
        assert!(validate_reconciliation(f, rec).is_err());
        rec.epoch = EpochId(5);
        rec.reason = QuarantineReason::LeaseConflict;
        assert!(validate_reconciliation(f, rec).is_err());
    }
}
