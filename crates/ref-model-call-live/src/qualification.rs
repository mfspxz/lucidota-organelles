//! Model qualification registry + qualified-only routing (Wave 7,
//! from the 120B blitz spec, adjudicated in
//! `~/workspace/next-200-steps/nim-blitz.md`).
//!
//! Law implemented here, deterministically, no inference:
//! - **Hard-reject unprobed.** A (lane, model) with no snapshot, a
//!   stale snapshot, a snapshot against a different sealed corpus,
//!   or a non-serving snapshot is never routed to.
//! - **Sealed corpus.** Qualification probes run against a corpus
//!   whose digest is pinned; a tampered corpus refuses to seal and
//!   snapshots taken against another digest do not qualify.
//! - **Pin refusal.** A pinned candidate that is not qualified is
//!   refused loudly; pinning never falls back to another model
//!   (silent substitution is the defect this estate already paid
//!   for — see the crate pin contract).
//! - **Ordered qualified-only fallback.** Unpinned routing walks
//!   the caller's order and keeps only qualified candidates.
//! - **Admission cap.** Global 40 RPM sliding window, max 6
//!   concurrent leases, injected clock (no wall-clock reads here).
//! - **Containment.** Truncated (`finish_reason=length`),
//!   reasoning-leak, and served-model-mismatch responses are
//!   classified unusable, never laundered into answers.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// One sealed probe case. Scoring is deterministic: every required
/// substring present, no forbidden substring present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CorpusCase {
    pub id: String,
    pub prompt: String,
    pub required: Vec<String>,
    pub forbidden: Vec<String>,
}

impl CorpusCase {
    pub fn score(&self, answer: &str) -> bool {
        self.required.iter().all(|r| answer.contains(r.as_str()))
            && !self.forbidden.iter().any(|f| answer.contains(f.as_str()))
    }
}

/// A probe corpus with a pinned digest. Construct via
/// [`SealedCorpus::seal`]; deserialized corpora must pass
/// [`SealedCorpus::verify_seal`] before use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedCorpus {
    pub version: String,
    pub cases: Vec<CorpusCase>,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QualificationError {
    EmptyCorpus,
    DuplicateCase(String),
    InvalidCase(String),
    SealMismatch {
        pinned: String,
        computed: String,
    },
    Unprobed {
        lane: String,
        model: String,
    },
    Stale {
        lane: String,
        model: String,
        age_ms: u64,
    },
    CorpusMismatch {
        lane: String,
        model: String,
    },
    NotServing {
        lane: String,
        model: String,
        outcome: String,
    },
    PinRefused {
        lane: String,
        model: String,
        reason: String,
    },
    NoQualifiedCandidate,
    AdmissionRateLimited,
    AdmissionConcurrencyLimited,
    InvalidAdmissionLease,
}

impl fmt::Display for QualificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCorpus => write!(f, "qualification corpus is empty"),
            Self::DuplicateCase(id) => write!(f, "duplicate corpus case id: {id}"),
            Self::InvalidCase(why) => write!(f, "invalid corpus case: {why}"),
            Self::SealMismatch { pinned, computed } => {
                write!(
                    f,
                    "corpus seal mismatch: pinned {pinned}, computed {computed}"
                )
            }
            Self::Unprobed { lane, model } => {
                write!(f, "unprobed model hard-rejected: {lane}/{model}")
            }
            Self::Stale {
                lane,
                model,
                age_ms,
            } => {
                write!(
                    f,
                    "stale snapshot hard-rejected: {lane}/{model} age {age_ms}ms"
                )
            }
            Self::CorpusMismatch { lane, model } => {
                write!(f, "snapshot corpus mismatch hard-rejected: {lane}/{model}")
            }
            Self::NotServing {
                lane,
                model,
                outcome,
            } => {
                write!(
                    f,
                    "not serving hard-rejected: {lane}/{model} outcome {outcome}"
                )
            }
            Self::PinRefused {
                lane,
                model,
                reason,
            } => {
                write!(f, "pin refused, no substitution: {lane}/{model}: {reason}")
            }
            Self::NoQualifiedCandidate => write!(f, "no qualified candidate"),
            Self::AdmissionRateLimited => write!(f, "admission rate limited (40 RPM)"),
            Self::AdmissionConcurrencyLimited => {
                write!(f, "admission concurrency limited (6 concurrent)")
            }
            Self::InvalidAdmissionLease => {
                write!(
                    f,
                    "invalid admission lease: not an outstanding lease of this Admission"
                )
            }
        }
    }
}
impl std::error::Error for QualificationError {}

