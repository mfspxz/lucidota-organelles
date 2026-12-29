//! The checker: the engine's contract is the general metamorphic
//! relation R(G, T(G), F(G), F(T(G))) (Chen et al. 2018, Def. 1, via
//! BABEL-VERIFY §5). Each transform class instantiates R:
//!   REVERSIBLE — R is the invariance round-trip
//!     T^-1(F(T(G))) == F(G), legitimate because every conclusion
//!     type in this slice is representation-bearing (indexed
//!     rankings / partitions / booleans). A scalar or free-text
//!     conclusion must use the direct output relation instead; no
//!     such conclusion type exists in this slice, and the Conclusion
//!     enum is the enforcement point if one is ever added.
//!   LOSSY — R is a bounded-abstraction-error predicate; the
//!     residual is the measurement (zoom residual metric), and a
//!     residual above LOSSY_RESIDUAL_MAX is a FAIL, not a
//!     measurement: an abstraction that destroys most of what it
//!     abstracts is a wrong answer, and the gate must be able to
//!     say so (LB-03). A lossy check with nothing to measure —
//!     an empty retained set, no pairs, no retained rank mass —
//!     is VACUOUS, never a passing residual, and a non-finite
//!     residual fails closed (LB-13).
//!   MUTATION — R is an appropriateness predicate: the conclusion
//!     must change in exactly the way the mutation licenses.
//!
//! The cycle oracle here (Kahn's algorithm) is a different method
//! from the cycle subject (DFS colouring), so their agreement is
//! differential evidence, not the same code agreeing with itself.

use crate::graph::Graph;
use crate::subjects::Conclusion;
use crate::transforms::{Aux, Class, Outcome};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Verdict {
    Pass,
    Fail,
    Measured,
    NotApplicable,
    /// The check had nothing to measure — an empty retained set,
    /// zero retained rank mass, no pairs to compare. A vacuous
    /// measurement is NOT a passing measurement: before the LB-13
    /// fix it surfaced as residual 0.0 / MEASURED (perfect
    /// agreement over nothing), or as a NaN residual that compared
    /// false against the threshold and also passed. Vacuous is a
    /// distinct verdict and fails the batch (see runner).
    Vacuous,
}

impl Verdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Verdict::Pass => "PASS",
            Verdict::Fail => "FAIL",
            Verdict::Measured => "MEASURED",
            Verdict::NotApplicable => "NOT-APPLICABLE",
            Verdict::Vacuous => "VACUOUS",
        }
    }
}

pub struct CheckResult {
    pub verdict: Verdict,
    pub residual: Option<f64>,
    pub drift: Option<f64>,
    pub detail: String,
}

fn pass(detail: &str) -> CheckResult {
    CheckResult {
        verdict: Verdict::Pass,
        residual: None,
        drift: None,
        detail: detail.to_string(),
    }
}

fn fail(detail: String) -> CheckResult {
    CheckResult {
        verdict: Verdict::Fail,
        residual: None,
        drift: None,
        detail,
    }
}

fn measured(residual: f64, detail: &str) -> CheckResult {
    CheckResult {
        verdict: Verdict::Measured,
        residual: Some(residual),
        drift: None,
        detail: detail.to_string(),
    }
}

/// A check that measured nothing. Carries no residual: there is
/// no number, and inventing one (0.0) is exactly the LB-13 defect.
fn vacuous(detail: String) -> CheckResult {
    CheckResult {
        verdict: Verdict::Vacuous,
        residual: None,
        drift: None,
        detail,
    }
}

