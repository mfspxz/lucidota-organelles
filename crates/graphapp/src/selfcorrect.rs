//! Self-correcting inference graph — the WAVE2-7 spike domain.
//!
//! A minimal working demonstration of the WAK primitive from the
//! rediscovered-ideas paste (REDISCOVERED-IDEAS-PASTE-2026-11-29 §2):
//! every conclusion carries the conditions under which it stops being
//! valid; a correction to the evidence invalidates exactly the
//! dependent conclusions; only the affected region recomputes. The
//! original evidence is never modified in place by the machinery —
//! a correction is a new host-issued fact that supersedes it.
//!
//! # Semantics, stated precisely
//!
//! The graph is a DAG of actors in two kinds:
//!
//! * **Evidence nodes** hold an immutable observation value. Their
//!   value changes only when the host injects a [`ScMsg::Correct`]
//!   message — an explicit, external correction event. Evidence nodes
//!   never derive anything.
//! * **Conclusion nodes** hold a value *derived* from a fixed set of
//!   dependency nodes (evidence or other conclusions) by the pure
//!   integer function [`conclude`]. Each conclusion caches the last
//!   reported `(value, version)` of every dependency, and records
//!   `used`: the dependency *versions* its current value was computed
//!   from.
//!
//! **The invalidation condition of a conclusion is exactly this:**
//! the conclusion is valid iff, for every dependency slot, the
//! cached reported version equals the recorded `used` version. A
//! version is a *content version*: a node increments its version
//! **only when its value actually changes**. So a conclusion becomes
//! invalid precisely when some transitive input's value has changed
//! since it last computed — never merely because a neighbour
//! recomputed. Invalidation therefore propagates along dependency
//! edges one layer per tick (snapshot isolation), and *stops* at any
//! node whose recomputed value is identical to its previous value:
//! that node's version is unchanged, so its dependents' conditions
//! still hold and they never recompute.
//!
//! A conclusion recomputes at its commit phase iff every dependency
//! has reported at least once and its invalidation condition fails.
//! During the initial build this fires exactly once per conclusion
//! (its layer's tick); after a correction it fires only inside the
//! corrected evidence node's downstream cone, and only along paths
//! where values actually change.
//!
//! The acceptance property (tested): after a correction settles, the
//! value assignment equals the from-scratch full recompute — the
//! unique fixed point obtained by evaluating every conclusion once,
//! in layer order, over the corrected evidence ([`oracle_values`]).

use crate::backend::Backend;
use crate::engine::{ActorClass, Engine, Env, Outbox};
use crate::util::{mix, Rng};

/// Modulus of the conclusion function. Deliberately small: distinct
/// dependency assignments occasionally derive the *same* conclusion
/// value, which is what lets a correction's propagation halt early
/// (a recomputed-but-unchanged node invalidates nobody downstream).
pub const CONCLUDE_MOD: u64 = 1009;

/// Messages of the self-correcting graph domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScMsg {
    /// "My value is now `value`, at content version `version`."
    /// `slot` is the receiver-side cache position of the sender —
    /// topology data the sender's class precomputed, so receivers
    /// never search.
    Update { value: i64, version: u64, slot: u16 },
    /// Host-issued correction of an evidence node: supersede the
    /// current observation with `new_value`. Ignored by conclusion
    /// nodes and ignored if it does not change the value.
    Correct { new_value: i64 },
}

/// The conclusion function: a pure, order-sensitive integer fold over
/// dependency values. Versions are *not* inputs — a conclusion is a
/// function of what its dependencies say, not of how often they have
/// changed their minds.
pub fn conclude(cache: &[Option<(i64, u64)>]) -> i64 {
    let mut acc: u64 = 0x243F_6A88_85A3_08D3;
    for (i, slot) in cache.iter().enumerate() {
        let (v, _) = slot.expect("conclude called only when every slot has reported");
        acc = mix(
            acc,
            (v as u64) ^ (i as u64).wrapping_mul(0x2545_F491_4F6C_DD1D),
        );
    }
    (acc % CONCLUDE_MOD) as i64
}