impl SealedCorpus {
    fn compute_digest(version: &str, cases: &[CorpusCase]) -> String {
        // Structured canonical preimage (v2): every level is tagged
        // and counted. v1 flattened fields with no case boundaries
        // or counts, so distinct corpora collided — e.g. cases
        // [(x,y,[],[]), ("required",z,[],[])] and [(x,y,[z],[])]
        // produced the identical preimage and seal. Case order is
        // part of the seal (reordering is tampering). Old v1 seals
        // fail verification / corpus-match: fail closed, re-seal.
        fn push(pre: &mut Vec<u8>, s: &str) {
            pre.extend_from_slice(&(s.len() as u64).to_be_bytes());
            pre.extend_from_slice(s.as_bytes());
        }
        fn push_count(pre: &mut Vec<u8>, tag: &str, n: usize) {
            push(pre, tag);
            pre.extend_from_slice(&(n as u64).to_be_bytes());
        }
        let mut pre = Vec::new();
        push(&mut pre, "organelle-qualification-corpus-v2");
        push(&mut pre, "version");
        push(&mut pre, version);
        push_count(&mut pre, "cases", cases.len());
        for c in cases {
            push(&mut pre, "case");
            push(&mut pre, "id");
            push(&mut pre, &c.id);
            push(&mut pre, "prompt");
            push(&mut pre, &c.prompt);
            push_count(&mut pre, "required", c.required.len());
            for r in &c.required {
                push(&mut pre, r);
            }
            push_count(&mut pre, "forbidden", c.forbidden.len());
            for r in &c.forbidden {
                push(&mut pre, r);
            }
        }
        sha256_hex(&pre)
    }

    fn validate(cases: &[CorpusCase]) -> Result<(), QualificationError> {
        if cases.is_empty() {
            return Err(QualificationError::EmptyCorpus);
        }
        let mut seen = std::collections::BTreeSet::new();
        for c in cases {
            if !seen.insert(c.id.clone()) {
                return Err(QualificationError::DuplicateCase(c.id.clone()));
            }
            // Degenerate scoring rules seal fine but prove nothing:
            // an empty required substring always passes, an empty
            // forbidden substring always fails, duplicates and
            // required∩forbidden are contradictory evidence.
            if c.id.is_empty() || c.prompt.is_empty() {
                return Err(QualificationError::InvalidCase(format!(
                    "case {:?} has empty id or prompt",
                    c.id
                )));
            }
            for (kind, list) in [("required", &c.required), ("forbidden", &c.forbidden)] {
                let mut uniq = std::collections::BTreeSet::new();
                for s in list {
                    if s.is_empty() || !uniq.insert(s) {
                        return Err(QualificationError::InvalidCase(format!(
                            "case {:?} {kind} has empty or duplicate entry {s:?}",
                            c.id
                        )));
                    }
                }
            }
            if c.required.iter().any(|r| c.forbidden.contains(r)) {
                return Err(QualificationError::InvalidCase(format!(
                    "case {:?} requires and forbids the same substring",
                    c.id
                )));
            }
        }
        Ok(())
    }

    pub fn seal(version: &str, cases: Vec<CorpusCase>) -> Result<Self, QualificationError> {
        Self::validate(&cases)?;
        let digest = Self::compute_digest(version, &cases);
        Ok(Self {
            version: version.to_string(),
            cases,
            digest,
        })
    }

