//! Per-tick content-addressed journal (RE spec §6, "ours" construction).
//!
//! One record per tick, appended by the single leader thread after the
//! tick's delivery phase — the point at which the tick becomes atomic
//! (§13 crash policy: a tick with no journal record is a torn tick and a
//! run must never silently continue past one).
//!
//! Construction:
//! * `state_fold` — a rolling 64-bit fold over every actor's post-tick
//!   state digest, combined in actor-index order (cheap: one mix per
//!   actor per tick, no bulk hashing of state).
//! * `state_digest = SHA256(prev_state_digest ‖ state_fold ‖ tick)` —
//!   chains the state history.
//! * `digest = SHA256(canonical record bytes including prev_digest)` —
//!   the record's content address; each record commits to its
//!   predecessor, so the journal is a hash chain.
//!
//! The journal is an audit/replay-verification artifact: re-running the
//! same inputs must reproduce the same digest sequence (that is the
//! determinism gate). The chain is **unkeyed** SHA-256 over public
//! fields, so its tamper bound is stated honestly: `verify_chain`
//! detects naive edits — any single-field change, reorder, or splice
//! that does not recompute the chain — and enforces the structural
//! invariants of an engine-produced journal (records are exactly the
//! genesis record followed by ticks 1..=n, consecutive, with
//! `hlc_physical == tick`). A wholesale forgery or a mid-chain rewrite
//! that recomputes every downstream digest is **indistinguishable by
//! the chain alone**; completeness and authenticity against such an
//! adversary require the run-level [`JournalAnchor`] — the final
//! digest and record count, pinned out-of-band by the caller — checked
//! with [`verify_against_anchor`] (the ORL1 ReceiptAnchor pattern).
//! It is deliberately NOT a state-recovery log — no artifact of the
//! original system shows recovery being exercised, and this
//! construction does not pretend otherwise (§13/§14 of the spec).

use crate::sha256::sha256;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JournalRecord {
    /// Tick index, starting at 1. (Tick 0 is construction/`on_init`.)
    pub tick: u64,
    /// HLC physical component at this tick — the tick index itself,
    /// under the barrier synchrony property (§8).
    pub hlc_physical: u64,
    /// Largest HLC logical component reached by any actor this tick.
    pub hlc_logical: u64,
    /// Messages processed (drained) this tick, summed over actors.
    /// The spec's correctness oracle: must equal messages delivered
    /// in all prior ticks once mailboxes are empty (§4.2).
    pub processed: u64,
    /// Cumulative messages dropped by mailbox overflow from
    /// construction through the end of this tick (drop + count, §5).
    /// The genesis record (tick 0) carries the construction drops, so
    /// the last record's `dropped` always equals the engine's
    /// `dropped_total` — a journal-only audit reproduces the run's
    /// total drop count exactly. The per-tick delta is the difference
    /// of consecutive records.
    pub dropped: u64,
    /// Rolling fold of all actor state digests after this tick.
    pub state_fold: u64,
    /// Chained digest of the state history.
    pub state_digest: [u8; 32],
    /// Digest of the previous record ([0; 32] at genesis).
    pub prev_digest: [u8; 32],
    /// This record's content address.
    pub digest: [u8; 32],
}

impl JournalRecord {
    pub fn compute_state_digest(
        prev_state_digest: &[u8; 32],
        state_fold: u64,
        tick: u64,
    ) -> [u8; 32] {
        let mut buf = [0u8; 48];
        buf[..32].copy_from_slice(prev_state_digest);
        buf[32..40].copy_from_slice(&state_fold.to_le_bytes());
        buf[40..48].copy_from_slice(&tick.to_le_bytes());
        sha256(&buf)
    }

    /// Digest over every field except `digest` itself, in fixed order,
    /// little-endian — the canonical encoding.
    pub fn compute_digest(&self) -> [u8; 32] {
        let mut buf = [0u8; 136];
        buf[0..8].copy_from_slice(&self.tick.to_le_bytes());
        buf[8..16].copy_from_slice(&self.hlc_physical.to_le_bytes());
        buf[16..24].copy_from_slice(&self.hlc_logical.to_le_bytes());
        buf[24..32].copy_from_slice(&self.processed.to_le_bytes());
        buf[32..40].copy_from_slice(&self.dropped.to_le_bytes());
        buf[40..48].copy_from_slice(&self.state_fold.to_le_bytes());
        buf[48..80].copy_from_slice(&self.state_digest);
        buf[80..112].copy_from_slice(&self.prev_digest);
        buf[112..120].copy_from_slice(&self.tick.to_le_bytes());
        // Bytes 120..136 are a fixed domain separator so a journal
        // digest can never collide with a bare state digest preimage
        // layout.
        buf[120..136].copy_from_slice(b"graphapp-journal");
        sha256(&buf)
    }
}

