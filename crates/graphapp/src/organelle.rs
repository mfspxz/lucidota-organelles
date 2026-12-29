//! graphapp as a native organelle (`gk`, registry rows 56-60): the
//! deterministic tick engine + actor classes (PageRank / Ledger /
//! Counter, rows 56/57), the self-correction substrate with its
//! from-scratch oracle (row 58), and the merge Governor with kernel
//! decision export (rows 59/60), behind the host membrane.
//!
//! Every op is a pure, bounded, deterministic run over caller data:
//! no state, no paths, no caps, ReadOnly. Inputs are fail-closed
//! bounded (actors, edges, ticks, proposals) so a membrane call
//! cannot turn the substrate into an unbounded compute sink. The
//! journal chain is verified inside each engine op and its head
//! digest returned, so the receipt commits to a replayable run.
//! Compiled only under `governed` (row 60's kernel export needs
//! ref-guards); the default substrate build stays dependency-free.

use crate::backend::SequentialBackend;
use crate::classes::{
    AccountState, Counter, DanglingMode, Ledger, PageRank, Ping, PrState, ENDOWMENT,
};
use crate::engine::Engine;
use crate::journal::verify_chain;
use crate::merge::{
    Governor, GovernorPolicy, GraphSnapshot, MergeKind, MergeProposal, NodeSnapshot,
    ProposalPayload, PropositionContext, Verdict, HOST_PROPOSER,
};
use crate::selfcorrect::run_correction_scenario;
use crate::util::hex32;
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::atomic::Ordering;
use std::sync::Arc;

const MAX_ACTORS: u64 = 1024;
const MAX_EDGES: usize = 16384;
const MAX_TICKS: u64 = 1000;
const MAX_PROPOSALS: usize = 256;

pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "graphapp".to_string(),
        codon: "gk".to_string(),
        version: "0.1.0".to_string(),
        description: "deterministic graph-as-app tick engine (rows 56/57: pagerank/ledger/counter classes, snapshot isolation, hash-chained journal verified per run) + self-correction scenario vs from-scratch oracle (row 58) + merge Governor with ref-guards kernel decision export (rows 59/60)".to_string(),
        contracts: vec![
            Contract { op: "pagerank".to_string(), description: "run PageRank actor class for ticks power iterations over caller edges; dangling leaky (default, spec form) or redistribute; returns ranks, mass, journal head".to_string(), input_schema: json!({"type":"object","required":["n","edges"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "ledger".to_string(), description: "run double-entry Ledger class, stop generation, drain; returns balances and exact conservation verdict".to_string(), input_schema: json!({"type":"object","required":["n"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "counter".to_string(), description: "inject one counted host ping into the Counter ring and run ticks; returns per-actor counts".to_string(), input_schema: json!({"type":"object","required":["n"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "correct".to_string(), description: "run the self-correction scenario (seed default 2501): build, one evidence correction, settle; cone locality + oracle mismatch report".to_string(), input_schema: json!({"type":"object","required":[]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
            Contract { op: "govern".to_string(), description: "submit CorrectEvidence proposals to the merge Governor, select once, export decisions under ref-guards kernel records+claims law and verify the chain".to_string(), input_schema: json!({"type":"object","required":["nodes","proposals"]}), mutation_class: Some(MutationClass::ReadOnly), required_capability: None },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Candidate,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

pub struct GraphappOrganelle {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(GraphappOrganelle {
        manifest: manifest(),
    })
}

fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::failed(m.into())
}

fn bounded_u64(
    input: &Value,
    field: &str,
    default: u64,
    lo: u64,
    hi: u64,
) -> Result<u64, OrganelleError> {
    let v = match input.get(field) {
        None | Some(Value::Null) => default,
        Some(x) => x
            .as_u64()
            .ok_or_else(|| err(format!("{field} requires an unsigned integer")))?,
    };
    if v < lo || v > hi {
        return Err(err(format!("{field} must be {lo}..={hi}, got {v}")));
    }
    Ok(v)
}

fn actors(input: &Value) -> Result<u32, OrganelleError> {
    Ok(bounded_u64(input, "n", 0, 1, MAX_ACTORS)? as u32)
}

fn journal_json<A: crate::engine::ActorClass, B: crate::backend::Backend, const C: usize>(
    eng: &Engine<A, B, C>,
) -> Value {
    let verified = verify_chain(eng.journal()).is_ok();
    json!({
        "backend": eng.backend_name(),
        "ticks": eng.tick_count(),
        "journal_records": eng.journal().len(),
        "journal_head": eng.journal().last().map(|r| hex32(&r.digest)),
        "journal_verified": verified,
        "processed_total": eng.processed_total(),
        "dropped_total": eng.dropped_total(),
        "injected_total": eng.injected_total(),
        "bytes_per_actor": eng.bytes_per_actor(),
    })
}

fn pagerank(input: &Value) -> Result<Value, OrganelleError> {
    let n = actors(input)?;
    let raw = input["edges"]
        .as_array()
        .ok_or_else(|| err("edges: array of [from,to] required"))?;
    if raw.len() > MAX_EDGES {
        return Err(err(format!("edges: at most {MAX_EDGES}")));
    }
    let mut edges: Vec<(u32, u32)> = Vec::with_capacity(raw.len());
    for e in raw {
        let a = e
            .as_array()
            .ok_or_else(|| err("edges[]: [from,to] pair required"))?;
        if a.len() != 2 {
            return Err(err("edges[]: [from,to] pair required"));
        }
        let f = a[0]
            .as_u64()
            .ok_or_else(|| err("edges[]: from unsigned required"))?;
        let t = a[1]
            .as_u64()
            .ok_or_else(|| err("edges[]: to unsigned required"))?;
        if f >= n as u64 || t >= n as u64 {
            return Err(err(format!(
                "edges[]: endpoint out of range for n={n}: {f}->{t}"
            )));
        }
        edges.push((f as u32, t as u32));
    }
    let damping = input["damping"].as_f64().unwrap_or(0.85);
    if !(damping > 0.0 && damping < 1.0) {
        return Err(err("damping: (0,1) required"));
    }
    let dangling = match input["dangling"].as_str().unwrap_or("leaky") {
        "leaky" => DanglingMode::Leaky,
        "redistribute" => DanglingMode::Redistribute,
        other => {
            return Err(err(format!(
                "dangling: leaky|redistribute required, got {other}"
            )))
        }
    };
    let ticks = bounded_u64(input, "ticks", 50, 1, MAX_TICKS)?;
    let class = PageRank::from_edges_with_dangling(n, &edges, damping as f32, dangling);
    let mut eng =
        Engine::<PageRank, SequentialBackend, 256>::new(class, SequentialBackend, n, |_| {
            PrState::default()
        });
    eng.run(ticks);
    let ranks: Vec<f64> = eng.states().iter().map(|s| s.rank as f64).collect();
    let mass: f64 = ranks.iter().sum();
    let top = ranks
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(i, _)| i);
    Ok(json!({
        "n": n, "edges": edges.len(), "damping": damping,
        "dangling": if dangling == DanglingMode::Leaky { "leaky" } else { "redistribute" },
        "ranks": ranks, "mass": mass, "top_actor": top,
        "run": journal_json(&eng),
    }))
}

fn ledger(input: &Value) -> Result<Value, OrganelleError> {
    let n = actors(input)?;
    if n < 2 {
        return Err(err("n: ledger needs at least 2 actors"));
    }
    let ticks = bounded_u64(input, "ticks", 50, 1, MAX_TICKS)?;
    let mut eng =
        Engine::<Ledger, SequentialBackend, 64>::new(Ledger::new(n), SequentialBackend, n, |_| {
            AccountState::endowed()
        });
    eng.run(ticks);
    // Stop the world and drain: in-flight transfers settle, escrow
    // returns to balances, conservation becomes an exact equality.
    eng.class().generating.store(false, Ordering::Relaxed);
    eng.run(4);
    let balances: Vec<i64> = eng.states().iter().map(|s| s.balance).collect();
    let escrow: i64 = eng.states().iter().map(|s| s.escrow).sum();
    let total: i64 = balances.iter().sum();
    let expected = n as i64 * ENDOWMENT;
    let violations = eng.states().iter().filter(|s| s.violation).count();
    Ok(json!({
        "n": n, "balances": balances, "total": total, "expected_total": expected,
        "escrow_outstanding": escrow, "violations": violations,
        "conserved": total == expected && escrow == 0 && violations == 0,
        "run": journal_json(&eng),
    }))
}

fn counter(input: &Value) -> Result<Value, OrganelleError> {
    let n = actors(input)?;
    let ticks = bounded_u64(input, "ticks", 10, 1, 10_000)?;
    let value = bounded_u64(input, "value", 0, 0, u32::MAX as u64)? as u32;
    let mut eng =
        Engine::<Counter, SequentialBackend, 16>::new(Counter { n }, SequentialBackend, n, |_| {
            Default::default()
        });
    // Host injection is a counted privilege, never silent minting.
    let delivered = eng.inject(0, Ping(value));
    eng.run(ticks);
    Ok(json!({
        "n": n, "injected_delivered": delivered,
        "counts": eng.states().iter().map(|s| s.count).collect::<Vec<_>>(),
        "sums": eng.states().iter().map(|s| s.sum).collect::<Vec<_>>(),
        "run": journal_json(&eng),
    }))
}

fn correct(input: &Value) -> Result<Value, OrganelleError> {
    let seed = bounded_u64(
        input,
        "seed",
        crate::selfcorrect::SCENARIO_SEED,
        0,
        u64::MAX,
    )?;
    let r = run_correction_scenario(SequentialBackend, seed);
    Ok(json!({
        "seed": seed, "target": r.target,
        "old_value": r.old_value, "new_value": r.new_value,
        "cone_conclusions": r.cone_conclusions,
        "total_conclusions": r.total_conclusions,
        "recomputed_nodes": r.recomputed_nodes,
        "recompute_events": r.recompute_events,
        "build_recompute_events": r.build_recompute_events,
        "outside_cone_recomputed": r.outside_cone_recomputed,
        "build_ticks": r.build_ticks, "settle_ticks": r.settle_ticks,
        "dropped": r.dropped, "oracle_mismatches": r.oracle_mismatches,
        "journal_records": r.journal_digests.len(),
        "journal_head": r.journal_digests.last().map(hex32),
        "local": r.outside_cone_recomputed == 0 && r.oracle_mismatches == 0 && r.dropped == 0,
    }))
}

fn govern(input: &Value) -> Result<Value, OrganelleError> {
    let raw_nodes = input["nodes"]
        .as_array()
        .ok_or_else(|| err("nodes: array of {value,version} required"))?;
    if raw_nodes.is_empty() || raw_nodes.len() > MAX_ACTORS as usize {
        return Err(err(format!("nodes: 1..={MAX_ACTORS} required")));
    }
    let mut nodes = Vec::with_capacity(raw_nodes.len());
    for nd in raw_nodes {
        let value = nd["value"].as_i64().unwrap_or(0);
        let version = nd["version"].as_u64().unwrap_or(0);
        let deps = match nd.get("deps") {
            None | Some(Value::Null) => Vec::new(),
            Some(d) => d
                .as_array()
                .ok_or_else(|| err("nodes[].deps: array required"))?
                .iter()
                .map(|x| {
                    x.as_u64()
                        .filter(|v| *v < raw_nodes.len() as u64)
                        .map(|v| v as u32)
                        .ok_or_else(|| err("nodes[].deps: in-range unsigned required"))
                })
                .collect::<Result<Vec<u32>, _>>()?,
        };
        nodes.push(NodeSnapshot {
            value,
            version,
            deps,
        });
    }
    let raw_props = input["proposals"]
        .as_array()
        .ok_or_else(|| err("proposals: array of {target,value} required"))?;
    if raw_props.is_empty() || raw_props.len() > MAX_PROPOSALS {
        return Err(err(format!("proposals: 1..={MAX_PROPOSALS} required")));
    }
    let tick = bounded_u64(input, "tick", 1, 1, MAX_TICKS)?;
    let mut gov = Governor::new(GovernorPolicy::default());
    for p in raw_props {
        let target = p["target"]
            .as_u64()
            .filter(|v| *v < nodes.len() as u64)
            .ok_or_else(|| err("proposals[].target: in-range unsigned required"))?
            as u32;
        let value = p["value"]
            .as_i64()
            .ok_or_else(|| err("proposals[].value: integer required"))?;
        let base_version = p["base_version"].as_u64().unwrap_or(0);
        gov.submit(
            tick,
            MergeProposal::new(
                HOST_PROPOSER,
                MergeKind::CorrectEvidence,
                target,
                PropositionContext::default(),
                ProposalPayload::SetValue { new_value: value },
                base_version,
                None,
                Vec::new(),
                Vec::new(),
            ),
        );
    }
    let decisions = gov.select(tick, &GraphSnapshot { nodes }, &BTreeSet::new());
    let verdicts: Vec<Value> = decisions
        .iter()
        .map(|d| {
            let (verdict, detail) = match &d.verdict {
                Verdict::Accept => ("Accept", Value::Null),
                Verdict::Reject { reason, rule } => {
                    ("Reject", json!({"reason": reason, "rule": rule}))
                }
                Verdict::Blocked { by } => (
                    "Blocked",
                    json!({"by": by.iter().map(hex32).collect::<Vec<_>>()}),
                ),
                Verdict::NeedsRebase { onto } => ("NeedsRebase", json!({"onto": onto})),
                Verdict::Superseded { by } => ("Superseded", json!({"by": hex32(by)})),
            };
            json!({
                "proposal_id": hex32(&d.proposal_id), "verdict": verdict,
                "detail": detail, "digest": hex32(&d.digest),
                "conflicts": d.conflicts.len(),
            })
        })
        .collect();
    // Row 60: kernel export under ref-guards records+claims law,
    // verified here, never merely transcribed.
    let chain = gov.kernel_decision_chain().map_err(err)?;
    let verified = crate::kernel_export::verify_decision_chain(&chain).map_err(err)?;
    let claims = gov
        .kernel_decision_claims()
        .map_err(|e| err(format!("kernel claims export failed: {e:?}")))?;
    Ok(json!({
        "tick": tick, "decisions": verdicts,
        "accepted": decisions.iter().filter(|d| d.verdict == Verdict::Accept).count(),
        "journal_head": hex32(&gov.journal().head_digest()),
        "kernel_chain_records": chain.len(),
        "kernel_chain_verified": verified,
        "kernel_claims": claims.iter().map(|c| json!({
            "state": format!("{:?}", c.state()), "promotable": c.promotable(),
        })).collect::<Vec<_>>(),
    }))
}

impl Organelle for GraphappOrganelle {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        match op {
            "pagerank" => pagerank(&input),
            "ledger" => ledger(&input),
            "counter" => counter(&input),
            "correct" => correct(&input),
            "govern" => govern(&input),
            _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn host() -> Arc<Host> {
        let host = Host::new();
        host.register(organelle()).unwrap();
        host
    }

    fn call(host: &Host, op: &str, input: Value) -> Value {
        host.call(&CallContext::new("test", vec![]), "gk", op, input)
            .unwrap()
            .output
    }

    #[test]
    fn manifest_validates_and_ops_run_through_host() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
        let host = host();

        // PageRank: 0,1 -> 2 ; 2 -> 0. Redistribute conserves mass.
        let out = call(
            &host,
            "pagerank",
            json!({"n": 3, "edges": [[0,2],[1,2],[2,0]], "ticks": 100, "dangling": "redistribute"}),
        );
        assert!((out["mass"].as_f64().unwrap() - 1.0).abs() < 1e-5, "{out}");
        assert_eq!(out["top_actor"], 2);
        assert_eq!(out["run"]["journal_verified"], true);
        assert_eq!(out["run"]["dropped_total"], 0);
        // Determinism: identical input, identical journal head.
        let again = call(
            &host,
            "pagerank",
            json!({"n": 3, "edges": [[0,2],[1,2],[2,0]], "ticks": 100, "dangling": "redistribute"}),
        );
        assert_eq!(out["run"]["journal_head"], again["run"]["journal_head"]);
        // Out-of-range endpoint and unbounded n refuse.
        assert!(host
            .call(
                &CallContext::new("t", vec![]),
                "gk",
                "pagerank",
                json!({"n": 2, "edges": [[0,5]]})
            )
            .is_err());
        assert!(host
            .call(
                &CallContext::new("t", vec![]),
                "gk",
                "pagerank",
                json!({"n": 99999, "edges": []})
            )
            .is_err());

        let out = call(&host, "ledger", json!({"n": 16, "ticks": 60}));
        assert_eq!(out["conserved"], true, "{out}");
        assert_eq!(out["total"], 16 * ENDOWMENT);
        assert_eq!(out["run"]["journal_verified"], true);

        let out = call(&host, "counter", json!({"n": 4, "ticks": 9, "value": 10}));
        assert_eq!(out["injected_delivered"], true);
        assert_eq!(out["run"]["injected_total"], 1);
        let counts: Vec<u64> = serde_json::from_value(out["counts"].clone()).unwrap();
        assert_eq!(counts.iter().sum::<u64>(), 9, "{out}");

        let out = call(&host, "correct", json!({}));
        assert_eq!(out["local"], true, "{out}");
        assert_eq!(out["oracle_mismatches"], 0);
        assert_eq!(out["outside_cone_recomputed"], 0);
        assert!(
            out["recomputed_nodes"].as_u64().unwrap() < out["total_conclusions"].as_u64().unwrap(),
            "cone-local recompute must beat from-scratch: {out}"
        );

        // Two corrections contend for node 0: one Accept, one
        // NeedsRebase; kernel chain verifies, claims split.
        let out = call(
            &host,
            "govern",
            json!({
                "nodes": [{"value": 0, "version": 0}, {"value": 0, "version": 0}],
                "proposals": [{"target": 0, "value": 10}, {"target": 0, "value": 20}],
            }),
        );
        assert_eq!(out["accepted"], 1, "{out}");
        assert_eq!(out["kernel_chain_verified"], 2);
        let verdicts: Vec<&str> = out["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["verdict"].as_str().unwrap())
            .collect();
        assert!(verdicts.contains(&"Accept") && verdicts.contains(&"NeedsRebase"));
    }
}
