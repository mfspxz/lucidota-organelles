//! MERGE-SLICE-1 acceptance tests — T1..T7 named in advance in
//! WRECK-MERGE-DESIGN.md §2.6, plus two beyond the design's seven:
//! T8 (MERGE-FAILED returns to pending, §2.5 misfit 4) and T9
//! (context divergence, Addendum 1).
//!
//! The seven, as the design states them:
//! * T1 CONFLICT-SELECT — two CorrectEvidence proposals, same node,
//!   same base_version, different payloads: exactly one selected;
//!   the other NeedsRebase (default disposition) with a
//!   TargetContention naming the winner; the journal holds both
//!   proposals and both decisions.
//! * T2 SUPERSEDES-CHAIN — B supersedes pending A: A is decided
//!   Superseded (never applied); B is evaluated against the current
//!   head and its decision states so (the `displaced` field).
//! * T3 SELECTION-DETERMINISM — a fixed proposal set in every
//!   arrival permutation, on sequential and parallel-4 backends:
//!   the selection sequence and the journal digest sequence are
//!   identical in every run. (Asserted on the decision chain and on
//!   the engine journal; the merge journal's ProposalReceived
//!   events preserve true arrival order as provenance — selection
//!   never reads it. See MERGE-SLICE-1.md.)
//! * T4 ORACLE-EQUIVALENCE — the spike's scenario through the merge
//!   path equals the from-scratch oracle at all 1,480 nodes.
//! * T5 CYCLE-BLOCK — cycle-forming EditDependencies proposals are
//!   all refused per policy, none applies, the engine keeps ticking.
//! * T6 REJECTION-CORPUS — every losing proposal's full record is
//!   retrievable from the journal bytes alone.
//! * T7 PREFERENCE-IS-DATA — T1 with the preference list reordered
//!   flips the winner with no code change; the winning decision
//!   names the preference entry that fired.

use graphapp::merge::{
    application_message, Conflict, CyclePolicy, EvidenceClass, EvidenceRef, Governor,
    GovernorPolicy, GraphSnapshot, LoserDisposition, MergeJournal, MergeKind, MergeProposal,
    PreferenceKey, ProposalPayload, PropositionContext, Verdict, HOST_PROPOSER,
};
use graphapp::selfcorrect::{
    build_scenario, median_cone_evidence, oracle_values, run_until_quiet, ScGraph, ScMsg,
    SelfCorrect, CORRECTION_DELTA, SCENARIO_SEED,
};
use graphapp::sha256::sha256;
use graphapp::{Engine, ParallelBackend, SequentialBackend};
use std::collections::BTreeSet;

// ---------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------

fn ext_refs(n: u8, seed: u8) -> Vec<EvidenceRef> {
    (0..n)
        .map(|i| EvidenceRef {
            digest: sha256(&[seed, i]),
            class: EvidenceClass::External,
        })
        .collect()
}

fn correct(
    proposer: u32,
    target: u32,
    value: i64,
    base_version: u64,
    refs: Vec<EvidenceRef>,
) -> MergeProposal {
    MergeProposal::new(
        proposer,
        MergeKind::CorrectEvidence,
        target,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value: value },
        base_version,
        None,
        refs,
        Vec::new(),
    )
}

/// The hand-built 5-node graph of the spike tests: evidence A=0,
/// B=1; X=2 deps [0]; Y=3 deps [1]; Z=4 deps [2].
fn small_graph() -> ScGraph {
    let mut g = ScGraph {
        n: 5,
        is_evidence: vec![true, true, false, false, false],
        evidence_value: vec![10, 20, 0, 0, 0],
        layer: vec![0, 0, 1, 1, 2],
        deps: vec![vec![], vec![], vec![0], vec![1], vec![2]],
        dependents: Vec::new(),
    };
    g.finalize();
    g
}

fn no_digests() -> BTreeSet<[u8; 32]> {
    BTreeSet::new()
}