    pub fn verify_seal(&self) -> Result<(), QualificationError> {
        // A deserialized corpus must satisfy the same invariants
        // seal() enforces; a matching digest over an empty or
        // duplicate-id corpus is not a seal.
        Self::validate(&self.cases)?;
        let computed = Self::compute_digest(&self.version, &self.cases);
        if computed != self.digest {
            return Err(QualificationError::SealMismatch {
                pinned: self.digest.clone(),
                computed,
            });
        }
        Ok(())
    }
}

/// What a probe observed. Only `Serving` with every corpus case
/// passed qualifies; every other outcome is a named refusal class
/// (404/503 = unavailable, timeout = failover class, truncation /
/// reasoning leak = containment class).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum ProbeOutcome {
    Serving {
        cases_passed: u32,
        cases_total: u32,
        latency_ms: u64,
    },
    Unavailable {
        http: u16,
    },
    Timeout,
    Truncated,
    ReasoningLeak,
    WrongModel {
        served: String,
    },
    TransportError {
        message: String,
    },
}

impl ProbeOutcome {
    fn label(&self) -> String {
        match self {
            Self::Serving {
                cases_passed,
                cases_total,
                ..
            } => {
                format!("serving {cases_passed}/{cases_total}")
            }
            Self::Unavailable { http } => format!("unavailable http {http}"),
            Self::Timeout => "timeout".into(),
            Self::Truncated => "truncated".into(),
            Self::ReasoningLeak => "reasoning_leak".into(),
            Self::WrongModel { served } => format!("wrong_model served={served}"),
            Self::TransportError { message } => format!("transport_error {message}"),
        }
    }
    fn qualifies(&self) -> bool {
        matches!(self, Self::Serving { cases_passed, cases_total, .. }
            if cases_total > &0 && cases_passed == cases_total)
    }
}

/// Timestamped availability snapshot for one exact (lane, model).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub lane: String,
    pub model: String,
    pub corpus_digest: String,
    pub probed_at_ms: u64,
    pub outcome: ProbeOutcome,
}

/// Qualification registry keyed by exact (lane, model). No fuzzy
/// matching, no aliasing: identity is exact or it is unprobed.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QualificationRegistry {
    pub corpus_digest: String,
    /// Case count of the sealed corpus. A Serving snapshot only
    /// qualifies when its cases_total equals this — 1/1 against a
    /// 2-case corpus (or 3/3 against anything) is not evidence.
    /// Default 0 (pre-binding serialized registries) fails closed.
    #[serde(default)]
    pub corpus_cases: u32,
    pub max_age_ms: u64,
    snapshots: BTreeMap<(String, String), Snapshot>,
}

impl QualificationRegistry {
    pub fn new(corpus: &SealedCorpus, max_age_ms: u64) -> Result<Self, QualificationError> {
        corpus.verify_seal()?;
        Ok(Self {
            corpus_digest: corpus.digest.clone(),
            corpus_cases: corpus.cases.len() as u32,
            max_age_ms,
            snapshots: BTreeMap::new(),
        })
    }

    /// Record a snapshot. Strictly newer replaces older; an older
    /// or equal-timestamp snapshot never overwrites (replay of
    /// stale evidence, including same-instant substitution).
    pub fn record(&mut self, snap: Snapshot) {
        let key = (snap.lane.clone(), snap.model.clone());
        match self.snapshots.get(&key) {
            Some(old) if old.probed_at_ms >= snap.probed_at_ms => {}
            _ => {
                self.snapshots.insert(key, snap);
            }
        }
    }

