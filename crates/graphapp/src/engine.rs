//! The semantic core: actor classes, mailboxes, the tick loop, delivery
//! and the journal. Everything observable lives here and is
//! backend-independent — a [`crate::backend::Backend`] only decides how
//! the per-actor phase work is partitioned across threads; it cannot
//! change ordering, delivery, or journal semantics.

use crate::backend::{Backend, PhaseWork};
use crate::hlc::Hlc;
use crate::journal::JournalRecord;
use crate::util::mix;

/// Per-tick environment handed to hooks. Deliberately minimal: the tick
/// index is the one piece of global context classes legitimately need
/// (HLC stamps, seeded per-tick randomness). Additive over the spec's
/// hook signatures; changes no semantics.
#[derive(Clone, Copy, Debug)]
pub struct Env {
    tick: u64,
}

impl Env {
    pub(crate) fn new(tick: u64) -> Self {
        Env { tick }
    }
    /// Current tick index (0 during `on_init`).
    pub fn tick(&self) -> u64 {
        self.tick
    }
}

/// Staged outbound messages for one actor during one phase. Emissions
/// are never delivered in the tick they are produced (snapshot
/// isolation, spec §4.2): the engine flushes outboxes only after every
/// actor has finished the phase, in sender-index order.
pub struct Outbox<M> {
    pub(crate) msgs: Vec<(u32, M)>,
}

impl<M> Outbox<M> {
    pub(crate) fn new() -> Self {
        Outbox { msgs: Vec::new() }
    }
    /// Stage a message for delivery to actor `dst` after this tick's
    /// phase completes. Delivery order across senders is actor-index
    /// order; within one sender it is emission order.
    pub fn emit(&mut self, dst: u32, msg: M) {
        self.msgs.push((dst, msg));
    }
    pub fn is_empty(&self) -> bool {
        self.msgs.is_empty()
    }
    pub fn len(&self) -> usize {
        self.msgs.len()
    }
}

/// An actor class: the only domain-specific surface in the substrate
/// (spec §2.1). One handler object (shared, immutable, `Sync`) serves
/// all actors; per-actor state lives in the engine's state array.
///
/// * `on_init` — once at construction (tick 0); may emit.
/// * `on_message` — once per drained message, in mailbox claim order.
/// * `on_commit` — once per tick after the actor's messages; may emit.
/// * `state_fold` — a deterministic 64-bit digest of one actor's state,
///   folded into the journal in actor-index order. Floats must be
///   folded by bit pattern, never by value formatting.
pub trait ActorClass: Sync {
    type State: Clone + Send;
    type Msg: Copy + Send;

    fn on_init(&self, id: u32, state: &mut Self::State, env: &Env, out: &mut Outbox<Self::Msg>);
    fn on_message(
        &self,
        id: u32,
        state: &mut Self::State,
        msg: Self::Msg,
        env: &Env,
        out: &mut Outbox<Self::Msg>,
    );
    fn on_commit(&self, id: u32, state: &mut Self::State, env: &Env, out: &mut Outbox<Self::Msg>);
    fn state_fold(&self, state: &Self::State) -> u64;

    /// Delivery-failure callback (hardening, WAVE2 red-team P4): when
    /// a message this actor emitted in the previous flush was dropped
    /// on mailbox overflow, the engine hands the *message itself* back
    /// to the sender's class at the start of the actor's next phase —
    /// before Drain — in the order the drops occurred. Value-bearing
    /// classes (see [`crate::classes::Ledger`]) use this to refund
    /// in-flight value, which is what makes their conservation
    /// invariant unconditional under overflow. Default: ignore (the
    /// substrate's drop + count semantics, unchanged for classes that
    /// do not carry value).
    fn on_dropped(&self, _id: u32, _state: &mut Self::State, _msg: Self::Msg, _env: &Env) {}

    /// The causal stamp a message carries, if the class's message type
    /// embeds one (hardening, WAVE2 red-team P5). When this returns
    /// `Some`, the engine applies the HLC receive rule with the real
    /// sender stamp; when it returns `None` (the default), the
    /// collapsed stamp `(tick-1, 0, 0)` is used, as before.
    fn stamp_of(&self, _msg: &Self::Msg) -> Option<Hlc> {
        None
    }
}