// ---------------------------------------------------------------------
// T1 CONFLICT-SELECT
// ---------------------------------------------------------------------

#[test]
fn t1_conflict_select() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let policy = GovernorPolicy {
        authority: vec![(7, 10), (9, 1)],
        ..Default::default()
    };
    let mut gov = Governor::new(policy);

    // Same evidence node, same pin (head version 0), different
    // payloads. Proposer 7 outranks 9 but brings less evidence.
    let a = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    let b = correct(9, 0, 222, 0, ext_refs(3, 0xB2));
    gov.submit(1, a.clone());
    gov.submit(1, b.clone());

    let decisions = gov.select(1, &snap, &no_digests());
    assert_eq!(decisions.len(), 2, "both proposals are decided");

    let da = gov.journal().decision_for(&a.proposal_id).unwrap();
    let db = gov.journal().decision_for(&b.proposal_id).unwrap();
    assert_eq!(
        da.verdict,
        Verdict::Accept,
        "higher authority wins under the default preference"
    );
    assert_eq!(da.preference_fired, Some(PreferenceKey::Authority));
    assert_eq!(
        db.verdict,
        Verdict::NeedsRebase { onto: 1 },
        "the losing correction is rebased onto the post-merge head, not dropped"
    );
    assert_eq!(
        db.conflicts,
        vec![Conflict::TargetContention {
            winner: a.proposal_id
        }],
        "the loser's conflict names the winner"
    );

    // The journal contains both proposals and both decisions.
    assert_eq!(gov.journal().proposals().len(), 2);
    assert_eq!(gov.journal().decisions().len(), 2);
    assert!(!gov.is_pending(&b.proposal_id) && !gov.is_applied(&b.proposal_id));
}

// ---------------------------------------------------------------------
// T2 SUPERSEDES-CHAIN
// ---------------------------------------------------------------------

#[test]
fn t2_supersedes_chain() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut gov = Governor::new(GovernorPolicy::default());

    let a = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    let mut b = correct(9, 0, 222, 0, ext_refs(1, 0xB2));
    // Rebuild B with the supersedes link (id is content, so this is
    // a different proposal than the unlinked one).
    b = MergeProposal::new(
        9,
        MergeKind::CorrectEvidence,
        0,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value: 222 },
        0,
        Some(a.proposal_id),
        b.evidence_refs.clone(),
        Vec::new(),
    );
    gov.submit(1, a.clone());
    gov.submit(1, b.clone());

    gov.select(1, &snap, &no_digests());

    let da = gov.journal().decision_for(&a.proposal_id).unwrap();
    assert_eq!(
        da.verdict,
        Verdict::Superseded { by: b.proposal_id },
        "a superseded pending proposal is never applied and never evaluated"
    );
    let db = gov.journal().decision_for(&b.proposal_id).unwrap();
    assert_eq!(db.verdict, Verdict::Accept);
    assert_eq!(
        db.displaced,
        Some(a.proposal_id),
        "B's decision states it displaced A and was evaluated against the untouched head"
    );
    assert!(!gov.is_applied(&a.proposal_id) && !gov.is_pending(&a.proposal_id));
}

// ---------------------------------------------------------------------
// T3 SELECTION-DETERMINISM
// ---------------------------------------------------------------------

fn t3_proposals() -> Vec<MergeProposal> {
    let p1 = correct(7, 0, 100, 0, ext_refs(1, 0x11));
    let p2 = correct(9, 0, 200, 0, ext_refs(2, 0x22));
    let mut p3 = correct(7, 1, 300, 0, ext_refs(1, 0x33));
    p3 = MergeProposal::new(
        7,
        MergeKind::CorrectEvidence,
        1,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value: 300 },
        0,
        None,
        p3.evidence_refs.clone(),
        vec![p1.proposal_id],
    );
    let p4 = MergeProposal::new(
        8,
        MergeKind::EditDependencies,
        4,
        PropositionContext::default(),
        ProposalPayload::EditDeps {
            new_deps: vec![2, 3],
        },
        0,
        None,
        ext_refs(1, 0x44),
        Vec::new(),
    );
    let p5 = MergeProposal::new(
        8,
        MergeKind::CorrectEvidence,
        0,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value: 999 },
        0,
        Some(p2.proposal_id),
        ext_refs(1, 0x55),
        Vec::new(),
    );
    let p6 = MergeProposal::new(
        8,
        MergeKind::CorrectEvidence,
        1,
        PropositionContext {
            time_window: 9,
            ..PropositionContext::default()
        },
        ProposalPayload::SetValue { new_value: 400 },
        0,
        None,
        ext_refs(1, 0x66),
        Vec::new(),
    );
    vec![p1, p2, p3, p4, p5, p6]
}

fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let head = rest.remove(i);
        for mut tail in permutations(&rest) {
            let mut v = vec![head.clone()];
            v.append(&mut tail);
            out.push(v);
        }
    }
    out
}

/// One full governor run over a submission order: two selection
/// rounds, confirming round-1 acceptances between them. Returns the
/// decision sequence as (proposal_id, verdict, preference_fired,
/// decision digest) — the chain whose identity T3 asserts.
type T3Decision = ([u8; 32], Verdict, Option<PreferenceKey>, [u8; 32]);

fn t3_run(order: &[MergeProposal]) -> Vec<T3Decision> {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let policy = GovernorPolicy {
        authority: vec![(7, 10), (9, 1), (8, 5)],
        ..Default::default()
    };
    let mut gov = Governor::new(policy);
    for p in order {
        gov.submit(1, p.clone());
    }
    let mut seq = Vec::new();
    for round in 1..=2u64 {
        let decisions = gov.select(round, &snap, &no_digests());
        for d in &decisions {
            seq.push((
                d.proposal_id,
                d.verdict.clone(),
                d.preference_fired,
                d.digest,
            ));
            if d.verdict == Verdict::Accept {
                gov.mark_applied(round, &d.proposal_id);
            }
        }
    }
    seq
}

#[test]
fn t3_selection_determinism() {
    let props = t3_proposals();
    let perms = permutations(&props);
    assert_eq!(perms.len(), 720, "6 proposals, every arrival permutation");
    let reference = t3_run(&perms[0]);
    assert!(!reference.is_empty());
    for perm in &perms[1..] {
        assert_eq!(
            t3_run(perm),
            reference,
            "selection sequence and decision chain must not depend on arrival order"
        );
    }

    // Engine-level: the same contention, submitted in both orders,
    // on sequential and parallel-4 backends — the engine journal
    // digest sequences are identical, because selection (not
    // arrival) decided what applied.
    let engine_runs: Vec<Vec<[u8; 32]>> = vec![
        t3_engine_run(SequentialBackend, false),
        t3_engine_run(SequentialBackend, true),
        t3_engine_run(ParallelBackend::new(4), false),
        t3_engine_run(ParallelBackend::new(4), true),
    ];
    for run in &engine_runs[1..] {
        assert_eq!(
            run, &engine_runs[0],
            "engine journal digests identical across backends and arrival orders"
        );
    }
}