    pub fn check(
        &self,
        lane: &str,
        model: &str,
        now_ms: u64,
    ) -> Result<&Snapshot, QualificationError> {
        let snap = self
            .snapshots
            .get(&(lane.to_string(), model.to_string()))
            .ok_or_else(|| QualificationError::Unprobed {
                lane: lane.into(),
                model: model.into(),
            })?;
        if snap.corpus_digest != self.corpus_digest {
            return Err(QualificationError::CorpusMismatch {
                lane: lane.into(),
                model: model.into(),
            });
        }
        // Future-dated snapshots are not fresh evidence.
        if snap.probed_at_ms > now_ms || now_ms - snap.probed_at_ms > self.max_age_ms {
            return Err(QualificationError::Stale {
                lane: lane.into(),
                model: model.into(),
                age_ms: now_ms.saturating_sub(snap.probed_at_ms),
            });
        }
        let total_bound = match &snap.outcome {
            ProbeOutcome::Serving { cases_total, .. } => *cases_total == self.corpus_cases,
            _ => true,
        };
        if !total_bound || !snap.outcome.qualifies() {
            return Err(QualificationError::NotServing {
                lane: lane.into(),
                model: model.into(),
                outcome: snap.outcome.label(),
            });
        }
        Ok(snap)
    }

    pub fn is_qualified(&self, lane: &str, model: &str, now_ms: u64) -> bool {
        self.check(lane, model, now_ms).is_ok()
    }
}

/// One routing candidate in caller order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candidate {
    pub lane: String,
    pub model: String,
}

/// Qualified-only routing plan.
///
/// - `pinned = Some(c)`: `c` must be qualified or the plan is
///   refused (`PinRefused`) — never substituted, never reordered.
/// - `pinned = None`: candidates filtered to qualified, caller
///   order preserved; empty result is `NoQualifiedCandidate`.
pub fn qualified_plan(
    registry: &QualificationRegistry,
    candidates: &[Candidate],
    pinned: Option<&Candidate>,
    now_ms: u64,
) -> Result<Vec<Candidate>, QualificationError> {
    if let Some(pin) = pinned {
        registry.check(&pin.lane, &pin.model, now_ms).map_err(|e| {
            QualificationError::PinRefused {
                lane: pin.lane.clone(),
                model: pin.model.clone(),
                reason: e.to_string(),
            }
        })?;
        return Ok(vec![pin.clone()]);
    }
    let plan: Vec<Candidate> = candidates
        .iter()
        .filter(|c| registry.is_qualified(&c.lane, &c.model, now_ms))
        .cloned()
        .collect();
    if plan.is_empty() {
        return Err(QualificationError::NoQualifiedCandidate);
    }
    Ok(plan)
}

/// One outstanding admission lease. Non-`Clone`, consumed by
/// [`Admission::release`]: a lease can be released exactly once,
/// only to the `Admission` that issued it. There is no tokenless
/// release path, so no caller can release another caller's lease
/// or double-release into a silently saturating counter.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "an admission lease must be released via Admission::release"]
pub struct AdmissionLease {
    owner: u64,
    id: u64,
}

impl AdmissionLease {
    pub fn id(&self) -> u64 {
        self.id
    }
}

/// Global admission: 40 RPM sliding window + 6 concurrent leases.
/// Injected clock. Deliberately not `Clone`: cloning duplicated
/// the window/in-flight state, forking the cap into independent
/// counters that each admitted up to the full limit. Caps are
/// private for the same reason — a caller raising its own cap is
/// not admission control.
#[derive(Debug)]
pub struct Admission {
    rpm_cap: usize,
    concurrent_cap: usize,
    admitted_at_ms: Vec<u64>,
    owner: u64,
    next_lease_id: u64,
    outstanding: std::collections::BTreeSet<u64>,
}

impl Default for Admission {
    fn default() -> Self {
        Self::new(40, 6)
    }
}

impl Admission {
    pub fn new(rpm_cap: usize, concurrent_cap: usize) -> Self {
        static NEXT_OWNER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let owner = NEXT_OWNER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Self {
            rpm_cap,
            concurrent_cap,
            admitted_at_ms: Vec::new(),
            owner,
            next_lease_id: 1,
            outstanding: std::collections::BTreeSet::new(),
        }
    }

