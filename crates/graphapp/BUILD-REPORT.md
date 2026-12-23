# graphapp — Build Report

**What this is:** our own implementation of the RustGraph "graph as app"
dataflow substrate, built from the reconstruction spec
(`~/workspace/kernel-bench/RUSTGRAPH-RE.md`) — a CPU-first, std-only Rust
crate (~1,420 lines of source, 435 lines of tests at build time,
2026-11-29; **zero external dependencies**). Counts restamped at the
deslop audit, 2026-11-29: the crate is now 4,075 lines of source and
2,296 lines of tests (45 test functions) — merge.rs and the hardening
tests landed after this report was written. This build is the **reference implementation**: every
future backend (CUDA included) is verified differentially against it.

**Epistemic status of the original's numbers:** RustGraph's published
performance figures (5.5 Gmsg/s and friends) remain **UNVERIFIED** — they
come from proprietary code and single-pass PoC kernels (spec §11/§14).
Nothing in this report cites them as targets met or missed. The
deliverable is an implementation of the spec's stated semantics,
checked against the fixtures in §2, measured on this box.

**Status (at build time): all 12 tests pass; bench runs clean; journal digests identical
across backends, thread counts, and repeated runs.**

---

## 1. Architecture — the nine components

### 1.1 Graph representation

There is deliberately **no substrate-level edge store**. A "graph" in
this architecture is three things, each with a fixed layout:

* **Nodes = actors**, addressed by bare `u32` index (the spec's routing
  unit, §2.1 — no name service, no discovery). Actor *i*'s state sits at
  `states[i]` in one flat `Vec<State>` — the spec's AoS layout (§3.1):
  one actor's state is one contiguous record, touched only by its owner.
* **Per-actor substrate record** = state struct + 64 B header + ring
  mailbox of `C × |M|` bytes. Footprint formula (§2.2, reproduced
  exactly): `size_of::<State>() + C × size_of::<Msg>() + 64`.
* **Edges exist in two forms only.** (a) *Message flow* — transient,
  materialised as mailbox slots. (b) *Class-held topology* — where a
  domain needs a static graph (PageRank), the handler owns it in CSR:
  `offsets: (n+1) × u32` + `targets: E × u32` = **4 B/edge + 4 B/node**,
  targets in input order per source. Topology is handler data, never
  actor state — the same split the paper makes (its PageRank state is
  the 12 B triple and nothing else).

Addressing is index arithmetic throughout; there is no pointer graph
anywhere in the substrate, which is what makes the in-process range
chunking of §1.5 straightforward. Cross-process/GPU partitioning is
not built (§4.8).

### 1.2 Tick engine

One fixed loop, owned by `Engine::tick`, identical for every domain and
every backend:

1. **Drain + Process + Commit** per actor (executed via the backend,
   §1.8): Drain snapshots the actor's mailbox head; Process runs
   `on_message` over exactly the snapshotted prefix; Commit runs
   `on_commit`, advances the actor's HLC, publishes header counters.
2. **Emit flush**: all staged outboxes are delivered, in canonical
   sender-index order (§1.3).
3. **Journal append**: the leader (the engine thread) folds the state
   digests and appends one hash-chained record (§1.4).

The original's two grid barriers (§4.2) map to two points here: the
phase join (scoped threads rendezvous) and the delivery/journal
boundary. **Snapshot isolation** is the load-bearing invariant: a
message emitted in tick *t* is claimed into a mailbox slot only after
every actor's Drain snapshot for *t* exists, so it is processed in tick
*t+1*, never *t*. This is what makes "one tick ≡ one PageRank power
iteration" an identity rather than an approximation.

### 1.3 Message passing

* **Buffering:** per-actor ring mailbox, capacity `C` (power of two,
  a const generic), slot index `cursor & mask`. A slot is occupied from
  delivery until its owner drains it; claimed slots are never
  overwritten.
* **Ordering:** FIFO per mailbox. Because delivery is a single
  canonical flush — senders in actor-index order, each sender's
  messages in emission order — the claim order (and therefore the
  processing order, and therefore every float accumulation order) is a
  pure function of the inputs. This replaces the original's
  nondeterministic `atomicAdd` claim order (§4.2/§9 of the spec accept
  non-reproducibility there); determinism is *our* correctness
  property, so the refinement is deliberate and recorded in §3.