/// Per-actor mailbox header: exactly 64 B, mirroring the spec's layout
/// (§3.1) — producer cursor `head`, consumer cursor `tail`, ring `mask`,
/// plus the overflow counter (§5, ours), the processed oracle (§4.2)
/// and the actor's current HLC logical component (§8). The remaining
/// bytes are reserved, as in the original (their use is UNKNOWN there).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MailboxHeader {
    /// Total slots ever claimed (messages delivered) for this actor.
    pub head: u64,
    /// Total slots ever consumed (messages drained) by this actor.
    /// `head - tail` is the count of delivered-but-unprocessed
    /// messages — the overflow condition of §5.
    pub tail: u64,
    /// Ring mask, `capacity - 1` (capacity is a power of two).
    pub mask: u32,
    pub _pad: u32,
    /// Messages dropped on overflow for this actor (drop + count).
    pub dropped_overflow: u64,
    /// Total messages this actor has processed. Sum over actors must
    /// equal total deliveries once mailboxes are empty (§4.2 oracle).
    pub processed: u64,
    /// The actor's HLC logical component as of its last commit.
    pub hlc_logical: u64,
    pub _reserved: [u8; 16],
}

impl MailboxHeader {
    fn new(capacity: usize) -> Self {
        MailboxHeader {
            head: 0,
            tail: 0,
            mask: (capacity - 1) as u32,
            _pad: 0,
            dropped_overflow: 0,
            processed: 0,
            hlc_logical: 0,
            _reserved: [0; 16],
        }
    }
    /// Delivered-but-unprocessed messages right now.
    pub fn pending(&self) -> u64 {
        self.head - self.tail
    }
}

/// One actor's ring mailbox: `C` slots, indexed `(cursor & mask)`.
/// A slot is `Some` from delivery until the owner drains it — claimed
/// slots are never overwritten (the §5 deviation: drop + count instead
/// of the pseudocode's silent ring overwrite).
pub struct Mailbox<M: Copy, const C: usize> {
    slots: [Option<M>; C],
}

impl<M: Copy, const C: usize> Mailbox<M, C> {
    fn new() -> Self {
        Mailbox { slots: [None; C] }
    }
    pub(crate) fn put(&mut self, slot: usize, msg: M) {
        self.slots[slot] = Some(msg);
    }
    pub(crate) fn take(&mut self, slot: usize) -> Option<M> {
        self.slots[slot].take()
    }
}

/// The substrate engine. Generic over the actor class `A`, the
/// execution backend `B`, and the mailbox capacity `C` (a power of
/// two) — the spec's per-class footprint parameters `(s, |M|, c, h)`
/// are this type's parameters (§2.2).
pub struct Engine<A: ActorClass, B: Backend, const C: usize> {
    class: A,
    backend: B,
    tick_count: u64,
    states: Vec<A::State>,
    mailboxes: Vec<Mailbox<A::Msg, C>>,
    headers: Vec<MailboxHeader>,
    outboxes: Vec<Outbox<A::Msg>>,
    scratch: Vec<(u32, A::Msg)>,
    hlcs: Vec<Hlc>,
    journal: Vec<JournalRecord>,
    processed_total: u64,
    dropped_total: u64,
    /// Messages dropped from each sender's emissions in the most
    /// recent flush, awaiting the `on_dropped` callbacks of the next
    /// phase (indexed by sender).
    drop_returns: Vec<Vec<A::Msg>>,
    /// Host-injected messages ever accepted or dropped via
    /// [`Engine::inject`] — injection is a host privilege and is
    /// counted so domain oracles can account for it explicitly.
    injected_total: u64,
}

