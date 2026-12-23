//! Hardening regression tests — the WAVE2 red team's CONFIRMED
//! graphapp probes (P1–P5), adapted into the crate's own suite.
//! Every test here corresponds to a finding in
//! `polymath-factory/REDTEAM-WAVE2.md` §1; the probe constructions are
//! kept as close to the originals as the fixed APIs allow.

use graphapp::classes::{
    AccountState, Counter, CounterState, DanglingMode, Ledger, PageRank, PrState, Transfer,
    ENDOWMENT,
};
use graphapp::selfcorrect::{ScGraph, SelfCorrect};
use graphapp::{
    verify_against_anchor, verify_chain, ActorClass, AnchorError, Engine, Env, Hlc,
    JournalAnchor, JournalRecord, Outbox, SequentialBackend,
};
use std::sync::atomic::Ordering;

// ---------------------------------------------------------------------
// P1 — fold completeness: mutating ANY state field moves the fold
// ---------------------------------------------------------------------

#[test]
fn p1_ledger_fold_covers_every_field() {
    let class = Ledger::new(2);
    let base = AccountState::endowed();
    let f0 = class.state_fold(&base);
    let mut variants: Vec<(&str, AccountState)> = Vec::new();
    let mut v = base.clone();
    v.balance += 1;
    variants.push(("balance", v));
    let mut v = base.clone();
    v.escrow = 1;
    variants.push(("escrow", v));
    let mut v = base.clone();
    v.total_in += 1;
    variants.push(("total_in", v));
    let mut v = base.clone();
    v.total_out = 1;
    variants.push(("total_out", v));
    let mut v = base.clone();
    v.n_tx = 1;
    variants.push(("n_tx", v));
    let mut v = base.clone();
    v.hlc_last = 999;
    variants.push(("hlc_last", v));
    let mut v = base.clone();
    v.violation = true;
    variants.push(("violation", v));
    for (field, state) in variants {
        assert_ne!(
            class.state_fold(&state),
            f0,
            "Ledger state_fold is blind to {field}"
        );
    }
}

#[test]
fn p1_pagerank_fold_covers_every_field() {
    let class = PageRank::from_edges(2, &[(0, 1), (1, 0)], 0.85);
    let base = PrState {
        rank: 0.5,
        pending: 0.25,
        deg_out: 2.0,
    };
    let f0 = class.state_fold(&base);
    for (field, state) in [
        (
            "rank",
            PrState {
                rank: 0.6,
                ..base
            },
        ),
        (
            "pending",
            PrState {
                pending: 0.5,
                ..base
            },
        ),
        (
            "deg_out",
            PrState {
                deg_out: 9.0,
                ..base
            },
        ),
    ] {
        assert_ne!(
            class.state_fold(&state),
            f0,
            "PageRank state_fold is blind to {field}"
        );
    }
}

#[test]
fn p1_counter_fold_covers_every_field() {
    let class = Counter { n: 8 };
    let base = CounterState {
        count: 3,
        sum: 10,
        last: 5,
        forwarded: 1,
    };
    let f0 = class.state_fold(&base);
    for (field, state) in [
        (
            "count",
            CounterState {
                count: 4,
                ..base.clone()
            },
        ),
        (
            "sum",
            CounterState {
                sum: 11,
                ..base.clone()
            },
        ),
        (
            "last",
            CounterState {
                last: 99,
                ..base.clone()
            },
        ),
        (
            "forwarded",
            CounterState {
                forwarded: 3,
                ..base.clone()
            },
        ),
    ] {
        assert_ne!(
            class.state_fold(&state),
            f0,
            "Counter state_fold is blind to {field}"
        );
    }
}

