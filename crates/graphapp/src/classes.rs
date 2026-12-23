//! The three worked example domains, all running on the same
//! unmodified substrate — the neutrality proof of the paper (§2.3, §9),
//! reproduced as acceptance fixtures:
//!
//! 1. [`PageRank`] — one tick ≡ one damped power iteration (§9).
//! 2. [`Ledger`] — double-entry transfers with a conservation
//!    invariant checked per-actor in `on_commit` (§8.3 pattern: domain
//!    violations raise a flag in state, never an engine fault, §13).
//! 3. [`Counter`] — the minimal third domain: a token circulating a
//!    ring.

use crate::engine::{ActorClass, Env, Outbox};
use crate::util::{mix, splitmix64};
use std::sync::atomic::{AtomicBool, Ordering};

// ---------------------------------------------------------------------
// PageRank (§9)
// ---------------------------------------------------------------------

/// How a dangling vertex (deg_out = 0) is treated — the semantic
/// fork the RustGraph article's PageRank pseudocode never mentions
/// (acceptance-fixture paste §5, 2026-11-29): it divides by
/// `deg_out` with no zero-degree handling and no dangling-mass
/// redistribution, so the choice has to be made explicitly here.
///
/// * [`DanglingMode::Leaky`] — the spec's actor form as written
///   (§9): a dangling vertex emits nothing and its mass leaks; total
///   rank converges below 1 on any graph that has dangling vertices.
///   This is the substrate's default, preserved from the original
///   build — which variant *should* be the default is an operator
///   decision (see `polymath-factory/GRAPHAPP-FIXTURES.md`).
/// * [`DanglingMode::Redistribute`] — textbook PageRank: a dangling
///   vertex is treated as linking to every vertex, so each tick it
///   emits `rank / N` to all N actors and total mass is conserved
///   at 1. Cost: O(N) messages per dangling vertex per tick instead
///   of O(0) — the price of the textbook semantics on this substrate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DanglingMode {
    Leaky,
    Redistribute,
}

/// PageRank handler: holds the graph in CSR (offsets + targets) and
/// the global parameters `d` and `N`. Topology is handler data, not
/// actor state — the same split the paper uses (state is the 12 B
/// `<rank, pending, deg_out>` triple and nothing else).
pub struct PageRank {
    offsets: Vec<u32>,
    targets: Vec<u32>,
    damping: f32,
    n: u32,
    dangling: DanglingMode,
}

impl PageRank {
    /// Build CSR from a directed edge list, with the default
    /// (spec §9, leaky) dangling-vertex semantics. Targets per source
    /// keep input order; duplicate edges are kept (they are parallel
    /// contributions, as in the reference iteration).
    pub fn from_edges(n: u32, edges: &[(u32, u32)], damping: f32) -> Self {
        Self::from_edges_with_dangling(n, edges, damping, DanglingMode::Leaky)
    }

    /// Build CSR with an explicit dangling-vertex semantics.
    pub fn from_edges_with_dangling(
        n: u32,
        edges: &[(u32, u32)],
        damping: f32,
        dangling: DanglingMode,
    ) -> Self {
        let mut deg = vec![0u32; n as usize];
        for &(s, _) in edges {
            deg[s as usize] += 1;
        }
        let mut offsets = vec![0u32; n as usize + 1];
        for i in 0..n as usize {
            offsets[i + 1] = offsets[i] + deg[i];
        }
        let mut targets = vec![0u32; edges.len()];
        let mut cursor = offsets[..n as usize].to_vec();
        for &(s, t) in edges {
            targets[cursor[s as usize] as usize] = t;
            cursor[s as usize] += 1;
        }
        PageRank {
            offsets,
            targets,
            damping,
            n,
            dangling,
        }
    }

    pub fn dangling_mode(&self) -> DanglingMode {
        self.dangling
    }

    /// Emit one tick's contributions for an actor holding `rank`,
    /// under the configured dangling semantics. Non-dangling actors
    /// split `rank` over their out-edges; a dangling actor emits
    /// nothing (Leaky) or `rank / N` to every actor (Redistribute).
    /// Emission order is fixed (edge order, then actor index), so
    /// both modes keep the substrate's determinism property.
    fn emit_contributions(&self, id: u32, rank: f32, out: &mut Outbox<f32>) {
        let deg = self.out_degree(id);
        if deg > 0 {
            let c = rank / deg as f32;
            for &t in self.out_neighbours(id) {
                out.emit(t, c);
            }
        } else if self.dangling == DanglingMode::Redistribute {
            let c = rank / self.n as f32;
            for t in 0..self.n {
                out.emit(t, c);
            }
        }
    }

    pub fn out_neighbours(&self, id: u32) -> &[u32] {
        let i = id as usize;
        &self.targets[self.offsets[i] as usize..self.offsets[i + 1] as usize]
    }
    pub fn out_degree(&self, id: u32) -> u32 {
        self.offsets[id as usize + 1] - self.offsets[id as usize]
    }
    pub fn num_edges(&self) -> usize {
        self.targets.len()
    }
}