* **Delivery semantics:** exactly-once processing within a completed
  tick; at-most-once across overflow or a torn tick. Emissions during
  Process are staged in a per-actor outbox and flushed in the Emit
  step — never handed off mid-phase.
* **Overflow (spec §5, the flagged "ours" choice):** if
  `head − tail ≥ C` at delivery, the message is **dropped and counted**
  — on the destination's header (`dropped_overflow`) and in the tick's
  journal record. Never overwrite an unread slot; never block (blocking
  inside a barrier-synchronised tick is a deadlock).
* **Host injection** uses the identical delivery path and accounting
  (the spec leaves the mechanism open, §5). It is a **host
  privilege**: an injected message is fabricated by the host, debited
  from no actor — for value-bearing classes it is a mint, and every
  injection is counted (`Engine::injected_total`) so domain
  conservation oracles account for injected value explicitly
  (hardening, WAVE2 red team §1.6/P4b).

### 1.4 Journal

One record per tick, appended by the single leader after the delivery
flush — the point where the tick becomes atomic.

* **Contents:** tick, HLC physical (= tick, §1.9), max HLC logical,
  processed count, dropped count, `state_fold` (a 64-bit rolling fold
  over every actor's post-tick state digest, combined in actor-index
  order — one mix per actor per tick, no bulk state hashing), and two
  SHA-256 digests.
* **Chaining:** `state_digest = SHA256(prev_state_digest ‖ state_fold ‖
  tick)`; `digest = SHA256(canonical record bytes ‖ prev_digest)` —
  the digest is the record's content address, and each record commits
  to its predecessor.
* **Re-execution check:** a run is re-executed from its inputs; the new journal must equal the original, digest for digest.
  That equality is the differential gate used by every test and by the
  bench.
* **Recovery / crash policy (spec §13, "ours"):** ticks are atomic
  only at the journal append. `verify_chain` returns the first bad
  index; the verified prefix is the only legal rollback point, and a
  torn tick must be declared, never silently continued.
* **Tamper bound — stated honestly (hardening, WAVE2 red team §1.3):**
  the chain is *unkeyed* SHA-256. `verify_chain` detects naive edits
  (any change that does not recompute the chain) and enforces the
  structural invariants of an engine journal — a genesis record at
  tick 0, then ticks strictly consecutive with `hlc_physical ==
  tick`. It does **not**, by itself, detect a recomputed mid-chain
  rewrite or a tail truncation. Completeness against those requires
  the run-level `JournalAnchor` (record count + head digests, pinned
  out-of-band by the caller, ORL1 ReceiptAnchor style) checked with
  `verify_against_anchor`. Earlier wording in this report and in
  `journal.rs` ("detects any tampering with a recorded field")
  overclaimed and is superseded by this bound. The journal also now
  opens with a genesis (tick-0) record carrying construction drops,
  and each record's `dropped` field is cumulative — the last record
  reproduces `dropped_total` exactly.
* **Durability — stated plainly:** in this build the journal is an
  in-memory append-only `Vec`. It is an audit/verification artifact,
  **not** a state-recovery log: actor state cannot be reconstructed
  from it, and no persistence (file, fsync) is implemented. That
  matches the evidence position of the original (recovery is UNKNOWN
  there, §6/§14) without pretending otherwise.

### 1.5 Scheduler

Static partitioning, no work stealing, no dynamic load balancing —
the same shape the spec infers for the original (§11, variance
argument). The parallel backend splits the actor range into `workers`
contiguous chunks (CPU analogue of grid-stride, §3.3) and runs one
scoped thread per chunk. **Active-node selection: none.** Every actor
drains and commits every tick, even with an empty mailbox — semantics
first; a sparse-activation optimisation would have to prove it leaves
journal contents unchanged before it could be admitted, and it is not
in this build. Scheduling is the *only* thing a backend controls
(§1.8), so scheduling policy can evolve without touching semantics.

### 1.6 Mutation model

* **Within a run:** the graph topology is immutable; actor count is
  fixed at construction. The only mutations are actor state evolution
  (owner-only) and message flow. Dynamic spawn/kill/migration is not
  implemented — the spec notes no original artifact exercises it
  either (§14.13); changing the graph means building a new `Engine`.
