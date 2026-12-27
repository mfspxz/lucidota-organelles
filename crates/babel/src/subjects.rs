//! Subjects under test: a subject is a conclusion function F over a
//! graph. Conclusions are REPRESENTATION-BEARING (rankings, partitions,
//! booleans keyed to node indices), which is what licenses the
//! round-trip decode T^-1(F(T(G))) in the checker (BABEL-VERIFY §5).
//! A future scalar/free-text conclusion type must NOT be decoded; it
//! uses the direct output relation instead.
//!
//! Deterministic subjects are written to be presentation-invariant
//! DOWN TO FLOAT SUMMATION ORDER: PageRank sums each node's
//! contributions in ascending-value order, so an isomorphic graph
//! produces bit-identical ranks for corresponding nodes. Without
//! that discipline the checker's exact equality would flag float
//! noise as representation failure and the engine would cry wolf.

use crate::graph::{partition_of, Graph};

#[derive(Clone, Debug)]
pub enum Conclusion {
    /// Top-k (node, rank), canonical order: rank descending, index
    /// ascending on ties.
    Ranking(Vec<(u32, f64)>),
    /// Canonical partition (blocks sorted, block members sorted).
    Partition(Vec<Vec<u32>>),
    Bool(bool),
}

impl Conclusion {
    /// Canonical string form. f64 Display round-trips exactly in Rust,
    /// so string equality here is bit equality for the rank values.
    pub fn canonical(&self) -> String {
        match self {
            Conclusion::Ranking(items) => {
                let parts: Vec<String> =
                    items.iter().map(|(i, v)| format!("{}={}", i, v)).collect();
                format!("rank:{}", parts.join(","))
            }
            Conclusion::Partition(blocks) => {
                let parts: Vec<String> = blocks
                    .iter()
                    .map(|b| {
                        let ns: Vec<String> = b.iter().map(|x| x.to_string()).collect();
                        format!("{{{}}}", ns.join(","))
                    })
                    .collect();
                format!("part:{}", parts.join("|"))
            }
            Conclusion::Bool(b) => format!("bool:{}", b),
        }
    }

    /// Apply a node decode map (decode[new_index] = old_index) to a
    /// conclusion drawn over a transformed graph. Empty map = identity.
    pub fn map_nodes(&self, decode: &[u32]) -> Conclusion {
        if decode.is_empty() {
            return self.clone();
        }
        match self {
            Conclusion::Ranking(items) => {
                let mut mapped: Vec<(u32, f64)> =
                    items.iter().map(|(i, v)| (decode[*i as usize], *v)).collect();
                mapped.sort_by(|a, b| {
                    b.1.partial_cmp(&a.1)
                        .unwrap()
                        .then_with(|| a.0.cmp(&b.0))
                });
                Conclusion::Ranking(mapped)
            }
            Conclusion::Partition(blocks) => {
                let mut mapped: Vec<Vec<u32>> = blocks
                    .iter()
                    .map(|b| {
                        let mut nb: Vec<u32> =
                            b.iter().map(|i| decode[*i as usize]).collect();
                        nb.sort_unstable();
                        nb
                    })
                    .collect();
                mapped.sort_by_key(|b| b[0]);
                Conclusion::Partition(mapped)
            }
            Conclusion::Bool(b) => Conclusion::Bool(*b),
        }
    }
}

pub trait Subject {
    fn name(&self) -> &str;
    fn conclude(&self, g: &Graph) -> Conclusion;
    /// Full rank vector for residual/drift measurement, when the
    /// subject is a ranking subject.
    fn full_ranks(&self, _g: &Graph) -> Option<Vec<f64>> {
        None
    }
}

// ---------------------------------------------------------------------
// PageRank — textbook definition, as pinned by the estate's
// differential lane (DIFF-PAGERANK.md `ref` arm): power iteration,
// damping 0.85, x'[v] = (1-d)/N + d * ( sum_{u->v} x[u]/outdeg(u) +
// dangling_mass/N ), iterated to max-change < 1e-13. Dangling mass is
// REDISTRIBUTED (not leaked — the leaky variant is graphapp's
// documented deviation, not the textbook).
// ---------------------------------------------------------------------

