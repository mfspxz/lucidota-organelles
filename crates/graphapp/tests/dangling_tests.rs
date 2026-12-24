//! Acceptance fixtures for the dangling-vertex (deg_out = 0)
//! semantics fork — WAVE2-8, from the RustGraph article's PageRank
//! pseudocode defects (paste §5): the pseudocode divides by
//! `deg_out` with no zero-degree handling and no dangling-mass
//! redistribution, so both choices are pinned here explicitly.
//!
//! * The substrate default ([`DanglingMode::Leaky`], the spec §9 form
//!   as written) is pinned against closed-form fixed points computed
//!   by hand and against an independent f64 iteration.
//! * The textbook variant ([`DanglingMode::Redistribute`]) is pinned
//!   the same way, and the two variants are differentially compared
//!   on karate (no dangling vertices — the variants must coincide)
//!   and on a dangling-heavy synthetic (50% dangling — the divergence
//!   is measured and printed, not argued).

use graphapp::classes::{DanglingMode, PageRank, PrState};
use graphapp::util::splitmix64;
use graphapp::{Engine, SequentialBackend};

// ---------------------------------------------------------------------
// Independent f64 references (second implementations, not engine calls)
// ---------------------------------------------------------------------

fn out_lists(n: u32, edges: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); n as usize];
    for &(s, t) in edges {
        out[s as usize].push(t);
    }
    out
}

/// Leaky iteration: dangling vertices contribute nothing.
fn reference_leaky(n: usize, out: &[Vec<u32>], damping: f64, iters: usize) -> Vec<f64> {
    let mut rank = vec![1.0 / n as f64; n];
    for _ in 0..iters {
        let mut pending = vec![0.0f64; n];
        for i in 0..n {
            if !out[i].is_empty() {
                let c = rank[i] / out[i].len() as f64;
                for &t in &out[i] {
                    pending[t as usize] += c;
                }
            }
        }
        for i in 0..n {
            rank[i] = (1.0 - damping) / n as f64 + damping * pending[i];
        }
    }
    rank
}

/// Textbook iteration: dangling mass is spread uniformly over all
/// vertices each step.
fn reference_redistributed(n: usize, out: &[Vec<u32>], damping: f64, iters: usize) -> Vec<f64> {
    let mut rank = vec![1.0 / n as f64; n];
    for _ in 0..iters {
        let dangling_mass: f64 = (0..n).filter(|&i| out[i].is_empty()).map(|i| rank[i]).sum();
        let mut pending = vec![dangling_mass / n as f64; n];
        for i in 0..n {
            if !out[i].is_empty() {
                let c = rank[i] / out[i].len() as f64;
                for &t in &out[i] {
                    pending[t as usize] += c;
                }
            }
        }
        for i in 0..n {
            rank[i] = (1.0 - damping) / n as f64 + damping * pending[i];
        }
    }
    rank
}

fn run_pagerank<const C: usize>(
    n: u32,
    edges: &[(u32, u32)],
    mode: DanglingMode,
    ticks: u64,
) -> Vec<f32> {
    let pr = PageRank::from_edges_with_dangling(n, edges, 0.85, mode);
    assert_eq!(pr.dangling_mode(), mode);
    let mut eng = Engine::<_, _, C>::new(pr, SequentialBackend, n, |_| PrState::default());
    eng.run(ticks);
    assert_eq!(eng.dropped_total(), 0, "no contribution may be dropped");
    eng.states().iter().map(|s| s.rank).collect()
}

fn top_k(ranks: &[f32], k: usize) -> Vec<u32> {
    let mut order: Vec<u32> = (0..ranks.len() as u32).collect();
    order.sort_by(|&a, &b| {
        ranks[b as usize]
            .partial_cmp(&ranks[a as usize])
            .unwrap()
            .then(a.cmp(&b))
    });
    order.truncate(k);
    order
}

fn divergence(a: &[f32], b: &[f32], k: usize) -> (f64, f64, usize) {
    let max_delta = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (*x as f64 - *y as f64).abs())
        .fold(0.0f64, f64::max);
    let l1: f64 = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (*x as f64 - *y as f64).abs())
        .sum();
    let ta = top_k(a, k);
    let tb = top_k(b, k);
    let overlap = ta.iter().filter(|x| tb.contains(x)).count();
    (max_delta, l1, overlap)
}

// ---------------------------------------------------------------------
// (1) Leaky default, pinned to hand-computed fixed points
// ---------------------------------------------------------------------

