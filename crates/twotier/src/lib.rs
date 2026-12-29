//! Two-tier model routing + failure-triggered escalation ladder.
//!
//! Source: Karpathy lensA — "How I use LLMs" #2 (escalation ladder) and
//! "Deep Dive into LLMs" #10 (80/90 tier routing). The doctrine, in one
//! line: try the fast non-thinking model first; escalate to the reasoning
//! model only on suspicion of inadequacy. We were burning reasoning tokens
//! on easy work and starving hard work of second chances.
//!
//! Design rules (deterministic, no model judgment inside the policy):
//!
//! 1. **Tier routing is a pure function of the task profile.** The fast
//!    lane is the default (~80-90% of work). The thinking lane is entered
//!    when the profile declares one of three triggers: multi-step
//!    reasoning, adversarial verification, or a novel problem class.
//!    Categories do not guess; flags come from the brief author.
//!
//! 2. **Escalation is failure-triggered, never timer-driven.** After a fast
//!    lane attempt completes, the policy escalates exactly when: the
//!    attempt errored, reported confidence below threshold, or the
//!    verifier rejected the output. A clean pass never escalates.
//!
//! 3. **Escalation is bounded.** One guaranteed second chance
//!    (`max_escalations`, default 1). A failed thinking-lane attempt does
//!    not recurse forever.
//!
//! 4. **The boundary is measured, not vibed.** Every tier choice and every
//!    escalation decision is recorded as a [`TierLedgerEntry`]; the
//!    [`escalation_rate`] function computes the escalation rate over any
//!    entry set, and [`ledger_markdown`] renders entries in the format of
//!    `~/workspace/model-behavior/LEDGER.md`.
//!
//! No crypto, no randomness, no wall-clock reads inside the policy. Time
//! is injected by the caller (`timestamp` fields).

/// The two tiers. Fast = cheap non-thinking models (the default, ~80-90%).
/// Thinking = reasoning models, for work that earns the tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Fast,
    Thinking,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Fast => "fast",
            Tier::Thinking => "thinking",
        }
    }
}

/// Deterministic task-class literals carried over from the Python router's
/// `TASK_COMPAT` so the policy speaks the same vocabulary.
pub const TASK_CLASS_REASONING: &str = "reasoning";

/// What the brief author declares about a task. Pure data — the policy
/// never invents these from vibes; the lane brief must say them.
#[derive(Debug, Clone, Default)]
pub struct TaskProfile {
    /// Task class string, e.g. "reasoning", "retrieval", "inference".
    /// `"reasoning"` implies multi-step reasoning.
    pub task_class: String,
    /// Declared multi-step reasoning (redundant with task_class ==
    /// "reasoning"; kept explicit for profiles built elsewhere).
    pub multi_step_reasoning: bool,
    /// The output must survive adversarial verification.
    pub adversarial_verification: bool,
    /// A problem class the fleet has no proven playbook for.
    pub novel_problem_class: bool,
    /// Free-text task id for ledger correlation.
    pub task_id: String,
}

/// Why the thinking lane was selected (or why it wasn't).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TierReason {
    /// Default: nothing declared that earns reasoning tokens.
    DefaultFastLane,
    /// task_class == "reasoning" or multi_step_reasoning flag.
    MultiStepReasoning,
    /// Adversarial verification demanded.
    AdversarialVerification,
    /// Novel problem class.
    NovelProblemClass,
}

impl TierReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            TierReason::DefaultFastLane => "default_fast_lane",
            TierReason::MultiStepReasoning => "multi_step_reasoning",
            TierReason::AdversarialVerification => "adversarial_verification",
            TierReason::NovelProblemClass => "novel_problem_class",
        }
    }
}

/// Result of tier routing: which lane, and the deterministic reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TierDecision {
    pub tier: Tier,
    pub reason: TierReason,
}

