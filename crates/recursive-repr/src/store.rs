//! PatternStore: the content-addressed store for graphs and pattern
//! versions.
//!
//! Identity discipline (the anti-regress mechanism): a pattern may only
//! reference graphs already stored, and its graphs may only contain
//! pattern nodes referencing patterns *already stored*. References
//! therefore always point strictly backwards in insertion order — the
//! pattern-reference structure is a DAG by construction, cycles are
//! unrepresentable, and nesting depth is always finite. Resolution is
//! one hash-map lookup per reference; there is no "latest" pointer a
//! reference could chase, because graph refs name immutable versions.
//!
//! Immutability: stored graphs and patterns are never mutated.
//! Refinement is `revise`, which appends a new version linked to its
//! predecessor; every prior version stays addressable forever (A4.4(3)).

use crate::graph::{GraphId, MicroGraph, NodeKind};
use crate::pattern::{Pattern, PatternDraft, PatternId};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    UnknownGraph(GraphId),
    UnknownPattern(PatternId),
    /// A graph to be referenced contains a pattern node whose target is
    /// not (yet) in the store. Insert the target first.
    DanglingPatternRef {
        referenced: PatternId,
    },
    /// Opaque stubs are projection output only; storing one would let
    /// hidden content into the canonical store.
    OpaqueInStoredGraph,
    /// `revise` was given an id that is not the current head of its
    /// lineage — branching histories are not silently created.
    NotHead {
        id: PatternId,
        head: PatternId,
    },
}

pub struct PatternStore {
    graphs: HashMap<GraphId, MicroGraph>,
    patterns: HashMap<PatternId, Pattern>,
    /// version chain: id -> successor id (absent at the head).
    successor: HashMap<PatternId, PatternId>,
}

impl Default for PatternStore {
    fn default() -> Self {
        Self::new()
    }
}

impl PatternStore {
    pub fn new() -> Self {
        PatternStore {
            graphs: HashMap::new(),
            patterns: HashMap::new(),
            successor: HashMap::new(),
        }
    }

    // ---- graphs -------------------------------------------------------

    /// Store a graph, returning its content id. Idempotent: storing the
    /// same graph twice returns the same id and keeps one copy — this
    /// is what makes graph sharing across pattern versions free.
    pub fn insert_graph(&mut self, g: MicroGraph) -> Result<GraphId, StoreError> {
        if g.contains_opaque() {
            return Err(StoreError::OpaqueInStoredGraph);
        }
        let id = g.id();
        self.graphs.entry(id).or_insert(g);
        Ok(id)
    }

    pub fn graph(&self, id: &GraphId) -> Option<&MicroGraph> {
        self.graphs.get(id)
    }

    // ---- patterns -----------------------------------------------------

    fn validate_draft(&self, draft: &PatternDraft) -> Result<(), StoreError> {
        for gid in [&draft.conditions, &draft.response, &draft.exceptions] {
            let g = self.graphs.get(gid).ok_or(StoreError::UnknownGraph(*gid))?;
            for node in g.nodes() {
                if let NodeKind::Pattern(p) = node {
                    if !self.patterns.contains_key(p) {
                        return Err(StoreError::DanglingPatternRef { referenced: *p });
                    }
                }
            }
        }
        Ok(())
    }

    fn store_version(
        &mut self,
        draft: PatternDraft,
        version: u32,
        prev: Option<PatternId>,
    ) -> PatternId {
        let id = draft.id_for(version, prev.as_ref());
        let pattern = Pattern {
            id,
            version,
            prev,
            conditions: draft.conditions,
            response: draft.response,
            exceptions: draft.exceptions,
            evidence: draft.evidence.clone(),
            support: draft.support,
            counterexamples: draft.counterexamples,
            layers: draft.layers.clone(),
        };
        self.patterns.entry(id).or_insert(pattern);
        if let Some(prev_id) = prev {
            self.successor.insert(prev_id, id);
        }
        id
    }

    /// Insert a pattern as version 1 of a new lineage.
    pub fn insert_pattern(&mut self, draft: PatternDraft) -> Result<PatternId, StoreError> {
        self.validate_draft(&draft)?;
        Ok(self.store_version(draft, 1, None))
    }