/// Verify a journal chain end to end. Returns `Ok(last_tick)` (0 for an
/// empty journal) or `Err(i)` where `i` is the index of the first record
/// that fails linkage or digest recomputation — i.e. records `[0, i)`
/// are the verified prefix, and per the crash policy a run may roll
/// back to that prefix but must not continue past it silently.
///
/// Structural invariants of an engine-produced journal are enforced in
/// addition to the hash linkage: record `i` must carry `tick == i`
/// (the genesis record is tick 0, then ticks are strictly consecutive
/// from 1) and `hlc_physical == tick` (the barrier synchrony collapse,
/// §8). A fabricated chain that starts at tick 5, skips a tick, or
/// carries a physical stamp inconsistent with its tick is rejected at
/// the first offending record even if its digests recompute cleanly.
///
/// Bound (stated plainly): this detects edits that do not recompute
/// the chain, and structurally impossible chains. It cannot, by
/// itself, detect a recomputed rewrite or a tail truncation — use
/// [`verify_against_anchor`] with a pinned [`JournalAnchor`] for that.
pub fn verify_chain(records: &[JournalRecord]) -> Result<u64, usize> {
    let mut prev_digest = [0u8; 32];
    let mut prev_state = [0u8; 32];
    let mut last_tick = 0u64;
    for (i, r) in records.iter().enumerate() {
        if r.tick != i as u64 {
            return Err(i);
        }
        if r.hlc_physical != r.tick {
            return Err(i);
        }
        if r.prev_digest != prev_digest {
            return Err(i);
        }
        if r.state_digest != JournalRecord::compute_state_digest(&prev_state, r.state_fold, r.tick)
        {
            return Err(i);
        }
        if r.digest != r.compute_digest() {
            return Err(i);
        }
        prev_digest = r.digest;
        prev_state = r.state_digest;
        last_tick = r.tick;
    }
    Ok(last_tick)
}

/// A run-level head commitment over a journal: the record count and
/// the final record's digests. Publish/store it somewhere the journal's
/// holder does NOT control (append-only store, separate machine,
/// printed page — the anchor is only as trustworthy as its store's
/// independence), exactly the ORL1 `ReceiptAnchor` discipline.
/// [`verify_against_anchor`] then detects what the unkeyed chain
/// cannot: tail truncation (count shrinks), wholesale replacement and
/// recomputed mid-chain rewrites (head digest changes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JournalAnchor {
    /// Total records in the journal, genesis included.
    pub records: u64,
    /// `digest` of the final record.
    pub head_digest: [u8; 32],
    /// `state_digest` of the final record.
    pub head_state_digest: [u8; 32],
}

impl JournalAnchor {
    /// Capture the anchor of a journal slice. Returns `None` for an
    /// empty journal — an empty run has no head to pin, and an anchor
    /// check against it must fail rather than vacuously pass.
    pub fn of(records: &[JournalRecord]) -> Option<JournalAnchor> {
        records.last().map(|r| JournalAnchor {
            records: records.len() as u64,
            head_digest: r.digest,
            head_state_digest: r.state_digest,
        })
    }
}

/// Why an anchor check failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorError {
    /// The chain itself failed verification at this record index
    /// (the `verify_chain` bound applies first).
    Chain(usize),
    /// The journal is empty; there is no head to match the anchor.
    Empty,
    /// Record count differs from the anchor — the tail was truncated
    /// or extended after the anchor was taken.
    LengthMismatch { anchored: u64, found: u64 },
    /// The final record's digests differ from the anchor — the chain
    /// was replaced or rewritten (and recomputed) after anchoring.
    HeadMismatch,
}

/// Verify a journal against a pinned [`JournalAnchor`]: the chain must
/// verify on its own terms AND be exactly the chain the anchor was
/// taken from — same length, same head. Returns the last tick on
/// success. This is the strongest statement an unkeyed chain supports:
/// completeness and integrity *relative to the pinned head*, never
/// absolute provenance (a forgery anchored by its own author is still
/// a forgery — the anchor's store is the trust root, as in ORL1).
pub fn verify_against_anchor(
    records: &[JournalRecord],
    anchor: &JournalAnchor,
) -> Result<u64, AnchorError> {
    let last = verify_chain(records).map_err(AnchorError::Chain)?;
    let head = records.last().ok_or(AnchorError::Empty)?;
    if records.len() as u64 != anchor.records {
        return Err(AnchorError::LengthMismatch {
            anchored: anchor.records,
            found: records.len() as u64,
        });
    }
    if head.digest != anchor.head_digest || head.state_digest != anchor.head_state_digest {
        return Err(AnchorError::HeadMismatch);
    }
    Ok(last)
}
