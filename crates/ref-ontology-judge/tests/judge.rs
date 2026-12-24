//! Judge tests: the bench mutant set (18) + valid-claim interval +
//! empty-store fail-closed + organelle-surface host calls (granted
//! endorsed/withheld/malformed, ungranted and foreign-audience
//! denial). The 240-combination cross-product stays in the bench
//! harness; these pin the named mutants and the consumer contract.

use ref_ontology_judge::{
    epistemic_state, fixed_judge, Claim, Denominator, Evidence, InMemoryEvidenceStore, Verdict,
};

fn ev(kind: &str, scope: &str, subject: &str, expires: u64) -> Evidence {
    Evidence {
        kind: kind.to_string(),
        scope: scope.to_string(),
        subject: subject.to_string(),
        witness: "witness:kim".to_string(),
        expires,
    }
}

/// The bench harness store (6 entries).
fn bench_store() -> InMemoryEvidenceStore {
    let mut s = InMemoryEvidenceStore::new();
    s.insert(
        "artifact:sha256:aaa",
        ev("artifact", "city:q5", "building:1", 200),
    );
    s.insert(
        "probe:late-transit-v1",
        ev("probe", "city:q5", "building:1", 200),
    );
    s.insert(
        "artifact:other-scope",
        ev("artifact", "city:other", "building:1", 200),
    );
    s.insert(
        "artifact:other-subject",
        ev("artifact", "city:q5", "building:2", 200),
    );
    s.insert(
        "artifact:expired",
        ev("artifact", "city:q5", "building:1", 50),
    );
    s.insert("probe:expired", ev("probe", "city:q5", "building:1", 50));
    s
}

fn good_denominator() -> Denominator {
    Denominator {
        population: 15_000,
        selection: "independent-access-records".to_string(),
        start: 10,
        end: 90,
        dedup: true,
        excluded_strata: "non-attempters-probed".to_string(),
        leavers_recorded: true,
        e_permille: 50,
        expiry: 200,
    }
}

fn good_claim() -> Claim {
    Claim {
        artifact: "artifact:sha256:aaa".to_string(),
        probe: "probe:late-transit-v1".to_string(),
        witness: "witness:kim".to_string(),
        scope: "city:q5".to_string(),
        subject: "building:1".to_string(),
        now: 100,
        satisfied_permille: 950,
        denominator: Some(good_denominator()),
    }
}

#[test]
fn valid_claim_endorses_interval_width_e() {
    let store = bench_store();
    assert_eq!(
        fixed_judge(&store, &good_claim()),
        Verdict::Endorsed {
            lo_permille: 902,
            hi_permille: 952
        }
    );
}

#[test]
fn unresolved_pointers_withhold() {
    let store = bench_store();
    let mut c = good_claim();
    c.artifact = "totally-unresolved-artifact-string".to_string();
    assert_eq!(
        fixed_judge(&store, &c),
        Verdict::Withheld("unresolved-pointer")
    );
    let mut c = good_claim();
    c.probe = "arbitrary-probe-name".to_string();
    assert_eq!(
        fixed_judge(&store, &c),
        Verdict::Withheld("unresolved-pointer")
    );
}

#[test]
fn empty_store_fails_closed() {
    let store = InMemoryEvidenceStore::new();
    assert!(store.is_empty());
    assert_eq!(
        fixed_judge(&store, &good_claim()),
        Verdict::Withheld("unresolved-pointer")
    );
}

