use organelle_host::{CallContext, Host, HostRef};
use ref_policy_gate::{
    evaluate, organelle, EmptyPolicy, Gate, Inputs, MissingInput, Op, Policy, Predicate,
    SignedPolicyRevision, Verdict,
};
use serde_json::json;

fn policy(gates: Vec<Gate>) -> Policy {
    Policy {
        on_empty: EmptyPolicy::Deny,
        on_missing_input: MissingInput::Fail,
        gates,
    }
}
fn gate(name: &str, preds: Vec<Predicate>) -> Gate {
    Gate {
        name: name.into(),
        predicates: preds,
    }
}
fn pred(input: &str, op: Op, threshold: Option<serde_json::Value>) -> Predicate {
    Predicate {
        input: input.into(),
        op,
        threshold,
    }
}
fn call(
    op: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    let host = Host::new();
    let ctx = CallContext::new("wave85", vec![]);
    let href: &dyn HostRef = &*host;
    organelle().handle(&ctx, href, op, input)
}

#[test]
fn valid_evaluate_preserved() {
    let p = policy(vec![gate(
        "QUOTA",
        vec![pred("used", Op::Le, Some(json!(40)))],
    )]);
    let inputs: Inputs = [("used".to_string(), json!(40))].into_iter().collect();
    assert_eq!(evaluate(&p, &inputs).unwrap().verdict, Verdict::Allow);
}

#[test]
fn defect_open_schema_and_unknown_fields_ignored() {
    let m = organelle().manifest();
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let base = json!({"policy": {"on_empty": "deny", "on_missing_input": "fail", "gates": []}, "inputs": {}});
    let mut v = base.clone();
    v["junk"] = json!(1);
    assert!(call("evaluate", v).is_err(), "top-level junk");
    let mut v = base.clone();
    v["policy"]["junk"] = json!(1);
    assert!(call("evaluate", v).is_err(), "policy junk");
    let mut v = base.clone();
    v["policy"]["gates"] = json!([{"name": "G", "predicates": [], "junk": 1}]);
    assert!(call("evaluate", v).is_err(), "gate junk");
    let huge = "x".repeat(100_000);
    let e = call(&huge, json!({})).unwrap_err();
    assert!(e.message.len() < 256, "{}", e.message.len());
}

#[test]
fn defect_exact_integer_comparison_beyond_2pow53() {
    // 2^53+1 <= 2^53 is false; as_f64 rounding made it pass.
    let p = policy(vec![gate(
        "G",
        vec![pred("n", Op::Le, Some(json!(9007199254740992u64)))],
    )]);
    let inputs: Inputs = [("n".to_string(), json!(9007199254740993u64))]
        .into_iter()
        .collect();
    assert_eq!(evaluate(&p, &inputs).unwrap().verdict, Verdict::Deny);
    let p = policy(vec![gate(
        "G",
        vec![pred("n", Op::Gt, Some(json!(9007199254740992u64)))],
    )]);
    assert_eq!(evaluate(&p, &inputs).unwrap().verdict, Verdict::Allow);
    // Negative side, i64 branch.
    let p = policy(vec![gate(
        "G",
        vec![pred("n", Op::Ge, Some(json!(-9007199254740992i64)))],
    )]);
    let inputs: Inputs = [("n".to_string(), json!(-9007199254740993i64))]
        .into_iter()
        .collect();
    assert_eq!(evaluate(&p, &inputs).unwrap().verdict, Verdict::Deny);
}

#[test]
fn defect_identity_and_size_budgets() {
    let inputs: Inputs = Default::default();
    // Duplicate gate names make failed_gate ambiguous.
    let p = policy(vec![gate("G", vec![]), gate("G", vec![])]);
    assert!(evaluate(&p, &inputs).is_err(), "duplicate gates");
    let p = policy(vec![gate("G\u{1}", vec![])]);
    assert!(evaluate(&p, &inputs).is_err(), "control gate name");
    let p = policy(vec![gate(&"g".repeat(100_000), vec![])]);
    assert!(evaluate(&p, &inputs).is_err(), "unbounded gate name");
    // Huge threshold cloned into every trace entry: total budget.
    let p = policy(vec![gate(
        "G",
        vec![pred("s", Op::Eq, Some(json!("t".repeat(2_000_000))))],
    )]);
    let inputs: Inputs = [("s".to_string(), json!("x"))].into_iter().collect();
    assert!(evaluate(&p, &inputs).is_err(), "threshold budget");
}

#[test]
fn defect_signed_tag_noncanonical_and_error_echo() {
    let key = [7u8; 32];
    let p = policy(vec![gate("G", vec![pred("n", Op::Le, Some(json!(1)))])]);
    let rev = SignedPolicyRevision::sign(&key, 1, p);
    assert!(rev.verify(&key).is_ok());
    let mut upper = rev.clone();
    upper.tag = upper.tag.to_uppercase();
    assert!(upper.verify(&key).is_err(), "uppercase tag");
    // Missing-input error echoed the unbounded input name.
    let p = Policy {
        on_empty: EmptyPolicy::Deny,
        on_missing_input: MissingInput::Error,
        gates: vec![gate(
            "G",
            vec![pred(&"i".repeat(100_000), Op::Le, Some(json!(1)))],
        )],
    };
    let e = evaluate(&p, &Inputs::default()).unwrap_err();
    assert!(e.0.len() < 256, "{}", e.0.len());
}

#[test]
fn guard_determinism_and_trace_completeness() {
    let p = policy(vec![
        gate("A", vec![pred("n", Op::Le, Some(json!(1)))]),
        gate("B", vec![pred("n", Op::Le, Some(json!(2)))]),
    ]);
    let inputs: Inputs = [("n".to_string(), json!(5))].into_iter().collect();
    let a = evaluate(&p, &inputs).unwrap();
    let b = evaluate(&p, &inputs).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.trace.len(), 2);
    assert_eq!(a.failed_gate.as_deref(), Some("A"));
}