#[test]
fn p1_selfcorrect_fold_covers_every_field() {
    let mut g = ScGraph {
        n: 3,
        is_evidence: vec![true, false, false],
        evidence_value: vec![10, 0, 0],
        layer: vec![0, 1, 1],
        deps: vec![vec![], vec![0], vec![0]],
        dependents: Vec::new(),
    };
    g.finalize();
    let class = SelfCorrect::new(g.clone());
    let base = SelfCorrect::initial_state(&g, 1);
    let f0 = class.state_fold(&base);
    let mut v = base.clone();
    v.value += 1;
    assert_ne!(class.state_fold(&v), f0, "blind to value");
    let mut v = base.clone();
    v.version += 1;
    assert_ne!(class.state_fold(&v), f0, "blind to version");
    let mut v = base.clone();
    v.cache[0] = Some((10, 1));
    assert_ne!(class.state_fold(&v), f0, "blind to cache");
    let mut v = base.clone();
    v.used[0] = 7;
    assert_ne!(class.state_fold(&v), f0, "blind to used");
    let mut v = base.clone();
    v.computed = !v.computed;
    assert_ne!(class.state_fold(&v), f0, "blind to computed");
    let mut v = base.clone();
    v.announced = !v.announced;
    assert_ne!(class.state_fold(&v), f0, "blind to announced");
    let mut v = base.clone();
    v.recomputes += 1;
    assert_ne!(class.state_fold(&v), f0, "blind to recomputes");
}

// ---------------------------------------------------------------------
// P2 — journal commitment: strict tick sequence + pinned anchor
// ---------------------------------------------------------------------

fn genuine_journal() -> Vec<JournalRecord> {
    let class = Ledger::new(16);
    let mut eng = Engine::<_, _, 64>::new(class, SequentialBackend, 16, |_| {
        AccountState::endowed()
    });
    eng.run(10);
    eng.journal().to_vec()
}

#[test]
fn p2_fabricated_chain_rejected_by_tick_sequence() {
    // The probe's forgery, verbatim shape: ticks 5, 6, 7, absurd
    // counters, digests recomputed with the crate's own functions.
    let mut records = Vec::new();
    let (mut pd, mut ps) = ([0u8; 32], [0u8; 32]);
    for t in [5u64, 6, 7] {
        let fold = 0xDEAD_BEEFu64 ^ t;
        let sd = JournalRecord::compute_state_digest(&ps, fold, t);
        let mut r = JournalRecord {
            tick: t,
            hlc_physical: t,
            hlc_logical: 0,
            processed: 999_999,
            dropped: 12_345,
            state_fold: fold,
            state_digest: sd,
            prev_digest: pd,
            digest: [0u8; 32],
        };
        r.digest = r.compute_digest();
        pd = r.digest;
        ps = r.state_digest;
        records.push(r);
    }
    // Before hardening this verified as Ok(7). The chain must start
    // with the genesis record: tick 5 at index 0 is rejected there.
    assert_eq!(verify_chain(&records), Err(0));
}

#[test]
fn p2_anchor_catches_truncation_and_rewrite() {
    let real = genuine_journal();
    assert_eq!(real.len(), 11, "genesis + 10 ticks");
    let anchor = JournalAnchor::of(&real).expect("non-empty journal has an anchor");
    assert_eq!(verify_against_anchor(&real, &anchor), Ok(10));

    // Tail truncation: the prefix still verifies on its own (that is
    // the crash-recovery property), but against the pinned anchor it
    // is a length mismatch — "run ended at 7" is now distinguishable
    // from "records 8..10 were deleted".
    let truncated = &real[..8];
    assert_eq!(verify_chain(truncated), Ok(7));
    assert_eq!(
        verify_against_anchor(truncated, &anchor),
        Err(AnchorError::LengthMismatch {
            anchored: 11,
            found: 8
        })
    );

    // Mid-chain rewrite with downstream digests recomputed (probe
    // P2c): the unkeyed chain alone still verifies — that is its
    // honest bound — but the head no longer matches the anchor.
    let mut rewritten = real.clone();
    rewritten[4].processed += 1;
    let mut pd = rewritten[3].digest;
    let mut ps = rewritten[3].state_digest;
    for r in rewritten.iter_mut().skip(4) {
        r.prev_digest = pd;
        r.state_digest = JournalRecord::compute_state_digest(&ps, r.state_fold, r.tick);
        r.digest = r.compute_digest();
        pd = r.digest;
        ps = r.state_digest;
    }
    assert_eq!(verify_chain(&rewritten), Ok(10), "unkeyed bound, documented");
    assert_eq!(
        verify_against_anchor(&rewritten, &anchor),
        Err(AnchorError::HeadMismatch)
    );

    // An anchor from a different run matches nothing here.
    let class = Ledger::new(16);
    let mut other = Engine::<_, _, 64>::new(class, SequentialBackend, 16, |_| {
        AccountState::endowed()
    });
    other.run(4);
    let foreign = JournalAnchor::of(other.journal()).unwrap();
    assert!(verify_against_anchor(&real, &foreign).is_err());
}