/// One engine-level T3 run: build the small graph, quiesce, run the
/// T1 contention through the governor (submission order optionally
/// swapped), apply the winner, settle. Returns the engine journal
/// digest sequence.
fn t3_engine_run<B: graphapp::Backend>(backend: B, swapped: bool) -> Vec<[u8; 32]> {
    let g = small_graph();
    let closure = g.clone();
    let mut eng =
        Engine::<SelfCorrect, B, 16>::new(SelfCorrect::new(g.clone()), backend, 5, move |id| {
            SelfCorrect::initial_state(&closure, id)
        });
    run_until_quiet(&mut eng, 100);
    let policy = GovernorPolicy {
        authority: vec![(7, 10), (9, 1)],
        ..Default::default()
    };
    let mut gov = Governor::new(policy);
    let a = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    let b = correct(9, 0, 222, 0, ext_refs(3, 0xB2));
    if swapped {
        gov.submit(eng.tick_count(), b.clone());
        gov.submit(eng.tick_count(), a.clone());
    } else {
        gov.submit(eng.tick_count(), a.clone());
        gov.submit(eng.tick_count(), b.clone());
    }
    let snap = GraphSnapshot::from_engine(&eng, gov.dep_overrides());
    let digests: BTreeSet<[u8; 32]> = eng.journal().iter().map(|r| r.digest).collect();
    let decisions = gov.select(eng.tick_count(), &snap, &digests);
    assert_eq!(decisions.len(), 2);
    for d in &decisions {
        if d.verdict == Verdict::Accept {
            let p = gov.journal().proposal(&d.proposal_id).unwrap().clone();
            let msg = application_message(&p).expect("winner is a correction");
            assert!(eng.inject(p.target, msg));
            gov.mark_applied(eng.tick_count(), &d.proposal_id);
        }
    }
    run_until_quiet(&mut eng, 100);
    assert_eq!(
        eng.states()[0].value,
        111,
        "authority winner lands on every backend/order"
    );
    eng.journal().iter().map(|r| r.digest).collect()
}

// ---------------------------------------------------------------------
// T4 ORACLE-EQUIVALENCE
// ---------------------------------------------------------------------

fn t4_run<B: graphapp::Backend>(backend: B) -> (Vec<i64>, Vec<[u8; 32]>, usize, usize) {
    let graph = build_scenario(SCENARIO_SEED);
    let n = graph.n;
    let (target, _cone) = median_cone_evidence(&graph);
    let cone = graph.downstream_cone(target);
    let closure = graph.clone();
    let mut eng =
        Engine::<SelfCorrect, B, 16>::new(SelfCorrect::new(graph.clone()), backend, n, move |id| {
            SelfCorrect::initial_state(&closure, id)
        });
    run_until_quiet(&mut eng, 10_000);
    let counters_before: Vec<u64> = eng.states().iter().map(|s| s.recomputes).collect();
    let old_value = eng.states()[target as usize].value;
    let new_value = old_value + CORRECTION_DELTA;

    // The correction enters as a proposal, resting on the engine
    // journal's head digest as journal-internal evidence — verified
    // by the governor against the journal it trusts (misfit 3).
    let mut gov = Governor::new(GovernorPolicy::default());
    let head_digest = eng.journal().last().unwrap().digest;
    let snap = GraphSnapshot::from_engine(&eng, gov.dep_overrides());
    let proposal = MergeProposal::new(
        HOST_PROPOSER,
        MergeKind::CorrectEvidence,
        target,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value },
        snap.nodes[target as usize].version,
        None,
        vec![EvidenceRef {
            digest: head_digest,
            class: EvidenceClass::JournalInternal,
        }],
        Vec::new(),
    );
    gov.submit(eng.tick_count(), proposal.clone());
    let digests: BTreeSet<[u8; 32]> = eng.journal().iter().map(|r| r.digest).collect();
    let decisions = gov.select(eng.tick_count(), &snap, &digests);
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].verdict, Verdict::Accept);

    // Application: the selected merge lands as next-tick delivery,
    // exactly where the spike's raw injection landed.
    let msg = application_message(&proposal).expect("correction applies as Correct");
    assert!(eng.inject(target, msg));
    gov.mark_applied(eng.tick_count(), &proposal.proposal_id);
    run_until_quiet(&mut eng, 10_000);
    assert_eq!(eng.dropped_total(), 0);

    let mut outside_cone = 0usize;
    for i in 0..n as usize {
        if eng.states()[i].recomputes > counters_before[i] && !cone[i] && !graph.is_evidence[i] {
            outside_cone += 1;
        }
    }
    let oracle = oracle_values(&graph, &[(target, new_value)]);
    let values: Vec<i64> = eng.states().iter().map(|s| s.value).collect();
    let mismatches = values
        .iter()
        .zip(oracle.iter())
        .filter(|(a, b)| a != b)
        .count();
    (
        values,
        eng.journal().iter().map(|r| r.digest).collect(),
        mismatches,
        outside_cone,
    )
}

