use organelle_host::{CallContext, Host, Organelle};
use ref_ontology_judge::*;
use serde_json::json;
use std::sync::Arc;

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}
fn graph() -> ProvenanceGraph {
    ProvenanceGraph::build(&[
        ("census-registry".into(), vec![]),
        ("access-log".into(), ids(&["census-registry"])),
        ("gate-input-telemetry".into(), vec![]),
        ("gate:transit-access".into(), ids(&["gate-input-telemetry"])),
    ])
    .unwrap()
}
fn claim() -> ClaimBinding {
    ClaimBinding {
        gate_id: "gate:transit-access".into(),
        affected_audience: ids(&["riders", "wheelchair-users"]),
        window_start: 10,
        window_end: 90,
        now: 100,
    }
}
fn denom() -> DenominatorV2 {
    DenominatorV2 {
        included: 9500,
        excluded_strata: vec![
            Stratum {
                name: "non-attempters".into(),
                count: 300,
            },
            Stratum {
                name: "unreachable".into(),
                count: 200,
            },
        ],
        leavers: 0,
        leavers_recorded: true,
        dedup: true,
        satisfied_permille: 900,
        asserted_e_permille: Some(50),
        selection_mechanism: "mech:access-record-sample".into(),
        selection_label: "independent-access-records".into(),
        gate_id: "gate:transit-access".into(),
        gate_mechanism: "mech:gate-check".into(),
        denominator_operators: ids(&["op:denom-team"]),
        gate_operators: ids(&["op:gate-team"]),
        denominator_sources: ids(&["access-log"]),
        audience: ids(&["riders", "wheelchair-users", "visitors"]),
        start: 10,
        end: 90,
        expiry: 200,
    }
}
fn call(op: &str, input: serde_json::Value) -> serde_json::Value {
    let h = Host::new();
    let o: Arc<dyn Organelle> = organelle();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
        .unwrap()
}

#[test]
fn valid_judge_v2_preserved_wave163() {
    let v = judge_v2(&graph(), &claim(), &denom(), EMode::Derived);
    assert_eq!(
        v.verdict,
        Verdict::Endorsed {
            lo_permille: 855,
            hi_permille: 905
        }
    );
    assert_eq!(normalize_id("  Op:Gate-Team "), "op:gate-team");
}

#[test]
fn extended_invisible_aliases_cannot_evade() {
    let desc = organelle().manifest().description;
    assert!(
        desc.contains("strict"),
        "manifest must declare strict handling: {desc}"
    );
    for alias in [
        "op:gate-team\u{e0100}",
        "op:gate-team\u{fe0f}",
        "op:gate-team\u{e0020}",
        "op:gate-team\u{2065}",
        "op:gate-team\u{180e}",
        "op:gate-team\u{2800}",
    ] {
        let mut d = denom();
        d.denominator_operators = vec![alias.to_string()];
        assert_eq!(
            judge_v2(&graph(), &claim(), &d, EMode::Derived).verdict,
            Verdict::Withheld("operator-overlap-denominator-gate"),
            "alias {alias:?} evaded"
        );
    }
}

#[test]
fn interval_total_zero_and_inconsistent_counts_safe() {
    // Public interval_v2 panicked on total=0 (division by zero).
    assert_eq!(interval_v2(&denom(), 0, 0), (0, 1000));
    let (lo, hi) = interval_v2(&denom(), 999_999, 10);
    assert!(lo <= hi && hi <= 1000, "interval ({lo},{hi}) out of range");
}

#[test]
fn empty_or_duplicate_audience_never_endorses() {
    let mut c = claim();
    c.affected_audience = vec![];
    let mut d = denom();
    d.audience = vec![];
    assert!(
        !judge_v2(&graph(), &c, &d, EMode::Derived)
            .verdict
            .is_endorsed(),
        "empty audience endorsed"
    );
    let mut c2 = claim();
    c2.affected_audience = ids(&["riders", "RIDERS"]);
    assert!(
        !judge_v2(&graph(), &c2, &denom(), EMode::Derived)
            .verdict
            .is_endorsed(),
        "duplicate affected audience endorsed"
    );
    let mut c3 = claim();
    c3.affected_audience = ids(&["\u{e0100}"]);
    assert!(
        !judge_v2(&graph(), &c3, &denom(), EMode::Derived)
            .verdict
            .is_endorsed(),
        "invisible-only affected audience endorsed"
    );
}

#[test]
fn blank_denominator_prose_is_malformed() {
    let mut store = InMemoryEvidenceStore::new();
    for (ptr, kind) in [("art-1", "artifact"), ("probe-1", "probe")] {
        store.insert(
            ptr,
            Evidence {
                kind: kind.into(),
                scope: "transit".into(),
                subject: "access".into(),
                witness: "w-1".into(),
                expires: 500,
            },
        );
    }
    let mk = |selection: &str, excluded: &str| Claim {
        artifact: "art-1".into(),
        probe: "probe-1".into(),
        witness: "w-1".into(),
        scope: "transit".into(),
        subject: "access".into(),
        now: 100,
        satisfied_permille: 950,
        denominator: Some(Denominator {
            population: 10000,
            selection: selection.into(),
            start: 10,
            end: 90,
            dedup: true,
            excluded_strata: excluded.into(),
            leavers_recorded: true,
            e_permille: 0,
            expiry: 200,
        }),
    };
    for (sel, exc) in [
        ("   ", "none"),
        ("\u{e0100}", "none"),
        ("records", " \u{200b}"),
    ] {
        assert!(
            matches!(fixed_judge(&store, &mk(sel, exc)), Verdict::Malformed(_)),
            "blank prose sel={sel:?} exc={exc:?} judged {:?}",
            fixed_judge(&store, &mk(sel, exc))
        );
    }
}

#[test]
fn unknown_fields_are_malformed_verdicts() {
    // Top-level and nested unknown fields were silently ignored.
    let out = call("judge_v2", json!({"claim": null, "bogus": 1}));
    assert_eq!(out["verdict"], "malformed", "{out}");
    assert_eq!(out["reason"], "unknown-field", "{out}");
    let out = call(
        "judge_v2",
        json!({"claim": {"artifact": "a", "probe": "p", "witness": "w",
                         "scope": "s", "subject": "x", "bogus": 1}}),
    );
    assert_eq!(out["reason"], "unknown-field", "{out}");
    let out = call(
        "judge",
        json!({"artifact": "a", "probe": "p", "witness": "w", "scope": "s",
               "subject": "x", "now": 1, "satisfied_permille": 1,
               "denominator": null, "bogus": true}),
    );
    assert_eq!(out["reason"], "unknown-field", "{out}");
    // Non-object input names its shape in the reason.
    let out = call("judge_v2", json!([1, 2]));
    assert_eq!(out["verdict"], "malformed", "{out}");
    assert!(
        out["reason"].as_str().unwrap().contains("array"),
        "shape not named: {out}"
    );
}