impl<A: ActorClass, B: Backend, const C: usize> Engine<A, B, C> {
    /// Build a substrate of `n` actors. `init_state` produces each
    /// actor's initial state; then every actor's `on_init` runs (tick
    /// 0) and its emissions are delivered, so tick 1 drains exactly
    /// what `on_init` sent — the PageRank equivalence of §9 rests on
    /// this.
    pub fn new(class: A, backend: B, n: u32, init_state: impl Fn(u32) -> A::State) -> Self {
        assert!(
            C.is_power_of_two(),
            "mailbox capacity must be a power of two"
        );
        let mut eng = Engine {
            class,
            backend,
            tick_count: 0,
            states: (0..n).map(&init_state).collect(),
            mailboxes: (0..n).map(|_| Mailbox::new()).collect(),
            headers: (0..n).map(|_| MailboxHeader::new(C)).collect(),
            outboxes: (0..n).map(|_| Outbox::new()).collect(),
            scratch: Vec::new(),
            hlcs: (0..n).map(|i| Hlc::new(i)).collect(),
            journal: Vec::new(),
            processed_total: 0,
            dropped_total: 0,
            drop_returns: (0..n).map(|_| Vec::new()).collect(),
            injected_total: 0,
        };
        let env = Env::new(0);
        for id in 0..n {
            let i = id as usize;
            // Split borrows: class is a field, states/outboxes others.
            let (class, states, outboxes) = (&eng.class, &mut eng.states, &mut eng.outboxes);
            class.on_init(id, &mut states[i], &env, &mut outboxes[i]);
        }
        eng.deliver_all();
        // Genesis journal record (tick 0): commits to the post-init
        // state and carries the construction drops, so the journal
        // accounts for every drop from the very first flush (WAVE2
        // red-team P3) and the chain has a well-defined first record
        // for the tick-sequence invariant.
        let mut fold = 0x243F_6A88_85A3_08D3u64;
        for st in &eng.states {
            fold = mix(fold, eng.class.state_fold(st));
        }
        let state_digest = JournalRecord::compute_state_digest(&[0u8; 32], fold, 0);
        let mut rec = JournalRecord {
            tick: 0,
            hlc_physical: 0,
            hlc_logical: 0,
            processed: 0,
            dropped: eng.dropped_total,
            state_fold: fold,
            state_digest,
            prev_digest: [0u8; 32],
            digest: [0u8; 32],
        };
        rec.digest = rec.compute_digest();
        eng.journal.push(rec);
        eng
    }

    /// One delivery attempt, shared by host injection and the post-phase
    /// flush. Returns false iff the message was dropped on overflow
    /// (counted on the destination's header and in `dropped_total`).
    fn deliver(&mut self, dst: u32, msg: A::Msg) -> bool {
        let d = dst as usize;
        // KE003-WIRE Wave 1B (2026-12-04, from Lane D's prepared patch):
        // an out-of-range destination is a counted drop, never an index
        // panic. The governed seam (guardwire-graph injection) denies
        // this case before reservation; this .get_mut() guard keeps
        // direct Engine::inject callers fail-closed instead of crashing
        // the host process (Lane 2 failure note 2: dst=5, exit 101).
        let Some(header) = self.headers.get_mut(d) else {
            self.dropped_total += 1;
            return false;
        };
        if header.pending() >= C as u64 {
            header.dropped_overflow += 1;
            self.dropped_total += 1;
            return false;
        }
        let slot = (header.head & header.mask as u64) as usize;
        header.head += 1;
        match self.mailboxes.get_mut(d) {
            Some(mb) => {
                mb.put(slot, msg);
                true
            }
            None => {
                self.dropped_total += 1;
                false
            }
        }
    }

    /// Flush every outbox in sender-index order — the canonical,
    /// backend-independent delivery order that makes runs bit-for-bit
    /// reproducible at any thread count. Outbox buffers are drained,
    /// not replaced, so their capacity is retained across ticks:
    /// steady-state ticking allocates nothing per message. A message
    /// dropped on overflow is additionally recorded against its sender
    /// in `drop_returns`, to be handed back via
    /// [`ActorClass::on_dropped`] at the sender's next phase.
    fn deliver_all(&mut self) {
        for s in 0..self.states.len() {
            let (scratch, outboxes) = (&mut self.scratch, &mut self.outboxes);
            scratch.extend(outboxes[s].msgs.drain(..));
            let mut msgs = std::mem::take(&mut self.scratch);
            for (dst, msg) in msgs.drain(..) {
                if !self.deliver(dst, msg) {
                    self.drop_returns[s].push(msg);
                }
            }
            self.scratch = msgs; // empty again, capacity retained
        }
    }

