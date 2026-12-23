//! Acceptance tests for the graphapp substrate, mapped to the RE spec:
//!
//! * determinism across backends and thread counts (§4, doctrine:
//!   the CPU build is the reference; backends differ only in
//!   scheduling) — identical journal hash sequences;
//! * PageRank tick ≡ power iteration (§9) on the Zachary karate club
//!   (canonical NetworkX fixture) and on the 11-node Wikipedia web;
//! * next-tick delivery — no same-tick visibility (§4.2);
//! * journal hash-chain verification + tamper detection (§6, §13);
//! * ledger conservation over a seeded random run (§8.3 pattern);
//! * mailbox overflow = drop + count, counter visible (§5, ours);
//! * footprint formula (§2.2) and the 64 B header (§3.1).

use graphapp::classes::{
    AccountState, Counter, CounterState, Ledger, PageRank, Ping, PrState, ENDOWMENT,
};
use graphapp::util::mix;
use graphapp::{
    verify_chain, ActorClass, Engine, Env, MailboxHeader, Outbox, ParallelBackend,
    SequentialBackend,
};
use std::sync::atomic::Ordering;

// ---------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------

/// Zachary karate club, parsed from the canonical weighted adjacency
/// matrix as embedded verbatim in NetworkX's `social.py` (fixture
/// extracted mechanically from that source; entry >= 1 in either
/// direction = an undirected edge). Returns the 78 undirected edges.
fn karate_edges() -> Vec<(u32, u32)> {
    let text = include_str!("fixtures/karate_matrix.txt");
    let rows: Vec<Vec<i64>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            l.split_whitespace()
                .map(|x| x.parse().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(rows.len(), 34);
    assert!(rows.iter().all(|r| r.len() == 34));
    let mut edges = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        for (j, _) in rows.iter().enumerate().skip(i + 1) {
            if row[j] >= 1 || rows[j][i] >= 1 {
                edges.push((i as u32, j as u32));
            }
        }
    }
    assert_eq!(edges.len(), 78, "karate club has exactly 78 edges");
    edges
}

/// Independent f64 power iteration with the SAME semantics as the
/// actor form (no dangling correction — mass leaks), used as the
/// reference the engine is differentially checked against. This is a
/// second implementation of the iteration, not a call into the engine.
fn reference_pagerank(n: usize, out: &[Vec<u32>], damping: f64, iters: usize) -> Vec<f64> {
    let mut rank = vec![1.0 / n as f64; n];
    for _ in 0..iters {
        let mut pending = vec![0.0f64; n];
        for i in 0..n {
            if !out[i].is_empty() {
                let c = rank[i] / out[i].len() as f64;
                for &t in &out[i] {
                    pending[t as usize] += c;
                }
            }
        }
        for i in 0..n {
            rank[i] = (1.0 - damping) / n as f64 + damping * pending[i];
        }
    }
    rank
}

fn out_lists(n: u32, edges: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); n as usize];
    for &(s, t) in edges {
        out[s as usize].push(t);
    }
    out
}

// ---------------------------------------------------------------------
// PageRank (§9)
// ---------------------------------------------------------------------

#[test]
fn karate_pagerank_matches_reference_and_top2() {
    let undirected = karate_edges();
    let mut directed = Vec::new();
    for &(a, b) in &undirected {
        directed.push((a, b));
        directed.push((b, a));
    }
    let n = 34u32;
    let ticks = 100u64;
    let pr = PageRank::from_edges(n, &directed, 0.85);
    let mut eng = Engine::<_, _, 32>::new(pr, ParallelBackend::new(2), n, |_| PrState::default());
    eng.run(ticks);

    // The processed oracle: every tick processes exactly one
    // contribution per directed edge (156), with zero drops. (The
    // journal's first record is the tick-0 genesis record.)
    assert_eq!(eng.dropped_total(), 0);
    assert_eq!(eng.journal()[0].tick, 0);
    for rec in eng.journal().iter().skip(1) {
        assert_eq!(rec.processed, 156, "tick {} processed", rec.tick);
    }

    let reference = reference_pagerank(34, &out_lists(n, &directed), 0.85, ticks as usize);
    let mut max_diff = 0.0f64;
    for (state, expected) in eng.states().iter().zip(reference.iter()) {
        let got = state.rank as f64;
        max_diff = max_diff.max((got - expected).abs());
    }
    assert!(
        max_diff < 1e-4,
        "engine vs reference max rank diff {max_diff:e}"
    );

    // Published qualitative result for the karate club: the two
    // faction leaders top the ranking — node 33 (the president)
    // first, node 0 (Mr. Hi) second.
    let mut order: Vec<u32> = (0..34).collect();
    order.sort_by(|&a, &b| {
        eng.states()[b as usize]
            .rank
            .partial_cmp(&eng.states()[a as usize].rank)
            .unwrap()
    });
    assert_eq!(order[0], 33, "top-1 must be node 33");
    assert_eq!(order[1], 0, "top-2 must be node 0");
}