#[test]
fn leaky_two_node_closed_form() {
    // 0 -> 1, node 1 dangling. Hand-solved leaky fixed point
    // (d = 0.85, teleport (1-d)/2 = 0.075):
    //   rank0 = 0.075            (nothing points at 0)
    //   rank1 = 0.075 + 0.85 * rank0 = 0.13875
    //   total = 0.21375          (0.78625 of the mass has leaked)
    let edges = [(0u32, 1u32)];
    let ranks = run_pagerank::<8>(2, &edges, DanglingMode::Leaky, 300);
    assert!(
        (ranks[0] as f64 - 0.075).abs() < 1e-5,
        "rank0 = {}",
        ranks[0]
    );
    assert!(
        (ranks[1] as f64 - 0.13875).abs() < 1e-5,
        "rank1 = {}",
        ranks[1]
    );
    let total: f64 = ranks.iter().map(|r| *r as f64).sum();
    assert!((total - 0.21375).abs() < 1e-5, "total = {total}");
    // And the default constructor is the leaky one.
    let pr = PageRank::from_edges(2, &edges, 0.85);
    assert_eq!(pr.dangling_mode(), DanglingMode::Leaky);
}

#[test]
fn leaky_chain3_closed_form() {
    // 0 -> 1 -> 2, node 2 dangling. Hand-solved (teleport 0.15/3 = 0.05):
    //   rank0 = 0.05
    //   rank1 = 0.05 + 0.85 * 0.05    = 0.0925
    //   rank2 = 0.05 + 0.85 * 0.0925  = 0.128625
    //   total = 0.271125
    let edges = [(0u32, 1u32), (1, 2)];
    let ranks = run_pagerank::<8>(3, &edges, DanglingMode::Leaky, 300);
    let expected = [0.05f64, 0.0925, 0.128625];
    for i in 0..3 {
        assert!(
            (ranks[i] as f64 - expected[i]).abs() < 1e-5,
            "rank{i} = {} vs {}",
            ranks[i],
            expected[i]
        );
    }
    // Cross-check against the independent f64 leaky iteration.
    let reference = reference_leaky(3, &out_lists(3, &edges), 0.85, 300);
    for i in 0..3 {
        assert!((ranks[i] as f64 - reference[i]).abs() < 1e-5);
    }
}

// ---------------------------------------------------------------------
// (2) Redistribute variant, pinned the same way
// ---------------------------------------------------------------------

#[test]
fn redistributed_two_node_closed_form() {
    // Same graph as the leaky fixture, textbook semantics. Hand-solved:
    //   rank0 = 0.075 + 0.85 * rank1 / 2
    //   rank1 = 0.075 + 0.85 * (rank0 + rank1 / 2),  rank0 + rank1 = 1
    //   => rank0 = 0.5 / 1.425 = 0.350877..., rank1 = 0.649123...
    let edges = [(0u32, 1u32)];
    let ranks = run_pagerank::<8>(2, &edges, DanglingMode::Redistribute, 300);
    assert!(
        (ranks[0] as f64 - 0.3508771929824561).abs() < 1e-5,
        "rank0 = {}",
        ranks[0]
    );
    assert!(
        (ranks[1] as f64 - 0.6491228070175439).abs() < 1e-5,
        "rank1 = {}",
        ranks[1]
    );
    let total: f64 = ranks.iter().map(|r| *r as f64).sum();
    assert!(
        (total - 1.0).abs() < 1e-5,
        "mass conserved: total = {total}"
    );
}

/// The 11-page web from Wikipedia's PageRank article (A=0 .. K=10);
/// node A (0) is dangling. Wikipedia's published values assume the
/// textbook (redistributed) semantics.
fn wiki11_edges() -> Vec<(u32, u32)> {
    vec![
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
    ]
}

#[test]
fn redistributed_wiki11_matches_reference_and_conserves_mass() {
    let edges = wiki11_edges();
    let ranks = run_pagerank::<16>(11, &edges, DanglingMode::Redistribute, 300);
    let reference = reference_redistributed(11, &out_lists(11, &edges), 0.85, 300);
    for i in 0..11 {
        assert!(
            (ranks[i] as f64 - reference[i]).abs() < 1e-4,
            "node {i}: engine {} vs reference {}",
            ranks[i],
            reference[i]
        );
    }
    let total: f64 = ranks.iter().map(|r| *r as f64).sum();
    assert!(
        (total - 1.0).abs() < 1e-3,
        "mass conserved: total = {total}"
    );
    // The leaky run of the same graph (spec_tests pins it separately)
    // must end strictly below: the leak is the whole point of the fork.
    let leaky = run_pagerank::<16>(11, &edges, DanglingMode::Leaky, 300);
    let leaky_total: f64 = leaky.iter().map(|r| *r as f64).sum();
    assert!(
        leaky_total < total - 0.01,
        "leaky {leaky_total} vs redist {total}"
    );
}