    /// Append a new version refining `prev_id`. The predecessor must be
    /// the current head of its lineage (linear histories; a deliberate
    /// restriction for the prototype — see spec note). The predecessor
    /// itself is not modified.
    pub fn revise(
        &mut self,
        prev_id: &PatternId,
        draft: PatternDraft,
    ) -> Result<PatternId, StoreError> {
        let prev = self
            .patterns
            .get(prev_id)
            .ok_or(StoreError::UnknownPattern(*prev_id))?;
        let head = self.head(prev_id).expect("a stored pattern has a head");
        if head != *prev_id {
            return Err(StoreError::NotHead { id: *prev_id, head });
        }
        self.validate_draft(&draft)?;
        let version = prev.version + 1;
        Ok(self.store_version(draft, version, Some(*prev_id)))
    }

    pub fn pattern(&self, id: &PatternId) -> Option<&Pattern> {
        self.patterns.get(id)
    }

    /// The latest version in `id`'s lineage.
    pub fn head(&self, id: &PatternId) -> Option<PatternId> {
        if !self.patterns.contains_key(id) {
            return None;
        }
        let mut cur = *id;
        while let Some(next) = self.successor.get(&cur) {
            cur = *next;
        }
        Some(cur)
    }

    /// The full lineage containing `id`, oldest version first. A
    /// pattern's history is replayable version-by-version from this
    /// list — that replayability is the A4.4(3) audit property.
    pub fn lineage(&self, id: &PatternId) -> Option<Vec<PatternId>> {
        if !self.patterns.contains_key(id) {
            return None;
        }
        // Walk back to the root (version 1) via prev pointers.
        let mut root = *id;
        while let Some(prev) = self.patterns.get(&root).and_then(|p| p.prev) {
            root = prev;
        }
        let mut out = vec![root];
        let mut at = root;
        while let Some(next) = self.successor.get(&at) {
            out.push(*next);
            at = *next;
        }
        Some(out)
    }

    /// Nesting depth of a pattern: 1 + the maximum depth of any pattern
    /// referenced from its three graphs (1 = references no patterns).
    /// Terminates because references form a DAG by construction.
    pub fn depth(&self, id: &PatternId) -> Option<usize> {
        let p = self.patterns.get(id)?;
        let mut max_child = 0;
        for gid in [&p.conditions, &p.response, &p.exceptions] {
            let g = self.graphs.get(gid)?;
            for referenced in g.pattern_refs() {
                max_child = max_child.max(self.depth(&referenced)?);
            }
        }
        Some(1 + max_child)
    }

    pub fn pattern_count(&self) -> usize {
        self.patterns.len()
    }

    pub fn graph_count(&self) -> usize {
        self.graphs.len()
    }
}

#[cfg(test)]
pub(crate) mod testkit {
    //! Shared fixture builders for the crate's tests: a 3-level nesting
    //! P1 (atoms only) <- P2 (conditions reference P1) <- P3 (conditions
    //! reference P2), plus an unrelated pattern X with a distinctive
    //! atom (0xDEAD) used by the projection leak tests.
    use super::*;
    use crate::graph::GraphBuilder;
    use crate::pattern::SupportCounts;

    pub const REL_LINK: usize = 0;
    pub const REL_ALT: usize = 1;
    pub const NRELS: usize = 2;

    pub fn empty_graph(store: &mut PatternStore) -> GraphId {
        store
            .insert_graph(GraphBuilder::new(NRELS).build())
            .unwrap()
    }

    pub fn draft(conditions: GraphId, empty: GraphId) -> PatternDraft {
        PatternDraft {
            conditions,
            response: empty,
            exceptions: empty,
            evidence: "instances://sealed/test".to_string(),
            support: SupportCounts::observed(4),
            counterexamples: SupportCounts::observed(0),
            layers: vec!["Selective".to_string()],
        }
    }