#[test]
fn wiki11_pagerank_matches_reference() {
    // The 11-page web from Wikipedia's PageRank article (A=0 .. K=10).
    // NOTE: node A is dangling. Wikipedia's published values assume
    // dangling mass is redistributed uniformly; the spec's actor form
    // (§9) does NOT redistribute — so the gate here is exact agreement
    // with an independent iteration of the same (leaky) semantics,
    // not with Wikipedia's numbers.
    let edges: &[(u32, u32)] = &[
        (1, 2),
        (2, 1),
        (3, 0),
        (3, 1),
        (4, 1),
        (4, 3),
        (4, 5),
        (5, 1),
        (5, 4),
        (6, 1),
        (6, 4),
        (7, 1),
        (7, 4),
        (8, 1),
        (8, 4),
        (9, 4),
        (10, 4),
    ];
    let n = 11u32;
    let ticks = 300u64;
    let pr = PageRank::from_edges(n, edges, 0.85);
    let mut eng = Engine::<_, _, 16>::new(pr, SequentialBackend, n, |_| PrState::default());
    eng.run(ticks);
    let reference = reference_pagerank(11, &out_lists(n, edges), 0.85, ticks as usize);
    for (i, (state, expected)) in eng.states().iter().zip(reference.iter()).enumerate() {
        let got = state.rank as f64;
        assert!(
            (got - expected).abs() < 1e-4,
            "node {i}: engine {got} vs reference {expected}"
        );
    }
    // Leaky semantics: total mass < 1 (node A's share has leaked).
    let total: f64 = eng.states().iter().map(|s| s.rank as f64).sum();
    assert!(total < 0.999, "dangling mass must leak, total = {total}");
    // Qualitative agreement with the published ordering at the top:
    // B (node 1) first, C (node 2) second.
    let mut order: Vec<u32> = (0..11).collect();
    order.sort_by(|&a, &b| {
        eng.states()[b as usize]
            .rank
            .partial_cmp(&eng.states()[a as usize].rank)
            .unwrap()
    });
    assert_eq!(order[0], 1);
    assert_eq!(order[1], 2);
}

// ---------------------------------------------------------------------
// Determinism / differential backends (doctrine gate)
// ---------------------------------------------------------------------

fn ledger_journal<B: graphapp::Backend>(backend: B) -> Vec<graphapp::JournalRecord> {
    let class = Ledger::new(48);
    let mut eng = Engine::<_, _, 64>::new(class, backend, 48, |_| AccountState::endowed());
    eng.run(30);
    eng.journal().to_vec()
}

#[test]
fn determinism_across_backends_and_thread_counts() {
    let seq = ledger_journal(SequentialBackend);
    let p1 = ledger_journal(ParallelBackend::new(1));
    let p2 = ledger_journal(ParallelBackend::new(2));
    let p4 = ledger_journal(ParallelBackend::new(4));
    assert_eq!(seq, p1, "sequential vs parallel-1");
    assert_eq!(seq, p2, "sequential vs parallel-2");
    assert_eq!(seq, p4, "sequential vs parallel-4");
    // And the shared chain is internally valid.
    assert_eq!(verify_chain(&seq), Ok(30));
}

// ---------------------------------------------------------------------
// Next-tick delivery (§4.2)
// ---------------------------------------------------------------------

struct Relay;

#[derive(Clone, Default)]
struct RelayState {
    count: u64,
    sum: u64,
}

impl ActorClass for Relay {
    type State = RelayState;
    type Msg = u32;

