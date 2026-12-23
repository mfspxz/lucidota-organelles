//! The backend seam — the heart of the reference-implementation
//! doctrine.
//!
//! Observable semantics (hook order per actor, mailbox claim order,
//! HLC updates, header accounting) live in exactly one function,
//! [`process_range`]. A backend's ONLY freedom is how it partitions
//! the actor range and schedules those calls. Delivery, the journal,
//! and every ordering decision stay in [`crate::engine::Engine`],
//! shared by all backends. A future CUDA backend therefore cannot
//! re-implement semantics: it must produce the same per-actor effects
//! as `process_range`, and the differential tests in `tests/` are the
//! harness that proves it — two backends, identical inputs, identical
//! journal hash sequences.
//!
//! Backends shipped here:
//! * [`SequentialBackend`] — backend #0, the single-threaded executor.
//!   It is the differential reference for everything else.
//! * [`ParallelBackend`] — backend #1, the CPU reference: scoped
//!   threads over contiguous actor partitions (the CPU analogue of the
//!   spec's grid-stride mapping, §3.3).

use crate::engine::{ActorClass, Env, Mailbox, MailboxHeader, Outbox};
use crate::hlc::Hlc;

/// Everything one phase execution needs, as disjoint mutable slices.
/// Backends may split these slices but must keep the six slices for a
/// given actor together.
pub struct PhaseWork<'a, A: ActorClass, const C: usize> {
    pub class: &'a A,
    pub tick: u64,
    pub states: &'a mut [A::State],
    pub mailboxes: &'a mut [Mailbox<A::Msg, C>],
    pub headers: &'a mut [MailboxHeader],
    pub outboxes: &'a mut [Outbox<A::Msg>],
    pub hlcs: &'a mut [Hlc],
    /// Per-actor messages dropped from that actor's emissions in the
    /// previous flush, handed back via `on_dropped` before Drain.
    pub drop_returns: &'a mut [Vec<A::Msg>],
}

/// An execution backend. Implementations partition and schedule;
/// they do not interpret.
pub trait Backend {
    fn name(&self) -> &'static str;
    /// Execute Drain → Process → Commit for every actor exactly once.
    /// Returns the total number of messages drained.
    fn run_phase<A: ActorClass, const C: usize>(&self, work: PhaseWork<'_, A, C>) -> u64;
}

/// THE per-actor phase semantics — the single definition every backend
/// executes. For each actor, in index order within the range:
///
/// 0. **Drop returns**: messages this actor emitted that were dropped
///    in the previous flush are handed back via `on_dropped`, in drop
///    order, before anything else — a value-bearing class refunds
///    in-flight value here, so the refund is visible to the same
///    tick's Drain/Process/Commit.
/// 1. **Drain**: snapshot the mailbox head; exactly the messages
///    claimed before the snapshot are processed this tick (snapshot
///    isolation, §4.2). Messages delivered later wait for tick t+1.
/// 2. **Process**: `on_message` per drained message, FIFO by claim
///    order. Each receipt applies the HLC receive rule: with the
///    sender's real stamp when the class supplies one via
///    [`ActorClass::stamp_of`], otherwise with the collapsed stamp
///    `(tick-1, ·, ·)` — under the global barrier a message processed
///    in tick t was necessarily emitted in tick t-1 or earlier (§8).
/// 3. **Commit**: `on_commit`, then the actor's HLC ticks to the
///    current physical (the tick index) and header counters publish.
///
/// Emissions go only to the actor's own outbox; nothing here touches
/// another actor's state, mailbox, or header — which is precisely why
/// any partition of the range is observably equivalent.
#[allow(clippy::too_many_arguments)]
pub fn process_range<A: ActorClass, const C: usize>(
    class: &A,
    tick: u64,
    start_id: u32,
    states: &mut [A::State],
    mailboxes: &mut [Mailbox<A::Msg, C>],
    headers: &mut [MailboxHeader],
    outboxes: &mut [Outbox<A::Msg>],
    hlcs: &mut [Hlc],
    drop_returns: &mut [Vec<A::Msg>],
) -> u64 {
    let env = Env::new(tick);
    let mut processed = 0u64;
    for i in 0..states.len() {
        let id = start_id + i as u32;
        // Drop returns from the previous flush, in drop order. The
        // vec is taken and restored so its capacity survives.
        let mut returned = std::mem::take(&mut drop_returns[i]);
        for msg in returned.drain(..) {
            class.on_dropped(id, &mut states[i], msg, &env);
        }
        drop_returns[i] = returned;
        let header = &mut headers[i];
        let snap_head = header.head;
        let mut n = 0u64;
        while header.tail < snap_head {
            let slot = (header.tail & header.mask as u64) as usize;
            let msg = mailboxes[i]
                .take(slot)
                .expect("a claimed mailbox slot must contain a message");
            let stamp = class.stamp_of(&msg).unwrap_or(Hlc {
                physical: tick.saturating_sub(1),
                logical: 0,
                node: 0,
            });
            hlcs[i].update(stamp, tick);
            class.on_message(id, &mut states[i], msg, &env, &mut outboxes[i]);
            header.tail += 1;
            n += 1;
        }
        class.on_commit(id, &mut states[i], &env, &mut outboxes[i]);
        hlcs[i].tick(tick);
        header.processed += n;
        header.hlc_logical = hlcs[i].logical;
        processed += n;
    }
    processed
}

/// Backend #0: single-threaded executor. The differential reference.
pub struct SequentialBackend;

impl Backend for SequentialBackend {
    fn name(&self) -> &'static str {
        "sequential"
    }
    fn run_phase<A: ActorClass, const C: usize>(&self, work: PhaseWork<'_, A, C>) -> u64 {
        process_range(
            work.class,
            work.tick,
            0,
            work.states,
            work.mailboxes,
            work.headers,
            work.outboxes,
            work.hlcs,
            work.drop_returns,
        )
    }
}