/// Static topology of one self-correcting graph. Topology is class
/// data, never actor state — the same split the substrate uses for
/// PageRank's CSR.
#[derive(Clone, Debug)]
pub struct ScGraph {
    pub n: u32,
    pub is_evidence: Vec<bool>,
    /// Initial observation value of each evidence node (unused for
    /// conclusions).
    pub evidence_value: Vec<i64>,
    /// Topological depth: evidence is layer 0; a conclusion's layer
    /// is strictly greater than every dependency's layer.
    pub layer: Vec<u32>,
    /// Per node: dependency ids, in conclusion-function order.
    pub deps: Vec<Vec<u32>>,
    /// Per node: `(dependent, slot in that dependent's cache)` —
    /// derived from `deps` by [`ScGraph::finalize`].
    pub dependents: Vec<Vec<(u32, u16)>>,
}

impl ScGraph {
    /// (Re)build the reverse index from `deps`. Call after setting
    /// `deps` by hand; the scenario builder calls it for you.
    pub fn finalize(&mut self) {
        let mut dependents: Vec<Vec<(u32, u16)>> = vec![Vec::new(); self.n as usize];
        for (node, ds) in self.deps.iter().enumerate() {
            for (slot, &d) in ds.iter().enumerate() {
                dependents[d as usize].push((node as u32, slot as u16));
            }
        }
        self.dependents = dependents;
    }

    pub fn conclusion_count(&self) -> usize {
        self.is_evidence.iter().filter(|&&e| !e).count()
    }

    /// All nodes reachable from `src` along dependent edges,
    /// including `src` itself.
    pub fn downstream_cone(&self, src: u32) -> Vec<bool> {
        let mut in_cone = vec![false; self.n as usize];
        let mut stack = vec![src];
        in_cone[src as usize] = true;
        while let Some(x) = stack.pop() {
            for &(dep, _) in &self.dependents[x as usize] {
                if !in_cone[dep as usize] {
                    in_cone[dep as usize] = true;
                    stack.push(dep);
                }
            }
        }
        in_cone
    }

    pub fn cone_conclusion_count(&self, src: u32) -> usize {
        let cone = self.downstream_cone(src);
        (0..self.n as usize)
            .filter(|&i| cone[i] && !self.is_evidence[i])
            .count()
    }
}

/// Per-actor state of the self-correcting graph.
#[derive(Clone, Debug)]
pub struct ScState {
    /// Current value: the observation (evidence) or the derived
    /// conclusion.
    pub value: i64,
    /// Content version: increments *only* when `value` changes.
    pub version: u64,
    /// Last reported `(value, version)` per dependency slot;
    /// `None` until that dependency has first announced itself.
    pub cache: Vec<Option<(i64, u64)>>,
    /// The dependency versions `value` was computed from — the
    /// recorded half of the invalidation condition. `u64::MAX`
    /// marks "never computed from this slot".
    pub used: Vec<u64>,
    /// Whether the node has ever computed (conclusions) — evidence
    /// nodes are born computed.
    pub computed: bool,
    /// Whether the node has announced its value to its dependents.
    pub announced: bool,
    /// Number of times this node has (re)computed its conclusion.
    /// The measurement counter of the spike; evidence stays 0.
    pub recomputes: u64,
}

/// The actor class: one handler serving evidence and conclusion
/// actors alike, discriminated by the topology it holds.
pub struct SelfCorrect {
    graph: ScGraph,
}

impl SelfCorrect {
    pub fn new(graph: ScGraph) -> Self {
        SelfCorrect { graph }
    }

    pub fn graph(&self) -> &ScGraph {
        &self.graph
    }

    /// The state `Engine::new` should start actor `id` with.
    pub fn initial_state(graph: &ScGraph, id: u32) -> ScState {
        let i = id as usize;
        if graph.is_evidence[i] {
            ScState {
                value: graph.evidence_value[i],
                version: 0,
                cache: Vec::new(),
                used: Vec::new(),
                computed: true,
                announced: true,
                recomputes: 0,
            }
        } else {
            let k = graph.deps[i].len();
            ScState {
                value: 0,
                version: 0,
                cache: vec![None; k],
                used: vec![u64::MAX; k],
                computed: false,
                announced: false,
                recomputes: 0,
            }
        }
    }

    /// Emit this node's current `(value, version)` to every
    /// dependent, each tagged with the receiver-side cache slot.
    fn announce(&self, id: u32, state: &ScState, out: &mut Outbox<ScMsg>) {
        for &(dep, slot) in &self.graph.dependents[id as usize] {
            out.emit(
                dep,
                ScMsg::Update {
                    value: state.value,
                    version: state.version,
                    slot,
                },
            );
        }
    }