// ---------------------------------------------------------------------
// P3 — the journal accounts for ALL drops
// ---------------------------------------------------------------------

struct Count;
impl ActorClass for Count {
    type State = u64;
    type Msg = u32;
    fn on_init(&self, _id: u32, _s: &mut u64, _e: &Env, _o: &mut Outbox<u32>) {}
    fn on_message(&self, _id: u32, s: &mut u64, _m: u32, _e: &Env, _o: &mut Outbox<u32>) {
        *s += 1;
    }
    fn on_commit(&self, _id: u32, _s: &mut u64, _e: &Env, _o: &mut Outbox<u32>) {}
    fn state_fold(&self, s: &u64) -> u64 {
        *s
    }
}

struct InitFlood;
impl ActorClass for InitFlood {
    type State = u64;
    type Msg = u32;
    fn on_init(&self, id: u32, _s: &mut u64, _e: &Env, o: &mut Outbox<u32>) {
        if id == 0 {
            for v in 0..10 {
                o.emit(1, v);
            }
        }
    }
    fn on_message(&self, _id: u32, s: &mut u64, _m: u32, _e: &Env, _o: &mut Outbox<u32>) {
        *s += 1;
    }
    fn on_commit(&self, _id: u32, _s: &mut u64, _e: &Env, _o: &mut Outbox<u32>) {}
    fn state_fold(&self, s: &u64) -> u64 {
        *s
    }
}

#[test]
fn p3_journal_accounts_for_injection_drops() {
    let mut eng = Engine::<_, _, 4>::new(Count, SequentialBackend, 2, |_| 0u64);
    for v in 0..10 {
        eng.inject(1, v);
    }
    eng.tick();
    assert_eq!(eng.dropped_total(), 6);
    // Before hardening the journal sum was 0. Now the tick-1 record's
    // cumulative counter reproduces dropped_total exactly.
    assert_eq!(eng.journal().last().unwrap().dropped, 6);
    assert_eq!(eng.journal()[1].dropped, 6);
}

#[test]
fn p3_journal_accounts_for_construction_drops() {
    let mut eng = Engine::<_, _, 4>::new(InitFlood, SequentialBackend, 2, |_| 0u64);
    eng.run(2);
    assert_eq!(eng.dropped_total(), 6);
    // The genesis record carries the construction drops.
    assert_eq!(eng.journal()[0].tick, 0);
    assert_eq!(eng.journal()[0].dropped, 6);
    assert_eq!(eng.journal().last().unwrap().dropped, 6);
}

#[test]
fn p3_journal_last_record_always_reproduces_dropped_total() {
    let class = Ledger::new(32);
    let mut eng = Engine::<_, _, 1>::new(class, SequentialBackend, 32, |_| {
        AccountState::endowed()
    });
    eng.run(25);
    assert_eq!(
        eng.journal().last().unwrap().dropped,
        eng.dropped_total(),
        "journal-only audit must reproduce the drop total"
    );
}

// ---------------------------------------------------------------------
// P4 — Ledger conservation is unconditional under overflow
// ---------------------------------------------------------------------

#[test]
fn p4_ledger_conserves_with_drops_active() {
    // C=1: fan-in collisions in every flush make drops unavoidable —
    // the workload shape the shipped suite could never reach at C=64.
    let n = 32u32;
    let class = Ledger::new(n);
    let mut eng = Engine::<_, _, 1>::new(class, SequentialBackend, n, |_| {
        AccountState::endowed()
    });
    eng.run(60);
    assert!(
        eng.dropped_total() > 0,
        "this scenario must actually drop: dropped={}",
        eng.dropped_total()
    );
    // Stop generation, drain to quiescence (escrow settled).
    eng.class().generating.store(false, Ordering::Relaxed);
    let mut idle = 0;
    loop {
        let before = eng.processed_total();
        eng.tick();
        let settled = eng.states().iter().all(|s| s.escrow == 0);
        if eng.processed_total() == before && settled {
            idle += 1;
            if idle >= 2 {
                break;
            }
        } else {
            idle = 0;
        }
        assert!(eng.tick_count() < 10_000, "drain did not quiesce");
    }
    // Conservation, exact, WITH drops in the run's history.
    let total: i64 = eng.states().iter().map(|s| s.balance).sum();
    assert_eq!(total, n as i64 * ENDOWMENT, "drops destroyed value");
    assert!(eng.states().iter().all(|s| s.escrow == 0));
    assert!(eng.states().iter().all(|s| !s.violation));
    assert_eq!(eng.processed_total(), eng.delivered_total());
}

