//! Graph representation.
//!
//! A graph is nodes (label + context group) and a STORAGE form for its
//! arcs. Storage is presentation: `pairs_mode` stores each undirected
//! pair once (denoting both arcs), `reversed_storage` stores each arc
//! flipped. `canonical_arcs()` is the semantics every subject reads:
//! expand pairs, un-flip, dedupe, sort. The two storage flags exist so
//! the "equivalent logical rewrites" row of the BABEL table has two
//! genuinely different encodings of the same graph to rewrite between.

use crate::sha256::sha256_hex;

#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub labels: Vec<String>,
    pub groups: Vec<String>,
    pub edges: Vec<(u32, u32)>,
    pub pairs_mode: bool,
    pub reversed_storage: bool,
}

impl Graph {
    pub fn new(labels: Vec<String>, groups: Vec<String>, edges: Vec<(u32, u32)>) -> Graph {
        assert_eq!(labels.len(), groups.len());
        Graph {
            labels,
            groups,
            edges,
            pairs_mode: false,
            reversed_storage: false,
        }
    }

    pub fn n(&self) -> u32 {
        self.labels.len() as u32
    }

    /// The semantic arc set: sorted, deduplicated directed arcs.
    pub fn canonical_arcs(&self) -> Vec<(u32, u32)> {
        let mut arcs: Vec<(u32, u32)> = Vec::new();
        for &(u, v) in &self.edges {
            let (a, b) = if self.reversed_storage {
                (v, u)
            } else {
                (u, v)
            };
            arcs.push((a, b));
            if self.pairs_mode {
                arcs.push((b, a));
            }
        }
        arcs.sort_unstable();
        arcs.dedup();
        arcs
    }

    /// True iff the semantic arc set is symmetric (every arc's reverse
    /// is also present) — the precondition for pairs-mode rewriting.
    pub fn is_symmetric(&self) -> bool {
        let arcs = self.canonical_arcs();
        arcs.iter()
            .all(|&(u, v)| arcs.binary_search(&(v, u)).is_ok())
    }

    /// Canonical serialization of the SEMANTIC graph (labels, groups,
    /// canonical arcs). Storage order and storage flags do not appear:
    /// two presentations of one graph serialize identically.
    pub fn canonical_string(&self) -> String {
        let mut s = String::from("babel-graph-v1\n");
        for i in 0..self.n() {
            s.push_str(&format!(
                "n {} {} {}\n",
                i, self.labels[i as usize], self.groups[i as usize]
            ));
        }
        for (u, v) in self.canonical_arcs() {
            s.push_str(&format!("e {} {}\n", u, v));
        }
        s
    }

    pub fn hash(&self) -> String {
        sha256_hex(self.canonical_string().as_bytes())
    }

    /// Parse a canonical string back into an arcs-mode graph (fixture
    /// replay path).
    pub fn parse_canonical(text: &str) -> Graph {
        let mut labels: Vec<String> = Vec::new();
        let mut groups: Vec<String> = Vec::new();
        let mut edges: Vec<(u32, u32)> = Vec::new();
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() == 4 && parts[0] == "n" {
                let idx: usize = parts[1].parse().unwrap();
                assert_eq!(idx, labels.len(), "nodes must be in index order");
                labels.push(parts[2].to_string());
                groups.push(parts[3].to_string());
            } else if parts.len() == 3 && parts[0] == "e" {
                edges.push((parts[1].parse().unwrap(), parts[2].parse().unwrap()));
            }
        }
        Graph::new(labels, groups, edges)
    }
}

/// Union-find partition of nodes over arcs treated as undirected.
/// Canonical form: each block sorted ascending, blocks sorted by
/// first element. Shared by the components subject, transforms and
/// the checker (the partition ALGORITHM is not what is under test;
/// the independent-oracle role is played by the cycle checker, which
/// uses a different algorithm from the cycle subject).
pub fn partition_of(arcs: &[(u32, u32)], n: u32) -> Vec<Vec<u32>> {
    let mut parent: Vec<u32> = (0..n).collect();
    fn find(parent: &mut Vec<u32>, mut x: u32) -> u32 {
        while parent[x as usize] != x {
            let p = parent[x as usize];
            parent[x as usize] = parent[p as usize];
            x = p;
        }
        x
    }
    for &(u, v) in arcs {
        let (ru, rv) = (find(&mut parent, u), find(&mut parent, v));
        if ru != rv {
            parent[ru as usize] = rv;
        }
    }
    let mut blocks: Vec<Vec<u32>> = Vec::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        // group by root via a scan (n is small in every fixture)
        let pos = blocks
            .iter()
            .position(|b: &Vec<u32>| !b.is_empty() && find(&mut parent, b[0]) == r);
        match pos {
            Some(p) => blocks[p].push(i),
            None => blocks.push(vec![i]),
        }
    }
    for b in blocks.iter_mut() {
        b.sort_unstable();
    }
    blocks.sort_by_key(|b| b[0]);
    blocks
}