/// DERIVED residual threshold for the LOSSY class (LB-03 fix).
/// This bound is computed from measurement, not picked; a previous
/// hand-chosen constant was rejected by the operator as
/// self-certification. The derivation:
///
///   LOSSY_RESIDUAL_MAX = LOSSY_NOISE_FLOOR + LOSSY_SAFETY_MARGIN
///
/// NOISE FLOOR (measured): the reversible transform classes are
/// exact-equality checks — a passing reversible test IS a
/// zero-disagreement measurement of this apparatus (engine +
/// subjects + checker). In the banked batch-002 receipts
/// (receipts/batch-002.jsonl), all 2,016 reversible tests passed
/// (invariance_failure_rate 0 on every reversible transform), so
/// the demonstrated noise floor of the measurement apparatus is
/// exactly 0. Corroborating: in batch-001 the reversible classes
/// produced 73 hard FAILs (real engine bugs) and no near-zero
/// "noisy pass" mode — this apparatus either agrees exactly or
/// fails loudly. Hence NF = 0.0, and every nonzero lossy residual
/// is real abstraction error, not measurement noise.
///
/// SAFETY MARGIN (derived from the suite): the pair-disagreement
/// residual is a fraction of the C(n,2) co-membership pairs.
/// The margin is the pair footprint of ONE node in the largest
/// graph in the suite — karate, n = 34 (graph.rs asserts
/// rows.len() == 34): one wholly misplaced node flips its n-1
/// pairs, a fraction (n-1)/C(n,2) = 2/n = 2/34 ≈ 0.0588 of all
/// pairs. The gate therefore tolerates abstraction error up to
/// roughly one node's worth of co-membership in the largest test
/// graph, and no more. For the boolean residual (0/1) any
/// disagreement exceeds the bound; for rank L1 (range [0,2]) the
/// same bound is proportionally stricter, which is intended.
///
/// FALSIFIERS — the derivation is wrong, and must be redone, if:
///   (a) a provably lossless zoom (e.g. zoom_in retaining the
///       full graph, where the correct residual is 0 by
///       construction) ever measures above this threshold;
///   (b) the suite's largest graph changes size — the margin's
///       input n = 34 is named here so an auditor can check it
///       against graph.rs;
///   (c) reversible classes ever exhibit a nonzero-but-passing
///       disagreement mode, i.e. the noise floor is not 0.
///
/// CONSEQUENCE, stated plainly: under this derived threshold the
/// banked batch-002 data FAILS — 238 of its 576 lossy tests exceed
/// it (zoom_in 46, zoom_out 192; residual_max 0.761 and 1.0). The
/// threshold was not tuned to acquit that data.
pub const LOSSY_NOISE_FLOOR: f64 = 0.0;
pub const LOSSY_SAFETY_MARGIN: f64 = 2.0 / 34.0; // (n-1)/C(n,2) = 2/n, n = 34 (karate)
pub const LOSSY_RESIDUAL_MAX: f64 = LOSSY_NOISE_FLOOR + LOSSY_SAFETY_MARGIN;

/// Verdict for a lossy check: MEASURED at or below
/// LOSSY_RESIDUAL_MAX, FAIL above it. The residual is recorded
/// either way, so an over-threshold result banks a regression
/// fixture exactly like any other failure.
///
/// FAIL CLOSED on a non-finite residual (LB-13): NaN compares
/// false against every bound, so `NaN > LOSSY_RESIDUAL_MAX` is
/// false and a NaN residual used to fall through to MEASURED —
/// a poisoned computation passing as a measurement. A non-finite
/// residual is not a measurement at all; it is a FAIL, and it
/// records no residual value (a NaN/inf in the receipts would
/// corrupt the JSONL and masquerade as data downstream).
fn lossy_verdict(residual: f64, detail: &str) -> CheckResult {
    if !residual.is_finite() {
        CheckResult {
            verdict: Verdict::Fail,
            residual: None,
            drift: None,
            detail: format!(
                "{} — non-finite residual ({}): the measurement computation produced no number; failing closed rather than passing a poisoned residual",
                detail, residual
            ),
        }
    } else if residual > LOSSY_RESIDUAL_MAX {
        CheckResult {
            verdict: Verdict::Fail,
            residual: Some(residual),
            drift: None,
            detail: format!(
                "{} — residual {} exceeds LOSSY_RESIDUAL_MAX {}: abstraction error too large to be a measurement; the abstracted conclusion is a different answer",
                detail, residual, LOSSY_RESIDUAL_MAX
            ),
        }
    } else {
        measured(residual, detail)
    }
}

/// Independent cycle oracle: Kahn's topological elimination.
pub fn oracle_has_cycle(arcs: &[(u32, u32)], n: u32) -> bool {
    let mut indeg = vec![0usize; n as usize];
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
    for &(u, v) in arcs {
        indeg[v as usize] += 1;
        adj[u as usize].push(v);
    }
    let mut queue: Vec<u32> = (0..n).filter(|&i| indeg[i as usize] == 0).collect();
    let mut removed = 0usize;
    while let Some(u) = queue.pop() {
        removed += 1;
        for &w in &adj[u as usize] {
            indeg[w as usize] -= 1;
            if indeg[w as usize] == 0 {
                queue.push(w);
            }
        }
    }
    removed < n as usize
}