/// The red team's FanIn pattern, rebuilt on the escrow contract:
/// every non-hub actor sends 10 to the hub per tick; the hub's
/// mailbox (C=4) overflows every tick.
#[derive(Clone, Debug, Default)]
struct FanState {
    balance: i64,
    escrow: i64,
}
struct FanInEscrow;
impl ActorClass for FanInEscrow {
    type State = FanState;
    type Msg = i64;
    fn on_init(&self, _id: u32, s: &mut FanState, _e: &Env, _o: &mut Outbox<i64>) {
        s.balance = 1_000;
    }
    fn on_message(&self, _id: u32, s: &mut FanState, m: i64, _e: &Env, _o: &mut Outbox<i64>) {
        s.balance += m;
    }
    fn on_dropped(&self, _id: u32, s: &mut FanState, m: i64, _e: &Env) {
        s.escrow -= m;
        s.balance += m;
    }
    fn on_commit(&self, id: u32, s: &mut FanState, e: &Env, o: &mut Outbox<i64>) {
        s.escrow = 0; // settle: the un-refunded remainder was delivered
        if id != 0 && e.tick() <= 6 && s.balance >= 10 {
            s.balance -= 10;
            s.escrow += 10;
            o.emit(0, 10);
        }
    }
    fn state_fold(&self, s: &FanState) -> u64 {
        use graphapp::util::mix;
        mix(s.balance as u64, s.escrow as u64)
    }
}

#[test]
fn p4_fanin_pattern_conserves_under_overflow() {
    let mut eng = Engine::<_, _, 4>::new(FanInEscrow, SequentialBackend, 16, |_| {
        FanState::default()
    });
    // Six sending ticks, then drain.
    let mut idle = 0;
    loop {
        let before = eng.processed_total();
        eng.tick();
        let settled = eng.states().iter().all(|s| s.escrow == 0);
        if eng.tick_count() > 6 && eng.processed_total() == before && settled {
            idle += 1;
            if idle >= 2 {
                break;
            }
        } else {
            idle = 0;
        }
        assert!(eng.tick_count() < 1_000, "drain did not quiesce");
    }
    assert!(
        eng.dropped_total() > 0,
        "fan-in at C=4 must drop: dropped={}",
        eng.dropped_total()
    );
    let total: i64 = eng.states().iter().map(|s| s.balance).sum();
    // The probe's broken pattern ended at 15,300 of 16,000. On the
    // escrow contract the full endowment survives.
    assert_eq!(total, 16_000, "debited-but-dropped value vanished");
}

#[test]
fn p4_injection_is_counted_host_privilege() {
    let class = Ledger::new(2);
    let mut eng = Engine::<_, _, 64>::new(class, SequentialBackend, 2, |_| {
        AccountState::endowed()
    });
    eng.class().generating.store(false, Ordering::Relaxed);
    assert!(eng.inject(
        0,
        Transfer {
            to: 0,
            from: 1,
            amount: 5_000,
            hlc: 0
        }
    ));
    assert_eq!(eng.injected_total(), 1, "injection must be counted");
    eng.tick();
    // The conservation oracle now accounts explicitly: endowment +
    // injected value — the injection is visible, not a discrepancy.
    let total: i64 = eng.states().iter().map(|s| s.balance).sum();
    assert_eq!(total, 2 * ENDOWMENT + 5_000);
}

// ---------------------------------------------------------------------
// P5 — the HLC receive rule, exercised with a real sender stamp
// ---------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Stamped {
    _value: u32,
    stamp: Hlc,
}

#[derive(Clone, Default)]
struct StampState {
    count: u64,
}