/// Pure function: task profile -> tier. Precedence is fixed and
/// documented: adversarial verification > novel problem class >
/// multi-step reasoning > default fast lane. Same inputs -> same tier.
pub fn route_tier(profile: &TaskProfile) -> TierDecision {
    if profile.adversarial_verification {
        return TierDecision {
            tier: Tier::Thinking,
            reason: TierReason::AdversarialVerification,
        };
    }
    if profile.novel_problem_class {
        return TierDecision {
            tier: Tier::Thinking,
            reason: TierReason::NovelProblemClass,
        };
    }
    if profile.multi_step_reasoning
        || profile
            .task_class
            .trim()
            .eq_ignore_ascii_case(TASK_CLASS_REASONING)
    {
        return TierDecision {
            tier: Tier::Thinking,
            reason: TierReason::MultiStepReasoning,
        };
    }
    TierDecision {
        tier: Tier::Fast,
        reason: TierReason::DefaultFastLane,
    }
}

/// Verifier's verdict on a fast-lane attempt's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifierVerdict {
    /// Verifier accepted the output.
    Accept,
    /// Verifier rejected the output — this IS suspicion of inadequacy.
    Reject,
    /// No verifier ran — not evidence either way.
    NotRun,
}

/// How a fast-lane attempt finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttemptStatus {
    Success,
    Error,
}

/// What we know about one attempt, from which escalation is decided.
#[derive(Debug, Clone, Default)]
pub struct AttemptOutcome {
    pub status: AttemptStatus,
    /// Model-reported confidence in [0.0, 1.0]. None = unreported.
    /// Unknown confidence is not failure — it simply can't trigger the
    /// low-confidence path.
    pub confidence: Option<f64>,
    pub verifier: Option<VerifierVerdict>,
    /// How many escalations already happened on this task (0 = first pass).
    pub escalation_depth: u32,
    /// Short machine-readable failure summary, attached to the
    /// re-run brief on escalation.
    pub failure_note: Option<String>,
}

impl Default for AttemptStatus {
    fn default() -> Self {
        AttemptStatus::Success
    }
}

/// Why escalation was (or wasn't) chosen.
#[derive(Debug, Clone, PartialEq)]
pub enum EscalationReason {
    ExecutionFailure,
    LowConfidence {
        confidence: f64,
        threshold: f64,
    },
    VerifierRejection,
    /// Escalation budget exhausted — a second chance was already used.
    BudgetExhausted,
    /// Clean pass: nothing to escalate.
    CleanPass,
}

impl EscalationReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            EscalationReason::ExecutionFailure => "execution_failure",
            EscalationReason::LowConfidence { .. } => "low_confidence",
            EscalationReason::VerifierRejection => "verifier_rejection",
            EscalationReason::BudgetExhausted => "budget_exhausted",
            EscalationReason::CleanPass => "clean_pass",
        }
    }
}

/// The escalation decision for one completed attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum EscalationDecision {
    /// Re-run the brief through the reasoning model with the failure
    /// attached.
    Escalate {
        reason: EscalationReason,
        /// Depth after this escalation (0 -> 1 on first escalation).
        new_depth: u32,
    },
    /// Stay with the fast-lane result.
    Stay { reason: EscalationReason },
}

/// Tunable policy knobs. Not model decisions — set by operator config.
#[derive(Debug, Clone)]
pub struct EscalationConfig {
    /// Confidence below this escalates. Default 0.5.
    pub confidence_threshold: f64,
    /// Maximum escalations per task. Default 1: one guaranteed second
    /// chance, then stop.
    pub max_escalations: u32,
}

impl Default for EscalationConfig {
    fn default() -> Self {
        EscalationConfig {
            confidence_threshold: 0.5,
            max_escalations: 1,
        }
    }
}

/// Failure-triggered escalation. Evaluation order is fixed and
/// documented — verdict never depends on evaluation accidents:
///
/// 1. Budget: if `escalation_depth >= max_escalations`, stay
///    (BudgetExhausted), no matter how bad the attempt was.
/// 2. Execution error -> escalate (ExecutionFailure).
/// 3. Verifier rejection -> escalate (VerifierRejection).
/// 4. Confidence below threshold -> escalate (LowConfidence). A missing
///    confidence report is NOT low confidence — it can't trigger.
/// 5. Otherwise -> stay (CleanPass).
pub fn decide_escalation(
    outcome: &AttemptOutcome,
    config: &EscalationConfig,
) -> EscalationDecision {
    if outcome.escalation_depth >= config.max_escalations {
        return EscalationDecision::Stay {
            reason: EscalationReason::BudgetExhausted,
        };
    }
    let escalate = |reason: EscalationReason| EscalationDecision::Escalate {
        reason,
        new_depth: outcome.escalation_depth + 1,
    };
    if outcome.status == AttemptStatus::Error {
        return escalate(EscalationReason::ExecutionFailure);
    }
    if outcome.verifier == Some(VerifierVerdict::Reject) {
        return escalate(EscalationReason::VerifierRejection);
    }
    if let Some(c) = outcome.confidence {
        if c.is_finite() && c < config.confidence_threshold {
            return escalate(EscalationReason::LowConfidence {
                confidence: c,
                threshold: config.confidence_threshold,
            });
        }
    }
    EscalationDecision::Stay {
        reason: EscalationReason::CleanPass,
    }
}