    /// Host → actor injection (spec §5 leaves the mechanism open; ours
    /// is: same delivery path, same overflow accounting, effective from
    /// the next tick's Drain).
    ///
    /// **Host privilege:** injection fabricates a message from outside
    /// the actor graph — no actor emitted it and no actor is debited
    /// for it. For value-bearing classes that makes injection a *mint*
    /// (WAVE2 red-team P4b): the host is trusted to inject only what
    /// the domain's accounting explicitly allows for. Every injection
    /// is counted in [`Engine::injected_total`] so a domain's
    /// conservation oracle must — and can — include injected value in
    /// its endowment accounting rather than discovering it as a
    /// discrepancy. Dropped injections are counted in `dropped_total`
    /// like any drop, but are not returned to any actor (there is no
    /// sender to refund).
    pub fn inject(&mut self, dst: u32, msg: A::Msg) -> bool {
        self.injected_total += 1;
        self.deliver(dst, msg)
    }

    /// Run one full tick: Drain → Process → Commit per actor (via the
    /// backend), then the Emit flush, then the leader's journal append.
    /// The two grid barriers of the original (§4.2) correspond to the
    /// phase join and the delivery/journal boundary here.
    pub fn tick(&mut self) {
        self.tick_count += 1;
        let tick = self.tick_count;
        let work = PhaseWork {
            class: &self.class,
            tick,
            states: &mut self.states,
            mailboxes: &mut self.mailboxes,
            headers: &mut self.headers,
            outboxes: &mut self.outboxes,
            hlcs: &mut self.hlcs,
            drop_returns: &mut self.drop_returns,
        };
        let processed = self.backend.run_phase(work);
        self.processed_total += processed;
        self.deliver_all();
        // Cumulative through the end of this tick (genesis carries the
        // construction drops): the journal's last record always
        // reproduces `dropped_total` exactly.
        let dropped = self.dropped_total;

        // Journal append (leader, single-threaded, after the barrier).
        let mut fold = 0x243F_6A88_85A3_08D3u64;
        for st in &self.states {
            fold = mix(fold, self.class.state_fold(st));
        }
        let hlc_logical = self.hlcs.iter().map(|h| h.logical).max().unwrap_or(0);
        let (prev_digest, prev_state) = match self.journal.last() {
            Some(r) => (r.digest, r.state_digest),
            None => ([0u8; 32], [0u8; 32]),
        };
        let state_digest = JournalRecord::compute_state_digest(&prev_state, fold, tick);
        let mut rec = JournalRecord {
            tick,
            hlc_physical: tick,
            hlc_logical,
            processed,
            dropped,
            state_fold: fold,
            state_digest,
            prev_digest,
            digest: [0u8; 32],
        };
        rec.digest = rec.compute_digest();
        self.journal.push(rec);
    }

    pub fn run(&mut self, ticks: u64) {
        for _ in 0..ticks {
            self.tick();
        }
    }

    // --- Accessors ---------------------------------------------------

    pub fn class(&self) -> &A {
        &self.class
    }
    pub fn backend_name(&self) -> &'static str {
        self.backend.name()
    }
    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }
    pub fn num_actors(&self) -> u32 {
        self.states.len() as u32
    }
    pub fn states(&self) -> &[A::State] {
        &self.states
    }
    pub fn header(&self, actor: u32) -> &MailboxHeader {
        &self.headers[actor as usize]
    }
    pub fn headers(&self) -> &[MailboxHeader] {
        &self.headers
    }
    pub fn journal(&self) -> &[JournalRecord] {
        &self.journal
    }
    /// Total messages processed across all ticks (the §4.2 oracle).
    pub fn processed_total(&self) -> u64 {
        self.processed_total
    }
    /// Total messages dropped on overflow, all causes, all ticks.
    pub fn dropped_total(&self) -> u64 {
        self.dropped_total
    }
    /// Host-injected messages ever attempted via [`Engine::inject`]
    /// (admitted and dropped alike). Domain conservation oracles must
    /// account for injected value explicitly — see `inject`.
    pub fn injected_total(&self) -> u64 {
        self.injected_total
    }
    /// Total messages ever delivered (sum of header heads).
    pub fn delivered_total(&self) -> u64 {
        self.headers.iter().map(|h| h.head).sum()
    }
    /// Per-actor memory footprint, the spec's formula (§2.2):
    /// `size_of::<State>() + C * size_of::<Msg>() + size_of::<Header>()`.
    pub fn bytes_per_actor(&self) -> usize {
        std::mem::size_of::<A::State>()
            + C * std::mem::size_of::<A::Msg>()
            + std::mem::size_of::<MailboxHeader>()
    }
}