/// PageRank actor state — exactly the paper's 12 B layout (§5/§9).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PrState {
    pub rank: f32,
    pub pending: f32,
    pub deg_out: f32,
}

impl ActorClass for PageRank {
    type State = PrState;
    /// A contribution is a bare f32: `rank / deg_out` of the sender.
    type Msg = f32;

    fn on_init(&self, id: u32, state: &mut PrState, _env: &Env, out: &mut Outbox<f32>) {
        state.rank = 1.0 / self.n as f32;
        state.pending = 0.0;
        state.deg_out = self.out_degree(id) as f32;
        self.emit_contributions(id, state.rank, out);
    }

    fn on_message(&self, _id: u32, state: &mut PrState, msg: f32, _env: &Env, _out: &mut Outbox<f32>) {
        state.pending += msg;
    }

    fn on_commit(&self, id: u32, state: &mut PrState, _env: &Env, out: &mut Outbox<f32>) {
        // One damped power iteration, applied exactly once per tick.
        // Dangling vertices follow the configured DanglingMode: the
        // default Leaky is the §9 form as written (a deg_out = 0
        // vertex emits nothing, its mass leaks, and graphs with
        // dangling nodes converge to the leaky fixed point, not the
        // textbook one); Redistribute spreads the mass uniformly.
        state.rank = (1.0 - self.damping) / self.n as f32 + self.damping * state.pending;
        state.pending = 0.0;
        self.emit_contributions(id, state.rank, out);
    }

    fn state_fold(&self, state: &PrState) -> u64 {
        // Every field of PrState is folded (hardening P1): rank,
        // pending, and deg_out — the journal commits to the topology
        // parameter the ranks were computed with, not just the ranks.
        mix(
            mix(state.rank.to_bits() as u64, state.pending.to_bits() as u64),
            state.deg_out.to_bits() as u64,
        )
    }
}

// ---------------------------------------------------------------------
// Ledger (§8.3 pattern: Account/Transfer + Audit invariants)
// ---------------------------------------------------------------------

/// Initial per-account endowment, in minor units. Integer money: the
/// conservation invariant is then exact, not approximate. (The paper's
/// classes use f32 amounts in a 16 B message; ours is a 24 B message
/// with an i64 amount — a deliberate deviation for exact accounting,
/// recorded in BUILD-REPORT.md.)
pub const ENDOWMENT: i64 = 10_000;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub to: u32,
    pub from: u32,
    pub amount: i64,
    /// Tick at emission (the collapsed HLC physical component, §8).
    pub hlc: u32,
}

#[repr(C)]
#[derive(Clone, Debug, Default)]
pub struct AccountState {
    pub balance: i64,
    /// Value debited at emission and not yet settled: it is either
    /// in flight (in a mailbox, or about to be credited) or was
    /// dropped and will be refunded via `on_dropped`. Settled into
    /// `total_out` at the sender's next `on_commit` — by which point
    /// every drop from that emission has been reported back, so the
    /// remainder is exactly the delivered part.
    pub escrow: i64,
    pub total_in: i64,
    /// Completed (delivered) outflow, settled from `escrow`.
    pub total_out: i64,
    pub n_tx: u32,
    pub hlc_last: u32,
    /// Set in `on_commit` if the double-entry identity
    /// `balance == total_in - total_out` ever fails at a settle point.
    /// A domain flag, not an engine fault (§13).
    pub violation: bool,
}

impl AccountState {
    pub fn endowed() -> Self {
        AccountState {
            balance: ENDOWMENT,
            escrow: 0,
            total_in: ENDOWMENT,
            total_out: 0,
            n_tx: 0,
            hlc_last: 0,
            violation: false,
        }
    }
}

/// Double-entry transfer class, hardened against mailbox overflow
/// (WAVE2 red-team P4 — the original debit-at-emission shape destroyed
/// debited-but-dropped transfers). The contract now:
///
/// * At emission the sender debits `balance` into `escrow` — the
///   value has left the spendable balance but is still the sender's.
/// * A dropped transfer is handed back to the sender by the engine
///   (`on_dropped`) and refunded: `escrow` → `balance`. Value is
///   never destroyed by a drop.
/// * At the next `on_commit`, the un-refunded remainder of `escrow`
///   was delivered; it settles into `total_out`.
///
/// Global conservation therefore holds **unconditionally** — drops or
/// no drops: Σ (balance + escrow) + in-mailbox value ≡ N × ENDOWMENT
/// + injected value at every instant, and at quiescence (mailboxes
/// empty, escrow settled) Σ balances ≡ N × ENDOWMENT + injected value
/// exactly. Injected value enters only through the host-privileged
/// `Engine::inject` (counted by `Engine::injected_total`); the class
/// itself never mints.
///
/// Transfer generation is a deterministic function of (actor, tick,
/// own history) via splitmix64 — identical at any thread count.
/// `generating` lets a driver stop the world and drain it; it is only
/// ever flipped between ticks, never during one.
pub struct Ledger {
    pub n: u32,
    pub generating: AtomicBool,
}

