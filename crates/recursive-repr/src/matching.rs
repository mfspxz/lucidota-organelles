//! Recognition: condition-graph matching against an instance graph.
//!
//! `recognize(pattern, instance)` asks whether the pattern's conditions
//! graph embeds in the instance — a subgraph monomorphism (injective,
//! edge-preserving, extra instance structure allowed) found by
//! backtracking search. Node compatibility:
//!
//! - `Atom(a)` matches only `Atom(a)` — atom labels are exact.
//! - `Pattern(p)` matches `Pattern(q)` iff `satisfies(p, q)`: q *is* p,
//!   or q's conditions graph *contains* p as a component (possibly
//!   transitively), or p's conditions graph embeds in q's conditions
//!   graph (structural subsumption). This is what makes recognition
//!   compositional: an instance offering a composite pattern can
//!   satisfy a condition asking for one of its parts, or for a
//!   structural generalisation of the whole.
//! - `Opaque(_)` never matches anything: a projection stub is the
//!   absence of evidence, not evidence.
//!
//! Termination: store references form a DAG, but `satisfies` compares
//! arbitrary pattern pairs, so recursion is bounded by an explicit
//! depth cap (`max_satisfy_depth`, default 4). Worst-case cost is
//! exponential in the condition graph's size — the honest price of
//! monomorphism; condition graphs are micrographs (tens of nodes), and
//! the search orders condition nodes by descending degree to prune
//! early. See the spec note for the cost discussion.

use crate::graph::{MicroGraph, NodeKind};
use crate::pattern::PatternId;
use crate::store::PatternStore;

pub struct Matcher<'a> {
    store: &'a PatternStore,
    pub max_satisfy_depth: usize,
}

impl<'a> Matcher<'a> {
    pub fn new(store: &'a PatternStore) -> Self {
        Matcher {
            store,
            max_satisfy_depth: 4,
        }
    }

    /// Does `instance` satisfy `pattern`'s conditions?
    pub fn recognize(&self, pattern: &PatternId, instance: &MicroGraph) -> bool {
        let p = match self.store.pattern(pattern) {
            Some(p) => p,
            None => return false,
        };
        let cond = match self.store.graph(&p.conditions) {
            Some(g) => g,
            None => return false,
        };
        self.matches_graph(cond, instance, 0)
    }

    /// Does condition graph `cond` embed in `instance`?
    pub fn matches_graph(&self, cond: &MicroGraph, instance: &MicroGraph, depth: usize) -> bool {
        // A relation the instance lacks can carry no condition edges.
        for rel in instance.nrels()..cond.nrels() {
            if cond.edge_count(rel) > 0 {
                return false;
            }
        }
        // Matching is injective node-to-node, so a larger condition
        // graph can never embed in a smaller instance.
        if cond.node_count() > instance.node_count() {
            return false;
        }

        // Visit condition nodes most-constrained first.
        let mut order: Vec<usize> = (0..cond.node_count()).collect();
        order.sort_by_key(|&i| {
            std::cmp::Reverse(
                (0..cond.nrels())
                    .map(|rel| cond.out_neighbors(rel, i).len() + count_in(cond, rel, i))
                    .sum::<usize>(),
            )
        });

        let mut assign: Vec<Option<usize>> = vec![None; cond.node_count()];
        let mut used: Vec<bool> = vec![false; instance.node_count()];
        self.search(cond, instance, &order, 0, &mut assign, &mut used, depth)
    }

    #[allow(clippy::too_many_arguments)] // private state-step fn; param struct would be a refactor
    fn search(
        &self,
        cond: &MicroGraph,
        inst: &MicroGraph,
        order: &[usize],
        pos: usize,
        assign: &mut Vec<Option<usize>>,
        used: &mut Vec<bool>,
        depth: usize,
    ) -> bool {
        if pos == order.len() {
            return true;
        }
        let cn = order[pos];
        for cand in 0..inst.node_count() {
            if used[cand] || !self.node_compatible(cond.node(cn), inst.node(cand), depth) {
                continue;
            }
            // Edge consistency with already-assigned condition nodes.
            if !self.edges_consistent(cond, inst, cn, cand, assign) {
                continue;
            }
            assign[cn] = Some(cand);
            used[cand] = true;
            if self.search(cond, inst, order, pos + 1, assign, used, depth) {
                return true;
            }
            assign[cn] = None;
            used[cand] = false;
        }
        false
    }

    fn edges_consistent(
        &self,
        cond: &MicroGraph,
        inst: &MicroGraph,
        cn: usize,
        cand: usize,
        assign: &[Option<usize>],
    ) -> bool {
        for rel in 0..cond.nrels().min(inst.nrels()) {
            for (other_cond, &other_inst) in assign.iter().enumerate() {
                let other_inst = match other_inst {
                    Some(o) => o,
                    None => continue,
                };
                if cond.has_edge(rel, cn, other_cond) && !inst.has_edge(rel, cand, other_inst) {
                    return false;
                }
                if cond.has_edge(rel, other_cond, cn) && !inst.has_edge(rel, other_inst, cand) {
                    return false;
                }
            }
            // Self-loop.
            if cond.has_edge(rel, cn, cn) && !inst.has_edge(rel, cand, cand) {
                return false;
            }
        }
        true
    }

    fn node_compatible(&self, cond: &NodeKind, inst: &NodeKind, depth: usize) -> bool {
        match (cond, inst) {
            (NodeKind::Atom(a), NodeKind::Atom(b)) => a == b,
            (NodeKind::Pattern(p), NodeKind::Pattern(q)) => self.satisfies(p, q, depth),
            _ => false,
        }
    }