    pub fn rpm_cap(&self) -> usize {
        self.rpm_cap
    }

    pub fn concurrent_cap(&self) -> usize {
        self.concurrent_cap
    }

    pub fn admit(&mut self, now_ms: u64) -> Result<AdmissionLease, QualificationError> {
        self.admitted_at_ms
            .retain(|t| now_ms.saturating_sub(*t) < 60_000);
        if self.outstanding.len() >= self.concurrent_cap {
            return Err(QualificationError::AdmissionConcurrencyLimited);
        }
        if self.admitted_at_ms.len() >= self.rpm_cap {
            return Err(QualificationError::AdmissionRateLimited);
        }
        let id = self.next_lease_id;
        self.next_lease_id = id
            .checked_add(1)
            .ok_or(QualificationError::AdmissionConcurrencyLimited)?;
        self.admitted_at_ms.push(now_ms);
        self.outstanding.insert(id);
        Ok(AdmissionLease {
            owner: self.owner,
            id,
        })
    }

    /// Release exactly the lease `admit` issued. A lease from a
    /// different `Admission` (or one already released, were that
    /// representable) is refused and changes nothing.
    pub fn release(&mut self, lease: AdmissionLease) -> Result<(), QualificationError> {
        if lease.owner != self.owner || !self.outstanding.remove(&lease.id) {
            return Err(QualificationError::InvalidAdmissionLease);
        }
        Ok(())
    }

    pub fn in_flight(&self) -> usize {
        self.outstanding.len()
    }
}

/// Response containment classification. Anything but `Usable` is
/// quarantined: not returned as an answer, not counted as served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Containment {
    Usable,
    Truncated,
    ReasoningLeak,
    WrongModel {
        served: String,
    },
    /// The provider did not identify the served model (absent or
    /// blank). Identity unknown is not identity verified: never
    /// `Usable`, however clean the content looks.
    UnknownServedModel,
    Empty,
}