#[test]
fn t4_oracle_equivalence() {
    let (values, digests_seq, mismatches, outside) = t4_run(SequentialBackend);
    assert_eq!(
        mismatches, 0,
        "governed path must equal the from-scratch oracle at all 1,480 nodes"
    );
    assert_eq!(outside, 0, "governance must not widen the recompute cone");
    assert_eq!(values.len(), 1_480);

    let (values_par, digests_par, mismatches_par, _) = t4_run(ParallelBackend::new(4));
    assert_eq!(mismatches_par, 0);
    assert_eq!(values, values_par);
    assert_eq!(
        digests_seq, digests_par,
        "journal determinism with governance in the loop"
    );
}

// ---------------------------------------------------------------------
// T5 CYCLE-BLOCK
// ---------------------------------------------------------------------

fn t5_proposals() -> (MergeProposal, MergeProposal) {
    // E1: X(2) deps [0] -> [4]. Z(4) deps [2], so 2 -> 4 -> 2.
    let e1 = MergeProposal::new(
        7,
        MergeKind::EditDependencies,
        2,
        PropositionContext::default(),
        ProposalPayload::EditDeps { new_deps: vec![4] },
        0,
        None,
        ext_refs(1, 0xE1),
        Vec::new(),
    );
    // E2: Z(4) deps [2] -> [4]: a self-loop.
    let e2 = MergeProposal::new(
        7,
        MergeKind::EditDependencies,
        4,
        PropositionContext::default(),
        ProposalPayload::EditDeps { new_deps: vec![4] },
        0,
        None,
        ext_refs(1, 0xE2),
        Vec::new(),
    );
    (e1, e2)
}

#[test]
fn t5_cycle_block() {
    // Under the default cycle policy (Reject): both refused, cycle
    // named, nothing applies, the engine keeps ticking.
    let g = small_graph();
    let closure = g.clone();
    let mut eng = Engine::<SelfCorrect, _, 16>::new(
        SelfCorrect::new(g.clone()),
        SequentialBackend,
        5,
        move |id| SelfCorrect::initial_state(&closure, id),
    );
    run_until_quiet(&mut eng, 100);
    let values_before: Vec<i64> = eng.states().iter().map(|s| s.value).collect();

    let mut gov = Governor::new(GovernorPolicy::default());
    let (e1, e2) = t5_proposals();
    gov.submit(eng.tick_count(), e1.clone());
    gov.submit(eng.tick_count(), e2.clone());
    let snap = GraphSnapshot::from_engine(&eng, gov.dep_overrides());
    gov.select(eng.tick_count(), &snap, &no_digests());

    for e in [&e1, &e2] {
        let d = gov.journal().decision_for(&e.proposal_id).unwrap();
        match &d.verdict {
            Verdict::Reject { rule, .. } => assert_eq!(rule, "dependency-cycle"),
            other => panic!("cycle-forming proposal must be rejected, got {other:?}"),
        }
        assert!(
            d.conflicts.iter().any(|c| matches!(c, Conflict::DependencyCycle { cycle } if cycle.first() == cycle.last() && cycle.len() >= 2)),
            "the decision names the cycle: {:?}",
            d.conflicts
        );
        assert!(!gov.is_applied(&e.proposal_id));
    }
    assert!(gov.dep_overrides().is_empty(), "no structural edit landed");

    eng.run(3); // no deadlock, no panic
    let values_after: Vec<i64> = eng.states().iter().map(|s| s.value).collect();
    assert_eq!(values_before, values_after, "refused edits change nothing");

    // Under CyclePolicy::Block the same proposals are Blocked
    // instead — the policy is data, the code path is one.
    let policy = GovernorPolicy {
        cycle_policy: CyclePolicy::Block,
        ..Default::default()
    };
    let mut gov2 = Governor::new(policy);
    gov2.submit(1, e1.clone());
    gov2.submit(1, e2.clone());
    gov2.select(
        1,
        &GraphSnapshot::from_sc_graph(&small_graph()),
        &no_digests(),
    );
    for e in [&e1, &e2] {
        let d = gov2.journal().decision_for(&e.proposal_id).unwrap();
        assert!(
            matches!(d.verdict, Verdict::Blocked { .. }),
            "got {:?}",
            d.verdict
        );
        assert!(
            gov2.is_pending(&e.proposal_id),
            "blocked is non-terminal: still pending"
        );
    }
}

