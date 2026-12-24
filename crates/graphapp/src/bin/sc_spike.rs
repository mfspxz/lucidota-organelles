//! WAVE2-7 measurement driver: build the seeded self-correcting
//! graph, quiesce, inject one evidence correction, settle, and
//! report the recompute region, the oracle differential, and
//! journal determinism across backends. Printed numbers are the
//! ones quoted in ~/workspace/polymath-factory/SPIKE-SELFCORRECT.md.

use graphapp::selfcorrect::{run_correction_scenario, SCENARIO_SEED};
use graphapp::util::hex32;
use graphapp::{ParallelBackend, SequentialBackend};

fn main() {
    let seq = run_correction_scenario(SequentialBackend, SCENARIO_SEED);
    let par = run_correction_scenario(ParallelBackend::new(4), SCENARIO_SEED);

    println!("=== self-correcting graph spike (seed {SCENARIO_SEED}) ===");
    println!(
        "correction target        : evidence node {} (median cone)",
        seq.target
    );
    println!(
        "evidence value           : {} -> {}",
        seq.old_value, seq.new_value
    );
    println!("total conclusions        : {}", seq.total_conclusions);
    println!("build ticks to quiesce   : {}", seq.build_ticks);
    println!(
        "build recompute events   : {} (one per conclusion)",
        seq.build_recompute_events
    );
    println!("settle ticks             : {}", seq.settle_ticks);
    println!("cone conclusions         : {}", seq.cone_conclusions);
    println!(
        "recomputed nodes         : {} ({:.1}% of all conclusions, {:.1}% of cone)",
        seq.recomputed_nodes,
        100.0 * seq.recomputed_nodes as f64 / seq.total_conclusions as f64,
        100.0 * seq.recomputed_nodes as f64 / seq.cone_conclusions as f64
    );
    println!("recompute events         : {}", seq.recompute_events);
    println!("outside-cone recomputes  : {}", seq.outside_cone_recomputed);
    println!("dropped messages         : {}", seq.dropped);
    println!(
        "oracle mismatches        : {} (0 = post-correction state == from-scratch recompute)",
        seq.oracle_mismatches
    );
    println!(
        "journal records          : {} ticks",
        seq.journal_digests.len()
    );
    println!(
        "final journal digest     : {}",
        hex32(seq.journal_digests.last().unwrap())
    );

    let deterministic = seq.journal_digests == par.journal_digests
        && seq.final_values == par.final_values
        && seq.recomputed_nodes == par.recomputed_nodes
        && seq.recompute_events == par.recompute_events;
    println!(
        "determinism seq vs par-4 : {}",
        if deterministic {
            "IDENTICAL journals + values + counts"
        } else {
            "MISMATCH"
        }
    );
    println!(
        "parallel run             : recomputed {} nodes, {} events, oracle mismatches {}",
        par.recomputed_nodes, par.recompute_events, par.oracle_mismatches
    );
}
