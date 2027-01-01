// Wave128: ref-graph-store 23 -> 29. Composition: 1 guard + 5 defect.
#![cfg(feature = "organelle")]

use organelle_host::{CallContext, Host, Organelle};
use ref_graph_store::{
    organelle, Assertion, Direction, GraphStore, MemoryStore, NodeDecl, Query, State, Term,
};
use serde_json::{json, Value};
use std::sync::Arc;

fn call(
    o: &Arc<dyn Organelle>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    o.handle(
        &CallContext::new("t", vec!["graph.store".to_string()]),
        &*h,
        op,
        input,
    )
}

fn graph() -> GraphStore<MemoryStore> {
    let mut g = GraphStore::new(MemoryStore::new());
    g.declare_node("a", "Place", vec!["Place".into()]).unwrap();
    g.assert(
        Term::node("a"),
        "touches",
        Term::node("b"),
        State::Unknown,
        "src:1",
        None,
        None,
    )
    .unwrap();
    g
}

#[test]
fn guard_valid_semantics_preserved() {
    let mut g = graph();
    let hits = g.by_predicate("touches", None).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].state, State::Unknown);
    assert_eq!(hits[0].provenance, "src:1");
    let t = g.traverse("a", 1, Direction::Out, None).unwrap();
    assert_eq!(t.reached.len(), 2);
    // Identical node re-declaration is a replay.
    g.declare_node("a", "Place", vec!["Place".into()]).unwrap();
    assert_eq!(g.nodes().unwrap().len(), 1);
    // Unknown-but-canonical lookups stay empty, not errors.
    assert!(g.by_predicate("absent", None).unwrap().is_empty());
    assert!(g.get(&"0".repeat(64)).unwrap().is_none());
}

#[test]
fn extended_invisible_identities_and_echoes_rejected() {
    let mut g = GraphStore::new(MemoryStore::new());
    for id in [
        "a\u{fe0f}",
        "a\u{3164}",
        "a\u{2800}",
        "a\u{e0041}",
        "\u{115f}a",
    ] {
        assert!(
            g.assert(
                Term::node(id),
                "touches",
                Term::node("b"),
                State::Claimed,
                "src",
                None,
                None
            )
            .is_err(),
            "subject {id:?} accepted"
        );
        assert!(
            g.declare_node(id, "Place", vec![]).is_err(),
            "node {id:?} accepted"
        );
    }
    let org = organelle();
    let err = call(&org, "stats", json!({"x\u{fe0f}\u{3164}": 1})).unwrap_err();
    assert!(
        !err.message.contains('\u{fe0f}') && !err.message.contains('\u{3164}'),
        "echo leaked invisibles: {}",
        err.message
    );
}

#[test]
fn deserialize_validates_assertion_and_node_decl() {
    // Derived Deserialize accepted forged ids, literal subjects
    // and unknown fields as if store-issued.
    let mut g = graph();
    let good = serde_json::to_value(&g.list().unwrap()[0]).unwrap();
    assert!(serde_json::from_value::<Assertion>(good.clone()).is_ok());
    let mut forged = good.clone();
    forged["id"] = json!("0".repeat(64));
    assert!(
        serde_json::from_value::<Assertion>(forged).is_err(),
        "forged assertion id deserialized"
    );
    let mut literal_subject = good.clone();
    literal_subject["subject"] = json!({"kind": "literal", "value": 3});
    assert!(serde_json::from_value::<Assertion>(literal_subject).is_err());
    let mut unknown = good;
    unknown["note"] = json!("x");
    assert!(serde_json::from_value::<Assertion>(unknown).is_err());
    let node = json!({"id": "a", "class": "Place", "traits": ["Place"]});
    assert!(serde_json::from_value::<NodeDecl>(node.clone()).is_ok());
    let mut bad_node = node.clone();
    bad_node["id"] = json!(" a");
    assert!(serde_json::from_value::<NodeDecl>(bad_node).is_err());
    let mut dup_traits = node;
    dup_traits["traits"] = json!(["Place", "Place"]);
    assert!(serde_json::from_value::<NodeDecl>(dup_traits).is_err());
}

#[test]
fn organelle_noncanonical_queries_rejected_distinctly() {
    // Malformed get ids returned null and padded query fields
    // returned empty — indistinguishable from genuine absence.
    let org = organelle();
    for id in ["XYZ", &"A".repeat(64), &format!(" {}", "0".repeat(64))] {
        assert!(
            call(&org, "get", json!({"id": id})).is_err(),
            "get id {id:?} not rejected"
        );
    }
    assert_eq!(
        call(&org, "get", json!({"id": "0".repeat(64)})).unwrap(),
        Value::Null
    );
    for input in [
        json!({"predicate": " touches"}),
        json!({"predicate": ""}),
        json!({"subject": "a\u{fe0f}"}),
    ] {
        assert!(
            call(&org, "lookup", input.clone()).is_err(),
            "lookup {input} accepted"
        );
    }
    assert!(call(&org, "neighbors", json!({"node": " a"})).is_err());
    assert!(call(&org, "traverse", json!({"start": "a ", "max_depth": 1})).is_err());
    // Missing vs mistyped assert fields are distinct.
    let missing = call(
        &org,
        "assert",
        json!({"subject": "a", "predicate": "touches", "object": "b", "state": "claimed"}),
    )
    .unwrap_err();
    let mistyped = call(
        &org,
        "assert",
        json!({"subject": "a", "predicate": "touches", "object": "b", "state": "claimed", "provenance": 42}),
    )
    .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
}

#[test]
fn stats_explicit_zeros_and_query_validation() {
    // by_state omitted absent states, so the unknown mass was
    // not always a number; non-canonical core queries silently
    // matched nothing.
    let mut g = GraphStore::new(MemoryStore::new());
    g.assert(
        Term::node("a"),
        "touches",
        Term::node("b"),
        State::Proven,
        "src",
        None,
        None,
    )
    .unwrap();
    let stats = g.stats().unwrap();
    assert_eq!(stats.by_state.get("proven"), Some(&1));
    assert_eq!(stats.by_state.get("claimed"), Some(&0));
    assert_eq!(stats.by_state.get("unknown"), Some(&0));
    assert!(g.lookup(&Query::new().predicate(" touches")).is_err());
    assert!(g.lookup(&Query::new().predicate("")).is_err());
    assert!(g
        .lookup(&Query::new().subject(Term::literal(json!(3))))
        .is_err());
    assert!(g.neighbors(" a", Direction::Both, None).is_err());
    assert!(g.traverse("a\u{fe0f}", 1, Direction::Out, None).is_err());
}

#[test]
fn node_redeclaration_conflict_and_cap() {
    // put_node silently replaced a declaration (class/traits
    // history lost); node count was unbounded.
    let mut g = graph();
    assert!(
        g.declare_node("a", "Person", vec!["Place".into()]).is_err(),
        "conflicting node re-declaration replaced the original"
    );
    assert!(
        g.declare_node("a", "Place", vec!["Other".into()]).is_err(),
        "conflicting traits replaced the original"
    );
    assert_eq!(g.get_node("a").unwrap().unwrap().class, "Place");
    let mut big = GraphStore::new(MemoryStore::new());
    for i in 0..100_000 {
        big.declare_node(format!("n{i}"), "Place", vec![]).unwrap();
    }
    assert!(
        big.declare_node("one-too-many", "Place", vec![]).is_err(),
        "node cap not enforced"
    );
    // Replay at cap still succeeds.
    big.declare_node("n0", "Place", vec![]).unwrap();
}