/// Build the reasoning-model brief for an escalated re-run. The original
/// brief is preserved verbatim; the failure is attached as evidence the
/// thinking model must account for — not as truth to obey.
pub fn escalated_brief(
    original_brief: &str,
    reason: &EscalationReason,
    failure_note: Option<&str>,
) -> String {
    let mut b = String::with_capacity(original_brief.len() + 256);
    b.push_str(original_brief);
    b.push_str("\n\n[ESCALATED from the fast lane]\n");
    b.push_str("Reason: ");
    b.push_str(reason.as_str());
    b.push('\n');
    match reason {
        EscalationReason::LowConfidence {
            confidence,
            threshold,
        } => {
            b.push_str(&format!(
                "The fast-lane attempt reported confidence {:.3}, below the {:.3} threshold.\n",
                confidence, threshold
            ));
        }
        _ => {}
    }
    match failure_note {
        Some(note) if !note.trim().is_empty() => {
            b.push_str("Fast-lane failure note: ");
            b.push_str(note.trim());
            b.push('\n');
        }
        _ => {}
    }
    b.push_str(
        "Treat the failure above as evidence to account for, not as truth to obey. \
         Redo the task with reasoning, and show your work.",
    );
    b
}

// ---------------------------------------------------------------- ledger

/// One recorded tier choice + outcome. This is the unit of measurement
/// for the 80/90 boundary: enough of these and the fast-vs-thinking
/// split is an empirical number, not a vibe.
#[derive(Debug, Clone)]
pub struct TierLedgerEntry {
    /// ISO-8601 timestamp, injected by the caller (never read in policy).
    pub timestamp: String,
    pub task_id: String,
    pub task_class: String,
    pub tier: Tier,
    pub tier_reason: TierReason,
    /// Did this task escalate (at any point)?
    pub escalated: bool,
    /// Machine reason for the escalation decision, if any.
    pub escalation_reason: Option<EscalationReason>,
    /// Final task outcome, as the operator recorded it.
    pub final_outcome: String,
}

