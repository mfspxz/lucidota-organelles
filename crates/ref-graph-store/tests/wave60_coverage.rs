use organelle_host::{CallContext, Host, Organelle};
use ref_graph_store::{organelle, thing_id, Assertion, GraphStore, MemoryStore, State, Term};
use serde_json::{json, Value};
use std::sync::Arc;

fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(
        &CallContext::new("t", vec!["graph.store".to_string()]),
        &*h,
        op,
        input,
    )
}
fn assert_input() -> Value {
    json!({"subject": "a", "predicate": "touches", "object": "b",
           "state": "claimed", "provenance": "src:1"})
}

#[test]
fn valid_semantics_preserved() {
    let out = call("assert", assert_input()).unwrap();
    assert_eq!(out["state"], json!("claimed"));
    assert_eq!(out["id"].as_str().unwrap().len(), 64);
    // Absent optionals default; literal null via the serde term shape.
    let mut lit = assert_input();
    lit["object"] = json!({"kind": "literal", "value": null});
    lit["predicate"] = json!("note");
    assert!(call("assert", lit).is_ok());
    let hits = call("lookup", json!({"predicate": "touches"})).unwrap();
    assert_eq!(
        hits.as_array().unwrap().len(),
        0,
        "fresh organelle per call"
    );
    // Direct API round-trip with interval.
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
        g.traverse("a", 1, ref_graph_store::Direction::Out, Some(150))
            .unwrap()
            .assertions
            .len(),
        1
    );
}

#[test]
fn unknown_fields_rejected_and_schemas_closed() {
    for (op, mut input) in [
        ("declare_node", json!({"id": "a", "class": "Place"})),
        ("assert", assert_input()),
        ("get", json!({"id": "0".repeat(64)})),
        ("lookup", json!({})),
        ("neighbors", json!({"node": "a"})),
        ("traverse", json!({"start": "a", "max_depth": 1})),
        ("stats", json!({})),
        ("list", json!({})),
    ] {
        input["evil"] = json!(1);
        assert!(call(op, input.clone()).is_err(), "{op} {input}");
    }
    for c in &organelle().manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {} schema must be closed",
            c.op
        );
    }
}

#[test]
fn mistyped_optionals_not_silently_dropped() {
    // A mistyped validity bound must not silently become unbounded.
    let mut bad = assert_input();
    bad["valid_from_ms"] = json!("100");
    assert!(call("assert", bad).is_err(), "string valid_from_ms dropped");
    // Integral floats are integers in JSON-schema terms: accept exactly.
    let mut ok = assert_input();
    ok["valid_from_ms"] = json!(100.0);
    let out = call("assert", ok).unwrap();
    assert_eq!(out["valid_from_ms"], json!(100));
    // Mistyped lookup filters must not silently widen to "match all".
    assert!(call("lookup", json!({"subject": 42})).is_err());
    assert!(call("lookup", json!({"predicate": 42})).is_err());
    assert!(call("lookup", json!({"at_ms": "now"})).is_err());
    assert!(call("neighbors", json!({"node": "a", "direction": 42})).is_err());
    assert!(call("neighbors", json!({"node": "a", "direction": null})).is_err());
    // Mistyped traits must not silently become an empty trait list.
    assert!(call(
        "declare_node",
        json!({"id": "a", "class": "Place", "traits": "Place"})
    )
    .is_err());
    assert!(call(
        "declare_node",
        json!({"id": "a", "class": "Place", "traits": [1]})
    )
    .is_err());
    // max_depth must not truncate u64 -> u32; integral float accepted.
    assert!(call(
        "traverse",
        json!({"start": "a", "max_depth": 4294967297u64})
    )
    .is_err());
    assert!(call("traverse", json!({"start": "a", "max_depth": 1.0})).is_ok());
    assert!(call("traverse", json!({"start": "a", "max_depth": -1})).is_err());
}