// ---------------------------------------------------------------------
// Named fixture graphs (deterministic builders; known answers live in
// the subject tests).
// ---------------------------------------------------------------------

fn ctx(i: u32) -> String {
    ["ctx-a", "ctx-b", "ctx-c"][(i % 3) as usize].to_string()
}

/// Zachary karate club: 34 nodes, 78 undirected edges (symmetrized to
/// 156 arcs). Matrix fixture shared with the estate's graphapp spec
/// tests (extracted mechanically from NetworkX's social.py).
pub fn karate() -> Graph {
    let text = include_str!("../karate_matrix.txt");
    let rows: Vec<Vec<i64>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split_whitespace().map(|x| x.parse().unwrap()).collect())
        .collect();
    assert_eq!(rows.len(), 34);
    let mut edges = Vec::new();
    for i in 0..34u32 {
        for j in (i + 1)..34u32 {
            if rows[i as usize][j as usize] >= 1 || rows[j as usize][i as usize] >= 1 {
                edges.push((i, j));
                edges.push((j, i));
            }
        }
    }
    assert_eq!(edges.len(), 156, "karate: 78 undirected edges symmetrized");
    let labels = (0..34).map(|i| format!("member-{:02}", i)).collect();
    let groups = (0..34).map(ctx).collect();
    Graph::new(labels, groups, edges)
}

/// Langville & Meyer 11-node web (A=0..K=10); node 0 dangling — the
/// discriminating fixture for dangling-mass semantics. Edge list
/// verbatim from the estate's diff-pagerank harness.
pub fn lm11() -> Graph {
    let edges: Vec<(u32, u32)> = vec![
        (1, 2),
        (2, 1),
        (3, 0),
        (3, 1),
        (4, 1),
        (4, 3),
        (4, 5),
        (5, 1),
        (5, 4),
        (6, 1),
        (6, 4),
        (7, 1),
        (7, 4),
        (8, 1),
        (8, 4),
        (9, 4),
        (10, 4),
    ];
    let labels = (0..11)
        .map(|i| format!("page-{}", (b'A' + i as u8) as char))
        .collect();
    let groups = (0..11).map(ctx).collect();
    Graph::new(labels, groups, edges)
}

/// Directed path 0->1->2->3->4: acyclic, dangling tail.
pub fn path5() -> Graph {
    let labels = (0..5).map(|i| format!("step-{}", i)).collect();
    let groups = (0..5).map(ctx).collect();
    Graph::new(labels, groups, vec![(0, 1), (1, 2), (2, 3), (3, 4)])
}

/// Directed 6-cycle.
pub fn cycle6() -> Graph {
    let labels = (0..6).map(|i| format!("ring-{}", i)).collect();
    let groups = (0..6).map(ctx).collect();
    Graph::new(
        labels,
        groups,
        vec![(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0)],
    )
}

/// Two disjoint undirected triangles: partition known answer = 2
/// blocks; the contradiction-injection cross-component case.
pub fn two_triangles() -> Graph {
    let labels = (0..6).map(|i| format!("tri-{}", i)).collect();
    let groups = (0..6).map(ctx).collect();
    let mut edges = Vec::new();
    for (a, b) in [(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3)] {
        edges.push((a, b));
        edges.push((b, a));
    }
    Graph::new(labels, groups, edges)
}

/// Diamond DAG 0->1, 0->2, 1->3, 2->3: acyclic, single component.
pub fn diamond() -> Graph {
    let labels = (0..4).map(|i| format!("node-{}", i)).collect();
    let groups = (0..4).map(ctx).collect();
    Graph::new(labels, groups, vec![(0, 1), (0, 2), (1, 3), (2, 3)])
}

pub fn builder(name: &str) -> Option<Graph> {
    match name {
        "karate" => Some(karate()),
        "lm11" => Some(lm11()),
        "path5" => Some(path5()),
        "cycle6" => Some(cycle6()),
        "two_triangles" => Some(two_triangles()),
        "diamond" => Some(diamond()),
        _ => None,
    }
}

pub const GRAPH_NAMES: [&str; 6] = [
    "karate",
    "lm11",
    "path5",
    "cycle6",
    "two_triangles",
    "diamond",
];
