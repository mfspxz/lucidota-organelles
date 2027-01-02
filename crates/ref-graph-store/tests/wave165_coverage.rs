// Wave165: ref-graph-store 29 -> 35. Composition: 1 guard + 5 defect.
#![cfg(feature = "organelle")]

use organelle_host::{CallContext, Host, Organelle};
use ref_graph_store::{
    organelle, Assertion, GraphStore, MemoryStore, NodeDecl, Query, State, Term,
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
    assert!(g.get(&"0".repeat(64)).unwrap().is_none());
    assert!(g.get_node("absent").unwrap().is_none());
    let m = organelle().manifest();
    assert!(m.description.contains("ternary"));
}

#[test]
fn extended_invisible_supplement_and_space_lookalikes_rejected() {
    // U+E0100..U+E01EF and unicode space separators minted lookalike
    // identities and leaked through echoes (wave128 stopped at
    // U+E007F and had no space-separator class).
    let mut g = GraphStore::new(MemoryStore::new());
    for id in ["a\u{e0100}", "a\u{e01ef}", "a\u{a0}b", "a\u{2003}b"] {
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
        assert!(
            g.assert(
                Term::node("a"),
                "touches",
                Term::node("b"),
                State::Claimed,
                format!("src{id}"),
                None,
                None
            )
            .is_err(),
            "provenance with {id:?} accepted"
        );
    }
    let org = organelle();
    let err = call(&org, "stats", json!({"x\u{e0100}\u{a0}": 1})).unwrap_err();
    assert!(
        !err.message.contains('\u{e0100}') && !err.message.contains('\u{a0}'),
        "echo leaked invisibles: {}",
        err.message
    );
}

#[test]
fn field_shapes_named_and_null_distinct() {
    let org = organelle();
    let e = call(&org, "stats", json!([])).unwrap_err();
    assert!(e.message.contains("array"), "{}", e.message);
    let e = call(&org, "stats", json!({"bogus": [1]})).unwrap_err();
    assert!(
        e.message.contains("bogus") && e.message.contains("array"),
        "{}",
        e.message
    );
    // null is not mistyped, and missing is not null.
    let e = call(&org, "get", json!({"id": null})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = call(&org, "get", json!({"id": 42})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
    let base = json!({"subject": "a", "predicate": "touches", "object": "b",
                      "state": "claimed", "provenance": "src"});
    let mut missing_object = base.clone();
    missing_object.as_object_mut().unwrap().remove("object");
    let e = call(&org, "assert", missing_object).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let mut null_object = base.clone();
    null_object["object"] = Value::Null;
    let e = call(&org, "assert", null_object).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let mut missing_state = base.clone();
    missing_state.as_object_mut().unwrap().remove("state");
    let e = call(&org, "assert", missing_state).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let mut null_state = base.clone();
    null_state["state"] = Value::Null;
    let e = call(&org, "assert", null_state).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    // traits: null distinct, element errors name index and shape.
    let e = call(
        &org,
        "declare_node",
        json!({"id": "x", "class": "Place", "traits": null}),
    )
    .unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = call(
        &org,
        "declare_node",
        json!({"id": "x", "class": "Place", "traits": ["Place", 42]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("traits[1]") && e.message.contains("number"),
        "{}",
        e.message
    );
    // direction / optional integers name the shape.
    let e = call(&org, "neighbors", json!({"node": "a", "direction": null})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = call(&org, "neighbors", json!({"node": "a", "direction": 42})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
    let e = call(&org, "lookup", json!({"at_ms": "soon"})).unwrap_err();
    assert!(e.message.contains("string"), "{}", e.message);
    let e = call(&org, "lookup", json!({"subject": null})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    // Manifest declares strict handling.
    let m = org.manifest();
    assert!(m.description.contains("strict"), "{}", m.description);
    for c in &m.contracts {
        assert!(
            c.description.contains("strict"),
            "{}: {}",
            c.op,
            c.description
        );
    }
}

#[test]
fn direct_get_malformed_id_rejected_not_miss() {
    // The organelle surface rejected malformed ids (wave128) but the
    // direct API returned None, indistinguishable from genuine
    // absence; same for non-canonical node ids.
    let mut g = graph();
    for id in ["XYZ", &"A".repeat(64), &format!(" {}", "0".repeat(64)), ""] {
        assert!(g.get(id).is_err(), "get id {id:?} returned a miss");
    }
    assert!(g.get(&"0".repeat(64)).unwrap().is_none());
    for id in [" a", "a\u{e0100}", ""] {
        assert!(
            g.get_node(id).is_err(),
            "get_node id {id:?} returned a miss"
        );
    }
    assert!(g.get_node("a").unwrap().is_some());
}

#[test]
fn deserialize_canonical_record_only() {
    // Missing validity fields deserialized as unbounded (missing
    // conflated with null), float validity was accepted by the Raw
    // shape, and Term objects carried unknown extra fields.
    let mut g = graph();
    let good = serde_json::to_value(&g.list().unwrap()[0]).unwrap();
    assert!(serde_json::from_value::<Assertion>(good.clone()).is_ok());
    let mut missing_from = good.clone();
    missing_from
        .as_object_mut()
        .unwrap()
        .remove("valid_from_ms");
    assert!(
        serde_json::from_value::<Assertion>(missing_from).is_err(),
        "missing valid_from_ms deserialized as unbounded"
    );
    let mut float_from = good.clone();
    float_from["valid_from_ms"] = json!(1.5);
    assert!(serde_json::from_value::<Assertion>(float_from).is_err());
    let mut term_extra = good;
    term_extra["subject"] = json!({"kind": "node", "id": "a", "note": "x"});
    assert!(
        serde_json::from_value::<Assertion>(term_extra).is_err(),
        "term with unknown field deserialized"
    );
    assert!(serde_json::from_value::<Term>(json!({"kind": "literal", "value": 3})).is_ok());
    assert!(
        serde_json::from_value::<Term>(json!({"kind": "literal", "value": 3, "id": "a"})).is_err()
    );
}

#[test]
fn lookup_literal_validated_and_traits_canonical_order() {
    // A non-canonical literal query (float) silently matched
    // nothing; trait order made the same declaration conflict with
    // itself instead of replaying.
    let mut g = graph();
    assert!(
        g.lookup(&Query::new().object(Term::literal(json!(1.5))))
            .is_err(),
        "float literal query silently matched nothing"
    );
    assert!(g
        .lookup(&Query::new().object(Term::literal(json!(3))))
        .unwrap()
        .is_empty());
    let mut g2 = GraphStore::new(MemoryStore::new());
    g2.declare_node("n", "Place", vec!["Beta".into(), "Alpha".into()])
        .unwrap();
    // Same set, different order: replay, not conflict.
    g2.declare_node("n", "Place", vec!["Alpha".into(), "Beta".into()])
        .unwrap();
    assert_eq!(
        g2.get_node("n").unwrap().unwrap().traits,
        vec!["Alpha".to_string(), "Beta".to_string()]
    );
    let node: NodeDecl =
        serde_json::from_value(json!({"id": "m", "class": "Place", "traits": ["B", "A"]})).unwrap();
    assert_eq!(node.traits, vec!["A".to_string(), "B".to_string()]);
}