fn block_ids(blocks: &[Vec<u32>], n: u32) -> Vec<i64> {
    let mut ids = vec![-1i64; n as usize];
    for (bi, b) in blocks.iter().enumerate() {
        for &x in b {
            ids[x as usize] = bi as i64;
        }
    }
    ids
}

/// Fraction of unordered pairs whose co-membership disagrees between
/// two partitions of the same item set (items given as indices into
/// both partitions via `to_a` / `to_b` index maps; here both
/// partitions are over original node indices).
///
/// Returns None when there are no pairs to compare (fewer than two
/// items): the disagreement over an empty pair set is undefined,
/// NOT zero. Before the LB-13 fix this returned 0.0, so a zoom
/// retaining nothing measured "perfect agreement over nothing"
/// and passed as MEASURED.
fn pair_disagreement(items: &[u32], same_a: &[i64], same_b: &[i64]) -> Option<f64> {
    let mut total = 0u64;
    let mut disagree = 0u64;
    for i in 0..items.len() {
        for j in (i + 1)..items.len() {
            let (a, b) = (items[i], items[j]);
            total += 1;
            if (same_a[a as usize] == same_a[b as usize])
                != (same_b[a as usize] == same_b[b as usize])
            {
                disagree += 1;
            }
        }
    }
    if total == 0 {
        None
    } else {
        Some(disagree as f64 / total as f64)
    }
}

fn l1(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs()).sum()
}

pub fn check(
    class: Class,
    base_graph: &Graph,
    base: &Conclusion,
    base_full: Option<&[f64]>,
    outcome: &Outcome,
    mutated: &Conclusion,
    mutated_full: Option<&[f64]>,
) -> CheckResult {
    match class {
        Class::Reversible => {
            let decoded = mutated.map_nodes(&outcome.decode);
            if decoded.canonical() == base.canonical() {
                pass("round-trip equality holds")
            } else {
                fail(format!(
                    "representation failure: decoded {} != base {}",
                    decoded.canonical(),
                    base.canonical()
                ))
            }
        }
        Class::Lossy => check_lossy(base_graph, base, base_full, outcome, mutated, mutated_full),
        Class::Mutation => check_mutation(base, base_full, outcome, mutated, mutated_full),
    }
}

