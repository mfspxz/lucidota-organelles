//! WAVE2-7 acceptance tests for the self-correcting graph domain.
//!
//! The acceptance property of the spike: after one evidence
//! correction settles, (1) only the affected region recomputed,
//! (2) the resulting state equals a from-scratch full recompute
//! (the layer-order oracle), and (3) journal hash determinism is
//! preserved across backends.

use graphapp::selfcorrect::{
    build_scenario, oracle_values, run_correction_scenario, run_until_quiet, ScGraph, ScMsg,
    SelfCorrect, SCENARIO_SEED,
};
use graphapp::{Engine, ParallelBackend, SequentialBackend};

#[test]
fn correction_recomputes_only_the_cone_and_matches_oracle() {
    let r = run_correction_scenario(SequentialBackend, SCENARIO_SEED);

    assert_eq!(r.dropped, 0, "no message may drop in the scenario");
    assert!(
        r.total_conclusions >= 1_000,
        "scenario must have >= 1,000 conclusions"
    );
    // Build: every conclusion computes exactly once.
    assert_eq!(r.build_recompute_events, r.total_conclusions as u64);
    // The correction actually propagated somewhere...
    assert!(
        r.recomputed_nodes > 0,
        "correction must recompute something"
    );
    // ...but only inside the target's downstream cone...
    assert_eq!(
        r.outside_cone_recomputed, 0,
        "recompute leaked outside the cone"
    );
    assert!(r.recomputed_nodes <= r.cone_conclusions);
    // ...and the cone is a proper subset of the graph: the region
    // claim is meaningless if everything recomputed.
    assert!(
        r.recomputed_nodes < r.total_conclusions,
        "region must be smaller than the whole graph"
    );
    // Acceptance: incremental result == from-scratch full recompute.
    assert_eq!(r.oracle_mismatches, 0, "post-correction state != oracle");
}

#[test]
fn journal_determinism_preserved_across_backends() {
    let seq = run_correction_scenario(SequentialBackend, SCENARIO_SEED);
    let par = run_correction_scenario(ParallelBackend::new(4), SCENARIO_SEED);
    assert_eq!(seq.journal_digests, par.journal_digests);
    assert_eq!(seq.final_values, par.final_values);
    assert_eq!(seq.recomputed_nodes, par.recomputed_nodes);
    assert_eq!(seq.recompute_events, par.recompute_events);
    assert_eq!(par.oracle_mismatches, 0);
}

#[test]
fn noop_correction_recomputes_nothing() {
    let graph = build_scenario(SCENARIO_SEED);
    let n = graph.n;
    let closure_graph = graph.clone();
    let mut eng = Engine::<SelfCorrect, _, 16>::new(
        SelfCorrect::new(graph.clone()),
        SequentialBackend,
        n,
        move |id| SelfCorrect::initial_state(&closure_graph, id),
    );
    run_until_quiet(&mut eng, 10_000);
    let counters: Vec<u64> = eng.states().iter().map(|s| s.recomputes).collect();
    let values: Vec<i64> = eng.states().iter().map(|s| s.value).collect();

    // "Correct" evidence node 0 to the value it already holds.
    let current = values[0];
    assert!(eng.inject(0, ScMsg::Correct { new_value: current }));
    eng.run(3);

    let counters_after: Vec<u64> = eng.states().iter().map(|s| s.recomputes).collect();
    let values_after: Vec<i64> = eng.states().iter().map(|s| s.value).collect();
    assert_eq!(
        counters, counters_after,
        "a no-op correction recomputed something"
    );
    assert_eq!(values, values_after);
}

/// Hand-built graph with disjoint cones: evidence A feeds only X
/// (and through X, Z); evidence B feeds only Y. Correcting A must
/// recompute X exactly once more, leave Y untouched, and leave the
/// whole graph equal to the oracle.
#[test]
fn small_graph_exact_region() {
    let mut g = ScGraph {
        n: 5,
        is_evidence: vec![true, true, false, false, false],
        evidence_value: vec![10, 20, 0, 0, 0],
        layer: vec![0, 0, 1, 1, 2],
        deps: vec![vec![], vec![], vec![0], vec![1], vec![2]],
        dependents: Vec::new(),
    };
    g.finalize();
    let closure_graph = g.clone();
    let mut eng = Engine::<SelfCorrect, _, 16>::new(
        SelfCorrect::new(g.clone()),
        SequentialBackend,
        5,
        move |id| SelfCorrect::initial_state(&closure_graph, id),
    );
    run_until_quiet(&mut eng, 100);
    let before: Vec<u64> = eng.states().iter().map(|s| s.recomputes).collect();
    assert_eq!(
        before,
        vec![0, 0, 1, 1, 1],
        "build computes each conclusion once"
    );

    assert!(eng.inject(0, ScMsg::Correct { new_value: 99 }));
    run_until_quiet(&mut eng, 100);
    let after: Vec<u64> = eng.states().iter().map(|s| s.recomputes).collect();
    assert_eq!(after[2] - before[2], 1, "X recomputes exactly once");
    assert_eq!(after[3] - before[3], 0, "Y is outside A's cone: untouched");
    assert!(after[4] - before[4] <= 1, "Z recomputes at most once");

    let oracle = oracle_values(&g, &[(0, 99)]);
    let values: Vec<i64> = eng.states().iter().map(|s| s.value).collect();
    assert_eq!(values, oracle, "final state must equal the oracle");
}
