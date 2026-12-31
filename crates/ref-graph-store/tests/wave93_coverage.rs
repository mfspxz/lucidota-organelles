use organelle_host::{CallContext, Host, Organelle};
use ref_graph_store::{
    organelle, thing_id, Assertion, Direction, GraphStore, MemoryStore, State, Store, Term,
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

#[test]
fn valid_semantics_preserved() {
    let mut g = GraphStore::new(MemoryStore::new());
    g.declare_node("a", "Place", vec!["Place".into()]).unwrap();
    let a = g
        .assert(
            Term::node("a"),
            "touches",
            Term::node("b"),
            State::Unknown,
            "src:1",
            Some(100),
            Some(200),
        )
        .unwrap();
    assert_eq!(a.state, State::Unknown);
    assert_eq!(
        g.point(&Term::node("a"), "touches", &Term::node("b"), Some(150))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        g.traverse("a", 1, Direction::Out, Some(150))
            .unwrap()
            .reached
            .len(),
        2
    );
    assert_eq!(g.stats().unwrap().by_state.get("unknown"), Some(&1));
    // Integral-float timestamps remain accepted exactly.
    let o = organelle();
    let out = call(
        &o,
        "assert",
        json!({"subject": "a", "predicate": "touches", "object": "b", "state": "claimed",
               "provenance": "s", "valid_from_ms": 100.0}),
    )
    .unwrap();
    assert_eq!(out["valid_from_ms"], json!(100));
}

#[test]
fn invisible_identities_and_echoes_bounded() {
    let mut g = GraphStore::new(MemoryStore::new());
    for bad in ["a\u{200b}", "\u{feff}a", "a\u{202e}", "a\u{2028}x"] {
        assert!(
            g.assert(
                Term::node(bad),
                "touches",
                Term::node("b"),
                State::Claimed,
                "s",
                None,
                None
            )
            .is_err(),
            "subject {bad:?} accepted"
        );
        assert!(
            g.declare_node(bad, "Place", vec![]).is_err(),
            "node {bad:?} accepted"
        );
    }
    let o = organelle();
    let huge = format!("{}\u{202e}", "x".repeat(5000));
    let e = call(&o, &huge, json!({})).unwrap_err();
    assert!(e.message.len() <= 320, "op echo {}", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
    let e = call(&o, "neighbors", json!({"node": "a", "direction": huge})).unwrap_err();
    assert!(e.message.len() <= 320, "direction echo {}", e.message.len());
}

#[test]
fn literal_canonical_byte_cap() {
    let huge = json!({"x": "A".repeat(2_000_000)});
    assert!(thing_id(&huge).is_err(), "unbounded canonical bytes hashed");
    let mut g = GraphStore::new(MemoryStore::new());
    assert!(
        g.assert(
            Term::node("a"),
            "note",
            Term::literal(json!("A".repeat(2_000_000))),
            State::Claimed,
            "s",
            None,
            None,
        )
        .is_err(),
        "huge literal asserted"
    );
}

#[test]
fn traverse_not_quadratic_in_depth() {
    let n = 60_000usize;
    let mut g = GraphStore::new(MemoryStore::new());
    for i in 0..n {
        g.assert(
            Term::node(format!("n{i}")),
            "next",
            Term::node(format!("n{}", i + 1)),
            State::Claimed,
            "s",
            None,
            None,
        )
        .unwrap();
    }
    let t = g.traverse("n0", n as u32, Direction::Out, None).unwrap();
    assert_eq!(t.reached.len(), n + 1);
    assert_eq!(t.assertions.len(), n);
    assert_eq!(t.reached.last().unwrap().depth, n as u32);
}

#[test]
fn put_assertion_id_content_mismatch_rejected() {
    let a = Assertion::new(
        Term::node("a"),
        "touches",
        Term::node("b"),
        State::Claimed,
        "s",
        None,
        None,
    )
    .unwrap();
    let mut store = MemoryStore::new();
    let mut forged = a.clone();
    forged.id = "0".repeat(64);
    assert!(store.put_assertion(forged).is_err(), "forged id stored");
    store.put_assertion(a.clone()).unwrap();
    // Same id, different content: must not silently return existing.
    let mut other = Assertion::new(
        Term::node("a"),
        "touches",
        Term::node("c"),
        State::Claimed,
        "s",
        None,
        None,
    )
    .unwrap();
    other.id = a.id.clone();
    assert!(store.put_assertion(other).is_err(), "id collision masked");
    assert_eq!(store.assertions().unwrap().len(), 1);
    assert_eq!(store.assertions().unwrap()[0].object, Term::node("b"));
}

#[test]
fn float_timestamp_exact_and_schema_bounds() {
    let o = organelle();
    // 2^53+1 as a float has already rounded; accepting it would
    // silently store a different instant than the caller wrote.
    let e = call(
        &o,
        "assert",
        json!({"subject": "a", "predicate": "touches", "object": "b", "state": "claimed",
               "provenance": "s", "valid_from_ms": 9007199254740993.0}),
    );
    assert!(e.is_err(), "rounded float timestamp accepted");
    let m = o.manifest();
    let contract = |op: &str| {
        m.contracts
            .iter()
            .find(|c| c.op == op)
            .unwrap()
            .input_schema
            .clone()
    };
    assert_eq!(
        contract("traverse")["properties"]["max_depth"]["minimum"],
        json!(0)
    );
    assert_eq!(
        contract("assert")["properties"]["predicate"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        contract("declare_node")["properties"]["traits"]["maxItems"],
        json!(1024)
    );
}