* **Conflict resolution: by construction.** Each actor's state is
  written by exactly one phase call per tick (its own); mailbox slots
  and head counters are written only by the single delivery flush, in
  canonical order; headers' consumer fields only by the owner. There
  are no shared mutable locations on the semantic path, hence nothing
  to arbitrate and no lock anywhere in the crate.
* **Domain-level conflicts** (e.g. an overdraft) are not engine events:
  handlers raise flags in their own state, per the Audit class pattern
  (§13 of the spec) — the Ledger's `violation` flag is the worked
  example.

### 1.7 Memory management

* **Allocation:** everything structural is allocated once at
  `Engine::new` — states, mailboxes (`N × C` slots), headers, HLCs.
  Steady-state ticking allocates nothing per message: outboxes are
  drained (capacity retained), and the delivery scratch buffer is
  reused across ticks.
* **Bounded consumption:** total memory is
  `N × bytes_per_actor + |topology| + O(journal)`, fixed at
  construction except for the journal (one ~136 B record per tick)
  and outbox high-water marks. There is no allocator traffic on the
  hot path to bound later; the bound is structural.
* **Locality:** AoS state (owner touches one contiguous record),
  actor-major mailbox layout (an actor's slots are contiguous),
  contiguous scheduler partitions (a worker's actors are a single
  slice range).

### 1.8 Backend interface

The seam is one trait:

```rust
pub trait Backend {
    fn name(&self) -> &'static str;
    fn run_phase<A: ActorClass, const C: usize>(&self, work: PhaseWork<'_, A, C>) -> u64;
}
```

`PhaseWork` is six disjoint mutable slices (states, mailboxes,
headers, outboxes, HLCs + the shared class). A backend may split and
schedule them; it may not interpret them. The per-actor semantics —
Drain snapshot, hook order, HLC updates, counter publication — live in
exactly one function, `backend::process_range`, which both shipped
backends call. Tick sequencing, delivery order, and the journal live
in `Engine`, above the seam. **Identical observable semantics across
backends is therefore a structural property, and the differential
tests are its proof harness:**

* `SequentialBackend` (backend #0) — single-threaded; the
  differential reference.
* `ParallelBackend` (backend #1) — scoped threads over contiguous
  partitions.

A CUDA backend enters as backend #2 implementing the same trait: it
must reproduce `process_range`'s per-actor effects (its kernel is the
spec's `tick_loop`), while delivery and journal stay host-side in the
engine. The harness it must pass already exists: the tests in §2 run
unchanged against any `Backend`, plus the bench's three-way journal
equality at 100k actors.

### 1.9 Verification

* **Differential tests across backends** (the doctrine gate):
  sequential vs parallel at 1/2/4 workers must produce *identical
  journal record sequences* — run on the Ledger domain in tests, and
  on PageRank at 100k actors in the bench.
* **Known-answer tests:** PageRank vs an independent in-test f64 power
  iteration on the karate club and the 11-node web; karate top-2 =
  nodes 33, 0.
* **Property tests:** the processed oracle (processed ≡ delivered at
  quiescence, §4.2 of the spec), ledger conservation (exact, integer),
  no-same-tick delivery, overflow drop+count, journal tamper evidence
  at the exact tampered index, SHA-256 against FIPS vectors, HLC
  monotonicity/dominance.
* **HLC (spec §8):** full `(physical, logical, node)` struct with the
  standard tick/update rules. Under the barrier, the engine drives
  physical from the tick index — the spec's synchrony collapse — and
  receipts apply the receive rule with the collapsed `(tick−1)` stamp;
  at tick granularity this is observationally equivalent to carrying
  stamps on messages. The Ledger class additionally carries an
  explicit `hlc: u32` (emission tick) on its messages, as the paper's
  Transfer does.

---

## 2. Test results (systemd run, quoted)

All cargo steps ran under a systemd unit (this box's agent-ancestry
exec fault makes freshly built binaries un-runnable from an agent
shell). `cargo build --release` clean, `TEST_RC=0`:

```text
running 3 tests
test hlc::tests::tick_is_monotone ... ok
test hlc::tests::update_dominates_both_parents ... ok
test sha256::tests::fips_vectors ... ok
test result: ok. 3 passed; 0 failed

running 9 tests
test counter_token_circulates_the_ring ... ok
test footprint_formula_and_header_layout ... ok
test journal_chain_verifies_and_tamper_is_detected ... ok
test no_same_tick_delivery ... ok
test overflow_drops_and_counts_never_overwrites ... ok
test wiki11_pagerank_matches_reference ... ok
test determinism_across_backends_and_thread_counts ... ok
test karate_pagerank_matches_reference_and_top2 ... ok
test ledger_conservation_over_seeded_run ... ok
test result: ok. 9 passed; 0 failed
```

Notes on specific gates:

* **Karate:** fixture is the canonical NetworkX adjacency matrix,
  extracted mechanically from NetworkX source and checked (34×34,
  exactly 78 undirected edges). After 100 ticks the engine's f32 ranks
  match the independent f64 reference iteration to < 1e-4 at every
  node; top-1 = 33, top-2 = 0; every tick's journal records exactly
  156 processed (one contribution per directed edge), zero drops.
* **Ledger conservation:** 64 accounts × 120 seeded ticks on 4
  workers, then drained: `processed_total == delivered_total`,
  Σ balances == 64 × 10,000 exactly, zero violations, zero drops,
  > 4,000 transfers moved.
* **Journal tamper:** mutating record 4's `processed` fails
  verification at exactly index 4; a state-fold tamper at index 7;
  a record swap breaks linkage; the 4-record prefix still verifies
  (the rollback point).

## 3. Bench — honest CPU numbers for this box

`graphapp-bench`: PageRank, deterministic synthetic graph (seed 2501),
100,000 actors × out-degree 10 = 1,000,000 directed edges, mailbox
C=64, 3 warmup + 50 measured ticks per config:

```text
graph: actors=100000 directed_edges=1000000 (synthetic, seed 2501)
sequential             backend=sequential   ticks=50 elapsed=10.792s ticks/s=4.6  msgs/s=4632887  bytes/actor=332 dropped=0 final_digest=06596d6506888c59
parallel workers=1     backend=parallel-cpu ticks=50 elapsed=8.400s  ticks/s=6.0  msgs/s=5952432  bytes/actor=332 dropped=0 final_digest=06596d6506888c59
parallel workers=4     backend=parallel-cpu ticks=50 elapsed=6.102s  ticks/s=8.2  msgs/s=8194640  bytes/actor=332 dropped=0 final_digest=06596d6506888c59
differential: journal hash sequences identical across sequential / parallel-1 / parallel-4 at 100000 actors (53 ticks compared)
```

**Variance caveat (measured, not decorative):** this VM has 1.5
shared CPUs with noisy neighbours. A previous run of the identical
semantics measured sequential 10.7 ticks/s and parallel-4 3.3 ticks/s
— the *ordering* of backends flipped between runs while the journal
digests stayed bit-identical (`06596d65…` in both runs, all configs).
Treat ticks/s here as ±2× run-to-run; the stable, checkable outputs
are the digest equality and zero drops. No comparison with the
original's H100 figures is made or implied (UNVERIFIED, see header).

**Bytes/actor (measured via `bytes_per_actor()`, C=64 unless noted):**

| Class | State | Msg | Footprint |
|---|---|---|---|
| PageRank | 12 B | 4 B | **332 B** (C=64); **140 B at C=16** — the paper's own instantiation (§2.2) reproduced exactly |
| Ledger | 40 B | 24 B | **1,640 B** |
| Counter | 32 B | 4 B | **352 B** |

## 4. Deviations from the RE spec

Every place this build differs from the spec, with the reason. Items
the spec itself flags as "ours" (overflow, journal format, crash
policy) are implemented as flagged; the rest are new.

1. **Journal record format** — the build brief mandates a SHA-256
   hash chain; the spec's §6 sketch used 64 B records with u64
   digests. Ours: ~136 B records, SHA-256 digests (implemented
   in-crate, FIPS-verified — zero dependency cost; swapping in the
   `blake3` crate later touches only `journal.rs`). Matches the
   spec's stated properties: per-tick, single-writer,
   content-addressed, cheap.
2. **Delivery order canonicalised** — sender-index order instead of
   atomic-claim order (§1.3). Required by our determinism property;
   the spec's design accepts non-reproducible float sums, ours must
   not.
3. **Emit is one post-phase flush** for both Process-staged and
   Commit emissions, rather than a per-actor Emit step before Commit.
   Unobservable under snapshot isolation: no delivery can be seen
   before the next tick either way.
4. **HLC receive stamps collapsed** to `(tick−1, ·, ·)` — generic
   messages carry no stamp field in our API; §8's barrier argument
   makes this equivalent at tick granularity. The full HLC struct and
   rules are implemented and unit-tested, so a stamped-message
   variant is an API change, not a redesign.
5. **Ledger message/state sizes** — `Transfer` is 24 B with an
   `i64` amount (paper: 16 B, f32 amount inferred) and `AccountState`
   is 40 B (paper: 32 B with field widths UNKNOWN). Reason: exact
   integer conservation. The Account/Audit *shape* (fields, invariant,
   flag-not-fault) is preserved.
6. **Hook signature addition** — hooks receive an `Env` carrying the
   tick index. Additive; the spec's three-hook surface is otherwise
   exact.
7. **Host query path / mapped mirror** — not applicable to the CPU
   reference: state is host-resident by construction (the state array
   *is* the mirror; a read is a slice read). The spec's 50 ns vs
   6.9 µs path distinction (§7) is a GPU-residency artifact.
8. **Multi-GPU partitioning and exchange buffers** — not built
   (spec blueprint phase 2). The backend seam is where they attach;
   partitioning inside one process is the scheduler's static chunking.
9. **Journal durability** — in-memory only (§1.4). No file
   persistence is claimed.

## 5. Organeyes comparison gate — OWED

Per the operator's gate, graph primitives must be compared against
the estate's own graph engines before implementation. Status:

* The designated capability capture (`~/workspace/polymath-factory/
  ROUND-ORGANEYES-1.md`) and census (`CENSUS.md`) **were not present**
  when the graph-representation work was reached; per instructions
  the substrate core proceeded and this comparison is recorded as
  **OWED**, not waived.
* What a location sweep did establish: Organeyes and Organeyes
  Oneshot exist as Rust code at
  `~/workspace/polymath-factory/work-r1/organeyes{,-oneshot}` (plus
  earlier waves under `~/workspace/full-send/waves/organeyes-*`).
  From their READMEs/contracts, Organeyes is a **deterministic
  organisation-mapping engine**: a persistent, queryable fact graph
  (nodes in four semantic layers — HUMAN / TECHNICAL / JURISDICTIONAL
  / MARKET — with sourced-fact provenance, analytics and a board
  model).
* **Preliminary fit assessment (to be confirmed against the capture
  when it lands):** Organeyes' graph is a *data* graph — nodes/edges
  as stored, provenanced facts, queried analytically. graphapp has no
  equivalent primitive to reuse or wrap: its only graph structures
  are (a) the actor topology, which is addressing, not data, and
  (b) the PageRank handler's CSR, a read-only fixture layout. The
  plausible composition runs the other direction — an Organeyes-style
  fact graph could be *hosted as an actor class* on this substrate —
  and no Organeyes machinery (ingest, store, query) overlaps the
  tick/mailbox/journal layer built here. If the capability capture
  contradicts this (e.g. Organeyes turns out to have a traversal or
  buffering engine with substrate semantics), the CSR fixture is the
  single seam where a wrap would land; it is 60 lines and behind the
  handler boundary.

## 6. Files

```text
graphapp/
  Cargo.toml            (zero dependencies)
  src/lib.rs            (doctrine + module map)
  src/sha256.rs         (in-crate SHA-256, FIPS-tested)
  src/hlc.rs            (HLC: tick/update rules, unit-tested)
  src/journal.rs        (record, chaining, verify_chain)
  src/engine.rs         (ActorClass, Engine, mailbox, delivery, tick)
  src/backend.rs        (Backend seam, process_range, 2 backends)
  src/classes.rs        (PageRank, Ledger, Counter)
  src/bin/bench.rs      (graphapp-bench)
  tests/spec_tests.rs   (9 acceptance tests)
  tests/fixtures/karate_matrix.txt  (NetworkX-canonical fixture)
  run/run.sh            (systemd build/test/bench runner)
```