/// Backend #1: the parallel CPU reference backend. Partitions the
/// actor range into `workers` contiguous chunks (the last chunks may
/// be one larger) and runs one scoped thread per chunk. Static
/// assignment, no work stealing — matching the original's variance
/// profile (§11) and keeping scheduling out of the semantics.
pub struct ParallelBackend {
    pub workers: usize,
}

impl ParallelBackend {
    pub fn new(workers: usize) -> Self {
        ParallelBackend {
            workers: workers.max(1),
        }
    }
}

impl Backend for ParallelBackend {
    fn name(&self) -> &'static str {
        "parallel-cpu"
    }
    fn run_phase<A: ActorClass, const C: usize>(&self, work: PhaseWork<'_, A, C>) -> u64 {
        let n = work.states.len();
        if self.workers <= 1 || n == 0 {
            return process_range(
                work.class,
                work.tick,
                0,
                work.states,
                work.mailboxes,
                work.headers,
                work.outboxes,
                work.hlcs,
                work.drop_returns,
            );
        }
        let w = self.workers.min(n);
        let chunk = n.div_ceil(w);
        let class = work.class;
        let tick = work.tick;
        std::thread::scope(|s| {
            let mut handles = Vec::new();
            let zipped = work
                .states
                .chunks_mut(chunk)
                .zip(work.mailboxes.chunks_mut(chunk))
                .zip(work.headers.chunks_mut(chunk))
                .zip(work.outboxes.chunks_mut(chunk))
                .zip(work.hlcs.chunks_mut(chunk))
                .zip(work.drop_returns.chunks_mut(chunk));
            for (idx, (((((st, mb), hd), ob), hl), dr)) in zipped.enumerate() {
                let start = (idx * chunk) as u32;
                handles.push(s.spawn(move || {
                    process_range(class, tick, start, st, mb, hd, ob, hl, dr)
                }));
            }
            handles.into_iter().map(|h| h.join().unwrap()).sum()
        })
    }
}
