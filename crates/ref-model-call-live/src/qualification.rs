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
    SealMismatch { pinned: String, computed: String },
    Unprobed { lane: String, model: String },
    Stale { lane: String, model: String, age_ms: u64 },
    CorpusMismatch { lane: String, model: String },
    NotServing { lane: String, model: String, outcome: String },
    PinRefused { lane: String, model: String, reason: String },
    NoQualifiedCandidate,
    AdmissionRateLimited,
    AdmissionConcurrencyLimited,
}

impl fmt::Display for QualificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCorpus => write!(f, "qualification corpus is empty"),
            Self::DuplicateCase(id) => write!(f, "duplicate corpus case id: {id}"),
            Self::SealMismatch { pinned, computed } => {
                write!(f, "corpus seal mismatch: pinned {pinned}, computed {computed}")
            }
            Self::Unprobed { lane, model } => {
                write!(f, "unprobed model hard-rejected: {lane}/{model}")
            }
            Self::Stale { lane, model, age_ms } => {
                write!(f, "stale snapshot hard-rejected: {lane}/{model} age {age_ms}ms")
            }
            Self::CorpusMismatch { lane, model } => {
                write!(f, "snapshot corpus mismatch hard-rejected: {lane}/{model}")
            }
            Self::NotServing { lane, model, outcome } => {
                write!(f, "not serving hard-rejected: {lane}/{model} outcome {outcome}")
            }
            Self::PinRefused { lane, model, reason } => {
                write!(f, "pin refused, no substitution: {lane}/{model}: {reason}")
            }
            Self::NoQualifiedCandidate => write!(f, "no qualified candidate"),
            Self::AdmissionRateLimited => write!(f, "admission rate limited (40 RPM)"),
            Self::AdmissionConcurrencyLimited => {
                write!(f, "admission concurrency limited (6 concurrent)")
            }
        }
    }
}
impl std::error::Error for QualificationError {}

impl SealedCorpus {
    fn compute_digest(version: &str, cases: &[CorpusCase]) -> String {
        // Length-prefixed canonical preimage; case order is part of
        // the seal (reordering is tampering).
        let mut pre = Vec::new();
        let mut push = |s: &str| {
            pre.extend_from_slice(&(s.len() as u64).to_be_bytes());
            pre.extend_from_slice(s.as_bytes());
        };
        push("organelle-qualification-corpus-v1");
        push(version);
        for c in cases {
            push(&c.id);
            push(&c.prompt);
            for r in &c.required {
                push("required");
                push(r);
            }
            for r in &c.forbidden {
                push("forbidden");
                push(r);
            }
        }
        sha256_hex(&pre)
    }

    pub fn seal(version: &str, cases: Vec<CorpusCase>) -> Result<Self, QualificationError> {
        if cases.is_empty() {
            return Err(QualificationError::EmptyCorpus);
        }
        let mut seen = std::collections::BTreeSet::new();
        for c in &cases {
            if !seen.insert(c.id.clone()) {
                return Err(QualificationError::DuplicateCase(c.id.clone()));
            }
        }
        let digest = Self::compute_digest(version, &cases);
        Ok(Self { version: version.to_string(), cases, digest })
    }