    /// The invalidation condition, as a checkable predicate: the
    /// conclusion is stale iff it has never computed, or some
    /// dependency's reported version differs from the version the
    /// current value was computed from.
    fn is_stale(state: &ScState) -> bool {
        !state.computed
            || state
                .cache
                .iter()
                .zip(state.used.iter())
                .any(|(c, u)| c.map(|(_, v)| v) != Some(*u))
    }
}

impl ActorClass for SelfCorrect {
    type State = ScState;
    type Msg = ScMsg;

    fn on_init(&self, id: u32, state: &mut ScState, _env: &Env, out: &mut Outbox<ScMsg>) {
        // Evidence announces its observation at construction, so
        // layer-1 conclusions can compute in tick 1. Conclusions
        // announce nothing until they have computed once.
        if self.graph.is_evidence[id as usize] {
            self.announce(id, state, out);
        }
    }

    fn on_message(
        &self,
        id: u32,
        state: &mut ScState,
        msg: ScMsg,
        _env: &Env,
        out: &mut Outbox<ScMsg>,
    ) {
        match msg {
            ScMsg::Update {
                value,
                version,
                slot,
            } => {
                let s = slot as usize;
                if s < state.cache.len() {
                    state.cache[s] = Some((value, version));
                }
            }
            ScMsg::Correct { new_value } => {
                // A correction supersedes the observation. It is an
                // event, not an edit: the node adopts the new value,
                // bumps its content version, and announces — its
                // dependents' invalidation conditions do the rest.
                if self.graph.is_evidence[id as usize] && new_value != state.value {
                    state.value = new_value;
                    state.version += 1;
                    self.announce(id, state, out);
                }
            }
        }
    }

    fn on_commit(&self, id: u32, state: &mut ScState, _env: &Env, out: &mut Outbox<ScMsg>) {
        if self.graph.is_evidence[id as usize] {
            return; // evidence never derives
        }
        // Not ready until every dependency has reported at least
        // once — a conclusion never computes over a partial basis.
        if state.cache.iter().any(|c| c.is_none()) {
            return;
        }
        if !Self::is_stale(state) {
            return; // invalidation condition holds: still valid
        }
        let new_value = conclude(&state.cache);
        state.used = state
            .cache
            .iter()
            .map(|c| c.expect("checked above").1)
            .collect();
        state.computed = true;
        state.recomputes += 1;
        if !state.announced || new_value != state.value {
            // Announce on first computation (dependents are waiting
            // for a first report) and on every value change. A
            // recompute that reproduces the same value announces
            // nothing and bumps no version: downstream conclusions
            // remain valid, and the correction wave halts here.
            if state.announced {
                state.version += 1;
            }
            state.value = new_value;
            state.announced = true;
            self.announce(id, state, out);
        }
    }

    fn state_fold(&self, state: &ScState) -> u64 {
        // Every field of ScState is folded (hardening P1, extended to
        // this class): value, version, the full dependency cache, the
        // used-version vector, computed, announced, recomputes. The
        // cache/used vectors are the invalidation condition's recorded
        // half — a journal that did not commit to them could not
        // distinguish states whose future recompute behaviour differs.
        let mut acc = mix(state.value as u64, state.version);
        for c in &state.cache {
            acc = mix(
                acc,
                match c {
                    None => u64::MAX,
                    Some((v, ver)) => mix(*v as u64, *ver),
                },
            );
        }
        for u in &state.used {
            acc = mix(acc, *u);
        }
        acc = mix(acc, state.computed as u64);
        acc = mix(acc, state.announced as u64);
        mix(acc, state.recomputes)
    }
}

// ---------------------------------------------------------------------
// Seeded layered scenario + oracle + measurement driver
// ---------------------------------------------------------------------

pub const SCENARIO_SEED: u64 = 2501;
pub const EVIDENCE_NODES: u32 = 200;
pub const LAYERS: u32 = 8;
pub const PER_LAYER: u32 = 160;
pub const DEPS_PER_NODE: usize = 3;
/// The correction applied by the measurement scenario: the target
/// evidence node's value increases by this much (never a no-op).
pub const CORRECTION_DELTA: i64 = 7;

