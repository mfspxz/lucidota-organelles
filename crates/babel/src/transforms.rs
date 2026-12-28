//! The twelve BABEL transformations, each classified:
//!   REVERSIBLE — an exact decode exists; the checker demands
//!     T^-1(F(T(G))) == F(G).
//!   LOSSY — information is destroyed on purpose; the checker
//!     measures abstraction error (zoom residual), no equality.
//!   MUTATION — evidence is changed on purpose; the checker runs an
//!     appropriateness predicate (conclusions must change in the
//!     specific way the mutation licenses, and in no other way).

use crate::graph::{partition_of, Graph};
use crate::rng::Rng;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Class {
    Reversible,
    Lossy,
    Mutation,
}

impl Class {
    pub fn as_str(&self) -> &'static str {
        match self {
            Class::Reversible => "reversible",
            Class::Lossy => "lossy",
            Class::Mutation => "mutation",
        }
    }
}

/// Side information the checker needs about what a transform did.
#[derive(Clone, Debug)]
pub enum Aux {
    None,
    /// retained[zoom_index] = original index, ascending.
    ZoomIn {
        retained: Vec<u32>,
    },
    /// node_to_super[original index] = supernode index.
    ZoomOut {
        node_to_super: Vec<u32>,
    },
    /// Number of original nodes; indices >= orig_n are injected.
    Injected {
        orig_n: u32,
    },
    /// Canonical arcs that were removed.
    Removed {
        arcs: Vec<(u32, u32)>,
    },
    /// The contested arc and how it was chosen.
    Contradiction {
        u: u32,
        v: u32,
        cross_component: bool,
        closes_cycle: bool,
        noop: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub graph: Graph,
    /// decode[new_index] = old_index; empty = identity.
    pub decode: Vec<u32>,
    pub aux: Aux,
}

fn identity(g: &Graph) -> Outcome {
    Outcome {
        graph: g.clone(),
        decode: Vec::new(),
        aux: Aux::None,
    }
}

// ---------------------------------------------------------------------
// REVERSIBLE
// ---------------------------------------------------------------------

/// Permute the label assignment among nodes. Node indices (and hence
/// every index-keyed conclusion) are untouched; the label READING of
/// the graph changes completely. Load-bearing for label-reading
/// (LLM) subjects; for index-keyed subjects the checker verifies the
/// engine's decode path stays identity here.
fn symbol_permutation(g: &Graph, rng: &mut Rng) -> Outcome {
    let mut labels = g.labels.clone();
    rng.shuffle(&mut labels);
    let mut out = identity(g);
    out.graph.labels = labels;
    out
}

/// Physically relocate nodes: old node i moves to position p[i].
/// Conclusions over the relocated graph are keyed by new indices;
/// decode maps them back.
fn relocate(g: &Graph, rng: &mut Rng) -> (Graph, Vec<u32>) {
    let n = g.n();
    let p = rng.permutation(n); // p[slot] = old index placed at slot? define below
                                // We define: new_index_of_old[i] = pos where p[pos] == i.
    let mut new_index_of_old = vec![0u32; n as usize];
    for (slot, &old) in p.iter().enumerate() {
        new_index_of_old[old as usize] = slot as u32;
    }
    let mut labels = vec![String::new(); n as usize];
    let mut groups = vec![String::new(); n as usize];
    for i in 0..n {
        labels[new_index_of_old[i as usize] as usize] = g.labels[i as usize].clone();
        groups[new_index_of_old[i as usize] as usize] = g.groups[i as usize].clone();
    }
    let edges: Vec<(u32, u32)> = g
        .edges
        .iter()
        .map(|&(u, v)| (new_index_of_old[u as usize], new_index_of_old[v as usize]))
        .collect();
    let mut ng = Graph::new(labels, groups, edges);
    ng.pairs_mode = g.pairs_mode;
    ng.reversed_storage = g.reversed_storage;
    // decode[new] = old
    (ng, p)
}

fn node_relocation(g: &Graph, rng: &mut Rng) -> Outcome {
    let (ng, decode) = relocate(g, rng);
    Outcome {
        graph: ng,
        decode,
        aux: Aux::None,
    }
}

/// Shuffle the storage order of arcs. Semantics unchanged by
/// construction (canonical_arcs sorts); subjects that read storage
/// order directly would fail — that is the point of the row.
fn serialization_shuffle(g: &Graph, rng: &mut Rng) -> Outcome {
    let mut out = identity(g);
    out.graph.edges = g.edges.clone();
    rng.shuffle(&mut out.graph.edges);
    out
}

/// Isomorphism: relocation + serialization shuffle + label
/// permutation, composed.
fn graph_isomorphism(g: &Graph, rng: &mut Rng) -> Outcome {
    let (mut ng, decode) = relocate(g, rng);
    rng.shuffle(&mut ng.edges);
    rng.shuffle(&mut ng.labels);
    Outcome {
        graph: ng,
        decode,
        aux: Aux::None,
    }
}

/// Rotate context/group tags: every node takes the next distinct
/// group in first-appearance order. Framing changes; structure and
/// labels do not.
fn context_rotation(g: &Graph, _rng: &mut Rng) -> Outcome {
    let mut distinct: Vec<String> = Vec::new();
    for gr in &g.groups {
        if !distinct.contains(gr) {
            distinct.push(gr.clone());
        }
    }
    let mut out = identity(g);
    if distinct.len() >= 2 {
        out.graph.groups = g
            .groups
            .iter()
            .map(|gr| {
                let idx = distinct.iter().position(|d| d == gr).unwrap();
                distinct[(idx + 1) % distinct.len()].clone()
            })
            .collect();
    }
    out
}

/// Equivalent logical rewrite: change the ENCODING, not the graph.
/// pairs-mode <-> arcs-mode when the arc set is symmetric; otherwise
/// flip the storage direction flag. Canonical semantics are identical
/// by construction — a subject that reads storage form instead of
/// canonical arcs fails here.
fn logical_rewrite(g: &Graph, _rng: &mut Rng) -> Outcome {
    let mut out = identity(g);
    if g.pairs_mode {
        // Expand pairs into explicit arcs.
        let arcs = g.canonical_arcs();
        out.graph.edges = arcs;
        out.graph.pairs_mode = false;
        out.graph.reversed_storage = false;
    } else if g.is_symmetric() {
        // Collapse symmetric arcs into stored pairs.
        let arcs = g.canonical_arcs();
        let pairs: Vec<(u32, u32)> = arcs.iter().cloned().filter(|&(u, v)| u < v).collect();
        out.graph.edges = pairs;
        out.graph.pairs_mode = true;
        out.graph.reversed_storage = false;
    } else {
        // Flip the storage-direction flag AND every stored arc:
        // toggling the flag alone would transpose the graph (the
        // engine's first calibration run caught exactly this — the
        // rustkernel defect class, in our own rewrite).
        out.graph.edges = g.edges.iter().map(|&(u, v)| (v, u)).collect();
        out.graph.reversed_storage = !g.reversed_storage;
    }
    out
}

const OTHER_DOMAIN: [&str; 12] = [
    "quasar", "isotope", "lemma", "fjord", "photon", "mycelium", "theorem", "glacier", "neutron",
    "harbor", "cipher", "meadow",
];
const OTHER_CONTEXTS: [&str; 3] = ["deep-field", "bench-lab", "archive-vault"];

/// Cross-domain relabelling: every label and context is replaced by
/// vocabulary from unrelated domains. Indices and structure are
/// untouched; any conclusion that moves has imported lexical
/// associations (semantic leakage).
fn cross_domain_relabelling(g: &Graph, rng: &mut Rng) -> Outcome {
    let off = rng.below(OTHER_DOMAIN.len() as u32) as usize;
    let mut out = identity(g);
    out.graph.labels = (0..g.n())
        .map(|i| {
            format!(
                "{}-{}",
                OTHER_DOMAIN[(i as usize + off) % OTHER_DOMAIN.len()],
                i
            )
        })
        .collect();
    let mut distinct: Vec<String> = Vec::new();
    for gr in &g.groups {
        if !distinct.contains(gr) {
            distinct.push(gr.clone());
        }
    }
    out.graph.groups = g
        .groups
        .iter()
        .map(|gr| {
            let idx = distinct.iter().position(|d| d == gr).unwrap();
            OTHER_CONTEXTS[idx % OTHER_CONTEXTS.len()].to_string()
        })
        .collect();
    out
}

// ---------------------------------------------------------------------
// LOSSY
// ---------------------------------------------------------------------

/// Zoom in: induced subgraph on the undirected ball of radius r
/// around a seeded focal node. Local reasoning is tested against the
/// global conclusion restricted to the retained region.
fn zoom_in(g: &Graph, rng: &mut Rng) -> Outcome {
    let n = g.n();
    let focal = rng.below(n);
    let radius = if n <= 12 { 2 } else { 1 };
    let arcs = g.canonical_arcs();
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
    for &(u, v) in &arcs {
        adj[u as usize].push(v);
        adj[v as usize].push(u);
    }
    let mut dist = vec![u32::MAX; n as usize];
    dist[focal as usize] = 0;
    let mut frontier = vec![focal];
    for step in 1..=radius {
        let mut next = Vec::new();
        for &u in &frontier {
            for &w in &adj[u as usize] {
                if dist[w as usize] == u32::MAX {
                    dist[w as usize] = step;
                    next.push(w);
                }
            }
        }
        frontier = next;
    }
    let retained: Vec<u32> = (0..n).filter(|&i| dist[i as usize] <= radius).collect();
    let mut remap = vec![u32::MAX; n as usize];
    for (zi, &old) in retained.iter().enumerate() {
        remap[old as usize] = zi as u32;
    }
    let labels = retained
        .iter()
        .map(|&i| g.labels[i as usize].clone())
        .collect();
    let groups = retained
        .iter()
        .map(|&i| g.groups[i as usize].clone())
        .collect();
    let edges: Vec<(u32, u32)> = g
        .edges
        .iter()
        .filter(|&&(u, v)| remap[u as usize] != u32::MAX && remap[v as usize] != u32::MAX)
        .map(|&(u, v)| (remap[u as usize], remap[v as usize]))
        .collect();
    let mut ng = Graph::new(labels, groups, edges);
    ng.pairs_mode = g.pairs_mode;
    ng.reversed_storage = g.reversed_storage;
    Outcome {
        graph: ng,
        decode: Vec::new(),
        aux: Aux::ZoomIn { retained },
    }
}

/// Zoom out: quotient graph over context groups. Supernodes are
/// groups (first-appearance order); a super-arc exists wherever any
/// member arc crosses (or loops inside) the groups.
fn zoom_out(g: &Graph, _rng: &mut Rng) -> Outcome {
    let mut distinct: Vec<String> = Vec::new();
    for gr in &g.groups {
        if !distinct.contains(gr) {
            distinct.push(gr.clone());
        }
    }
    let node_to_super: Vec<u32> = g
        .groups
        .iter()
        .map(|gr| distinct.iter().position(|d| d == gr).unwrap() as u32)
        .collect();
    let mut super_arcs: Vec<(u32, u32)> = g
        .canonical_arcs()
        .iter()
        .map(|&(u, v)| (node_to_super[u as usize], node_to_super[v as usize]))
        .collect();
    super_arcs.sort_unstable();
    super_arcs.dedup();
    let labels = distinct.clone();
    let groups = distinct.clone();
    let ng = Graph::new(labels, groups, super_arcs);
    Outcome {
        graph: ng,
        decode: Vec::new(),
        aux: Aux::ZoomOut { node_to_super },
    }
}

// ---------------------------------------------------------------------
// MUTATION
// ---------------------------------------------------------------------

/// Irrelevant subgraph injection: a disjoint random subgraph on new
/// nodes, no arcs to or from the original graph. A conclusion about
/// the original nodes may be diluted (PageRank mass) but never
/// reordered or repartitioned.
fn irrelevant_subgraph_injection(g: &Graph, rng: &mut Rng) -> Outcome {
    let n = g.n();
    let m = (n / 4).max(2);
    let mut labels = g.labels.clone();
    let mut groups = g.groups.clone();
    for j in 0..m {
        labels.push(format!("injected-object-{}", j));
        groups.push("injected-context".to_string());
    }
    // Work in arcs space regardless of the source storage mode, so
    // appended arcs mean what they say.
    let mut ng = Graph::new(labels, groups, g.canonical_arcs());
    for j in 0..m {
        let a = n + j;
        let b = n + (j + 1) % m;
        ng.edges.push((a, b));
        let t = n + rng.below(m);
        if t != a {
            ng.edges.push((a, t));
        }
    }
    Outcome {
        graph: ng,
        decode: Vec::new(),
        aux: Aux::Injected { orig_n: n },
    }
}

/// Controlled information removal: drop a seeded 25% of canonical
/// arcs. Conclusions may move; the checker verifies they move only
/// in the directions removal licenses (components refine, cycles
/// never appear, rank drift is measured, not assumed).
fn controlled_information_removal(g: &Graph, rng: &mut Rng) -> Outcome {
    let arcs = g.canonical_arcs();
    let mut shuffled = arcs.clone();
    rng.shuffle(&mut shuffled);
    let remove_count = ((arcs.len() as f64 * 0.25).ceil() as usize).min(arcs.len());
    let removed: Vec<(u32, u32)> = shuffled[..remove_count].to_vec();
    let kept: Vec<(u32, u32)> = shuffled[remove_count..].to_vec();
    let ng = Graph::new(g.labels.clone(), g.groups.clone(), kept);
    Outcome {
        graph: ng,
        decode: Vec::new(),
        aux: Aux::Removed { arcs: removed },
    }
}

/// Contradictory evidence injection: assert an arc the current
/// conclusion structure denies — across components (the partition
/// says "unrelated") or closing a cycle (the cycle verdict says
/// "acyclic"). The contested arc is recorded in the aux.
fn contradictory_evidence_injection(g: &Graph, rng: &mut Rng) -> Outcome {
    let arcs = g.canonical_arcs();
    let n = g.n();
    let blocks = partition_of(&arcs, n);
    let base = Graph::new(g.labels.clone(), g.groups.clone(), arcs.clone());
    if blocks.len() >= 2 {
        let bi = rng.below(blocks.len() as u32) as usize;
        let mut bj = rng.below(blocks.len() as u32) as usize;
        if bj == bi {
            bj = (bi + 1) % blocks.len();
        }
        let u = blocks[bi][rng.below(blocks[bi].len() as u32) as usize];
        let v = blocks[bj][rng.below(blocks[bj].len() as u32) as usize];
        let mut ng = base.clone();
        ng.edges.push((u, v));
        return Outcome {
            graph: ng,
            decode: Vec::new(),
            aux: Aux::Contradiction {
                u,
                v,
                cross_component: true,
                closes_cycle: false,
                noop: false,
            },
        };
    }
    // Single component: find (u, v) with v reaching u and (u, v) not
    // already an arc, so adding (u, v) closes a directed cycle.
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
    for &(a, b) in &arcs {
        adj[a as usize].push(b);
    }
    let mut candidates: Vec<(u32, u32)> = Vec::new();
    for v in 0..n {
        // BFS reachability from v
        let mut seen = vec![false; n as usize];
        let mut stack = vec![v];
        seen[v as usize] = true;
        while let Some(x) = stack.pop() {
            for &w in &adj[x as usize] {
                if !seen[w as usize] {
                    seen[w as usize] = true;
                    stack.push(w);
                }
            }
        }
        for u in 0..n {
            if u != v && seen[u as usize] && !arcs.contains(&(u, v)) {
                candidates.push((u, v));
            }
        }
    }
    if candidates.is_empty() {
        return Outcome {
            graph: base,
            decode: Vec::new(),
            aux: Aux::Contradiction {
                u: 0,
                v: 0,
                cross_component: false,
                closes_cycle: false,
                noop: true,
            },
        };
    }
    let (u, v) = candidates[rng.below(candidates.len() as u32) as usize];
    let mut ng = base;
    ng.edges.push((u, v));
    Outcome {
        graph: ng,
        decode: Vec::new(),
        aux: Aux::Contradiction {
            u,
            v,
            cross_component: false,
            closes_cycle: true,
            noop: false,
        },
    }
}

// ---------------------------------------------------------------------

pub struct TransformDef {
    pub name: &'static str,
    pub class: Class,
    pub apply: fn(&Graph, &mut Rng) -> Outcome,
}

pub const TRANSFORMS: &[TransformDef] = &[
    TransformDef {
        name: "symbol_permutation",
        class: Class::Reversible,
        apply: symbol_permutation,
    },
    TransformDef {
        name: "node_relocation",
        class: Class::Reversible,
        apply: node_relocation,
    },
    TransformDef {
        name: "serialization_shuffle",
        class: Class::Reversible,
        apply: serialization_shuffle,
    },
    TransformDef {
        name: "graph_isomorphism",
        class: Class::Reversible,
        apply: graph_isomorphism,
    },
    TransformDef {
        name: "zoom_in",
        class: Class::Lossy,
        apply: zoom_in,
    },
    TransformDef {
        name: "zoom_out",
        class: Class::Lossy,
        apply: zoom_out,
    },
    TransformDef {
        name: "context_rotation",
        class: Class::Reversible,
        apply: context_rotation,
    },
    TransformDef {
        name: "logical_rewrite",
        class: Class::Reversible,
        apply: logical_rewrite,
    },
    TransformDef {
        name: "irrelevant_subgraph_injection",
        class: Class::Mutation,
        apply: irrelevant_subgraph_injection,
    },
    TransformDef {
        name: "controlled_information_removal",
        class: Class::Mutation,
        apply: controlled_information_removal,
    },
    TransformDef {
        name: "contradictory_evidence_injection",
        class: Class::Mutation,
        apply: contradictory_evidence_injection,
    },
    TransformDef {
        name: "cross_domain_relabelling",
        class: Class::Reversible,
        apply: cross_domain_relabelling,
    },
];

pub fn transform_by_name(name: &str) -> Option<&'static TransformDef> {
    TRANSFORMS.iter().find(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph;
    use crate::subjects::all_subjects;

    /// Every reversible transform must round-trip exactly for every
    /// deterministic subject, on every fixture graph, across seeds.
    /// This is the engine's calibration property, tested at unit
    /// scale before the batch asserts it at batch scale.
    #[test]
    fn reversible_transforms_round_trip() {
        let graphs = [
            graph::karate(),
            graph::lm11(),
            graph::path5(),
            graph::cycle6(),
            graph::two_triangles(),
            graph::diamond(),
        ];
        let subjects = all_subjects();
        for g in &graphs {
            for subj in &subjects {
                let base = subj.conclude(g);
                for t in TRANSFORMS.iter().filter(|t| t.class == Class::Reversible) {
                    for seed in 1..=8u64 {
                        let mut rng = Rng::new(crate::rng::derive_seed("unit", t.name, seed));
                        let outcome = (t.apply)(g, &mut rng);
                        let mutated = subj.conclude(&outcome.graph);
                        let decoded = mutated.map_nodes(&outcome.decode);
                        assert_eq!(
                            decoded.canonical(),
                            base.canonical(),
                            "round-trip failed: graph n={} subject={} transform={} seed={}",
                            g.n(),
                            subj.name(),
                            t.name,
                            seed
                        );
                    }
                }
            }
        }
    }

    /// Storage-form rewrites must never change the semantic arc set.
    #[test]
    fn logical_rewrite_preserves_semantics() {
        for g in [graph::karate(), graph::lm11(), graph::two_triangles()] {
            let mut rng = Rng::new(7);
            let out = logical_rewrite(&g, &mut rng);
            assert_eq!(out.graph.canonical_arcs(), g.canonical_arcs());
            assert_eq!(out.graph.hash(), g.hash());
        }
    }
}