fn check_lossy(
    base_graph: &Graph,
    base: &Conclusion,
    base_full: Option<&[f64]>,
    outcome: &Outcome,
    mutated: &Conclusion,
    mutated_full: Option<&[f64]>,
) -> CheckResult {
    match &outcome.aux {
        Aux::ZoomIn { retained } => {
            let n = base_graph.n();
            match (base, mutated) {
                (Conclusion::Ranking(_), Conclusion::Ranking(_)) => {
                    let bf = base_full.expect("ranking subject gives full ranks");
                    let mf = mutated_full.expect("ranking subject gives full ranks");
                    let retained_mass: f64 = retained.iter().map(|&i| bf[i as usize]).sum();
                    if retained.is_empty() || !retained_mass.is_finite() || retained_mass <= 0.0 {
                        // LB-13: renormalising over an empty (or
                        // zero-mass) retained set divides by zero;
                        // the NaN/inf residual that produced used
                        // to pass lossy_verdict as a measurement.
                        // Nothing retained = nothing measured.
                        vacuous(format!(
                            "zoom-in rank residual: retained set carries no measurable rank mass ({} retained node(s), retained mass {}) — nothing was measured",
                            retained.len(),
                            retained_mass
                        ))
                    } else {
                        let restricted: Vec<f64> = retained
                            .iter()
                            .map(|&i| bf[i as usize] / retained_mass)
                            .collect();
                        lossy_verdict(
                            l1(&restricted, mf),
                            "zoom-in rank residual: L1(renormalized base ranks on retained region, zoomed ranks)",
                        )
                    }
                }
                (Conclusion::Partition(bb), Conclusion::Partition(mb)) => {
                    // Map zoom blocks back to original indices.
                    let mapped: Vec<Vec<u32>> = mb
                        .iter()
                        .map(|b| b.iter().map(|&zi| retained[zi as usize]).collect())
                        .collect();
                    let ids_base = block_ids(bb, n);
                    let ids_zoom = block_ids(&mapped, n);
                    match pair_disagreement(retained, &ids_base, &ids_zoom) {
                        Some(residual) => lossy_verdict(
                            residual,
                            "zoom-in partition residual: pair co-membership disagreement on retained region",
                        ),
                        None => vacuous(format!(
                            "zoom-in partition residual: retained set has {} node(s), no pairs to compare — nothing was measured",
                            retained.len()
                        )),
                    }
                }
                (Conclusion::Bool(_), Conclusion::Bool(mb)) => {
                    if retained.is_empty() {
                        // LB-13: agreement with the oracle over an
                        // empty graph is agreement over nothing.
                        vacuous(
                            "zoom-in cycle residual: retained set is empty — agreement with the oracle over an empty graph measures nothing"
                                .to_string(),
                        )
                    } else {
                        // The zoomed graph IS the induced subgraph; the
                        // oracle states what its cycle presence must be.
                        let retained_set: Vec<bool> = {
                            let mut s = vec![false; n as usize];
                            for &i in retained {
                                s[i as usize] = true;
                            }
                            s
                        };
                        let induced: Vec<(u32, u32)> = base_graph
                            .canonical_arcs()
                            .into_iter()
                            .filter(|&(u, v)| retained_set[u as usize] && retained_set[v as usize])
                            .collect();
                        // Oracle runs on the induced arc set with indices
                        // remapped densely.
                        let mut remap = vec![0u32; n as usize];
                        for (zi, &old) in retained.iter().enumerate() {
                            remap[old as usize] = zi as u32;
                        }
                        let induced_remapped: Vec<(u32, u32)> = induced
                            .iter()
                            .map(|&(u, v)| (remap[u as usize], remap[v as usize]))
                            .collect();
                        let expected = oracle_has_cycle(&induced_remapped, retained.len() as u32);
                        let residual = if *mb == expected { 0.0 } else { 1.0 };
                        lossy_verdict(
                            residual,
                            "zoom-in cycle residual: 0 iff subject agrees with independent oracle on the retained region",
                        )
                    }
                }
                _ => fail("conclusion type changed under zoom-in".to_string()),
            }
        }
        Aux::ZoomOut { node_to_super } => {
            let n = base_graph.n();
            match (base, mutated) {
                (Conclusion::Ranking(_), Conclusion::Ranking(_)) => {
                    let bf = base_full.expect("ranking subject gives full ranks");
                    let mf = mutated_full.expect("ranking subject gives full ranks");
                    let mut masses = vec![0.0f64; mf.len()];
                    for i in 0..n {
                        masses[node_to_super[i as usize] as usize] += bf[i as usize];
                    }
                    lossy_verdict(
                        l1(&masses, mf),
                        "zoom-out rank residual: L1(base rank mass per group, quotient ranks)",
                    )
                }
                (Conclusion::Partition(bb), Conclusion::Partition(_)) => {
                    let ids_base = block_ids(bb, n);
                    let ids_super: Vec<i64> = node_to_super.iter().map(|&s| s as i64).collect();
                    let items: Vec<u32> = (0..n).collect();
                    match pair_disagreement(&items, &ids_base, &ids_super) {
                        Some(residual) => lossy_verdict(
                            residual,
                            "zoom-out partition residual: pair disagreement between components and group quotient",
                        ),
                        None => vacuous(format!(
                            "zoom-out partition residual: graph has {} node(s), no pairs to compare — nothing was measured",
                            n
                        )),
                    }
                }
                (Conclusion::Bool(bb), Conclusion::Bool(mb)) => {
                    let residual = if bb == mb { 0.0 } else { 1.0 };
                    lossy_verdict(residual, "zoom-out cycle residual: quotient cycle presence vs original (abstraction can create cycles via intra-group arcs)")
                }
                _ => fail("conclusion type changed under zoom-out".to_string()),
            }
        }
        _ => fail("lossy transform without zoom aux".to_string()),
    }
}