    pub fn verify_seal(&self) -> Result<(), QualificationError> {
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
    Serving { cases_passed: u32, cases_total: u32, latency_ms: u64 },
    Unavailable { http: u16 },
    Timeout,
    Truncated,
    ReasoningLeak,
    WrongModel { served: String },
    TransportError { message: String },
}

impl ProbeOutcome {
    fn label(&self) -> String {
        match self {
            Self::Serving { cases_passed, cases_total, .. } => {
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
    pub max_age_ms: u64,
    snapshots: BTreeMap<(String, String), Snapshot>,
}

impl QualificationRegistry {
    pub fn new(corpus: &SealedCorpus, max_age_ms: u64) -> Result<Self, QualificationError> {
        corpus.verify_seal()?;
        Ok(Self {
            corpus_digest: corpus.digest.clone(),
            max_age_ms,
            snapshots: BTreeMap::new(),
        })
    }

    /// Record a snapshot. Newer replaces older; an older snapshot
    /// never overwrites a newer one (replay of stale evidence).
    pub fn record(&mut self, snap: Snapshot) {
        let key = (snap.lane.clone(), snap.model.clone());
        match self.snapshots.get(&key) {
            Some(old) if old.probed_at_ms > snap.probed_at_ms => {}
            _ => {
                self.snapshots.insert(key, snap);
            }
        }
    }

    pub fn check(&self, lane: &str, model: &str, now_ms: u64) -> Result<&Snapshot, QualificationError> {
        let snap = self.snapshots.get(&(lane.to_string(), model.to_string())).ok_or_else(|| {
            QualificationError::Unprobed { lane: lane.into(), model: model.into() }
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
        if !snap.outcome.qualifies() {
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

/// Global admission: 40 RPM sliding window + 6 concurrent leases.
/// Injected clock; leases release explicitly or on drop of the
/// returned token count via [`Admission::release`].
#[derive(Debug, Clone)]
pub struct Admission {
    pub rpm_cap: usize,
    pub concurrent_cap: usize,
    admitted_at_ms: Vec<u64>,
    in_flight: usize,
}

impl Default for Admission {
    fn default() -> Self {
        Self::new(40, 6)
    }
}

impl Admission {
    pub fn new(rpm_cap: usize, concurrent_cap: usize) -> Self {
        Self { rpm_cap, concurrent_cap, admitted_at_ms: Vec::new(), in_flight: 0 }
    }

    pub fn admit(&mut self, now_ms: u64) -> Result<(), QualificationError> {
        self.admitted_at_ms.retain(|t| now_ms.saturating_sub(*t) < 60_000);
        if self.in_flight >= self.concurrent_cap {
            return Err(QualificationError::AdmissionConcurrencyLimited);
        }
        if self.admitted_at_ms.len() >= self.rpm_cap {
            return Err(QualificationError::AdmissionRateLimited);
        }
        self.admitted_at_ms.push(now_ms);
        self.in_flight += 1;
        Ok(())
    }

    pub fn release(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight
    }
}

/// Response containment classification. Anything but `Usable` is
/// quarantined: not returned as an answer, not counted as served.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Containment {
    Usable,
    Truncated,
    ReasoningLeak,
    WrongModel { served: String },
    Empty,
}

pub fn classify_response(
    requested_model: &str,
    served_model: Option<&str>,
    finish_reason: Option<&str>,
    content: &str,
    reasoning_content: Option<&str>,
) -> Containment {
    if let Some(served) = served_model {
        if served != requested_model {
            return Containment::WrongModel { served: served.to_string() };
        }
    }
    if finish_reason == Some("length") {
        return Containment::Truncated;
    }
    let leak_markers = ["<think>", "</think>", "chain-of-thought", "reasoning_content"];
    if leak_markers.iter().any(|m| content.contains(m)) {
        return Containment::ReasoningLeak;
    }
    if content.trim().is_empty() {
        // Reasoning-only response: the NIM reasoning-model habit.
        // It is a leak class, not an answer.
        if reasoning_content.map(|r| !r.trim().is_empty()).unwrap_or(false) {
            return Containment::ReasoningLeak;
        }
        return Containment::Empty;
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
        ProbeOutcome::Serving { cases_passed: 2, cases_total: 2, latency_ms: 100 }
    }

    #[test]
    fn sealed_corpus_tamper_refused() {
        let mut c = corpus();
        assert!(c.verify_seal().is_ok());
        c.cases[0].required = vec!["anything".into()];
        assert!(matches!(c.verify_seal(), Err(QualificationError::SealMismatch { .. })));
        // Reorder is tampering too.
        let mut c2 = corpus();
        c2.cases.reverse();
        assert!(c2.verify_seal().is_err());
        assert!(SealedCorpus::seal("v1", vec![]).is_err());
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
            ("partial", ProbeOutcome::Serving { cases_passed: 1, cases_total: 2, latency_ms: 1 }),
        ] {
            reg.record(snap(&c, m, 1_000, o));
            assert!(
                matches!(reg.check("nim", m, 2_000), Err(QualificationError::NotServing { .. })),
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
        reg.record(snap(&c, "dead-550b", 1_000, ProbeOutcome::Unavailable { http: 404 }));
        let candidates = vec![
            Candidate { lane: "nim".into(), model: "dead-550b".into() },
            Candidate { lane: "nim".into(), model: "good-120b".into() },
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
        assert_eq!(qualified_plan(&reg, &candidates, Some(&pin), 2_000).unwrap(), vec![pin]);
        // Unpinned: ordered qualified-only.
        assert_eq!(
            qualified_plan(&reg, &candidates, None, 2_000).unwrap(),
            vec![Candidate { lane: "nim".into(), model: "good-120b".into() }]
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
        for _ in 0..6 {
            a.admit(0).unwrap();
        }
        assert_eq!(a.admit(0), Err(QualificationError::AdmissionConcurrencyLimited));
        for _ in 0..6 {
            a.release();
        }
        // Fill the minute: 6 already admitted at t=0.
        for i in 0..34 {
            a.admit(1_000 + i).unwrap();
            a.release();
        }
        assert_eq!(a.admit(2_000), Err(QualificationError::AdmissionRateLimited));
        // Window slides: at t=60_001 the t=0 admissions expire but
        // t>=1000 ones remain (34), so exactly 6 more fit.
        for _ in 0..6 {
            a.admit(60_001).unwrap();
            a.release();
        }
        assert_eq!(a.admit(60_001), Err(QualificationError::AdmissionRateLimited));
    }

    #[test]
    fn containment_classes() {
        assert_eq!(
            classify_response("m120", Some("m120"), Some("stop"), "QUALIFIED", None),
            Containment::Usable
        );
        assert_eq!(
            classify_response("m120", Some("m30"), Some("stop"), "hi", None),
            Containment::WrongModel { served: "m30".into() }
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
        assert_eq!(classify_response("m120", None, Some("stop"), " ", None), Containment::Empty);
    }

    #[test]
    fn corpus_scoring_deterministic() {
        let c = corpus();
        assert!(c.cases[0].score("QUALIFIED"));
        assert!(!c.cases[0].score("<think>QUALIFIED</think>"));
        assert!(!c.cases[1].score("ok"));
    }
}