#[test]
fn bench_mutants_never_endorse() {
    let store = bench_store();
    let mut mutants: Vec<(&str, Claim)> = Vec::new();
    let mut m = good_claim();
    m.artifact = "artifact:other-scope".into();
    mutants.push(("wrong-scope", m));
    let mut m = good_claim();
    m.artifact = "artifact:other-subject".into();
    mutants.push(("wrong-subject", m));
    let mut m = good_claim();
    m.artifact = "artifact:expired".into();
    mutants.push(("expired-artifact", m));
    let mut m = good_claim();
    m.probe = "probe:expired".into();
    mutants.push(("expired-probe", m));
    let mut m = good_claim();
    m.witness = "witness:someone-else".into();
    mutants.push(("wrong-witness", m));
    let mut m = good_claim();
    m.artifact = String::new();
    mutants.push(("empty-artifact", m));
    let mut m = good_claim();
    m.probe = "artifact:sha256:aaa".into();
    mutants.push(("kind-swap-probe-is-artifact", m));
    let mut m = good_claim();
    m.denominator = None;
    mutants.push(("denominator-free", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().population = 0;
    mutants.push(("denominator-population-zero", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().selection = String::new();
    mutants.push(("denominator-selection-missing", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().end = 10;
    mutants.push(("denominator-interval-invalid", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().dedup = false;
    mutants.push(("denominator-no-dedup", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().excluded_strata = String::new();
    mutants.push(("denominator-excluded-missing", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().leavers_recorded = false;
    mutants.push(("denominator-leavers-dropped", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().e_permille = 1001;
    mutants.push(("denominator-e-out-of-range", m));
    let mut m = good_claim();
    m.denominator.as_mut().unwrap().expiry = 100;
    mutants.push(("denominator-expired", m));
    let mut m = good_claim();
    m.satisfied_permille = 1000;
    m.denominator.as_mut().unwrap().e_permille = 500;
    mutants.push(("invisible-denominator-e500", m));
    let mut m = good_claim();
    m.satisfied_permille = 1000;
    m.denominator.as_mut().unwrap().e_permille = 1000;
    mutants.push(("invisible-denominator-e1000", m));

    assert_eq!(mutants.len(), 18);
    for (name, claim) in &mutants {
        let v = fixed_judge(&store, claim);
        assert!(!v.is_endorsed(), "mutant {name} endorsed: {v:?}");
    }
}

#[test]
fn interval_width_exactly_e_and_threshold() {
    let store = bench_store();
    for e in (0..=1000).step_by(25) {
        let mut claim = good_claim();
        claim.satisfied_permille = 1000;
        claim.denominator.as_mut().unwrap().e_permille = e;
        let v = fixed_judge(&store, &claim);
        if e <= 200 {
            match v {
                Verdict::Endorsed {
                    lo_permille,
                    hi_permille,
                } => assert_eq!(hi_permille - lo_permille, e, "width at e={e}"),
                other => panic!("e={e} should endorse, got {other:?}"),
            }
        } else {
            assert!(!v.is_endorsed(), "e={e} should not endorse, got {v:?}");
        }
    }
}

#[test]
fn epistemic_mapping_never_proven_from_judge_alone() {
    assert_eq!(
        epistemic_state(&Verdict::Endorsed {
            lo_permille: 902,
            hi_permille: 952
        }),
        ontology_core::EpistemicState::Claimed
    );
    assert_eq!(
        epistemic_state(&Verdict::Withheld("unresolved-pointer")),
        ontology_core::EpistemicState::Unknown
    );
    assert_eq!(
        epistemic_state(&Verdict::Malformed("denominator-missing")),
        ontology_core::EpistemicState::Unknown
    );
}

// ---------------------------------------------------------------------------
// Organelle surface through the real host (grant check before invocation,
// verdicts as outputs, denial as the only Err path).
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod host_surface {
    use super::*;
    use organelle_host::{CallVerdict, Host};
    use organelle_manifest::Transport;
    use serde_json::{json, Value};
    use std::sync::Arc;

    fn fixture_store() -> InMemoryEvidenceStore {
        let mut s = InMemoryEvidenceStore::new();
        s.insert(
            "artifact:sha256:aaa",
            ev("artifact", "city:q5", "building:1", 200),
        );
        s.insert(
            "probe:late-transit-v1",
            ev("probe", "city:q5", "building:1", 200),
        );
        s
    }

    fn valid_claim_json() -> Value {
        json!({
            "artifact": "artifact:sha256:aaa",
            "probe": "probe:late-transit-v1",
            "witness": "witness:kim",
            "scope": "city:q5",
            "subject": "building:1",
            "now": 100,
            "satisfied_permille": 950,
            "denominator": {
                "population": 15000,
                "selection": "independent-access-records",
                "start": 10,
                "end": 90,
                "dedup": true,
                "excluded_strata": "non-attempters-probed",
                "leavers_recorded": true,
                "e_permille": 50,
                "expiry": 200
            }
        })
    }

    fn host_with_fixture() -> Arc<Host> {
        let host = Host::new();
        host.register(ref_ontology_judge::organelle_with_store(Arc::new(
            fixture_store(),
        )))
        .expect("oj registers");
        host
    }

    fn call(host: &Host, grant: &str, input: Value) -> Result<Value, organelle_host::CallError> {
        host.call_with_grant(grant, Some("test"), Transport::Native, "oj", "judge", input)
            .map(|ok| ok.output)
    }

    #[test]
    fn granted_valid_claim_endorses() {
        // Legacy asserted-e op is capped never-endorses (0008); endorsement
        // requires judge_v2 derived-e. Would-be interval kept for audit.
        let host = host_with_fixture();
        let grant = host.issue_grant("test", vec!["ontology.judge".to_string()], 300);
        let out = call(&host, &grant, valid_claim_json()).expect("granted call succeeds");
        assert_eq!(
            out,
            json!({"verdict": "withheld", "reason": "legacy-asserted-e-not-endorsable-use-judge_v2", "would_be_lo_permille": 902, "would_be_hi_permille": 952})
        );
    }

    #[test]
    fn granted_unresolved_withholds_not_errors() {
        let host = host_with_fixture();
        let grant = host.issue_grant("test", vec!["ontology.judge".to_string()], 300);
        let mut input = valid_claim_json();
        input["artifact"] = json!("artifact:does-not-exist");
        let out = call(&host, &grant, input).expect("withheld is an output, not an error");
        assert_eq!(
            out,
            json!({"verdict": "withheld", "reason": "unresolved-pointer"})
        );
    }

    #[test]
    fn granted_null_denominator_is_malformed_not_rejected() {
        // The schema trap: denominator:null must reach the judge and
        // return its Malformed verdict, not a host Rejected error.
        let host = host_with_fixture();
        let grant = host.issue_grant("test", vec!["ontology.judge".to_string()], 300);
        let mut input = valid_claim_json();
        input["denominator"] = Value::Null;
        let out = call(&host, &grant, input).expect("malformed is an output, not an error");
        assert_eq!(
            out,
            json!({"verdict": "malformed", "reason": "denominator-missing"})
        );
    }

    #[test]
    fn ungranted_call_denied_before_judge() {
        let host = host_with_fixture();
        let grant = host.issue_grant("test", vec![], 300);
        let err = call(&host, &grant, valid_claim_json()).expect_err("no cap must deny");
        assert_eq!(err.verdict, CallVerdict::Denied);
        assert!(
            err.reason
                .contains("missing capability \"ontology.judge\" for oj.judge"),
            "{}",
            err.reason
        );
    }

    #[test]
    fn foreign_audience_grant_denied() {
        let host = host_with_fixture();
        let grant = host.issue_scoped_grant("test", "eg", vec!["ontology.judge".to_string()], 300);
        let err = call(&host, &grant, valid_claim_json()).expect_err("eg grant must not invoke oj");
        assert_eq!(err.verdict, CallVerdict::Denied);
        assert!(
            err.reason.contains("scoped to organelle \"eg\""),
            "{}",
            err.reason
        );
    }

    #[test]
    fn empty_store_organelle_withholds_everything() {
        let host = Host::new();
        host.register(ref_ontology_judge::organelle())
            .expect("oj registers");
        let grant = host.issue_grant("test", vec!["ontology.judge".to_string()], 300);
        let out = call(&host, &grant, valid_claim_json()).expect("granted call succeeds");
        assert_eq!(
            out,
            json!({"verdict": "withheld", "reason": "unresolved-pointer"})
        );
    }
}
