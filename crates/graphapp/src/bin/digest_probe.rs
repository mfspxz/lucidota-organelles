//! Digest probe — the feature-invariance witness for the `governed`
//! feature (WIRING-DESIGN §2, task 2.7 acceptance).
//!
//! Prints two digest sequences for fixed, deterministic runs:
//!   * the engine journal digests of the canonical self-correction
//!     scenario (seed `SCENARIO_SEED`, sequential backend), and
//!   * the merge journal digests + decision digests of a fixed
//!     Governor contention scenario.
//!
//! The probe uses only the substrate's public API and compiles in
//! both configurations. Run it with and without `--features
//! governed` and diff the outputs: they must be byte-identical —
//! the feature adds a read-only export projection to the Governor
//! layer and changes no observable digest anywhere.

use graphapp::merge::{
    Governor, GovernorPolicy, GraphSnapshot, MergeKind, MergeProposal, NodeSnapshot,
    ProposalPayload, PropositionContext, HOST_PROPOSER,
};
use graphapp::selfcorrect::{run_correction_scenario, SCENARIO_SEED};
use graphapp::util::hex32;
use graphapp::SequentialBackend;
use std::collections::BTreeSet;

fn main() {
    // 1 — the canonical engine run.
    let report = run_correction_scenario(SequentialBackend, SCENARIO_SEED);
    println!("engine-journal {} digests", report.journal_digests.len());
    for (i, d) in report.journal_digests.iter().enumerate() {
        println!("engine {i} {}", hex32(d));
    }

    // 2 — a fixed Governor contention: two corrections compete for
    // node 0 (one wins, one is rebased), a third lands on node 1.
    let snap = GraphSnapshot {
        nodes: vec![
            NodeSnapshot {
                value: 0,
                version: 0,
                deps: vec![],
            },
            NodeSnapshot {
                value: 0,
                version: 0,
                deps: vec![],
            },
        ],
    };
    let mut gov = Governor::new(GovernorPolicy::default());
    let mk = |value: i64, target: u32| {
        MergeProposal::new(
            HOST_PROPOSER,
            MergeKind::CorrectEvidence,
            target,
            PropositionContext::default(),
            ProposalPayload::SetValue { new_value: value },
            0,
            None,
            Vec::new(),
            Vec::new(),
        )
    };
    gov.submit(1, mk(10, 0));
    gov.submit(1, mk(20, 0));
    gov.submit(1, mk(30, 1));
    let decisions = gov.select(1, &snap, &BTreeSet::new());
    println!("merge-journal {} digests", gov.journal().digests().len());
    for (i, d) in gov.journal().digests().iter().enumerate() {
        println!("merge {i} {}", hex32(d));
    }
    for (i, d) in decisions.iter().enumerate() {
        println!("decision {i} {}", hex32(&d.digest));
    }
    println!("merge-head {}", hex32(&gov.journal().head_digest()));
}