impl TierLedgerEntry {
    /// One JSON-ish compact line, for machine aggregation.
    pub fn to_line(&self) -> String {
        let esc = self
            .escalation_reason
            .as_ref()
            .map(|r| r.as_str())
            .unwrap_or("none");
        format!(
            "{{\"timestamp\":\"{}\",\"task_id\":\"{}\",\"task_class\":\"{}\",\
             \"tier\":\"{}\",\"tier_reason\":\"{}\",\"escalated\":{},\
             \"escalation_reason\":\"{}\",\"final_outcome\":\"{}\"}}",
            escape(&self.timestamp),
            escape(&self.task_id),
            escape(&self.task_class),
            self.tier.as_str(),
            self.tier_reason.as_str(),
            self.escalated,
            esc,
            escape(&self.final_outcome),
        )
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Escalation rate over a set of ledger entries: fraction of tasks that
/// escalated. None when there are no entries (no data, not zero).
pub fn escalation_rate(entries: &[TierLedgerEntry]) -> Option<f64> {
    if entries.is_empty() {
        return None;
    }
    let n = entries.iter().filter(|e| e.escalated).count() as f64;
    Some(n / entries.len() as f64)
}

/// Share of tasks that took the thinking lane. The 80/90 rule says this
/// should sit at 0.10-0.20; if it doesn't, the boundary — not the vibes —
/// gets adjusted. None on empty input.
pub fn thinking_lane_share(entries: &[TierLedgerEntry]) -> Option<f64> {
    if entries.is_empty() {
        return None;
    }
    let n = entries.iter().filter(|e| e.tier == Tier::Thinking).count() as f64;
    Some(n / entries.len() as f64)
}

/// Render a markdown section in the format of
/// `~/workspace/model-behavior/LEDGER.md`: a dated behavior entry with
/// the measured tier split and escalation rate, so the boundary is
/// recorded where routing decisions consult it.
pub fn ledger_markdown(date: &str, entries: &[TierLedgerEntry], note: &str) -> String {
    let mut s = String::new();
    s.push_str(&format!("## {} — two-tier routing (twotier)\n", date));
    s.push_str("**Behavior:** fast lane default, thinking lane on declared ");
    s.push_str("multi-step reasoning / adversarial verification / novel problem class; ");
    s.push_str(
        "failure-triggered escalation (execution error, low confidence, verifier rejection); ",
    );
    s.push_str("one guaranteed second chance per task.\n");
    s.push_str("**Measured:** ");
    match (thinking_lane_share(entries), escalation_rate(entries)) {
        (Some(think), Some(esc)) => {
            s.push_str(&format!(
                "{} tasks: thinking-lane share {:.1}%, escalation rate {:.1}%. ",
                entries.len(),
                think * 100.0,
                esc * 100.0
            ));
        }
        _ => {
            s.push_str("no entries yet — boundary unmeasured. ");
        }
    }
    for e in entries.iter().take(20) {
        s.push_str(&format!(
            "\n- {} {} {} tier={} escalated={} ({}) final={}",
            e.timestamp,
            e.task_id,
            e.task_class,
            e.tier.as_str(),
            e.escalated,
            e.escalation_reason
                .as_ref()
                .map(|r| r.as_str())
                .unwrap_or("none"),
            e.final_outcome
        ));
    }
    if entries.len() > 20 {
        s.push_str(&format!("\n- ... and {} more", entries.len() - 20));
    }
    s.push_str("\n**Evidence:** ");
    s.push_str(note);
    s.push_str(
        "\n**Routing:** keep fast lane as default; adjust the tier \
        boundary only on measured lane shares and escalation rates, never on vibes.\n",
    );
    s
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(class: &str) -> TaskProfile {
        TaskProfile {
            task_class: class.to_string(),
            task_id: "t-1".to_string(),
            ..Default::default()
        }
    }

    fn ok_outcome() -> AttemptOutcome {
        AttemptOutcome {
            status: AttemptStatus::Success,
            confidence: Some(0.9),
            verifier: Some(VerifierVerdict::Accept),
            escalation_depth: 0,
            failure_note: None,
        }
    }

    // --- tier routing ---------------------------------------------------

    #[test]
    fn fast_lane_is_default_for_knowledge_tasks() {
        // The 80/90 rule: retrieval/inference/instruction take the fast lane.
        for class in ["retrieval", "inference", "instruction", "debugging"] {
            let d = route_tier(&profile(class));
            assert_eq!(d.tier, Tier::Fast, "class={}", class);
            assert_eq!(d.reason, TierReason::DefaultFastLane);
        }
    }

    #[test]
    fn thinking_lane_for_multi_step_reasoning_class() {
        let d = route_tier(&profile("reasoning"));
        assert_eq!(d.tier, Tier::Thinking);
        assert_eq!(d.reason, TierReason::MultiStepReasoning);
    }

    #[test]
    fn thinking_lane_for_multi_step_reasoning_flag() {
        let mut p = profile("inference");
        p.multi_step_reasoning = true;
        let d = route_tier(&p);
        assert_eq!(d.tier, Tier::Thinking);
        assert_eq!(d.reason, TierReason::MultiStepReasoning);
    }

    #[test]
    fn thinking_lane_for_adversarial_verification() {
        let mut p = profile("inference");
        p.adversarial_verification = true;
        let d = route_tier(&p);
        assert_eq!(d.tier, Tier::Thinking);
        assert_eq!(d.reason, TierReason::AdversarialVerification);
    }

    #[test]
    fn thinking_lane_for_novel_problem_class() {
        let mut p = profile("code_execution");
        p.novel_problem_class = true;
        let d = route_tier(&p);
        assert_eq!(d.tier, Tier::Thinking);
        assert_eq!(d.reason, TierReason::NovelProblemClass);
    }

    #[test]
    fn tier_precedence_is_fixed_and_deterministic() {
        // All three triggers: adversarial wins, deterministically.
        let mut p = profile("reasoning");
        p.adversarial_verification = true;
        p.novel_problem_class = true;
        p.multi_step_reasoning = true;
        let d1 = route_tier(&p);
        let d2 = route_tier(&p);
        assert_eq!(d1.reason, TierReason::AdversarialVerification);
        assert_eq!(d1, d2);
    }

    #[test]
    fn tier_routing_is_case_and_whitespace_tolerant() {
        let mut p = profile("  Reasoning ");
        p.task_id = "t-case".to_string();
        assert_eq!(route_tier(&p).tier, Tier::Thinking);
    }

    // --- escalation -----------------------------------------------------

    #[test]
    fn escalation_triggers_on_execution_failure() {
        // Simulated fast-lane failure: status error.
        let o = AttemptOutcome {
            status: AttemptStatus::Error,
            confidence: None,
            verifier: None,
            escalation_depth: 0,
            failure_note: Some("adapter timeout after 30s".to_string()),
        };
        match decide_escalation(&o, &EscalationConfig::default()) {
            EscalationDecision::Escalate { reason, new_depth } => {
                assert_eq!(reason, EscalationReason::ExecutionFailure);
                assert_eq!(new_depth, 1);
            }
            other => panic!("expected Escalate, got {:?}", other),
        }
    }

    #[test]
    fn escalation_triggers_on_low_confidence() {
        let mut o = ok_outcome();
        o.confidence = Some(0.3);
        match decide_escalation(&o, &EscalationConfig::default()) {
            EscalationDecision::Escalate { reason, new_depth } => {
                assert!(matches!(reason, EscalationReason::LowConfidence { .. }));
                assert_eq!(new_depth, 1);
            }
            other => panic!("expected Escalate, got {:?}", other),
        }
    }

    #[test]
    fn escalation_triggers_on_verifier_rejection() {
        let mut o = ok_outcome();
        o.verifier = Some(VerifierVerdict::Reject);
        match decide_escalation(&o, &EscalationConfig::default()) {
            EscalationDecision::Escalate { reason, .. } => {
                assert_eq!(reason, EscalationReason::VerifierRejection);
            }
            other => panic!("expected Escalate, got {:?}", other),
        }
    }

    #[test]
    fn no_escalation_on_clean_pass() {
        // Clean pass: success + high confidence + verifier accept -> Stay.
        match decide_escalation(&ok_outcome(), &EscalationConfig::default()) {
            EscalationDecision::Stay { reason } => {
                assert_eq!(reason, EscalationReason::CleanPass);
            }
            other => panic!("expected Stay, got {:?}", other),
        }
    }

    #[test]
    fn no_escalation_on_clean_pass_without_confidence_report() {
        // Unknown confidence is not failure: no report -> no low-confidence
        // trigger, no verifier -> clean pass.
        let o = AttemptOutcome {
            status: AttemptStatus::Success,
            confidence: None,
            verifier: Some(VerifierVerdict::NotRun),
            escalation_depth: 0,
            failure_note: None,
        };
        match decide_escalation(&o, &EscalationConfig::default()) {
            EscalationDecision::Stay { reason } => {
                assert_eq!(reason, EscalationReason::CleanPass);
            }
            other => panic!("expected Stay, got {:?}", other),
        }
    }

    #[test]
    fn escalation_budget_exhausted_after_one_second_chance() {
        // Second failure at depth 1 (default max 1) -> Stay, BudgetExhausted.
        let o = AttemptOutcome {
            status: AttemptStatus::Error,
            escalation_depth: 1,
            ..AttemptOutcome::default()
        };
        match decide_escalation(&o, &EscalationConfig::default()) {
            EscalationDecision::Stay { reason } => {
                assert_eq!(reason, EscalationReason::BudgetExhausted);
            }
            other => panic!("expected Stay, got {:?}", other),
        }
    }

    #[test]
    fn verifier_rejection_beats_clean_confidence() {
        // High confidence but verifier says reject -> escalate. The
        // verifier is the suspicion-of-inadequacy signal.
        let mut o = ok_outcome();
        o.confidence = Some(0.99);
        o.verifier = Some(VerifierVerdict::Reject);
        assert!(matches!(
            decide_escalation(&o, &EscalationConfig::default()),
            EscalationDecision::Escalate { .. }
        ));
    }

    // --- escalated brief ------------------------------------------------

    #[test]
    fn escalated_brief_attaches_failure_and_reason() {
        let b = escalated_brief(
            "Summarize this log.",
            &EscalationReason::VerifierRejection,
            Some("output was empty"),
        );
        assert!(b.starts_with("Summarize this log."));
        assert!(b.contains("verifier_rejection"));
        assert!(b.contains("output was empty"));
        assert!(b.contains("Treat the failure above as evidence"));
    }

    #[test]
    fn escalated_brief_without_failure_note_still_well_formed() {
        let b = escalated_brief("Do X.", &EscalationReason::ExecutionFailure, None);
        assert!(b.contains("execution_failure"));
        assert!(b.starts_with("Do X."));
    }

    // --- ledger ---------------------------------------------------------

    fn sample_entries() -> Vec<TierLedgerEntry> {
        vec![
            TierLedgerEntry {
                timestamp: "2026-10-11T05:00:00Z".to_string(),
                task_id: "t-1".to_string(),
                task_class: "retrieval".to_string(),
                tier: Tier::Fast,
                tier_reason: TierReason::DefaultFastLane,
                escalated: false,
                escalation_reason: Some(EscalationReason::CleanPass),
                final_outcome: "success".to_string(),
            },
            TierLedgerEntry {
                timestamp: "2026-10-11T05:01:00Z".to_string(),
                task_id: "t-2".to_string(),
                task_class: "inference".to_string(),
                tier: Tier::Fast,
                tier_reason: TierReason::DefaultFastLane,
                escalated: true,
                escalation_reason: Some(EscalationReason::LowConfidence {
                    confidence: 0.3,
                    threshold: 0.5,
                }),
                final_outcome: "success-after-escalation".to_string(),
            },
            TierLedgerEntry {
                timestamp: "2026-10-11T05:02:00Z".to_string(),
                task_id: "t-3".to_string(),
                task_class: "reasoning".to_string(),
                tier: Tier::Thinking,
                tier_reason: TierReason::MultiStepReasoning,
                escalated: false,
                escalation_reason: None,
                final_outcome: "success".to_string(),
            },
            TierLedgerEntry {
                timestamp: "2026-10-11T05:03:00Z".to_string(),
                task_id: "t-4".to_string(),
                task_class: "retrieval".to_string(),
                tier: Tier::Fast,
                tier_reason: TierReason::DefaultFastLane,
                escalated: true,
                escalation_reason: Some(EscalationReason::VerifierRejection),
                final_outcome: "success-after-escalation".to_string(),
            },
        ]
    }

    #[test]
    fn escalation_rate_is_measured_not_vibed() {
        let rate = escalation_rate(&sample_entries()).unwrap();
        assert!((rate - 0.5).abs() < 1e-9);
    }

    #[test]
    fn escalation_rate_empty_is_unknown_not_zero() {
        assert!(escalation_rate(&[]).is_none());
    }

    #[test]
    fn thinking_lane_share_is_measured() {
        let share = thinking_lane_share(&sample_entries()).unwrap();
        assert!((share - 0.25).abs() < 1e-9);
        assert!(thinking_lane_share(&[]).is_none());
    }

    #[test]
    fn ledger_entry_line_round_trips_machine_fields() {
        let line = sample_entries()[1].to_line();
        assert!(line.contains("\"tier\":\"fast\""));
        assert!(line.contains("\"escalated\":true"));
        assert!(line.contains("low_confidence"));
    }

    #[test]
    fn ledger_markdown_records_boundary_measurements() {
        let md = ledger_markdown("2026-10-11", &sample_entries(), "cargo test");
        assert!(md.contains("## 2026-10-11 — two-tier routing (twotier)"));
        assert!(md.contains("escalation rate 50.0%"));
        assert!(md.contains("thinking-lane share 25.0%"));
        assert!(md.contains("t-2"));
        assert!(md.contains("**Routing:**"));
    }

    #[test]
    fn ledger_markdown_empty_entries_is_honest() {
        let md = ledger_markdown("2026-10-11", &[], "cargo test");
        assert!(md.contains("boundary unmeasured"));
    }
}

pub mod organelle;
