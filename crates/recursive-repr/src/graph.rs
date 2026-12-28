//! MicroGraph: a tiny directed multi-relation graph with bit-packed
//! adjacency (the micrographs audit's default substrate: rows of u64
//! words, one bitset per (relation, source node)).
//!
//! A graph's nodes are either local **atoms** (u32 labels), **pattern
//! nodes** (a reference to an immutable Pattern by content id — this is
//! how patterns nest inside other patterns' graphs), or **opaque stubs**.
//! Opaque nodes exist only in *projected* graphs (see `project`): they
//! mark the position of a sub-pattern a consumer is not permitted to see.
//! The store refuses to store a graph containing an opaque node.

use crate::pattern::PatternId;
use crate::sha256::sha256;

/// Content address of a stored graph: sha256 of its canonical encoding.
pub type GraphId = [u8; 32];

const GRAPH_DOMAIN: &[u8] = b"cute-city/micrograph/v1\0";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// A local atom, identified by a u32 label meaningful within the
    /// composition that declared the graph.
    Atom(u32),
    /// A nested pattern, referenced by its immutable content id.
    Pattern(PatternId),
    /// A projection stub. Carries only a projection-local counter —
    /// never the hidden pattern's id — so a projected graph cannot leak
    /// what it excluded. Valid only in projection output.
    Opaque(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicroGraph {
    nodes: Vec<NodeKind>,
    nrels: usize,
    /// rels[rel][src] = bitset row over destination indices,
    /// ceil(n/64) u64 words per row, bits >= n always zero.
    rels: Vec<Vec<Vec<u64>>>,
}

fn words_for(n: usize) -> usize {
    n.div_ceil(64)
}

impl MicroGraph {
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn nrels(&self) -> usize {
        self.nrels
    }

    pub fn node(&self, idx: usize) -> &NodeKind {
        &self.nodes[idx]
    }

    pub fn nodes(&self) -> &[NodeKind] {
        &self.nodes
    }

    pub fn has_edge(&self, rel: usize, from: usize, to: usize) -> bool {
        if rel >= self.nrels || from >= self.nodes.len() || to >= self.nodes.len() {
            return false;
        }
        (self.rels[rel][from][to / 64] >> (to % 64)) & 1 == 1
    }

    /// Out-neighbours of `from` under `rel`, ascending.
    pub fn out_neighbors(&self, rel: usize, from: usize) -> Vec<usize> {
        let mut out = Vec::new();
        if rel >= self.nrels || from >= self.nodes.len() {
            return out;
        }
        for (wi, &word) in self.rels[rel][from].iter().enumerate() {
            let mut w = word;
            while w != 0 {
                let bit = w.trailing_zeros() as usize;
                out.push(wi * 64 + bit);
                w &= w - 1;
            }
        }
        out
    }

    /// All (from, to) edges under `rel`, ascending by (from, to).
    pub fn edges(&self, rel: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if rel >= self.nrels {
            return out;
        }
        for from in 0..self.nodes.len() {
            for to in self.out_neighbors(rel, from) {
                out.push((from, to));
            }
        }
        out
    }

    pub fn edge_count(&self, rel: usize) -> usize {
        if rel >= self.nrels {
            return 0;
        }
        self.rels[rel]
            .iter()
            .flat_map(|row| row.iter())
            .map(|w| w.count_ones() as usize)
            .sum()
    }

    pub fn contains_opaque(&self) -> bool {
        self.nodes.iter().any(|n| matches!(n, NodeKind::Opaque(_)))
    }

    /// Pattern ids referenced by this graph's pattern nodes, in node order.
    pub fn pattern_refs(&self) -> Vec<PatternId> {
        self.nodes
            .iter()
            .filter_map(|n| match n {
                NodeKind::Pattern(p) => Some(*p),
                _ => None,
            })
            .collect()
    }

    /// Canonical byte encoding: the exact byte string whose sha256 is
    /// the graph's id. Node order is significant (canonicalisation up to
    /// graph isomorphism is deliberately NOT attempted — see spec note).
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(GRAPH_DOMAIN);
        buf.extend_from_slice(&(self.nrels as u32).to_le_bytes());
        buf.extend_from_slice(&(self.nodes.len() as u32).to_le_bytes());
        for node in &self.nodes {
            match node {
                NodeKind::Atom(a) => {
                    buf.push(0);
                    buf.extend_from_slice(&a.to_le_bytes());
                }
                NodeKind::Pattern(p) => {
                    buf.push(1);
                    buf.extend_from_slice(p);
                }
                NodeKind::Opaque(k) => {
                    buf.push(2);
                    buf.extend_from_slice(&k.to_le_bytes());
                }
            }
        }
        let words = words_for(self.nodes.len());
        for rel in 0..self.nrels {
            for row in &self.rels[rel] {
                for wi in 0..words {
                    let mut w = row.get(wi).copied().unwrap_or(0);
                    // Mask stray bits beyond n in the final word.
                    if wi == words - 1 && !self.nodes.len().is_multiple_of(64) {
                        w &= (1u64 << (self.nodes.len() % 64)) - 1;
                    }
                    buf.extend_from_slice(&w.to_le_bytes());
                }
            }
        }
        buf
    }

    pub fn id(&self) -> GraphId {
        sha256(&self.canonical_bytes())
    }
}

