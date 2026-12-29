//! Bounded projections — the discourse-sheaf "view" (investigation
//! §4.2): what one consumer of a composition is permitted to see of a
//! pattern graph, declared per composition under STITCH trust rules.
//!
//! A projection is computed by *construction*, not by filtering a
//! complete graph after the fact:
//!
//! - A nested pattern in the spec's `visible` set is **expanded**: its
//!   role-appropriate graph (conditions-in-a-conditions-frame, etc.)
//!   is inlined, with a `CONTAINS` edge from the pattern node to every
//!   inlined node. Expansion is bounded by `max_depth`.
//! - A visible pattern beyond the depth bound stays a **reference**:
//!   its id is shown, its contents are not.
//! - A pattern NOT in `visible` becomes an **opaque stub**: the node
//!   position and its incident edges are preserved (the consumer can
//!   see that a dependency exists and how it connects), but the stub
//!   carries only a projection-local counter. The excluded pattern's
//!   id and internal structure never enter the output builder at all —
//!   exclusion is structural, so a downstream consumer cannot leak
//!   what it never received.
//!
//! Relation vocabulary is per-composition: every graph expanded into a
//! projection must share the root graph's relation count, or the
//! projection fails with `RelationMismatch` rather than silently
//! dropping relations. The output graph has one extra relation,
//! `CONTAINS`, at index `root_nrels`.

use crate::graph::{GraphBuilder, GraphId, MicroGraph, NodeKind};
use crate::pattern::PatternId;
use crate::store::PatternStore;
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct ProjectionSpec {
    /// Patterns the consumer may see inside the projection. The root
    /// pattern itself is always viewable (the consumer asked for it);
    /// this set governs *nested* pattern nodes.
    pub visible: HashSet<PatternId>,
    /// How many levels of nested patterns to expand. 0 = expand
    /// nothing; the root's own graphs are always shown.
    pub max_depth: usize,
    /// Relations to keep; `None` keeps all of the root's relations.
    pub relations: Option<HashSet<usize>>,
}

impl ProjectionSpec {
    pub fn new(visible: HashSet<PatternId>, max_depth: usize) -> Self {
        ProjectionSpec {
            visible,
            max_depth,
            relations: None,
        }
    }
}

/// Which of a nested pattern's three graphs a frame inlines. A frame
/// keeps its role through the whole recursion: a pattern node inside a
/// conditions graph stands for that pattern's *conditions*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Conditions,
    Response,
    Exceptions,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectError {
    UnknownPattern(PatternId),
    UnknownGraph(GraphId),
    RelationMismatch { expected: usize, found: usize },
}

#[derive(Clone, Debug)]
pub struct ProjectedPattern {
    pub conditions: MicroGraph,
    pub response: MicroGraph,
    pub exceptions: MicroGraph,
}

impl PatternStore {
    /// Project one pattern: each of its three graphs under its own role.
    pub fn project_pattern(
        &self,
        id: &PatternId,
        spec: &ProjectionSpec,
    ) -> Result<ProjectedPattern, ProjectError> {
        let p = self.pattern(id).ok_or(ProjectError::UnknownPattern(*id))?;
        Ok(ProjectedPattern {
            conditions: self.project_graph(&p.conditions, Role::Conditions, spec)?,
            response: self.project_graph(&p.response, Role::Response, spec)?,
            exceptions: self.project_graph(&p.exceptions, Role::Exceptions, spec)?,
        })
    }

    /// Project a single stored graph under a role.
    pub fn project_graph(
        &self,
        graph: &GraphId,
        role: Role,
        spec: &ProjectionSpec,
    ) -> Result<MicroGraph, ProjectError> {
        let root = self
            .graph(graph)
            .ok_or(ProjectError::UnknownGraph(*graph))?;
        let root_nrels = root.nrels();
        let mut out = GraphBuilder::new(root_nrels + 1);
        let mut stubs = 0u32;
        self.project_frame(root, role, spec, 0, root_nrels, &mut out, &mut stubs)?;
        Ok(out.build())
    }