pub fn classify_response(
    requested_model: &str,
    served_model: Option<&str>,
    finish_reason: Option<&str>,
    content: &str,
    reasoning_content: Option<&str>,
) -> Containment {
    // Served-model identity: exact match, named mismatch, or
    // unknown. Unknown (None/blank) used to skip this check and
    // fall through to Usable on non-empty content — an unidentified
    // model laundered as the requested one. More specific defect
    // classes below (truncation/leak/empty) still win the label;
    // every path is quarantined, none reaches Usable.
    let served_unknown = match served_model {
        Some(served) if served == requested_model => false,
        Some(served) if !served.trim().is_empty() => {
            return Containment::WrongModel {
                served: served.to_string(),
            };
        }
        _ => true,
    };
    if finish_reason == Some("length") {
        return Containment::Truncated;
    }
    let leak_markers = [
        "<think>",
        "</think>",
        "chain-of-thought",
        "reasoning_content",
    ];
    if leak_markers.iter().any(|m| content.contains(m)) {
        return Containment::ReasoningLeak;
    }
    if content.trim().is_empty() {
        // Reasoning-only response: the NIM reasoning-model habit.
        // It is a leak class, not an answer.
        if reasoning_content
            .map(|r| !r.trim().is_empty())
            .unwrap_or(false)
        {
            return Containment::ReasoningLeak;
        }
        return Containment::Empty;
    }
    if served_unknown {
        return Containment::UnknownServedModel;
    }
    Containment::Usable
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corpus() -> SealedCorpus {
        SealedCorpus::seal(
            "v1",
            vec![
                CorpusCase {
                    id: "exact".into(),
                    prompt: "Reply with exactly: QUALIFIED".into(),
                    required: vec!["QUALIFIED".into()],
                    forbidden: vec!["<think>".into()],
                },
                CorpusCase {
                    id: "json".into(),
                    prompt: "Reply {\"ok\":true}".into(),
                    required: vec!["\"ok\"".into()],
                    forbidden: vec![],
                },
            ],
        )
        .unwrap()
    }

    fn snap(corpus: &SealedCorpus, model: &str, at: u64, outcome: ProbeOutcome) -> Snapshot {
        Snapshot {
            lane: "nim".into(),
            model: model.into(),
            corpus_digest: corpus.digest.clone(),
            probed_at_ms: at,
            outcome,
        }
    }

    fn serving() -> ProbeOutcome {
        ProbeOutcome::Serving {
            cases_passed: 2,
            cases_total: 2,
            latency_ms: 100,
        }
    }

    #[test]
    fn sealed_corpus_tamper_refused() {
        let mut c = corpus();
        assert!(c.verify_seal().is_ok());
        c.cases[0].required = vec!["anything".into()];
        assert!(matches!(
            c.verify_seal(),
            Err(QualificationError::SealMismatch { .. })
        ));
        // Reorder is tampering too.
        let mut c2 = corpus();
        c2.cases.reverse();
        assert!(c2.verify_seal().is_err());
        assert!(SealedCorpus::seal("v1", vec![]).is_err());
    }

    fn case(id: &str, prompt: &str, required: &[&str], forbidden: &[&str]) -> CorpusCase {
        CorpusCase {
            id: id.into(),
            prompt: prompt.into(),
            required: required.iter().map(|s| s.to_string()).collect(),
            forbidden: forbidden.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn seal_preimage_collision_pair_differs() {
        // The v1 collision: two cases vs one case with a required
        // entry flattened to the same field sequence.
        let two = SealedCorpus::seal(
            "v1",
            vec![case("x", "y", &[], &[]), case("required", "z", &[], &[])],
        )
        .unwrap();
        let one = SealedCorpus::seal("v1", vec![case("x", "y", &["z"], &[])]).unwrap();
        assert_ne!(two.digest, one.digest);
        // Cross-verification: one's seal does not verify the other.
        let mut forged = two.clone();
        forged.digest = one.digest.clone();
        assert!(matches!(
            forged.verify_seal(),
            Err(QualificationError::SealMismatch { .. })
        ));
        // Required/forbidden boundary and version/case regrouping.
        let a = SealedCorpus::seal("v1", vec![case("x", "y", &["forbidden", "z"], &[])]).unwrap();
        let b = SealedCorpus::seal("v1", vec![case("x", "y", &[], &["z"])]).unwrap();
        assert_ne!(a.digest, b.digest);
        // Deserialized empty / duplicate / degenerate corpora do
        // not verify even with a self-consistent digest.
        for bad_cases in [
            vec![],
            vec![case("x", "y", &[], &[]), case("x", "z", &[], &[])],
            vec![case("x", "y", &[""], &[])],
            vec![case("x", "y", &["a"], &["a"])],
        ] {
            let digest = SealedCorpus::compute_digest("v1", &bad_cases);
            let bad = SealedCorpus {
                version: "v1".into(),
                cases: bad_cases,
                digest,
            };
            assert!(bad.verify_seal().is_err());
            assert!(QualificationRegistry::new(&bad, 60_000).is_err());
        }
    }

    #[test]
    fn snapshot_total_bound_to_corpus_and_equal_ts_no_overwrite() {
        let c = corpus(); // 2 cases
        let mut reg = QualificationRegistry::new(&c, 60_000).unwrap();
        for (m, passed, total) in [("one-of-one", 1, 1), ("three-of-three", 3, 3)] {
            reg.record(snap(
                &c,
                m,
                1_000,
                ProbeOutcome::Serving {
                    cases_passed: passed,
                    cases_total: total,
                    latency_ms: 1,
                },
            ));
            assert!(
                matches!(
                    reg.check("nim", m, 2_000),
                    Err(QualificationError::NotServing { .. })
                ),
                "{m}"
            );
        }
        reg.record(snap(&c, "good-120b", 1_000, serving()));
        // Equal-timestamp substitution cannot downgrade evidence.
        reg.record(snap(&c, "good-120b", 1_000, ProbeOutcome::Timeout));
        assert!(reg.is_qualified("nim", "good-120b", 2_000));
    }

    #[test]
    fn unprobed_stale_mismatch_notserving_hard_rejected() {
        let c = corpus();
        let mut reg = QualificationRegistry::new(&c, 60_000).unwrap();
        // Unprobed.
        assert!(matches!(
            reg.check("nim", "ghost-550b", 1_000),
            Err(QualificationError::Unprobed { .. })
        ));
        reg.record(snap(&c, "good-120b", 1_000, serving()));
        assert!(reg.is_qualified("nim", "good-120b", 2_000));
        // Stale + future-dated.
        assert!(matches!(
            reg.check("nim", "good-120b", 1_000 + 60_001),
            Err(QualificationError::Stale { .. })
        ));
        assert!(matches!(
            reg.check("nim", "good-120b", 999),
            Err(QualificationError::Stale { .. })
        ));
        // Corpus mismatch.
        let mut bad = snap(&c, "other", 1_000, serving());
        bad.corpus_digest = "00".repeat(32);
        reg.record(bad);
        assert!(matches!(
            reg.check("nim", "other", 2_000),
            Err(QualificationError::CorpusMismatch { .. })
        ));
        // Not serving classes, incl. partial corpus pass.
        for (m, o) in [
            ("dead-550b", ProbeOutcome::Unavailable { http: 404 }),
            ("slow", ProbeOutcome::Timeout),
            ("trunc", ProbeOutcome::Truncated),
            ("leak", ProbeOutcome::ReasoningLeak),
            (
                "partial",
                ProbeOutcome::Serving {
                    cases_passed: 1,
                    cases_total: 2,
                    latency_ms: 1,
                },
            ),
        ] {
            reg.record(snap(&c, m, 1_000, o));
            assert!(
                matches!(
                    reg.check("nim", m, 2_000),
                    Err(QualificationError::NotServing { .. })
                ),
                "{m}"
            );
        }
        // Older snapshot never overwrites newer evidence.
        reg.record(snap(&c, "good-120b", 500, ProbeOutcome::Timeout));
        assert!(reg.is_qualified("nim", "good-120b", 2_000));
    }

    #[test]
    fn pin_refusal_never_substitutes() {
        let c = corpus();
        let mut reg = QualificationRegistry::new(&c, 60_000).unwrap();
        reg.record(snap(&c, "good-120b", 1_000, serving()));
        reg.record(snap(
            &c,
            "dead-550b",
            1_000,
            ProbeOutcome::Unavailable { http: 404 },
        ));
        let candidates = vec![
            Candidate {
                lane: "nim".into(),
                model: "dead-550b".into(),
            },
            Candidate {
                lane: "nim".into(),
                model: "good-120b".into(),
            },
        ];
        // Pinned dead model refused even though a qualified
        // fallback exists in the list.
        let pin = candidates[0].clone();
        assert!(matches!(
            qualified_plan(&reg, &candidates, Some(&pin), 2_000),
            Err(QualificationError::PinRefused { .. })
        ));
        // Pinned qualified = exactly that one.
        let pin = candidates[1].clone();
        assert_eq!(
            qualified_plan(&reg, &candidates, Some(&pin), 2_000).unwrap(),
            vec![pin]
        );
        // Unpinned: ordered qualified-only.
        assert_eq!(
            qualified_plan(&reg, &candidates, None, 2_000).unwrap(),
            vec![Candidate {
                lane: "nim".into(),
                model: "good-120b".into()
            }]
        );
        // None qualified = loud empty.
        assert!(matches!(
            qualified_plan(&reg, &candidates[..1], None, 2_000),
            Err(QualificationError::NoQualifiedCandidate)
        ));
    }

    #[test]
    fn admission_40rpm_6_concurrent() {
        let mut a = Admission::default();
        let mut leases = Vec::new();
        for _ in 0..6 {
            leases.push(a.admit(0).unwrap());
        }
        assert_eq!(a.in_flight(), 6);
        assert_eq!(
            a.admit(0).unwrap_err(),
            QualificationError::AdmissionConcurrencyLimited
        );
        for lease in leases {
            a.release(lease).unwrap();
        }
        assert_eq!(a.in_flight(), 0);
        // Fill the minute: 6 already admitted at t=0.
        for i in 0..34 {
            let lease = a.admit(1_000 + i).unwrap();
            a.release(lease).unwrap();
        }
        assert_eq!(
            a.admit(2_000).unwrap_err(),
            QualificationError::AdmissionRateLimited
        );
        // Window slides: at t=60_001 the t=0 admissions expire but
        // t>=1000 ones remain (34), so exactly 6 more fit.
        for _ in 0..6 {
            let lease = a.admit(60_001).unwrap();
            a.release(lease).unwrap();
        }
        assert_eq!(
            a.admit(60_001).unwrap_err(),
            QualificationError::AdmissionRateLimited
        );
    }

    #[test]
    fn admission_lease_token_bound_to_issuer() {
        // A lease releases only against its issuing Admission; a
        // foreign lease is refused and frees nothing on either side.
        // (Admission/AdmissionLease are non-Clone by construction —
        // the cap cannot be forked by copying state.)
        let mut a = Admission::new(40, 1);
        let mut b = Admission::new(40, 1);
        let lease_a = a.admit(0).unwrap();
        let lease_b = b.admit(0).unwrap();
        assert_eq!(
            a.release(lease_b),
            Err(QualificationError::InvalidAdmissionLease)
        );
        assert_eq!(a.in_flight(), 1);
        assert_eq!(b.in_flight(), 1);
        // The refused foreign lease did not consume a's slot: still capped.
        assert_eq!(
            a.admit(0).unwrap_err(),
            QualificationError::AdmissionConcurrencyLimited
        );
        a.release(lease_a).unwrap();
        assert_eq!(a.in_flight(), 0);
        let lease_a2 = a.admit(0).unwrap();
        a.release(lease_a2).unwrap();
    }

    #[test]
    fn containment_classes() {
        assert_eq!(
            classify_response("m120", Some("m120"), Some("stop"), "QUALIFIED", None),
            Containment::Usable
        );
        assert_eq!(
            classify_response("m120", Some("m30"), Some("stop"), "hi", None),
            Containment::WrongModel {
                served: "m30".into()
            }
        );
        assert_eq!(
            classify_response("m120", None, Some("length"), "partial", None),
            Containment::Truncated
        );
        assert_eq!(
            classify_response("m120", None, Some("stop"), "", Some("thinking...")),
            Containment::ReasoningLeak
        );
        assert_eq!(
            classify_response("m120", None, Some("stop"), "<think>x</think>hi", None),
            Containment::ReasoningLeak
        );
        assert_eq!(
            classify_response("m120", None, Some("stop"), " ", None),
            Containment::Empty
        );
        // Unknown served model: clean content is still not Usable.
        assert_eq!(
            classify_response("m120", None, Some("stop"), "QUALIFIED", None),
            Containment::UnknownServedModel
        );
        assert_eq!(
            classify_response("m120", Some(""), Some("stop"), "QUALIFIED", None),
            Containment::UnknownServedModel
        );
        assert_eq!(
            classify_response("m120", Some("  "), None, "QUALIFIED", None),
            Containment::UnknownServedModel
        );
    }

    #[test]
    fn corpus_scoring_deterministic() {
        let c = corpus();
        assert!(c.cases[0].score("QUALIFIED"));
        assert!(!c.cases[0].score("<think>QUALIFIED</think>"));
        assert!(!c.cases[1].score("ok"));
    }
}
