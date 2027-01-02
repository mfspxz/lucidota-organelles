//! Wave154 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host, HostRef, Organelle, OrganelleError};
use ref_policy_gate::{
    evaluate, organelle, EmptyPolicy, Gate, Inputs, MissingInput, Op, Policy, Predicate,
    PredicateOutcome, Verdict,
};
use serde_json::json;
use std::sync::Arc;
fn call(
    org: &Arc<dyn Organelle>,
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, OrganelleError> {
    let host = Host::new();
    let ctx = CallContext::new("wave154", vec![]);
    let href: &dyn HostRef = &*host;
    org.handle(&ctx, href, op, input)
}
fn msg(org: &Arc<dyn Organelle>, op: &str, v: serde_json::Value) -> String {
    call(org, op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn policy(preds: Vec<Predicate>) -> Policy {
    Policy {
        on_empty: EmptyPolicy::Deny,
        on_missing_input: MissingInput::Fail,
        gates: vec![Gate {
            name: "G".into(),
            predicates: preds,
        }],
    }
}
fn pred(input: &str, op: Op, threshold: Option<serde_json::Value>) -> Predicate {
    Predicate {
        input: input.into(),
        op,
        threshold,
    }
}
fn inputs(pairs: &[(&str, serde_json::Value)]) -> Inputs {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}
fn valid_input() -> serde_json::Value {
    json!({"policy":{"on_empty":"deny","on_missing_input":"fail","gates":[
        {"name":"QUOTA","predicates":[{"input":"used","op":"le","threshold":40}]}]},
        "inputs":{"used":41}})
}
#[test]
fn valid_semantics_preserved_wave154() {
    let i = inputs(&[("used", json!(40))]);
    assert_eq!(
        evaluate(&policy(vec![pred("used", Op::Le, Some(json!(40)))]), &i)
            .unwrap()
            .verdict,
        Verdict::Allow
    );
    let org = organelle();
    let v = call(&org, "evaluate", valid_input()).unwrap();
    assert_eq!(v["verdict"], json!("deny"));
    assert_eq!(v["failed_gate"], json!("QUOTA"));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let org = organelle();
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let m = msg(&org, &bad, json!({}));
    assert!(
        !m.contains('\u{e0100}') && !m.contains('\u{3164}') && !m.contains('\u{2800}'),
        "leaked {m:?}"
    );
    assert!(m.contains('\u{2026}') && m.contains("unknown op"), "{m}");
    let mut v = valid_input();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(&org, "evaluate", v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    for bad in ["a\u{e0100}b", "a\u{3164}b", "a\u{2800}b"] {
        let mut p = policy(vec![pred("x", Op::Exists, None)]);
        p.gates[0].name = bad.into();
        let e = evaluate(&p, &inputs(&[])).unwrap_err();
        assert!(e.0.contains("invisible"), "{bad:?}: {}", e.0);
        let p = policy(vec![pred(bad, Op::Exists, None)]);
        assert!(evaluate(&p, &inputs(&[]))
            .unwrap_err()
            .0
            .contains("invisible"));
        let p = policy(vec![pred("x", Op::Exists, None)]);
        assert!(evaluate(&p, &inputs(&[(bad, json!(1))]))
            .unwrap_err()
            .0
            .contains("invisible"));
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    let org = organelle();
    has(
        &msg(&org, "evaluate", json!({"inputs":{}})),
        "policy",
        "missing",
    );
    has(
        &msg(&org, "evaluate", json!({"policy":null,"inputs":{}})),
        "policy",
        "null",
    );
    has(
        &msg(&org, "evaluate", json!({"policy":[],"inputs":{}})),
        "policy",
        "array",
    );
    let p = valid_input()["policy"].clone();
    has(
        &msg(&org, "evaluate", json!({"policy":p})),
        "inputs",
        "missing",
    );
    has(
        &msg(&org, "evaluate", json!({"policy":p,"inputs":null})),
        "inputs",
        "null",
    );
    has(
        &msg(&org, "evaluate", json!({"policy":p,"inputs":[]})),
        "inputs",
        "array",
    );
}
#[test]
fn non_object_and_core_empty_in_threshold() {
    let org = organelle();
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = msg(&org, "evaluate", v);
        assert!(m.contains("object") && m.contains(word), "{word}: {m}");
    }
    // An empty `in` threshold can never pass: malformed predicate,
    // like the empty contains needle, not a plain failure.
    let i = inputs(&[("n", json!(1))]);
    let ev = evaluate(&policy(vec![pred("n", Op::In, Some(json!([])))]), &i).unwrap();
    assert_eq!(
        ev.trace[0].predicates[0].outcome,
        PredicateOutcome::InvalidPredicate
    );
    assert_eq!(ev.verdict, Verdict::Deny);
    let ev = evaluate(&policy(vec![pred("n", Op::In, Some(json!([1.0])))]), &i).unwrap();
    assert_eq!(ev.trace[0].predicates[0].outcome, PredicateOutcome::Passed);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "empty", "threshold"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    use std::io::Write;
    let exe = std::env::current_exe().unwrap();
    let bin = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("ref-policy-gate");
    for payload in [
        "{\"op\":\"evaluate\",\"\\u006fp\":\"evaluate\",\"input\":{}}",
        "{\"op\":\"evaluate\",\"input\":{\"policy\":{},\"\\u0070olicy\":{},\"inputs\":{}}}",
    ] {
        let mut child = std::process::Command::new(&bin)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("spawn {}: {e}", bin.display()));
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && err.contains("duplicate"), "{err}");
    }
}