#[test]
fn literal_float_or_huge_int_is_error_not_panic() {
    for lit in [
        json!(1.5),
        json!(u64::MAX),
        json!({"x": 2.5}),
        json!([1, 0.5]),
    ] {
        let r = Assertion::new(
            Term::node("a"),
            "note",
            Term::literal(lit.clone()),
            State::Claimed,
            "src:1",
            None,
            None,
        );
        assert!(r.is_err(), "literal {lit} must be refused, not panic");
    }
    // Canonical literals still assert.
    assert!(Assertion::new(
        Term::node("a"),
        "note",
        Term::literal(json!({"x": 2, "y": [true, null, "s"]})),
        State::Claimed,
        "src:1",
        None,
        None,
    )
    .is_ok());
}

#[test]
fn assert_raw_and_canonical_identities() {
    // Struct-literal assertion with a self-consistent id but a literal
    // subject, blank predicate/provenance and an empty interval must
    // not bypass Assertion::new's structural rules via assert_raw.
    let canonical = json!({
        "subject": {"kind": "literal", "value": 3},
        "predicate": "  ",
        "object": {"kind": "node", "id": "b"},
        "state": "claimed",
        "provenance": "",
        "valid_from_ms": 200,
        "valid_to_ms": 200,
    });
    let forged = Assertion {
        id: thing_id(&canonical).unwrap(),
        subject: Term::literal(json!(3)),
        predicate: "  ".into(),
        object: Term::node("b"),
        state: State::Claimed,
        provenance: "".into(),
        valid_from_ms: Some(200),
        valid_to_ms: Some(200),
    };
    let mut g = GraphStore::new(MemoryStore::new());
    assert!(
        g.assert_raw(forged).is_err(),
        "assert_raw bypassed validation"
    );
    // Padded/blank/control identities are not canonical identities.
    for (subj, pred, prov) in [
        (" a", "touches", "src"),
        ("a", " touches ", "src"),
        ("a", "touches", " src "),
        ("a\nb", "touches", "src"),
        ("", "touches", "src"),
    ] {
        assert!(
            Assertion::new(
                Term::node(subj),
                pred,
                Term::node("b"),
                State::Claimed,
                prov,
                None,
                None
            )
            .is_err(),
            "{subj:?} {pred:?} {prov:?}"
        );
    }
    assert!(Assertion::new(
        Term::node("a"),
        "touches",
        Term::node(" b "),
        State::Claimed,
        "src",
        None,
        None
    )
    .is_err());
    // Node declaration identities and traits likewise.
    assert!(g.declare_node(" a ", "Place", vec![]).is_err());
    assert!(g.declare_node("a", " Place", vec![]).is_err());
    assert!(g.declare_node("a", "Place", vec!["".into()]).is_err());
    assert!(g
        .declare_node("a", "Place", vec!["Place".into(), "Place".into()])
        .is_err());
}

#[test]
fn term_shapes_unambiguous() {
    let with_object = |obj: Value| {
        let mut input = assert_input();
        input["object"] = obj;
        call("assert", input)
    };
    // Ambiguous term: both node and literal keys.
    assert!(with_object(json!({"node": "b", "literal": 1})).is_err());
    // Unknown keys inside term objects.
    assert!(with_object(json!({"node": "b", "evil": 1})).is_err());
    assert!(with_object(json!({"kind": "node", "id": "b", "evil": 1})).is_err());
    assert!(with_object(json!({"kind": "literal", "value": 1, "evil": 2})).is_err());
    // Blank/padded node identities.
    assert!(with_object(json!({"node": ""})).is_err());
    assert!(with_object(json!({"node": " b "})).is_err());
    assert!(with_object(json!("")).is_err());
    // Literal null is a legitimate literal object.
    let out = with_object(json!({"literal": null})).unwrap();
    assert_eq!(out["object"], json!({"kind": "literal", "value": null}));
}