// ---------------------------------------------------------------------
// T6 REJECTION-CORPUS
// ---------------------------------------------------------------------

#[test]
fn t6_rejection_corpus() {
    // One run containing a contention loser (T1 shape) and a cycle
    // rejection (T5 shape).
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let policy = GovernorPolicy {
        authority: vec![(7, 10), (9, 1)],
        ..Default::default()
    };
    let mut gov = Governor::new(policy);
    let winner = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    let loser = correct(9, 0, 222, 0, ext_refs(3, 0xB2));
    let (cyc, _) = t5_proposals();
    gov.submit(1, winner.clone());
    gov.submit(1, loser.clone());
    gov.submit(1, cyc.clone());
    gov.select(1, &snap, &no_digests());

    // The corpus is retrieved from the journal BYTES alone, by a
    // reader that never saw the run.
    let bytes = gov.journal().to_bytes();
    let reader = MergeJournal::from_bytes(&bytes).expect("journal bytes must verify and decode");
    assert_eq!(reader.head_digest(), gov.journal().head_digest());

    let corpus = reader.losing_corpus();
    assert_eq!(
        corpus.len(),
        2,
        "exactly the two losing proposals form the corpus"
    );

    let (lp, ld) = corpus
        .iter()
        .find(|(p, _)| p.proposal_id == loser.proposal_id)
        .expect("contention loser is in the corpus");
    assert_eq!(
        lp.encode(),
        loser.encode(),
        "proposal bytes round-trip exactly"
    );
    assert_eq!(ld.verdict, Verdict::NeedsRebase { onto: 1 });
    assert_eq!(
        ld.conflicts,
        vec![Conflict::TargetContention {
            winner: winner.proposal_id
        }],
        "reason retrievable: contention, winner named"
    );
    assert_eq!(
        ld.policy_digest,
        gov.policy_digest(),
        "the policy the decision ran under is on the record"
    );

    let (cp, cd) = corpus
        .iter()
        .find(|(p, _)| p.proposal_id == cyc.proposal_id)
        .expect("cycle rejection is in the corpus");
    assert_eq!(cp.encode(), cyc.encode());
    assert!(matches!(cd.verdict, Verdict::Reject { .. }));
    assert!(cd
        .conflicts
        .iter()
        .any(|c| matches!(c, Conflict::DependencyCycle { .. })));

    // And the winner is NOT in the losing corpus.
    assert!(corpus
        .iter()
        .all(|(p, _)| p.proposal_id != winner.proposal_id));
}

// ---------------------------------------------------------------------
// T7 PREFERENCE-IS-DATA
// ---------------------------------------------------------------------