impl Ledger {
    pub fn new(n: u32) -> Self {
        Ledger {
            n,
            generating: AtomicBool::new(true),
        }
    }
}

impl ActorClass for Ledger {
    type State = AccountState;
    type Msg = Transfer;

    fn on_init(&self, _id: u32, _state: &mut AccountState, _env: &Env, _out: &mut Outbox<Transfer>) {
    }

    fn on_message(
        &self,
        _id: u32,
        state: &mut AccountState,
        msg: Transfer,
        _env: &Env,
        _out: &mut Outbox<Transfer>,
    ) {
        state.balance += msg.amount;
        state.total_in += msg.amount;
        state.n_tx += 1;
        state.hlc_last = msg.hlc;
    }

    fn on_dropped(
        &self,
        _id: u32,
        state: &mut AccountState,
        msg: Transfer,
        _env: &Env,
    ) {
        // The transfer never left the sender: refund escrow to the
        // spendable balance. Runs at the start of the phase, before
        // this tick's settle in `on_commit`, so `escrow` still holds
        // exactly the emission this drop came from.
        state.escrow -= msg.amount;
        state.balance += msg.amount;
    }

    fn on_commit(
        &self,
        id: u32,
        state: &mut AccountState,
        env: &Env,
        out: &mut Outbox<Transfer>,
    ) {
        // Settle the previous emission: drops were already refunded
        // via `on_dropped`, so the remaining escrow was delivered.
        state.total_out += state.escrow;
        state.escrow = 0;
        if state.balance != state.total_in - state.total_out {
            state.violation = true;
        }
        if self.generating.load(Ordering::Relaxed) {
            let r = splitmix64(
                (id as u64)
                    ^ env.tick().wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    ^ ((state.n_tx as u64) << 1),
            );
            if r % 3 != 0 {
                let to = ((r >> 8) % self.n as u64) as u32;
                let amount = 1 + ((r >> 20) % 50) as i64;
                if to != id && state.balance >= amount {
                    state.balance -= amount;
                    state.escrow += amount;
                    out.emit(
                        to,
                        Transfer {
                            to,
                            from: id,
                            amount,
                            hlc: env.tick() as u32,
                        },
                    );
                }
            }
        }
    }

    fn state_fold(&self, state: &AccountState) -> u64 {
        // Every field of AccountState is folded (hardening P1):
        // balance, escrow, total_in, total_out, n_tx, hlc_last and
        // the violation flag — a corruption of any of them moves the
        // journal.
        mix(
            mix(
                mix(state.balance as u64, state.escrow as u64),
                mix(state.total_in as u64, state.total_out as u64),
            ),
            mix(
                mix(state.n_tx as u64, state.hlc_last as u64),
                state.violation as u64,
            ),
        )
    }
}

// ---------------------------------------------------------------------
// Counter — the minimal third domain
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ping(pub u32);

#[derive(Clone, Debug, Default)]
pub struct CounterState {
    pub count: u64,
    pub sum: u64,
    pub last: u32,
    pub forwarded: u64,
}

/// A token circulates a ring: an actor that has received more pings
/// than it has forwarded forwards `last + 1` to its successor in
/// `on_commit`. Exercises init-free operation, next-tick delivery and
/// commit-phase emission with the smallest possible surface.
pub struct Counter {
    pub n: u32,
}

impl ActorClass for Counter {
    type State = CounterState;
    type Msg = Ping;

    fn on_init(&self, _id: u32, _state: &mut CounterState, _env: &Env, _out: &mut Outbox<Ping>) {}

    fn on_message(
        &self,
        _id: u32,
        state: &mut CounterState,
        msg: Ping,
        _env: &Env,
        _out: &mut Outbox<Ping>,
    ) {
        state.count += 1;
        state.sum += msg.0 as u64;
        state.last = msg.0;
    }

    fn on_commit(&self, id: u32, state: &mut CounterState, _env: &Env, out: &mut Outbox<Ping>) {
        if state.forwarded < state.count {
            out.emit((id + 1) % self.n, Ping(state.last + 1));
            state.forwarded += 1;
        }
    }

    fn state_fold(&self, state: &CounterState) -> u64 {
        // Every field of CounterState is folded (hardening P1):
        // count, sum, last, and forwarded — forwarded drives future
        // emissions, so two states that differ only there are on
        // divergent trajectories and must not share a journal.
        mix(
            mix(state.count, state.sum),
            mix(state.last as u64, state.forwarded),
        )
    }
}