/// Incremental graph construction. Node indices are assigned in
/// insertion order and are the graph's local identity for its nodes.
#[derive(Clone, Debug)]
pub struct GraphBuilder {
    nodes: Vec<NodeKind>,
    nrels: usize,
    edges: Vec<(usize, usize, usize)>, // (rel, from, to)
}

impl GraphBuilder {
    pub fn new(nrels: usize) -> Self {
        GraphBuilder {
            nodes: Vec::new(),
            nrels,
            edges: Vec::new(),
        }
    }

    pub fn atom(&mut self, a: u32) -> usize {
        self.nodes.push(NodeKind::Atom(a));
        self.nodes.len() - 1
    }

    pub fn pattern(&mut self, p: PatternId) -> usize {
        self.nodes.push(NodeKind::Pattern(p));
        self.nodes.len() - 1
    }

    pub fn opaque(&mut self, k: u32) -> usize {
        self.nodes.push(NodeKind::Opaque(k));
        self.nodes.len() - 1
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Add an edge. Panics on out-of-range indices — builder misuse is a
    /// programming error, not data.
    pub fn edge(&mut self, rel: usize, from: usize, to: usize) -> &mut Self {
        assert!(rel < self.nrels, "relation out of range");
        assert!(
            from < self.nodes.len() && to < self.nodes.len(),
            "node out of range"
        );
        self.edges.push((rel, from, to));
        self
    }

    pub fn build(self) -> MicroGraph {
        let n = self.nodes.len();
        let words = words_for(n);
        let mut rels = vec![vec![vec![0u64; words]; n]; self.nrels];
        for (rel, from, to) in &self.edges {
            rels[*rel][*from][to / 64] |= 1u64 << (to % 64);
        }
        MicroGraph {
            nodes: self.nodes,
            nrels: self.nrels,
            rels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> MicroGraph {
        let mut b = GraphBuilder::new(2);
        let a = b.atom(1);
        let c = b.atom(2);
        let d = b.atom(3);
        b.edge(0, a, c).edge(0, c, d).edge(1, a, d);
        b.build()
    }

    #[test]
    fn adjacency_queries() {
        let g = sample();
        assert!(g.has_edge(0, 0, 1));
        assert!(g.has_edge(0, 1, 2));
        assert!(!g.has_edge(0, 0, 2));
        assert!(g.has_edge(1, 0, 2));
        assert_eq!(g.out_neighbors(0, 0), vec![1]);
        assert_eq!(g.edges(0), vec![(0, 1), (1, 2)]);
        assert_eq!(g.edge_count(1), 1);
    }

    #[test]
    fn id_is_deterministic_and_sensitive() {
        let g1 = sample();
        let g2 = sample();
        assert_eq!(g1.id(), g2.id(), "same construction -> same id");

        let mut b = GraphBuilder::new(2);
        let a = b.atom(1);
        let c = b.atom(2);
        let d = b.atom(3);
        b.edge(0, a, c).edge(0, c, d).edge(1, d, a); // one edge differs
        assert_ne!(g1.id(), b.build().id(), "different edges -> different id");
    }

    #[test]
    fn id_depends_on_node_order_by_design() {
        // Canonical form is order-sensitive (documented limitation):
        // the same structure built in a different node order is a
        // different graph id.
        let mut b1 = GraphBuilder::new(1);
        let x = b1.atom(7);
        let y = b1.atom(8);
        b1.edge(0, x, y);
        let mut b2 = GraphBuilder::new(1);
        let y2 = b2.atom(8);
        let x2 = b2.atom(7);
        b2.edge(0, x2, y2);
        assert_ne!(b1.build().id(), b2.build().id());
    }

    #[test]
    fn wide_graph_word_boundaries() {
        // 130 nodes: rows span 3 u64 words; the last word must mask
        // bits >= 130.
        let mut b = GraphBuilder::new(1);
        let mut idx = Vec::new();
        for i in 0..130u32 {
            idx.push(b.atom(i));
        }
        b.edge(0, idx[0], idx[129]).edge(0, idx[64], idx[65]);
        let g = b.build();
        assert!(g.has_edge(0, 0, 129));
        assert!(g.has_edge(0, 64, 65));
        assert_eq!(g.edge_count(0), 2);
        assert_eq!(g.id(), g.clone().id());
    }
}