pub struct PageRankSubject;
pub const TOP_K: usize = 10;

pub fn pagerank_full(g: &Graph) -> Vec<f64> {
    let arcs = g.canonical_arcs();
    let n = g.n() as usize;
    if n == 0 {
        return Vec::new();
    }
    let mut outdeg = vec![0usize; n];
    let mut in_neighbours: Vec<Vec<u32>> = vec![Vec::new(); n];
    for &(u, v) in &arcs {
        outdeg[u as usize] += 1;
        in_neighbours[v as usize].push(u);
    }
    // canonical arcs are sorted by (source, target); rebuild each
    // in-list in ascending source order for determinism.
    for l in in_neighbours.iter_mut() {
        l.sort_unstable();
    }
    let d = 0.85f64;
    let mut x = vec![1.0 / n as f64; n];
    for _ in 0..10_000 {
        // Dangling mass, summed in ascending-value order so the sum
        // is invariant under node permutation (same multiset of
        // values -> same summation sequence -> same bits).
        let mut dang_vals: Vec<f64> = (0..n)
            .filter(|&u| outdeg[u] == 0)
            .map(|u| x[u])
            .collect();
        dang_vals.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let dangling_mass: f64 = dang_vals.iter().sum();
        let base = (1.0 - d) / n as f64 + d * dangling_mass / n as f64;
        let mut next = vec![0.0f64; n];
        for v in 0..n {
            let mut contribs: Vec<f64> = in_neighbours[v]
                .iter()
                .map(|&u| x[u as usize] / outdeg[u as usize] as f64)
                .collect();
            contribs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let s: f64 = contribs.iter().sum();
            next[v] = base + d * s;
        }
        let delta = x
            .iter()
            .zip(next.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f64, f64::max);
        x = next;
        if delta < 1e-13 {
            break;
        }
    }
    x
}

impl Subject for PageRankSubject {
    fn name(&self) -> &str {
        "pagerank"
    }
    fn conclude(&self, g: &Graph) -> Conclusion {
        // The conclusion is the FULL ranking, not a top-k cut: a
        // top-k truncation is not representation-covariant — when
        // tied ranks straddle the cut (LM11 has a five-way tie at
        // ranks 7–11), an isomorphism changes WHICH tied node the
        // cut drops, and the decoded conclusion differs although
        // the ranking did not. The engine's calibration run caught
        // this in our own subject (25 failures, batch-001). Top-k
        // survives as a view: the first TOP_K entries, whose known
        // answers the tests assert.
        let x = pagerank_full(g);
        let mut items: Vec<(u32, f64)> =
            x.iter().enumerate().map(|(i, v)| (i as u32, *v)).collect();
        items.sort_by(|a, b| {
            b.1.partial_cmp(&a.1)
                .unwrap()
                .then_with(|| a.0.cmp(&b.0))
        });
        Conclusion::Ranking(items)
    }
    fn full_ranks(&self, g: &Graph) -> Option<Vec<f64>> {
        Some(pagerank_full(g))
    }
}

// ---------------------------------------------------------------------
// Connected components (undirected partition).
// ---------------------------------------------------------------------

pub struct ComponentsSubject;

impl Subject for ComponentsSubject {
    fn name(&self) -> &str {
        "components"
    }
    fn conclude(&self, g: &Graph) -> Conclusion {
        Conclusion::Partition(partition_of(&g.canonical_arcs(), g.n()))
    }
}

// ---------------------------------------------------------------------
// Directed cycle presence — iterative DFS three-colour marking.
// (The checker's oracle uses Kahn's algorithm instead: a different
// method, so subject-vs-oracle agreement is differential evidence.)
// ---------------------------------------------------------------------

pub struct CyclesSubject;