    fn on_init(&self, _id: u32, _s: &mut RelayState, _e: &Env, _o: &mut Outbox<u32>) {}
    fn on_message(&self, id: u32, s: &mut RelayState, msg: u32, _e: &Env, o: &mut Outbox<u32>) {
        s.count += 1;
        s.sum += msg as u64;
        if id == 0 {
            o.emit(1, 200); // Process-phase emission: staged, flushed in Emit
        }
    }
    fn on_commit(&self, id: u32, _s: &mut RelayState, _e: &Env, o: &mut Outbox<u32>) {
        if id == 0 {
            o.emit(1, 100); // Commit-phase emission
        }
    }
    fn state_fold(&self, s: &RelayState) -> u64 {
        mix(s.count, s.sum)
    }
}

#[test]
fn no_same_tick_delivery() {
    let mut eng = Engine::<_, _, 8>::new(Relay, SequentialBackend, 2, |_| RelayState::default());
    assert!(eng.inject(0, 7));
    eng.tick();
    // Actor 0 processed the injection and emitted twice (200 from
    // Process, 100 from Commit) — but actor 1 must have seen NOTHING
    // in the same tick.
    assert_eq!(eng.states()[0].count, 1);
    assert_eq!(eng.states()[1].count, 0, "same-tick delivery leaked");
    eng.tick();
    // Both staged messages arrive together in tick 2.
    assert_eq!(eng.states()[1].count, 2);
    assert_eq!(eng.states()[1].sum, 300);
    eng.tick();
    // Actor 0's commit emits once per tick: one more 100 in tick 3.
    assert_eq!(eng.states()[1].count, 3);
    assert_eq!(eng.states()[1].sum, 400);
}

// ---------------------------------------------------------------------
// Journal (§6) — chain verification and tamper evidence
// ---------------------------------------------------------------------

#[test]
fn journal_chain_verifies_and_tamper_is_detected() {
    let class = Ledger::new(16);
    let mut eng = Engine::<_, _, 64>::new(class, ParallelBackend::new(2), 16, |_| {
        AccountState::endowed()
    });
    eng.run(10);
    let journal = eng.journal().to_vec();
    assert_eq!(verify_chain(&journal), Ok(10));

    // Tamper with a recorded field: detected at exactly that record.
    let mut tampered = journal.clone();
    tampered[4].processed += 1;
    assert_eq!(verify_chain(&tampered), Err(4));

    // Tamper with the state history: detected.
    let mut tampered2 = journal.clone();
    tampered2[7].state_fold ^= 0xFF;
    assert_eq!(verify_chain(&tampered2), Err(7));

    // Reorder two records: linkage breaks at the first swapped slot.
    let mut tampered3 = journal.clone();
    tampered3.swap(2, 3);
    assert!(verify_chain(&tampered3).is_err());

    // The verified prefix is the rollback point (§13 policy): the
    // records before the tampered one (genesis + ticks 1..=3) still
    // verify cleanly.
    assert_eq!(verify_chain(&tampered[..4]), Ok(3));
}

// ---------------------------------------------------------------------
// Ledger conservation (§8.3 pattern)
// ---------------------------------------------------------------------

#[test]
fn ledger_conservation_over_seeded_run() {
    let n = 64u32;
    let class = Ledger::new(n);
    let mut eng = Engine::<_, _, 64>::new(class, ParallelBackend::new(4), n, |_| {
        AccountState::endowed()
    });
    eng.run(120);
    // Stop generation and drain to quiescence.
    eng.class().generating.store(false, Ordering::Relaxed);
    let mut guard = 0;
    loop {
        let before = eng.processed_total();
        eng.tick();
        if eng.processed_total() == before {
            break;
        }
        guard += 1;
        assert!(guard < 10_000, "drain did not quiesce");
    }

    assert_eq!(eng.dropped_total(), 0, "no message may be lost");
    // The §4.2 oracle: everything delivered was processed exactly once.
    assert_eq!(eng.processed_total(), eng.delivered_total());
    // Conservation, exact (integer money): nothing created or destroyed.
    let total: i64 = eng.states().iter().map(|s| s.balance).sum();
    assert_eq!(total, n as i64 * ENDOWMENT);
    // The per-actor double-entry identity never failed.
    assert!(eng.states().iter().all(|s| !s.violation));
    // Every processed message was a credit: sum of n_tx == processed.
    let credits: u64 = eng.states().iter().map(|s| s.n_tx as u64).sum();
    assert_eq!(credits, eng.processed_total());
    assert!(credits > 4_000, "the run must actually move money: {credits}");
    assert!(eng.states().iter().all(|s| s.n_tx > 0));
}

// ---------------------------------------------------------------------
// Overflow: drop + count (§5, ours)
// ---------------------------------------------------------------------