#[test]
fn t7_preference_is_data() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let a = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    let b = correct(9, 0, 222, 0, ext_refs(3, 0xB2));

    // T1's exact proposals, one policy change: evidence count
    // before authority. No code changes — the policy is data.
    let mut policy = GovernorPolicy {
        preference: vec![
            PreferenceKey::EvidenceCount,
            PreferenceKey::Authority,
            PreferenceKey::BaseVersion,
        ],
        ..GovernorPolicy::default()
    };
    policy.authority = vec![(7, 10), (9, 1)];
    let mut gov = Governor::new(policy);
    gov.submit(1, a.clone());
    gov.submit(1, b.clone());
    gov.select(1, &snap, &no_digests());

    let da = gov.journal().decision_for(&a.proposal_id).unwrap();
    let db = gov.journal().decision_for(&b.proposal_id).unwrap();
    assert_eq!(
        db.verdict,
        Verdict::Accept,
        "with evidence counted first, the 3-ref proposal wins despite lower authority"
    );
    assert_eq!(
        db.preference_fired,
        Some(PreferenceKey::EvidenceCount),
        "the winning decision names the preference entry that fired"
    );
    assert_eq!(da.verdict, Verdict::NeedsRebase { onto: 1 });
    assert_eq!(
        da.conflicts,
        vec![Conflict::TargetContention {
            winner: b.proposal_id
        }]
    );

    // The two runs' policies are different data with different
    // digests, and both digests are on their decisions' records.
    let policy_t1 = GovernorPolicy {
        authority: vec![(7, 10), (9, 1)],
        ..Default::default()
    };
    assert_ne!(policy_t1.digest(), gov.policy_digest());
    assert_eq!(db.policy_digest, gov.policy_digest());
}

// ---------------------------------------------------------------------
// T8 MERGE-FAILED (beyond the design's seven — §2.5, misfit 4)
// ---------------------------------------------------------------------

#[test]
fn t8_merge_failed_returns_to_pending() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut gov = Governor::new(GovernorPolicy::default());
    let p = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    gov.submit(1, p.clone());
    let d1 = gov.select(1, &snap, &no_digests());
    assert_eq!(d1[0].verdict, Verdict::Accept);
    assert!(!gov.is_pending(&p.proposal_id));

    // Application drops: selection != application, the failure is
    // journal-recorded, and the proposal returns to pending.
    gov.mark_failed(2, &p.proposal_id);
    assert!(gov.is_pending(&p.proposal_id));
    assert!(gov
        .journal()
        .events()
        .iter()
        .any(|e| matches!(e, graphapp::merge::MergeEvent::MergeFailed { proposal_id, .. } if *proposal_id == p.proposal_id)));

    let d2 = gov.select(3, &snap, &no_digests());
    assert_eq!(d2.len(), 1);
    assert_eq!(
        d2[0].verdict,
        Verdict::Accept,
        "a failed merge is re-evaluated and re-selected"
    );
}

// ---------------------------------------------------------------------
// T9 CONTEXT-DIVERGENT (beyond the seven — Addendum 1)
// ---------------------------------------------------------------------

#[test]
fn t9_context_divergent_proposals_both_land() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut gov = Governor::new(GovernorPolicy::default());
    // Same target, same pin, different payloads — but different
    // time windows: different propositions, not a contradiction.
    let a = MergeProposal::new(
        7,
        MergeKind::CorrectEvidence,
        0,
        PropositionContext {
            time_window: 1,
            ..Default::default()
        },
        ProposalPayload::SetValue { new_value: 111 },
        0,
        None,
        ext_refs(1, 0xA1),
        Vec::new(),
    );
    let b = MergeProposal::new(
        9,
        MergeKind::CorrectEvidence,
        0,
        PropositionContext {
            time_window: 2,
            ..Default::default()
        },
        ProposalPayload::SetValue { new_value: 222 },
        0,
        None,
        ext_refs(1, 0xB2),
        Vec::new(),
    );
    gov.submit(1, a.clone());
    gov.submit(1, b.clone());
    gov.select(1, &snap, &no_digests());

    for (p, other) in [(&a, &b), (&b, &a)] {
        let d = gov.journal().decision_for(&p.proposal_id).unwrap();
        assert_eq!(
            d.verdict,
            Verdict::Accept,
            "context-divergent proposals do not contend (Addendum 1)"
        );
        assert_eq!(
            d.conflicts,
            vec![Conflict::ContextDivergent {
                rival: other.proposal_id
            }],
            "the divergence is recorded on the decision, never silently merged"
        );
    }
    let _ = LoserDisposition::Reject; // disposition enum is policy data; exercised via defaults above
    let _ = ScMsg::Correct { new_value: 0 };
}