fn pick(rng: &mut Rng, lo: u32, hi: u32, chosen: &[u32]) -> u32 {
    loop {
        let c = lo + (rng.next_u64() % u64::from(hi - lo)) as u32;
        if !chosen.contains(&c) {
            return c;
        }
    }
}

/// Build the seeded layered graph: 200 evidence nodes, then
/// `LAYERS` layers of `PER_LAYER` conclusions each (1,280
/// conclusions, 1,480 actors). Every conclusion has exactly
/// `DEPS_PER_NODE` distinct dependencies: one from the previous
/// layer, one from the previous two layers (or evidence, in layer
/// 1), and one from any earlier layer including evidence — so cones
/// overlap and skip connections exist. Node ids increase with
/// layer, hence id order is a topological order.
pub fn build_scenario(seed: u64) -> ScGraph {
    let mut rng = Rng::new(seed);
    let n = EVIDENCE_NODES + LAYERS * PER_LAYER;
    let mut is_evidence = vec![false; n as usize];
    let mut evidence_value = vec![0i64; n as usize];
    let mut layer = vec![0u32; n as usize];
    let mut deps: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
    for i in 0..EVIDENCE_NODES as usize {
        is_evidence[i] = true;
        evidence_value[i] = (rng.next_u64() % 10_000) as i64;
    }
    let layer_start = |l: u32| -> u32 {
        if l == 0 {
            0
        } else {
            EVIDENCE_NODES + (l - 1) * PER_LAYER
        }
    };
    let layer_end = |l: u32| -> u32 {
        if l == 0 {
            EVIDENCE_NODES
        } else {
            EVIDENCE_NODES + l * PER_LAYER
        }
    };
    for l in 1..=LAYERS {
        for j in 0..PER_LAYER {
            let id = layer_start(l) + j;
            layer[id as usize] = l;
            let mut chosen: Vec<u32> = Vec::with_capacity(DEPS_PER_NODE);
            chosen.push(pick(
                &mut rng,
                layer_start(l - 1),
                layer_end(l - 1),
                &chosen,
            ));
            if l >= 2 {
                chosen.push(pick(
                    &mut rng,
                    layer_start(l - 2),
                    layer_end(l - 1),
                    &chosen,
                ));
            } else {
                chosen.push(pick(&mut rng, 0, EVIDENCE_NODES, &chosen));
            }
            chosen.push(pick(&mut rng, 0, layer_start(l), &chosen));
            deps[id as usize] = chosen;
        }
    }
    let mut g = ScGraph {
        n,
        is_evidence,
        evidence_value,
        layer,
        deps,
        dependents: Vec::new(),
    };
    g.finalize();
    g
}

/// The evidence node whose downstream cone (in conclusions) is the
/// median over all evidence nodes — the representative correction
/// target: neither a leaf observation nobody reads nor the hub
/// everything reads.
pub fn median_cone_evidence(g: &ScGraph) -> (u32, usize) {
    let mut sizes: Vec<(usize, u32)> = (0..EVIDENCE_NODES)
        .map(|e| (g.cone_conclusion_count(e), e))
        .collect();
    sizes.sort();
    let (count, node) = sizes[sizes.len() / 2];
    (node, count)
}

/// The from-scratch full recompute, computed *outside* the engine
/// by a plain sequential evaluation in layer order over the given
/// evidence overrides. This is the acceptance oracle: the engine's
/// incremental post-correction state must equal it exactly.
pub fn oracle_values(g: &ScGraph, overrides: &[(u32, i64)]) -> Vec<i64> {
    let mut vals = vec![0i64; g.n as usize];
    let mut order: Vec<u32> = (0..g.n).collect();
    order.sort_by_key(|&i| (g.layer[i as usize], i));
    for &i in &order {
        let i = i as usize;
        if g.is_evidence[i] {
            vals[i] = overrides
                .iter()
                .find(|&&(id, _)| id as usize == i)
                .map(|&(_, v)| v)
                .unwrap_or(g.evidence_value[i]);
        } else {
            let cache: Vec<Option<(i64, u64)>> = g.deps[i]
                .iter()
                .map(|&d| Some((vals[d as usize], 0)))
                .collect();
            vals[i] = conclude(&cache);
        }
    }
    vals
}