    /// Builds P1, P2, P3 and returns (store, p1, p2, p3).
    /// P1.conditions: Atom(7) -link-> Atom(8)
    /// P2.conditions: Pattern(P1) -link-> Atom(9)
    /// P3.conditions: Pattern(P2) -link-> Atom(10)
    pub fn nested_store() -> (PatternStore, PatternId, PatternId, PatternId) {
        let mut store = PatternStore::new();
        let empty = empty_graph(&mut store);

        let mut b = GraphBuilder::new(NRELS);
        let a = b.atom(7);
        let c = b.atom(8);
        b.edge(REL_LINK, a, c);
        let g1 = store.insert_graph(b.build()).unwrap();
        let p1 = store.insert_pattern(draft(g1, empty)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        let n = b.pattern(p1);
        let a = b.atom(9);
        b.edge(REL_LINK, n, a);
        let g2 = store.insert_graph(b.build()).unwrap();
        let p2 = store.insert_pattern(draft(g2, empty)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        let n = b.pattern(p2);
        let a = b.atom(10);
        b.edge(REL_LINK, n, a);
        let g3 = store.insert_graph(b.build()).unwrap();
        let p3 = store.insert_pattern(draft(g3, empty)).unwrap();

        (store, p1, p2, p3)
    }
}

#[cfg(test)]
mod tests {
    use super::testkit::*;
    use super::*;
    use crate::graph::GraphBuilder;

    #[test]
    fn insert_and_resolve() {
        let (store, p1, _, _) = nested_store();
        let p = store.pattern(&p1).unwrap();
        assert_eq!(p.version, 1);
        assert_eq!(p.prev, None);
        let g = store.graph(&p.conditions).unwrap();
        assert_eq!(g.node_count(), 2);
    }

    #[test]
    fn graph_insert_is_idempotent_and_shared() {
        let mut store = PatternStore::new();
        let g = GraphBuilder::new(NRELS).build();
        let id1 = store.insert_graph(g.clone()).unwrap();
        let id2 = store.insert_graph(g).unwrap();
        assert_eq!(id1, id2);
        assert_eq!(store.graph_count(), 1);
    }

    #[test]
    fn dangling_pattern_ref_rejected() {
        let mut store = PatternStore::new();
        let empty = empty_graph(&mut store);
        let mut b = GraphBuilder::new(NRELS);
        b.pattern([42u8; 32]); // never inserted
        let g = store.insert_graph(b.build()).unwrap();
        let err = store.insert_pattern(draft(g, empty)).unwrap_err();
        assert_eq!(
            err,
            StoreError::DanglingPatternRef {
                referenced: [42u8; 32]
            }
        );
    }

    #[test]
    fn unknown_graph_rejected() {
        let mut store = PatternStore::new();
        let empty = empty_graph(&mut store);
        let err = store.insert_pattern(draft([7u8; 32], empty)).unwrap_err();
        assert_eq!(err, StoreError::UnknownGraph([7u8; 32]));
    }

    #[test]
    fn opaque_graph_cannot_be_stored() {
        let mut store = PatternStore::new();
        let mut b = GraphBuilder::new(NRELS);
        b.opaque(0);
        assert_eq!(
            store.insert_graph(b.build()),
            Err(StoreError::OpaqueInStoredGraph)
        );
    }

    #[test]
    fn revise_appends_and_preserves_history() {
        let (mut store, p1, _, _) = nested_store();
        let before = store.pattern(&p1).unwrap().clone();
        let before_bytes = before
            .conditions
            .iter()
            .chain(before.id.iter())
            .copied()
            .collect::<Vec<u8>>();

        let empty = before.response;
        let mut d = draft(before.conditions, empty);
        d.support.observed = 9; // refined counts in v2
        let p1v2 = store.revise(&p1, d).unwrap();

        assert_ne!(p1v2, p1);
        let v2 = store.pattern(&p1v2).unwrap();
        assert_eq!(v2.version, 2);
        assert_eq!(v2.prev, Some(p1));

        // The v1 record is byte-for-byte untouched.
        let after = store.pattern(&p1).unwrap();
        assert_eq!(*after, before);
        let after_bytes = after
            .conditions
            .iter()
            .chain(after.id.iter())
            .copied()
            .collect::<Vec<u8>>();
        assert_eq!(before_bytes, after_bytes);

        // Lineage replays in order; head follows the chain.
        assert_eq!(store.lineage(&p1v2).unwrap(), vec![p1, p1v2]);
        assert_eq!(store.lineage(&p1).unwrap(), vec![p1, p1v2]);
        assert_eq!(store.head(&p1), Some(p1v2));

        // Revising from a non-head is refused (no silent branching).
        let err = store
            .revise(&p1, draft(before.conditions, empty))
            .unwrap_err();
        assert_eq!(err, StoreError::NotHead { id: p1, head: p1v2 });
    }

    #[test]
    fn nesting_depth() {
        let (store, p1, p2, p3) = nested_store();
        assert_eq!(store.depth(&p1), Some(1));
        assert_eq!(store.depth(&p2), Some(2));
        assert_eq!(store.depth(&p3), Some(3));
    }
}