struct StampChat;
impl ActorClass for StampChat {
    type State = StampState;
    type Msg = Stamped;
    fn on_init(&self, _id: u32, _s: &mut StampState, _e: &Env, _o: &mut Outbox<Stamped>) {}
    fn on_message(&self, _id: u32, s: &mut StampState, _m: Stamped, _e: &Env, _o: &mut Outbox<Stamped>) {
        s.count += 1;
    }
    fn on_commit(&self, _id: u32, _s: &mut StampState, _e: &Env, _o: &mut Outbox<Stamped>) {}
    fn state_fold(&self, s: &StampState) -> u64 {
        s.count
    }
    fn stamp_of(&self, msg: &Stamped) -> Option<Hlc> {
        Some(msg.stamp)
    }
}

#[test]
fn p5_receive_rule_with_real_stamp_advances_logical_past_count() {
    let mut eng = Engine::<_, _, 8>::new(StampChat, SequentialBackend, 2, |_| {
        StampState::default()
    });
    // One message carrying a real stamp: physical 1 (the tick it will
    // be processed in), logical 99, from node 7.
    assert!(eng.inject(
        0,
        Stamped {
            _value: 1,
            stamp: Hlc {
                physical: 1,
                logical: 99,
                node: 7
            },
        }
    ));
    eng.tick();
    // Receive rule: update merges the stamp (logical 99 -> 100), then
    // the local tick at the same physical advances it to 101. The
    // actor processed exactly ONE message — if the logical component
    // were merely a per-tick message count it would read 1.
    assert_eq!(eng.states()[0].count, 1);
    assert_eq!(eng.header(0).hlc_logical, 101);
    assert_eq!(eng.journal()[1].hlc_logical, 101);
    assert_eq!(eng.journal()[1].processed, 1);
    // The unstamped actor's clock shows the plain collapse.
    assert_eq!(eng.header(1).hlc_logical, 0);
}

// ---------------------------------------------------------------------
// P6 — leaky-normalize equivalence (operator's mathematical claim):
// under uniform teleportation + uniform dangling redistribution, the
// converged LEAKY vector, once normalized, equals the REDISTRIBUTED
// vector (the leaky fixed point is a positive scalar multiple of the
// standard one). Lossless delivery is a hypothesis of the claim, so
// the equivalence is verified in a zero-drop configuration, and its
// degradation is measured in a with-drops configuration.
// ---------------------------------------------------------------------

/// Dangling-heavy fixture: N=120, nodes 60..120 dangling (50%),
/// nodes 0..60 each linking to three deterministic targets spread
/// over the whole graph (so dangling nodes hold real rank).
fn dangling_heavy_edges() -> (u32, Vec<(u32, u32)>) {
    let n = 120u32;
    let mut edges = Vec::new();
    for i in 0..60u32 {
        edges.push((i, (i + 1) % n));
        edges.push((i, (i * 13 + 65) % n));
        edges.push((i, (i * 29 + 7) % n));
    }
    (n, edges)
}

fn run_pagerank<const C: usize>(
    mode: DanglingMode,
    ticks: u64,
) -> (Vec<f64>, u64) {
    let (n, edges) = dangling_heavy_edges();
    run_pagerank_on::<C>(n, &edges, mode, ticks)
}

fn run_pagerank_on<const C: usize>(
    n: u32,
    edges: &[(u32, u32)],
    mode: DanglingMode,
    ticks: u64,
) -> (Vec<f64>, u64) {
    let pr = PageRank::from_edges_with_dangling(n, edges, 0.85, mode);
    let mut eng = Engine::<_, _, C>::new(pr, SequentialBackend, n, |_| PrState::default());
    eng.run(ticks);
    (
        eng.states().iter().map(|s| s.rank as f64).collect(),
        eng.dropped_total(),
    )
}

fn normalized(v: &[f64]) -> Vec<f64> {
    let sum: f64 = v.iter().sum();
    assert!(sum > 0.0, "rank mass vanished entirely");
    v.iter().map(|x| x / sum).collect()
}

fn max_abs_delta(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f64, f64::max)
}