    #[allow(clippy::too_many_arguments)]
    fn project_frame(
        &self,
        g: &MicroGraph,
        role: Role,
        spec: &ProjectionSpec,
        depth: usize,
        root_nrels: usize,
        out: &mut GraphBuilder,
        stubs: &mut u32,
    ) -> Result<Vec<usize>, ProjectError> {
        if g.nrels() != root_nrels {
            return Err(ProjectError::RelationMismatch {
                expected: root_nrels,
                found: g.nrels(),
            });
        }
        let contains_rel = root_nrels;
        let mut remap: Vec<usize> = Vec::with_capacity(g.node_count());

        for node in g.nodes() {
            let out_idx = match node {
                NodeKind::Atom(a) => out.atom(*a),
                NodeKind::Pattern(p) => {
                    if spec.visible.contains(p) && depth < spec.max_depth {
                        // Expand: keep the pattern node as a container,
                        // inline its role graph beneath it.
                        let container = out.pattern(*p);
                        let pat = self.pattern(p).ok_or(ProjectError::UnknownPattern(*p))?;
                        let gid = match role {
                            Role::Conditions => pat.conditions,
                            Role::Response => pat.response,
                            Role::Exceptions => pat.exceptions,
                        };
                        let nested = self.graph(&gid).ok_or(ProjectError::UnknownGraph(gid))?;
                        let child = self.project_frame(
                            nested,
                            role,
                            spec,
                            depth + 1,
                            root_nrels,
                            out,
                            stubs,
                        )?;
                        for child_idx in child {
                            out.edge(contains_rel, container, child_idx);
                        }
                        container
                    } else if spec.visible.contains(p) {
                        // Visible but beyond the depth bound: a
                        // reference, not an opening.
                        out.pattern(*p)
                    } else {
                        // Excluded: an opaque stub. The pattern's id is
                        // never copied into the output.
                        let k = *stubs;
                        *stubs += 1;
                        out.opaque(k)
                    }
                }
                NodeKind::Opaque(_) => {
                    // Stored graphs cannot contain stubs (the store
                    // rejects them); map defensively to a fresh stub.
                    let k = *stubs;
                    *stubs += 1;
                    out.opaque(k)
                }
            };
            remap.push(out_idx);
        }

        for rel in 0..g.nrels() {
            if let Some(keep) = &spec.relations {
                if !keep.contains(&rel) {
                    continue;
                }
            }
            for (from, to) in g.edges(rel) {
                out.edge(rel, remap[from], remap[to]);
            }
        }
        Ok(remap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::GraphBuilder;
    use crate::pattern::{PatternDraft, SupportCounts};
    use crate::store::testkit::NRELS;

    const LINK: usize = 0;
    const ALT: usize = 1;

    /// V: conditions {Atom(0x1111)}, response {Atom(0x2222)}.
    /// X: conditions {Atom(0xDEAD) -> Atom(0xBEEF)}, response {Atom(0xDEAD)}.
    /// W: conditions {Atom(0xCAFE)}.
    /// V2: conditions {Pattern(W), Atom(0x3333)}.
    /// R: conditions {Atom(1) -> Pattern(V), Atom(1) -> Pattern(X)},
    ///    response {Pattern(V)}.
    /// R2: conditions {Pattern(V2)}.
    struct Fixture {
        store: PatternStore,
        v: PatternId,
        x: PatternId,
        w: PatternId,
        r: PatternId,
        r2: PatternId,
    }

    fn fixture() -> Fixture {
        let mut store = PatternStore::new();
        let empty = store
            .insert_graph(GraphBuilder::new(NRELS).build())
            .unwrap();
        let draft = |conditions, response| PatternDraft {
            conditions,
            response,
            exceptions: empty,
            evidence: "instances://sealed/test".to_string(),
            support: SupportCounts::observed(4),
            counterexamples: SupportCounts::observed(0),
            layers: vec!["Selective".to_string()],
        };

        let mut b = GraphBuilder::new(NRELS);
        b.atom(0x1111);
        let v_cond = store.insert_graph(b.build()).unwrap();
        let mut b = GraphBuilder::new(NRELS);
        b.atom(0x2222);
        let v_resp = store.insert_graph(b.build()).unwrap();
        let v = store.insert_pattern(draft(v_cond, v_resp)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        let d1 = b.atom(0xDEAD);
        let d2 = b.atom(0xBEEF);
        b.edge(LINK, d1, d2);
        let x_cond = store.insert_graph(b.build()).unwrap();
        let mut b = GraphBuilder::new(NRELS);
        b.atom(0xDEAD);
        let x_resp = store.insert_graph(b.build()).unwrap();
        let x = store.insert_pattern(draft(x_cond, x_resp)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        b.atom(0xCAFE);
        let w_cond = store.insert_graph(b.build()).unwrap();
        let w = store.insert_pattern(draft(w_cond, empty)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        let n = b.pattern(w);
        let a = b.atom(0x3333);
        b.edge(LINK, n, a);
        let v2_cond = store.insert_graph(b.build()).unwrap();
        let v2 = store.insert_pattern(draft(v2_cond, empty)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        let root = b.atom(1);
        let nv = b.pattern(v);
        let nx = b.pattern(x);
        b.edge(LINK, root, nv).edge(LINK, root, nx);
        let r_cond = store.insert_graph(b.build()).unwrap();
        let mut b = GraphBuilder::new(NRELS);
        b.pattern(v);
        let r_resp = store.insert_graph(b.build()).unwrap();
        let r = store.insert_pattern(draft(r_cond, r_resp)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        b.pattern(v2);
        let r2_cond = store.insert_graph(b.build()).unwrap();
        let r2 = store.insert_pattern(draft(r2_cond, empty)).unwrap();

        Fixture {
            store,
            v,
            x,
            w,
            r,
            r2,
        }
    }

    fn atoms(g: &MicroGraph) -> Vec<u32> {
        g.nodes()
            .iter()
            .filter_map(|n| match n {
                NodeKind::Atom(a) => Some(*a),
                _ => None,
            })
            .collect()
    }

    fn opaque_count(g: &MicroGraph) -> usize {
        g.nodes()
            .iter()
            .filter(|n| matches!(n, NodeKind::Opaque(_)))
            .count()
    }

    #[test]
    fn projection_expands_visible_and_hides_excluded() {
        let f = fixture();
        let spec = ProjectionSpec::new([f.v].into_iter().collect(), 4);
        let proj = f.store.project_pattern(&f.r, &spec).unwrap();
        let cond = &proj.conditions;

        // Visible V was expanded: its conditions atom is present, and a
        // CONTAINS edge (relation index == NRELS) links the V node to it.
        assert!(atoms(cond).contains(&0x1111));
        let v_idx = cond
            .nodes()
            .iter()
            .position(|n| matches!(n, NodeKind::Pattern(p) if *p == f.v))
            .unwrap();
        let atom_idx = cond
            .nodes()
            .iter()
            .position(|n| matches!(n, NodeKind::Atom(0x1111)))
            .unwrap();
        assert!(cond.has_edge(NRELS, v_idx, atom_idx));

        // Excluded X: exactly one opaque stub, and the edge from the
        // root atom is preserved onto the stub (shape without content).
        assert_eq!(opaque_count(cond), 1);
        let stub_idx = cond
            .nodes()
            .iter()
            .position(|n| matches!(n, NodeKind::Opaque(_)))
            .unwrap();
        let root_idx = cond
            .nodes()
            .iter()
            .position(|n| matches!(n, NodeKind::Atom(1)))
            .unwrap();
        assert!(cond.has_edge(LINK, root_idx, stub_idx));
        assert!(cond.has_edge(LINK, root_idx, v_idx));
    }

    #[test]
    fn projection_does_not_leak_excluded_pattern() {
        let f = fixture();
        let spec = ProjectionSpec::new([f.v].into_iter().collect(), 4);
        let proj = f.store.project_pattern(&f.r, &spec).unwrap();

        for g in [&proj.conditions, &proj.response, &proj.exceptions] {
            // X's distinctive atoms appear nowhere.
            assert!(!atoms(g).contains(&0xDEAD));
            assert!(!atoms(g).contains(&0xBEEF));
            // X is not referenced.
            assert!(!g.pattern_refs().contains(&f.x));
            // X's id bytes appear nowhere in the canonical encoding.
            let bytes = g.canonical_bytes();
            assert!(
                !bytes.windows(32).any(|w| w == f.x),
                "excluded pattern id leaked into projection"
            );
        }

        // Control: with X visible, its atoms DO appear — the absence
        // above is the projection discipline, not a broken fixture.
        let spec2 = ProjectionSpec::new([f.v, f.x].into_iter().collect(), 4);
        let proj2 = f.store.project_pattern(&f.r, &spec2).unwrap();
        assert!(atoms(&proj2.conditions).contains(&0xDEAD));
        assert_eq!(opaque_count(&proj2.conditions), 0);
    }

    #[test]
    fn projection_role_selects_the_right_graph() {
        let f = fixture();
        let spec = ProjectionSpec::new([f.v].into_iter().collect(), 4);
        let proj = f.store.project_pattern(&f.r, &spec).unwrap();
        // R's response frame contains Pattern(V): projecting it inlines
        // V's RESPONSE graph (Atom 0x2222), not its conditions (0x1111).
        assert!(atoms(&proj.response).contains(&0x2222));
        assert!(!atoms(&proj.response).contains(&0x1111));
    }

    #[test]
    fn projection_depth_bound() {
        let f = fixture();
        // Chain: R2 -> V2 -> W(Atom 0xCAFE). Visibility: everything in
        // the chain is visible (V2's id recovered from R2's conditions
        // graph, since the fixture doesn't name it directly).
        let all_but_x: HashSet<PatternId> = {
            let mut s = HashSet::new();
            let r2pat = f.store.pattern(&f.r2).unwrap();
            let g = f.store.graph(&r2pat.conditions).unwrap();
            for p in g.pattern_refs() {
                s.insert(p);
            }
            s.insert(f.w);
            s.insert(f.v);
            s
        };

        // Depth 0: nothing expands — W's atom and V2's atom both absent.
        let spec0 = ProjectionSpec::new(all_but_x.clone(), 0);
        let p0 = f.store.project_pattern(&f.r2, &spec0).unwrap();
        assert!(!atoms(&p0.conditions).contains(&0xCAFE));
        assert!(!atoms(&p0.conditions).contains(&0x3333));

        // Depth 1: V2 expands (its atom 0x3333 present); W stays a
        // reference (0xCAFE absent, W id present as a node).
        let spec1 = ProjectionSpec::new(all_but_x.clone(), 1);
        let p1 = f.store.project_pattern(&f.r2, &spec1).unwrap();
        assert!(atoms(&p1.conditions).contains(&0x3333));
        assert!(!atoms(&p1.conditions).contains(&0xCAFE));
        assert!(p1.conditions.pattern_refs().contains(&f.w));

        // Depth 2: W expands too.
        let spec2 = ProjectionSpec::new(all_but_x, 2);
        let p2 = f.store.project_pattern(&f.r2, &spec2).unwrap();
        assert!(atoms(&p2.conditions).contains(&0xCAFE));
    }

    #[test]
    fn projection_relation_filter() {
        let f = fixture();
        let mut spec = ProjectionSpec::new([f.v, f.x].into_iter().collect(), 4);
        spec.relations = Some([ALT].into_iter().collect());
        let proj = f.store.project_pattern(&f.r, &spec).unwrap();
        // All of R's condition edges are LINK edges; filtered out.
        assert_eq!(proj.conditions.edge_count(LINK), 0);
        // CONTAINS edges are structural and survive the filter.
        assert!(proj.conditions.edge_count(NRELS) > 0);
    }

    #[test]
    fn projection_relation_mismatch_is_an_error() {
        // A nested pattern whose graph uses a different relation
        // vocabulary must fail loudly, not lose relations silently.
        let mut store = PatternStore::new();
        let empty2 = store
            .insert_graph(GraphBuilder::new(NRELS).build())
            .unwrap();
        let draft = |conditions| PatternDraft {
            conditions,
            response: empty2,
            exceptions: empty2,
            evidence: "instances://sealed/test".to_string(),
            support: SupportCounts::observed(4),
            counterexamples: SupportCounts::observed(0),
            layers: vec!["Selective".to_string()],
        };
        let mut b = GraphBuilder::new(3); // 3 relations, not 2
        b.atom(5);
        let wide = store.insert_graph(b.build()).unwrap();
        let inner = store.insert_pattern(draft(wide)).unwrap();

        let mut b = GraphBuilder::new(NRELS);
        b.pattern(inner);
        let outer_g = store.insert_graph(b.build()).unwrap();
        let outer = store.insert_pattern(draft(outer_g)).unwrap();

        let spec = ProjectionSpec::new([inner].into_iter().collect(), 4);
        let err = store.project_pattern(&outer, &spec).unwrap_err();
        assert_eq!(
            err,
            ProjectError::RelationMismatch {
                expected: NRELS,
                found: 3
            }
        );
    }
}
