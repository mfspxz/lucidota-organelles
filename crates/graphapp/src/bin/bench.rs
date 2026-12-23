//! graphapp-bench — honest CPU numbers for THIS box.
//!
//! PageRank over a deterministic synthetic graph (splitmix64 stream,
//! seed 2501): ~100k actors, fixed out-degree 10 → ~1M directed
//! edges, one tick = one power iteration = ~1M messages. Runs the
//! sequential backend, the parallel backend at 1 worker, and at 4
//! workers over identical inputs and asserts the three journal hash
//! sequences are identical — the bench doubles as a differential
//! verification at scale.
//!
//! The original system's H100 numbers are UNVERIFIED and are not a
//! target here; these are this machine's CPU numbers, printed as
//! measured.
//!
//! Usage: graphapp-bench [--actors N] [--deg D] [--ticks T]

use graphapp::classes::{AccountState, Counter, CounterState, Ledger, PageRank, PrState};
use graphapp::util::{hex32, Rng};
use graphapp::{Backend, Engine, ParallelBackend, SequentialBackend};
use std::time::Instant;

fn synth_edges(n: u32, deg: u32, seed: u64) -> Vec<(u32, u32)> {
    let mut rng = Rng::new(seed);
    let mut edges = Vec::with_capacity((n * deg) as usize);
    for i in 0..n {
        for _ in 0..deg {
            let mut t = (rng.next_u64() % n as u64) as u32;
            if t == i {
                t = (t + 1) % n;
            }
            edges.push((i, t));
        }
    }
    edges
}

fn run_config<B: Backend>(
    label: &str,
    backend: B,
    edges: &[(u32, u32)],
    n: u32,
    ticks: u64,
) -> Vec<[u8; 32]> {
    let pr = PageRank::from_edges(n, edges, 0.85);
    let mut eng = Engine::<_, _, 64>::new(pr, backend, n, |_| PrState::default());
    eng.run(3); // warmup, included in the compared journal
    let processed_before = eng.processed_total();
    let t0 = Instant::now();
    eng.run(ticks);
    let elapsed = t0.elapsed().as_secs_f64();
    let msgs = eng.processed_total() - processed_before;
    println!(
        "{label:<22} backend={:<12} ticks={} elapsed={:.3}s ticks/s={:.1} msgs/s={:.0} bytes/actor={} dropped={} final_digest={}",
        eng.backend_name(),
        ticks,
        elapsed,
        ticks as f64 / elapsed,
        msgs as f64 / elapsed,
        eng.bytes_per_actor(),
        eng.dropped_total(),
        &hex32(&eng.journal().last().unwrap().digest)[..16],
    );
    eng.journal().iter().map(|r| r.digest).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut actors: u32 = 100_000;
    let mut deg: u32 = 10;
    let mut ticks: u64 = 50;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--actors" => actors = args[i + 1].parse().unwrap(),
            "--deg" => deg = args[i + 1].parse().unwrap(),
            "--ticks" => ticks = args[i + 1].parse().unwrap(),
            other => panic!("unknown arg {other}"),
        }
        i += 2;
    }
    let edges = synth_edges(actors, deg, 2501);
    println!(
        "graph: actors={} directed_edges={} (synthetic, seed 2501)",
        actors,
        edges.len()
    );

    // Footprints of the other two example classes (small instances).
    let ledger = Engine::<_, _, 64>::new(
        Ledger::new(4),
        SequentialBackend,
        4,
        |_| AccountState::endowed(),
    );
    println!(
        "bytes/actor: pagerank(C=64)={} ledger(C=64)={} counter(C=64)={}",
        {
            let pr = Engine::<_, _, 64>::new(
                PageRank::from_edges(2, &[(0, 1), (1, 0)], 0.85),
                SequentialBackend,
                2,
                |_| PrState::default(),
            );
            pr.bytes_per_actor()
        },
        ledger.bytes_per_actor(),
        Engine::<_, _, 64>::new(Counter { n: 4 }, SequentialBackend, 4, |_| {
            CounterState::default()
        })
        .bytes_per_actor(),
    );

    let d_seq = run_config("sequential", SequentialBackend, &edges, actors, ticks);
    let d_p1 = run_config(
        "parallel workers=1",
        ParallelBackend::new(1),
        &edges,
        actors,
        ticks,
    );
    let d_p4 = run_config(
        "parallel workers=4",
        ParallelBackend::new(4),
        &edges,
        actors,
        ticks,
    );
    assert_eq!(d_seq, d_p1, "sequential vs parallel-1 journals differ");
    assert_eq!(d_seq, d_p4, "sequential vs parallel-4 journals differ");
    println!(
        "differential: journal hash sequences identical across sequential / parallel-1 / parallel-4 at {} actors ({} ticks compared)",
        actors,
        d_seq.len()
    );
}