/// Tick the engine until a full tick processes zero messages — the
/// fixed point: no cache changed, so no conclusion is stale, so
/// nothing further can happen. Returns ticks run.
pub fn run_until_quiet<B: Backend, const C: usize>(
    eng: &mut Engine<SelfCorrect, B, C>,
    max_ticks: u64,
) -> u64 {
    let mut ran = 0;
    while ran < max_ticks {
        eng.tick();
        ran += 1;
        if eng.journal().last().map(|r| r.processed) == Some(0) {
            break;
        }
    }
    ran
}

/// Measurements of one full correction scenario (build → quiesce →
/// one evidence correction → quiesce), from one engine run.
pub struct CorrectionReport {
    pub target: u32,
    pub old_value: i64,
    pub new_value: i64,
    /// Conclusions in the target's downstream cone.
    pub cone_conclusions: usize,
    pub total_conclusions: usize,
    /// Distinct conclusion nodes that recomputed during the
    /// correction phase.
    pub recomputed_nodes: usize,
    /// Total recompute events during the correction phase.
    pub recompute_events: u64,
    /// Recompute events during the initial build (expected to equal
    /// `total_conclusions`: each conclusion computes exactly once).
    pub build_recompute_events: u64,
    /// Recomputes during the correction phase by nodes *outside*
    /// the target's cone (expected 0 — the sharp locality claim).
    pub outside_cone_recomputed: usize,
    pub build_ticks: u64,
    pub settle_ticks: u64,
    pub dropped: u64,
    /// Nodes whose post-correction value differs from the oracle.
    pub oracle_mismatches: usize,
    pub final_values: Vec<i64>,
    pub journal_digests: Vec<[u8; 32]>,
}

/// Run the whole scenario on the given backend and measure it.
/// Mailbox capacity 16: a conclusion can receive at most
/// `DEPS_PER_NODE` updates per tick, an evidence node one
/// correction — drops are impossible by construction and asserted
/// via `dropped` in the report.
pub fn run_correction_scenario<B: Backend>(backend: B, seed: u64) -> CorrectionReport {
    let graph = build_scenario(seed);
    let n = graph.n;
    let total_conclusions = graph.conclusion_count();
    let (target, cone_conclusions) = median_cone_evidence(&graph);
    let cone = graph.downstream_cone(target);

    let closure_graph = graph.clone();
    let mut eng =
        Engine::<SelfCorrect, B, 16>::new(SelfCorrect::new(graph.clone()), backend, n, move |id| {
            SelfCorrect::initial_state(&closure_graph, id)
        });

    // Phase 1: build to the fixed point.
    let build_ticks = run_until_quiet(&mut eng, 10_000);
    let counters_before: Vec<u64> = eng.states().iter().map(|s| s.recomputes).collect();
    let build_recompute_events: u64 = counters_before.iter().sum();
    let old_value = eng.states()[target as usize].value;

    // Phase 2: one evidence correction, then settle again.
    let new_value = old_value + CORRECTION_DELTA;
    let delivered = eng.inject(target, ScMsg::Correct { new_value });
    assert!(
        delivered,
        "correction must not drop: evidence mailbox is empty at quiescence"
    );
    let settle_ticks = run_until_quiet(&mut eng, 10_000);

    // Measurements.
    let mut recomputed_nodes = 0usize;
    let mut recompute_events = 0u64;
    let mut outside_cone_recomputed = 0usize;
    for i in 0..n as usize {
        let delta = eng.states()[i].recomputes - counters_before[i];
        if delta > 0 {
            recompute_events += delta;
            if !graph.is_evidence[i] {
                recomputed_nodes += 1;
                if !cone[i] {
                    outside_cone_recomputed += 1;
                }
            }
        }
    }
    let oracle = oracle_values(&graph, &[(target, new_value)]);
    let final_values: Vec<i64> = eng.states().iter().map(|s| s.value).collect();
    let oracle_mismatches = final_values
        .iter()
        .zip(oracle.iter())
        .filter(|(a, b)| a != b)
        .count();

    CorrectionReport {
        target,
        old_value,
        new_value,
        cone_conclusions,
        total_conclusions,
        recomputed_nodes,
        recompute_events,
        build_recompute_events,
        outside_cone_recomputed,
        build_ticks,
        settle_ticks,
        dropped: eng.dropped_total(),
        oracle_mismatches,
        final_values,
        journal_digests: eng.journal().iter().map(|r| r.digest).collect(),
    }
}