#[test]
fn p6_leaky_normalized_equals_redistributed_at_zero_drops() {
    // Zero-drop configuration: C=256 holds every per-tick delivery
    // (redistribution fan-out is 60 dangling x 1 + in-edges per actor).
    let (leaky, leaky_drops) = run_pagerank::<256>(DanglingMode::Leaky, 500);
    let (redist, redist_drops) = run_pagerank::<256>(DanglingMode::Redistribute, 500);
    assert_eq!(leaky_drops, 0, "zero-drop hypothesis violated (leaky)");
    assert_eq!(redist_drops, 0, "zero-drop hypothesis violated (redist)");

    let leaky_sum: f64 = leaky.iter().sum();
    let redist_sum: f64 = redist.iter().sum();
    // The leaky vector really is leaky (mass < 1) and the
    // redistributed one conserves mass — otherwise the test is
    // comparing two copies of the same thing.
    assert!(leaky_sum < 0.99, "leaky sum should be < 1, got {leaky_sum}");
    assert!(
        (redist_sum - 1.0).abs() < 1e-3,
        "redistributed sum should be ~1, got {redist_sum}"
    );

    let d_zero = max_abs_delta(&normalized(&leaky), &redist);
    println!("P6 zero-drop: leaky_sum={leaky_sum:.6} max|normalized(leaky) - redistributed| = {d_zero:.3e}");
    assert!(
        d_zero < 1e-3,
        "leaky-normalize equivalence failed at zero drops: max abs delta {d_zero:e}"
    );

    // With-drops configuration: the base fixture's in-degree is too
    // flat to overflow C=4, so use a hot variant — every source also
    // links to the dangling hub node 119, which then receives 60
    // contributions per tick into a 4-slot mailbox. The reference is
    // the zero-drop redistributed run on the SAME hot graph, and the
    // equivalence is first re-verified at zero drops on that graph.
    let (n, base_edges) = dangling_heavy_edges();
    let mut hot = base_edges.clone();
    for i in 0..60u32 {
        hot.push((i, 119));
    }
    let (hot_leaky, hot_leaky_drops) =
        run_pagerank_on::<256>(n, &hot, DanglingMode::Leaky, 500);
    let (hot_redist, hot_redist_drops) =
        run_pagerank_on::<256>(n, &hot, DanglingMode::Redistribute, 500);
    assert_eq!(hot_leaky_drops, 0);
    assert_eq!(hot_redist_drops, 0);
    let d_zero_hot = max_abs_delta(&normalized(&hot_leaky), &hot_redist);
    println!("P6 hot graph zero-drop: max|normalized(leaky) - redistributed| = {d_zero_hot:.3e}");
    assert!(d_zero_hot < 1e-3, "equivalence failed on hot graph: {d_zero_hot:e}");

    let (leaky_d, drops_d) = run_pagerank_on::<4>(n, &hot, DanglingMode::Leaky, 500);
    assert!(drops_d > 0, "with-drops configuration must actually drop");
    let d_drops = max_abs_delta(&normalized(&leaky_d), &hot_redist);
    println!("P6 with-drops: drops={drops_d} max|normalized(leaky,drops) - redistributed| = {d_drops:.3e} (zero-drop delta on this graph was {d_zero_hot:.3e})");
    assert!(
        d_drops > d_zero_hot,
        "drops should degrade the equivalence: with-drops {d_drops:e} vs zero-drop {d_zero_hot:e}"
    );
}

// ---------------------------------------------------------------------
// Wave 1B (2026-12-04) — direct Engine::inject to a nonexistent actor
// is a counted drop, NEVER an index panic. Regression for Lane 2
// failure note 2 (dispatcher exit 101, dst=5 on a 5-actor engine).
// The governed seam denies this case first; this pins the engine's
// own fail-closed behaviour for direct callers.
// ---------------------------------------------------------------------

#[test]
fn wave1b_property_inject_out_of_range_never_panics() {
    use graphapp::classes::Ping;
    let mut eng = Engine::<_, _, 8>::new(Counter { n: 2 }, SequentialBackend, 2, |_| {
        CounterState::default()
    });
    let mut dsts: Vec<u32> = (2..=64).collect();
    dsts.extend([1_000, 65_535, u32::MAX - 1, u32::MAX]);
    for dst in dsts {
        assert!(
            !eng.inject(dst, Ping(7)),
            "dst={dst} must be a counted drop, not a delivery or a panic"
        );
    }
    // Engine is unharmed and still delivers to real actors.
    assert!(eng.inject(0, Ping(7)));
    eng.tick();
    assert_eq!(eng.states()[0].count, 1);
}