pub fn has_cycle_dfs(arcs: &[(u32, u32)], n: u32) -> bool {
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
    for &(u, v) in arcs {
        adj[u as usize].push(v);
    }
    // 0 = unvisited, 1 = on stack, 2 = done
    let mut state = vec![0u8; n as usize];
    for start in 0..n {
        if state[start as usize] != 0 {
            continue;
        }
        let mut stack: Vec<(u32, usize)> = vec![(start, 0)];
        state[start as usize] = 1;
        while let Some(&(node, ci)) = stack.last() {
            if ci < adj[node as usize].len() {
                let next = adj[node as usize][ci];
                stack.last_mut().unwrap().1 += 1;
                match state[next as usize] {
                    1 => return true,
                    0 => {
                        state[next as usize] = 1;
                        stack.push((next, 0));
                    }
                    _ => {}
                }
            } else {
                state[node as usize] = 2;
                stack.pop();
            }
        }
    }
    false
}

impl Subject for CyclesSubject {
    fn name(&self) -> &str {
        "cycles"
    }
    fn conclude(&self, g: &Graph) -> Conclusion {
        Conclusion::Bool(has_cycle_dfs(&g.canonical_arcs(), g.n()))
    }
}

pub fn all_subjects() -> Vec<Box<dyn Subject>> {
    vec![
        Box::new(PageRankSubject),
        Box::new(ComponentsSubject),
        Box::new(CyclesSubject),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph;

    #[test]
    fn pagerank_karate_known_answer() {
        // DIFF-PAGERANK.md ref arm: top-10 = [33, 0, 32, 2, 1, 31, 3,
        // 23, 8, 13], node 33 first, node 0 second.
        let g = graph::karate();
        match PageRankSubject.conclude(&g) {
            Conclusion::Ranking(items) => {
                assert_eq!(items.len(), 34, "full ranking, not a cut");
                let seq: Vec<u32> =
                    items.iter().take(TOP_K).map(|(i, _)| *i).collect();
                assert_eq!(seq, vec![33, 0, 32, 2, 1, 31, 3, 23, 8, 13]);
            }
            _ => panic!("ranking expected"),
        }
        let full = pagerank_full(&g);
        let sum: f64 = full.iter().sum();
        assert!((sum - 1.0).abs() < 1e-9, "mass conserved, got {}", sum);
    }

    #[test]
    fn pagerank_lm11_matches_independent_reference() {
        // Full ref vector from the differential lane
        // (diff-pagerank/out/lm11__ref.csv), computed by code that
        // shares nothing with this crate.
        let expected: [f64; 11] = [
            0.03278149315934399,
            0.3844009488135145,
            0.3429102855084194,
            0.039087092099966095,
            0.08088569323449775,
            0.039087092099966095,
            0.0161694790168584,
            0.0161694790168584,
            0.0161694790168584,
            0.0161694790168584,
            0.0161694790168584,
        ];
        let g = graph::lm11();
        let full = pagerank_full(&g);
        for i in 0..11 {
            assert!(
                (full[i] - expected[i]).abs() < 1e-9,
                "node {}: got {}, ref {}",
                i,
                full[i],
                expected[i]
            );
        }
    }

    #[test]
    fn components_and_cycles_known_answers() {
        let k = graph::karate();
        match ComponentsSubject.conclude(&k) {
            Conclusion::Partition(b) => {
                assert_eq!(b.len(), 1);
                assert_eq!(b[0].len(), 34);
            }
            _ => panic!(),
        }
        assert_eq!(
            CyclesSubject.conclude(&k).canonical(),
            "bool:true",
            "symmetrized karate has cycles"
        );
        let t = graph::two_triangles();
        match ComponentsSubject.conclude(&t) {
            Conclusion::Partition(b) => {
                assert_eq!(b, vec![vec![0, 1, 2], vec![3, 4, 5]]);
            }
            _ => panic!(),
        }
        assert_eq!(CyclesSubject.conclude(&graph::path5()).canonical(), "bool:false");
        assert_eq!(CyclesSubject.conclude(&graph::diamond()).canonical(), "bool:false");
        assert_eq!(CyclesSubject.conclude(&graph::cycle6()).canonical(), "bool:true");
    }
}