// ---------------------------------------------------------------------
// (2b) Differential: leaky vs redistributed, measured
// ---------------------------------------------------------------------

fn karate_directed() -> (u32, Vec<(u32, u32)>) {
    let text = include_str!("fixtures/karate_matrix.txt");
    let rows: Vec<Vec<i64>> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.split_whitespace().map(|x| x.parse().unwrap()).collect())
        .collect();
    let mut directed = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        for (j, _) in rows.iter().enumerate().skip(i + 1) {
            if row[j] >= 1 || rows[j][i] >= 1 {
                directed.push((i as u32, j as u32));
                directed.push((j as u32, i as u32));
            }
        }
    }
    (34, directed)
}

#[test]
fn variants_coincide_on_karate_no_dangling() {
    // Karate is undirected: every vertex has out-degree >= 1, so
    // there is no dangling mass and the two semantics are the same
    // iteration — the runs must agree to float noise.
    let (n, edges) = karate_directed();
    let leaky = run_pagerank::<32>(n, &edges, DanglingMode::Leaky, 100);
    let redist = run_pagerank::<32>(n, &edges, DanglingMode::Redistribute, 100);
    let (max_delta, l1, overlap) = divergence(&leaky, &redist, 10);
    println!(
        "DIVERGENCE karate: max_abs_delta={max_delta:.3e} l1={l1:.3e} top10_overlap={overlap}/10"
    );
    assert!(
        max_delta < 1e-6,
        "no dangling nodes => no divergence: {max_delta:e}"
    );
    assert_eq!(overlap, 10);
}

/// Dangling-heavy synthetic: N=120, only nodes 0..60 emit (3 seeded
/// edges each, targets anywhere); nodes 60..120 are dangling by
/// construction — a 50% dangling fraction.
fn dangling_heavy() -> (u32, Vec<(u32, u32)>) {
    let n = 120u32;
    let mut edges = Vec::new();
    let mut seed = 0x5EED_2501u64;
    for s in 0..60u32 {
        for _ in 0..3 {
            seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let t = (splitmix64(seed) % n as u64) as u32;
            edges.push((s, t));
        }
    }
    (n, edges)
}

#[test]
fn divergence_on_dangling_heavy_synthetic() {
    let (n, edges) = dangling_heavy();
    // Fixture sanity: exactly half the vertices are dangling.
    let out = out_lists(n, &edges);
    assert_eq!(out.iter().filter(|o| o.is_empty()).count(), 60);

    let ticks = 200;
    let leaky = run_pagerank::<512>(n, &edges, DanglingMode::Leaky, ticks);
    let redist = run_pagerank::<512>(n, &edges, DanglingMode::Redistribute, ticks);
    let leaky_total: f64 = leaky.iter().map(|r| *r as f64).sum();
    let redist_total: f64 = redist.iter().map(|r| *r as f64).sum();
    let (max_delta, l1, overlap) = divergence(&leaky, &redist, 10);
    println!(
        "DIVERGENCE synthetic(n=120, dangling=60, ticks={ticks}): \
         leaky_total={leaky_total:.6} redist_total={redist_total:.6} \
         max_abs_delta={max_delta:.6} l1={l1:.6} top10_overlap={overlap}/10"
    );

    // Textbook semantics conserves mass; leaky loses a large share
    // of it when half the graph is dangling.
    assert!(
        (redist_total - 1.0).abs() < 5e-3,
        "redistributed total = {redist_total}"
    );
    assert!(
        leaky_total < redist_total - 0.05,
        "leaky total = {leaky_total}"
    );
    // The divergence is real, not float noise — if this ever fails,
    // the fixture has stopped exercising the semantic fork.
    assert!(max_delta > 0.005, "max_abs_delta = {max_delta}");
    assert!(l1 > 0.05, "l1 = {l1}");

    // Both variants also agree with their own independent f64
    // references on this graph (the divergence is semantics, not bugs).
    let reference_l = reference_leaky(n as usize, &out, 0.85, ticks as usize);
    let reference_r = reference_redistributed(n as usize, &out, 0.85, ticks as usize);
    for i in 0..n as usize {
        assert!(
            (leaky[i] as f64 - reference_l[i]).abs() < 1e-4,
            "leaky node {i}"
        );
        assert!(
            (redist[i] as f64 - reference_r[i]).abs() < 1e-4,
            "redist node {i}"
        );
    }
}