struct Flood;

impl ActorClass for Flood {
    type State = u64;
    type Msg = u32;

    fn on_init(&self, _id: u32, _s: &mut u64, _e: &Env, _o: &mut Outbox<u32>) {}
    fn on_message(&self, _id: u32, s: &mut u64, _m: u32, _e: &Env, _o: &mut Outbox<u32>) {
        *s += 1;
    }
    fn on_commit(&self, id: u32, _s: &mut u64, e: &Env, o: &mut Outbox<u32>) {
        if id == 0 && e.tick() == 1 {
            for v in 0..10 {
                o.emit(1, v);
            }
        }
    }
    fn state_fold(&self, s: &u64) -> u64 {
        *s
    }
}

#[test]
fn overflow_drops_and_counts_never_overwrites() {
    // (a) Host injection overflow, capacity 4.
    let mut eng = Engine::<_, _, 4>::new(Flood, SequentialBackend, 2, |_| 0u64);
    let results: Vec<bool> = (0..10).map(|v| eng.inject(1, v)).collect();
    assert_eq!(
        results,
        vec![true, true, true, true, false, false, false, false, false, false]
    );
    assert_eq!(eng.header(1).dropped_overflow, 6);
    assert_eq!(eng.dropped_total(), 6);
    eng.tick();
    // The 4 admitted messages — and only those — were processed.
    assert_eq!(eng.states()[1], 4);
    // Journal layout: [0] is the genesis record, [1] is tick 1. The
    // counter is cumulative: tick 1's record accounts for the 6
    // injection drops above AND the 6 emission drops from Flood's
    // tick-1 commit (10 emitted into the just-drained 4-slot
    // mailbox) — 12 in total, exactly dropped_total at that point.
    assert_eq!(eng.journal()[0].dropped, 0);
    assert_eq!(eng.journal()[1].processed, 4);
    assert_eq!(eng.journal()[1].dropped, 12);
    assert_eq!(eng.journal()[1].dropped, eng.dropped_total());

    // (b) Emission overflow inside a run lands in the journal record.
    let mut eng2 = Engine::<_, _, 4>::new(Flood, SequentialBackend, 2, |_| 0u64);
    eng2.tick();
    assert_eq!(eng2.journal()[1].dropped, 6);
    assert_eq!(eng2.header(1).dropped_overflow, 6);
    eng2.tick();
    assert_eq!(eng2.states()[1], 4);
    assert_eq!(eng2.journal()[2].processed, 4);
}

// ---------------------------------------------------------------------
// Counter — third domain sanity
// ---------------------------------------------------------------------

#[test]
fn counter_token_circulates_the_ring() {
    let n = 8u32;
    let mut eng = Engine::<_, _, 8>::new(Counter { n }, SequentialBackend, n, |_| {
        CounterState::default()
    });
    assert!(eng.inject(0, Ping(7)));
    eng.run(8);
    // One message in flight per tick; actor k receives Ping(7 + k).
    // (Record [0] is the tick-0 genesis record and processes nothing.)
    assert_eq!(eng.journal()[0].processed, 0);
    for rec in eng.journal().iter().skip(1) {
        assert_eq!(rec.processed, 1, "tick {}", rec.tick);
    }
    assert!(eng.states().iter().all(|s| s.count == 1));
    let total_sum: u64 = eng.states().iter().map(|s| s.sum).sum();
    assert_eq!(total_sum, (7..=14).sum::<u64>());
    assert_eq!(eng.dropped_total(), 0);
}

// ---------------------------------------------------------------------
// Layout / footprint (§2.2, §3.1)
// ---------------------------------------------------------------------

#[test]
fn footprint_formula_and_header_layout() {
    assert_eq!(std::mem::size_of::<MailboxHeader>(), 64);
    assert_eq!(std::mem::size_of::<PrState>(), 12);
    // The paper's PageRank instantiation: s=12, |M|=4, c=16, h=64
    // → 140 B/actor (its Thm 5.1 arithmetic, reproduced exactly).
    let pr = PageRank::from_edges(2, &[(0, 1), (1, 0)], 0.85);
    let eng = Engine::<_, _, 16>::new(pr, SequentialBackend, 2, |_| PrState::default());
    assert_eq!(eng.bytes_per_actor(), 12 + 16 * 4 + 64);
    assert_eq!(eng.bytes_per_actor(), 140);
}