    /// Can a condition asking for pattern `asked` be satisfied by an
    /// instance offering pattern `offered`?
    pub fn satisfies(&self, asked: &PatternId, offered: &PatternId, depth: usize) -> bool {
        if asked == offered {
            return true;
        }
        if depth >= self.max_satisfy_depth {
            return false;
        }
        let offered_pat = match self.store.pattern(offered) {
            Some(p) => p,
            None => return false,
        };
        let offered_cond = match self.store.graph(&offered_pat.conditions) {
            Some(g) => g,
            None => return false,
        };
        // Component containment: the offered pattern's conditions
        // include the asked pattern as a part (transitively).
        for node in offered_cond.nodes() {
            if let NodeKind::Pattern(q) = node {
                if q == asked || self.satisfies(asked, q, depth + 1) {
                    return true;
                }
            }
        }
        // Structural subsumption: the asked pattern's conditions embed
        // in the offered pattern's conditions.
        if let Some(asked_pat) = self.store.pattern(asked) {
            if let Some(asked_cond) = self.store.graph(&asked_pat.conditions) {
                if self.matches_graph(asked_cond, offered_cond, depth + 1) {
                    return true;
                }
            }
        }
        false
    }
}

fn count_in(g: &MicroGraph, rel: usize, node: usize) -> usize {
    (0..g.node_count())
        .filter(|&src| g.has_edge(rel, src, node))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::GraphBuilder;
    use crate::store::testkit::*;
    use crate::store::PatternStore;

    fn instance_with_edges(edges: &[(u32, u32, usize)]) -> MicroGraph {
        // Build an instance graph whose atoms are 7,8,9,10 in order.
        let mut b = GraphBuilder::new(NRELS);
        let mut idx = std::collections::HashMap::new();
        for a in [7u32, 8, 9, 10] {
            idx.insert(a, b.atom(a));
        }
        for (from, to, rel) in edges {
            b.edge(*rel, idx[from], idx[to]);
        }
        b.build()
    }

    #[test]
    fn recognize_exact_atoms() {
        let (store, p1, _, _) = nested_store();
        let m = Matcher::new(&store);
        // P1 conditions: 7 -link-> 8. Instance has it (plus extra).
        let inst = instance_with_edges(&[(7, 8, REL_LINK), (8, 9, REL_LINK)]);
        assert!(m.recognize(&p1, &inst));
    }

    #[test]
    fn recognize_rejects_wrong_relation_and_missing_atom() {
        let (store, p1, _, _) = nested_store();
        let m = Matcher::new(&store);
        // Edge under the wrong relation.
        let inst = instance_with_edges(&[(7, 8, REL_ALT)]);
        assert!(!m.recognize(&p1, &inst));
        // Atom 8 absent entirely.
        let mut b = GraphBuilder::new(NRELS);
        let a = b.atom(7);
        let c = b.atom(9);
        b.edge(REL_LINK, a, c);
        assert!(!m.recognize(&p1, &b.build()));
    }

    #[test]
    fn recognize_direct_pattern_node() {
        // P2 conditions: Pattern(P1) -link-> Atom(9). Instance offers
        // exactly that shape.
        let (store, p1, p2, _) = nested_store();
        let m = Matcher::new(&store);
        let mut b = GraphBuilder::new(NRELS);
        let n = b.pattern(p1);
        let a = b.atom(9);
        b.edge(REL_LINK, n, a);
        assert!(m.recognize(&p2, &b.build()));
    }

    #[test]
    fn recognize_via_component_containment() {
        // P3's conditions ask for Pattern(P2). An instance offering
        // Pattern(P3) itself satisfies it, because P3's conditions
        // contain P2 as a component... no — direction matters: here we
        // ask for P1 and offer P2, whose conditions contain P1.
        let (store, p1, p2, _p3) = nested_store();
        let m = Matcher::new(&store);
        assert!(m.satisfies(&p1, &p2, 0), "P2 contains P1 as a component");
        // And the converse must fail: P1 does not contain P2.
        assert!(!m.satisfies(&p2, &p1, 0));
    }

    #[test]
    fn recognize_nested_instance() {
        // Ask for P2 (conditions: Pattern(P1) -> Atom(9)). Offer an
        // instance whose pattern node is P3: satisfies(P1, P3) holds
        // transitively (P3's conditions contain P2; P2's contain P1),
        // so the pattern node matches. But containment satisfies only
        // the pattern node, not the surrounding structure — swapping
        // the instance's Atom(9) for Atom(10) must break the match.
        let (store, _p1, p2, p3) = nested_store();
        let m = Matcher::new(&store);
        let mut b = GraphBuilder::new(NRELS);
        let n = b.pattern(p3);
        let a = b.atom(9);
        b.edge(REL_LINK, n, a);
        assert!(m.recognize(&p2, &b.build()));

        let mut b = GraphBuilder::new(NRELS);
        let n = b.pattern(p3);
        let a = b.atom(10);
        b.edge(REL_LINK, n, a);
        assert!(!m.recognize(&p2, &b.build()));
    }

    #[test]
    fn opaque_never_matches() {
        let (store, p1, _, _) = nested_store();
        let m = Matcher::new(&store);
        let mut b = GraphBuilder::new(NRELS);
        let o = b.opaque(0);
        let a = b.atom(8);
        b.edge(REL_LINK, o, a);
        // Even shaped like P1's conditions, a stub is not evidence:
        // the condition's Atom(7) has nothing it may match.
        assert!(!m.recognize(&p1, &b.build()));
    }

    #[test]
    fn unknown_pattern_does_not_recognize() {
        let store = PatternStore::new();
        let m = Matcher::new(&store);
        let inst = GraphBuilder::new(NRELS).build();
        assert!(!m.recognize(&[1u8; 32], &inst));
    }
}