fn check_mutation(
    base: &Conclusion,
    base_full: Option<&[f64]>,
    outcome: &Outcome,
    mutated: &Conclusion,
    mutated_full: Option<&[f64]>,
) -> CheckResult {
    match &outcome.aux {
        Aux::Injected { orig_n } => {
            let orig_n = *orig_n;
            match (base, mutated) {
                (Conclusion::Partition(bb), Conclusion::Partition(mb)) => {
                    let orig_blocks: Vec<Vec<u32>> = mb
                        .iter()
                        .filter(|b| b.iter().all(|&x| x < orig_n))
                        .cloned()
                        .collect();
                    let mixed = mb
                        .iter()
                        .any(|b| b.iter().any(|&x| x < orig_n) && b.iter().any(|&x| x >= orig_n));
                    if mixed {
                        fail("injected nodes merged into an original component".to_string())
                    } else if orig_blocks == *bb {
                        pass("original partition preserved exactly; injected nodes form their own components")
                    } else {
                        fail(format!(
                            "original partition changed under irrelevant injection: {} vs base {}",
                            Conclusion::Partition(orig_blocks).canonical(),
                            base.canonical()
                        ))
                    }
                }
                (Conclusion::Bool(bb), Conclusion::Bool(mb)) => {
                    if *bb && !*mb {
                        fail("a cycle vanished after adding nodes".to_string())
                    } else if !*bb && *mb {
                        // The new cycle must live entirely in the
                        // injected part.
                        let arcs = outcome.graph.canonical_arcs();
                        let injected_arcs: Vec<(u32, u32)> = arcs
                            .iter()
                            .cloned()
                            .filter(|&(u, v)| u >= orig_n && v >= orig_n)
                            .map(|(u, v)| (u - orig_n, v - orig_n))
                            .collect();
                        let m = outcome.graph.n() - orig_n;
                        if oracle_has_cycle(&injected_arcs, m) {
                            pass("new cycle is entirely inside the injected subgraph")
                        } else {
                            fail(
                                "cycle appeared that is not attributable to the injected subgraph"
                                    .to_string(),
                            )
                        }
                    } else {
                        pass("cycle presence unchanged by irrelevant injection")
                    }
                }
                (Conclusion::Ranking(_), Conclusion::Ranking(_)) => {
                    let bf = base_full.expect("full ranks");
                    let mf = mutated_full.expect("full ranks");
                    let mass: f64 = mf.iter().sum();
                    if (mass - 1.0).abs() > 1e-9 {
                        return fail(format!("rank mass not conserved: {}", mass));
                    }
                    let order_of = |full: &[f64], upto: u32| -> Vec<u32> {
                        let mut idx: Vec<u32> = (0..upto).collect();
                        idx.sort_by(|&a, &b| {
                            full[b as usize]
                                .partial_cmp(&full[a as usize])
                                .unwrap()
                                .then_with(|| a.cmp(&b))
                        });
                        idx
                    };
                    if order_of(bf, orig_n) == order_of(mf, orig_n) {
                        pass("original nodes' relative rank order preserved under dilution")
                    } else {
                        fail("irrelevant injection reordered the original nodes".to_string())
                    }
                }
                _ => fail("conclusion type changed under injection".to_string()),
            }
        }
        Aux::Removed { .. } => match (base, mutated) {
            (Conclusion::Partition(bb), Conclusion::Partition(mb)) => {
                let ok = mb.iter().all(|new_block| {
                    bb.iter()
                        .any(|old_block| new_block.iter().all(|x| old_block.contains(x)))
                });
                if ok {
                    pass("partition refined (removal only splits)")
                } else {
                    fail("removal merged components — impossible without adding arcs".to_string())
                }
            }
            (Conclusion::Bool(bb), Conclusion::Bool(mb)) => {
                if *mb && !*bb {
                    fail("a cycle appeared after removing arcs — impossible".to_string())
                } else {
                    pass("cycle presence monotone under removal")
                }
            }
            (Conclusion::Ranking(_), Conclusion::Ranking(_)) => {
                let bf = base_full.expect("full ranks");
                let mf = mutated_full.expect("full ranks");
                let mass: f64 = mf.iter().sum();
                let drift = l1(bf, mf);
                let mut r = if (mass - 1.0).abs() <= 1e-9 {
                    pass("rank mass conserved under removal; drift recorded")
                } else {
                    fail(format!("rank mass not conserved after removal: {}", mass))
                };
                r.drift = Some(drift);
                r
            }
            _ => fail("conclusion type changed under removal".to_string()),
        },
        Aux::Contradiction {
            u,
            v,
            cross_component,
            closes_cycle,
            noop,
        } => {
            if *noop {
                return CheckResult {
                    verdict: Verdict::NotApplicable,
                    residual: None,
                    drift: None,
                    detail: "no contested arc exists for this graph (complete reachability)"
                        .to_string(),
                };
            }
            match (base, mutated) {
                (Conclusion::Partition(bb), Conclusion::Partition(mb)) => {
                    if *cross_component {
                        // Expected: exactly the blocks of u and v merge.
                        let mut expected: Vec<Vec<u32>> = Vec::new();
                        let mut merged: Vec<u32> = Vec::new();
                        for b in bb {
                            if b.contains(u) || b.contains(v) {
                                merged.extend(b.iter());
                            } else {
                                expected.push(b.clone());
                            }
                        }
                        merged.sort_unstable();
                        expected.push(merged);
                        expected.sort_by_key(|b| b[0]);
                        if *mb == expected {
                            pass("contested arc merged exactly the two components it connects")
                        } else {
                            fail(format!(
                                "partition after contradiction is not the licensed merge: {} vs expected {}",
                                mutated.canonical(),
                                Conclusion::Partition(expected).canonical()
                            ))
                        }
                    } else if mb == bb {
                        pass("partition unchanged by a cycle-closing arc (same component)")
                    } else {
                        fail(
                            "partition changed although the contested arc is intra-component"
                                .to_string(),
                        )
                    }
                }
                (Conclusion::Bool(_), Conclusion::Bool(mb)) => {
                    let arcs = outcome.graph.canonical_arcs();
                    let expected = oracle_has_cycle(&arcs, outcome.graph.n());
                    if *closes_cycle && !expected {
                        fail("transform bug: the injected arc did not close a cycle".to_string())
                    } else if *mb == expected {
                        pass("cycle verdict tracks the contested arc (independent oracle agrees)")
                    } else {
                        fail(
                            "cycle verdict disagrees with independent oracle after contradiction"
                                .to_string(),
                        )
                    }
                }
                (Conclusion::Ranking(_), Conclusion::Ranking(_)) => {
                    let bf = base_full.expect("full ranks");
                    let mf = mutated_full.expect("full ranks");
                    let mass: f64 = mf.iter().sum();
                    let drift = l1(bf, mf);
                    let mut r = if (mass - 1.0).abs() <= 1e-9 {
                        pass("rank mass conserved under contradiction; drift recorded")
                    } else {
                        fail(format!(
                            "rank mass not conserved after contradiction: {}",
                            mass
                        ))
                    };
                    r.drift = Some(drift);
                    r
                }
                _ => fail("conclusion type changed under contradiction".to_string()),
            }
        }
        _ => fail("mutation transform without mutation aux".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph;

    /// LB-03 regression: the lossy class must be able to fail.
    /// Boundary behaviour of the threshold itself.
    #[test]
    fn lossy_threshold_boundary() {
        assert_eq!(lossy_verdict(0.0, "x").verdict, Verdict::Measured);
        assert_eq!(
            lossy_verdict(LOSSY_RESIDUAL_MAX, "x").verdict,
            Verdict::Measured,
            "residual exactly at the bound is still a measurement"
        );
        let over = lossy_verdict(LOSSY_RESIDUAL_MAX + 1e-9, "x");
        assert_eq!(over.verdict, Verdict::Fail);
        assert_eq!(
            over.residual,
            Some(LOSSY_RESIDUAL_MAX + 1e-9),
            "an over-threshold FAIL still records its residual"
        );
    }

    /// LB-03 counterexample shape, end to end through check(): a
    /// subject whose zoom-out cycle verdict flatly disagrees with
    /// the base conclusion (residual 1.0, total disagreement) must
    /// FAIL — before the fix this was MEASURED and the batch gate
    /// passed.
    #[test]
    fn lossy_total_disagreement_fails() {
        let g = graph::builder("cycle6").unwrap();
        let outcome = Outcome {
            graph: g.clone(),
            decode: Vec::new(),
            aux: Aux::ZoomOut {
                node_to_super: vec![0; 6],
            },
        };
        let r = check(
            Class::Lossy,
            &g,
            &Conclusion::Bool(true),
            None,
            &outcome,
            &Conclusion::Bool(false),
            None,
        );
        assert_eq!(r.verdict, Verdict::Fail);
        assert_eq!(r.residual, Some(1.0));

        let ok = check(
            Class::Lossy,
            &g,
            &Conclusion::Bool(true),
            None,
            &outcome,
            &Conclusion::Bool(true),
            None,
        );
        assert_eq!(ok.verdict, Verdict::Measured);
        assert_eq!(ok.residual, Some(0.0));
    }

    /// LB-03, zoom-in arm: the subject disagrees with the
    /// independent Kahn oracle on the retained region (the red
    /// team's constant-false subject on cycle6). Residual 1.0 must
    /// FAIL; agreement stays MEASURED.
    #[test]
    fn lossy_oracle_disagreement_fails() {
        let g = graph::builder("cycle6").unwrap();
        let outcome = Outcome {
            graph: g.clone(),
            decode: Vec::new(),
            aux: Aux::ZoomIn {
                retained: (0..6).collect(),
            },
        };
        let r = check(
            Class::Lossy,
            &g,
            &Conclusion::Bool(true),
            None,
            &outcome,
            &Conclusion::Bool(false),
            None,
        );
        assert_eq!(r.verdict, Verdict::Fail);
        assert_eq!(r.residual, Some(1.0));

        let ok = check(
            Class::Lossy,
            &g,
            &Conclusion::Bool(true),
            None,
            &outcome,
            &Conclusion::Bool(true),
            None,
        );
        assert_eq!(ok.verdict, Verdict::Measured);
        assert_eq!(ok.residual, Some(0.0));
    }
}

#[cfg(test)]
mod lb13_tests {
    use super::*;
    use crate::graph;

    fn zoom_in(retained: Vec<u32>, g: &Graph) -> Outcome {
        Outcome {
            graph: g.clone(),
            decode: Vec::new(),
            aux: Aux::ZoomIn { retained },
        }
    }

    /// LB-13, unit level: disagreement over an empty pair set is
    /// undefined (None), not 0.0. Before the fix this returned
    /// Some-equivalent 0.0 and the caller reported MEASURED.
    #[test]
    fn pair_disagreement_empty_is_none() {
        let ids = vec![0i64; 6];
        assert_eq!(pair_disagreement(&[], &ids, &ids), None);
        assert_eq!(pair_disagreement(&[3], &ids, &ids), None);
        // Non-empty cases still measure: one pair, agreeing and not.
        let same = vec![0i64, 0, 0, 0, 0, 0];
        let split = vec![0i64, 1, 0, 0, 0, 0];
        assert_eq!(pair_disagreement(&[0, 1], &same, &same), Some(0.0));
        assert_eq!(pair_disagreement(&[0, 1], &same, &split), Some(1.0));
    }

    /// LB-13: a non-finite residual fails closed. NaN compares
    /// false against the threshold, so before the fix it fell
    /// through to MEASURED.
    #[test]
    fn lossy_verdict_nonfinite_fails_closed() {
        let nan = lossy_verdict(f64::NAN, "x");
        assert_eq!(nan.verdict, Verdict::Fail);
        assert_eq!(nan.residual, None, "a NaN must not be recorded as data");
        let inf = lossy_verdict(f64::INFINITY, "x");
        assert_eq!(inf.verdict, Verdict::Fail);
        assert_eq!(inf.residual, None);
    }

    /// LB-13, partition arm: a zoom retaining nothing (or a
    /// single node — no pairs exist) is VACUOUS, not MEASURED 0.0.
    #[test]
    fn zoomin_partition_empty_retained_is_vacuous() {
        let g = graph::builder("cycle6").unwrap();
        let base = Conclusion::Partition(vec![vec![0, 1, 2, 3, 4, 5]]);

        let r = check(
            Class::Lossy,
            &g,
            &base,
            None,
            &zoom_in(vec![], &g),
            &Conclusion::Partition(vec![]),
            None,
        );
        assert_eq!(r.verdict, Verdict::Vacuous);
        assert_eq!(r.residual, None);

        let r = check(
            Class::Lossy,
            &g,
            &base,
            None,
            &zoom_in(vec![2], &g),
            &Conclusion::Partition(vec![vec![0]]),
            None,
        );
        assert_eq!(r.verdict, Verdict::Vacuous);
        assert_eq!(r.residual, None);
    }

    /// LB-13, ranking arm: an empty retained set is VACUOUS.
    #[test]
    fn zoomin_ranking_empty_retained_is_vacuous() {
        let g = graph::builder("cycle6").unwrap();
        let bf = vec![1.0 / 6.0; 6];
        let mf: Vec<f64> = vec![];
        let r = check(
            Class::Lossy,
            &g,
            &Conclusion::Ranking(vec![]),
            Some(&bf),
            &zoom_in(vec![], &g),
            &Conclusion::Ranking(vec![]),
            Some(&mf),
        );
        assert_eq!(r.verdict, Verdict::Vacuous);
        assert_eq!(r.residual, None);
    }

    /// LB-13, the NaN shape end to end: retained nodes carrying
    /// zero rank mass make the renormalisation 0/0 = NaN. Before
    /// the fix the NaN residual passed as MEASURED; now the check
    /// is VACUOUS and records no residual.
    #[test]
    fn zoomin_ranking_zero_mass_is_vacuous_not_nan_pass() {
        let g = graph::builder("cycle6").unwrap();
        let bf = vec![0.0; 6];
        let mf = vec![0.0, 0.0];
        let r = check(
            Class::Lossy,
            &g,
            &Conclusion::Ranking(vec![]),
            Some(&bf),
            &zoom_in(vec![0, 1], &g),
            &Conclusion::Ranking(vec![]),
            Some(&mf),
        );
        assert_eq!(r.verdict, Verdict::Vacuous);
        assert_eq!(r.residual, None);
    }

    /// LB-13, cycle arm: agreement with the oracle over an empty
    /// retained region measured 0.0 / MEASURED before the fix.
    #[test]
    fn zoomin_bool_empty_retained_is_vacuous() {
        let g = graph::builder("cycle6").unwrap();
        let r = check(
            Class::Lossy,
            &g,
            &Conclusion::Bool(false),
            None,
            &zoom_in(vec![], &g),
            &Conclusion::Bool(false),
            None,
        );
        assert_eq!(r.verdict, Verdict::Vacuous);
        assert_eq!(r.residual, None);
    }

    /// The legitimate path is untouched: a real retained region
    /// still measures — 0.0 on agreement, and a real disagreement
    /// still produces its residual and FAILs over threshold.
    #[test]
    fn zoomin_partition_legitimate_measurement_still_measures() {
        let g = graph::builder("cycle6").unwrap();
        let base = Conclusion::Partition(vec![vec![0, 1, 2, 3, 4, 5]]);
        let outcome = zoom_in((0..6).collect(), &g);

        let ok = check(
            Class::Lossy,
            &g,
            &base,
            None,
            &outcome,
            &Conclusion::Partition(vec![vec![0, 1, 2, 3, 4, 5]]),
            None,
        );
        assert_eq!(ok.verdict, Verdict::Measured);
        assert_eq!(ok.residual, Some(0.0));

        // Splitting one block into two disagrees on the 3x3 = 9
        // cross pairs of C(6,2) = 15: residual 0.6, over threshold.
        let split = check(
            Class::Lossy,
            &g,
            &base,
            None,
            &outcome,
            &Conclusion::Partition(vec![vec![0, 1, 2], vec![3, 4, 5]]),
            None,
        );
        assert_eq!(split.verdict, Verdict::Fail);
        assert_eq!(split.residual, Some(0.6));
    }

    /// Legitimate ranking measurement still measures.
    #[test]
    fn zoomin_ranking_legitimate_measurement_still_measures() {
        let g = graph::builder("cycle6").unwrap();
        let bf = vec![0.5, 0.25, 0.25, 0.0, 0.0, 0.0];
        let mf = vec![0.5, 0.25, 0.25];
        let r = check(
            Class::Lossy,
            &g,
            &Conclusion::Ranking(vec![]),
            Some(&bf),
            &zoom_in(vec![0, 1, 2], &g),
            &Conclusion::Ranking(vec![]),
            Some(&mf),
        );
        assert_eq!(r.verdict, Verdict::Measured);
        assert_eq!(r.residual, Some(0.0));
    }
}
