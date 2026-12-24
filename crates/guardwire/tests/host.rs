//! Host-path acceptance tests (WIRE-28 sprint): P01/P05 (predicate is
//! host policy, no default), W16 (pre-registered contracts), I01
//! (replayed state as a predicate input to authorization), L03 (anchor
//! verification contract for persisted runs).
use guardwire::{run_scenario, run_scenario_with_host, verify_persisted_run, WireHost};
use serde_json::{json, Value};
use std::path::PathBuf;

fn load(name: &str) -> Value {
    let p = format!("{}/scenarios/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}
fn root(name: &str) -> PathBuf {
    let r = std::env::temp_dir().join(format!("guardwire-host-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    r
}
/// The clean scenario split at the boundary the way a host assembles a
/// run: predicate out of the request, into the host policy.
fn split(name: &str) -> (Value, WireHost) {
    let mut sc = load(name);
    let completion = sc.as_object_mut().unwrap().remove("completion");
    let host = WireHost {
        completion,
        contracts: vec![("ops".into(), "publish".into())],
        authorization: None,
    };
    (sc, host)
}

#[test]
fn p01_host_supplied_predicate_completes() {
    let (sc, host) = split("01-clean.json");
    let r = run_scenario_with_host(&sc, &root("p01-ok"), &host);
    assert_eq!(r["verdict"], "COMPLETED");
}

#[test]
fn p01_scenario_carried_predicate_is_refused_at_admission() {
    let (_, host) = split("01-clean.json");
    let sc = load("01-clean.json"); // still carries its own "completion"
    let r = run_scenario_with_host(&sc, &root("p01-admission"), &host);
    assert_eq!(r["verdict"], "BLOCKED_AT_ADMISSION");
}

#[test]
fn p01_no_host_predicate_cannot_complete_and_no_work_runs() {
    let (sc, mut host) = split("01-clean.json");
    host.completion = None;
    let r = root("p01-none");
    let report = run_scenario_with_host(&sc, &r, &host);
    assert_eq!(report["verdict"], "BLOCKED_AT_PIPELINE");
    assert!(
        !r.join("data/out/report.json").exists(),
        "work must not run without a host predicate"
    );
    // The fixture path has no default either: a scenario file without a
    // completion predicate no longer rides a default `true`.
    let r2 = root("p01-fixture-none");
    let report2 = run_scenario(&sc, &r2);
    assert_eq!(report2["verdict"], "BLOCKED_AT_PIPELINE");
    assert!(!r2.join("data/out/report.json").exists());
}

#[test]
fn w16_unregistered_queue_is_blocked_registered_completes() {
    let (sc, mut host) = split("01-clean.json");
    host.contracts = vec![("other".into(), "kind".into())];
    let report = run_scenario_with_host(&sc, &root("w16-unregistered"), &host);
    assert_eq!(report["verdict"], "BLOCKED_AT_WORKFLOW");
    let detail = report["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["step"] == "workflow")
        .unwrap()["detail"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(detail.contains("UnknownKind"), "{detail}");
    // The registered pair completes (control).
    let (sc2, host2) = split("01-clean.json");
    let report2 = run_scenario_with_host(&sc2, &root("w16-registered"), &host2);
    assert_eq!(report2["verdict"], "COMPLETED");
}

#[test]
fn i01_replayed_state_is_a_predicate_input_to_authorization() {
    // 01-clean replays base {quota: 10} + patch replace /quota -> 9.
    let (sc, mut host) = split("01-clean.json");
    host.authorization = Some(json!({"==": [{"var": "quota"}, 10]}));
    let r = root("i01-denied");
    let report = run_scenario_with_host(&sc, &r, &host);
    assert_eq!(report["verdict"], "DENIED");
    assert!(
        !r.join("data/out/report.json").exists(),
        "denied by replayed state: no work may land"
    );
    // The state as replayed (quota 9) admits the operation (control).
    let (sc2, mut host2) = split("01-clean.json");
    host2.authorization = Some(json!({"==": [{"var": "quota"}, 9]}));
    let report2 = run_scenario_with_host(&sc2, &root("i01-admitted"), &host2);
    assert_eq!(report2["verdict"], "COMPLETED");
    // A malformed authorization predicate fails closed, never admits.
    let (sc3, mut host3) = split("01-clean.json");
    host3.authorization = Some(json!({"nope": [1]}));
    let report3 = run_scenario_with_host(&sc3, &root("i01-malformed"), &host3);
    assert_eq!(report3["verdict"], "DENIED");
}

#[test]
fn l03_truncated_chain_fails_anchor_verification() {
    let r = root("l03-anchor");
    let report = run_scenario(&load("01-clean.json"), &r);
    assert_eq!(report["verdict"], "COMPLETED");
    let head = report["head_hash"].as_str().unwrap().to_string();
    let count = report["receipts"].as_array().unwrap().len();
    // The intact run verifies against its own reported anchor.
    assert_eq!(verify_persisted_run(&r, &head, count), Ok(count));
    // Truncate the persisted chain and rewrite job.json to match the
    // shortened chain — the shape the bare chain cannot catch.
    let text = std::fs::read_to_string(r.join("receipts.json")).unwrap();
    let arr: Vec<Value> = serde_json::from_str(&text).unwrap();
    let short: Vec<Value> = arr.iter().take(2).cloned().collect();
    let short_maps: Vec<serde_json::Map<String, Value>> = short
        .iter()
        .map(|v| v.as_object().unwrap().clone())
        .collect();
    assert!(
        ref_guards::records::verify_chain(&short_maps).is_ok(),
        "the truncated chain verifies on its own terms"
    );
    let short_head = short_maps.last().unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(
        r.join("receipts.json"),
        serde_json::to_string_pretty(&short).unwrap(),
    )
    .unwrap();
    let mut job: Value =
        serde_json::from_str(&std::fs::read_to_string(r.join("job.json")).unwrap()).unwrap();
    job["receipt_head"] = json!(short_head);
    job["receipt_count"] = json!(2);
    std::fs::write(
        r.join("job.json"),
        serde_json::to_string_pretty(&job).unwrap(),
    )
    .unwrap();
    // Against the pinned anchor the truncation is refused.
    let err = verify_persisted_run(&r, &head, count).unwrap_err();
    assert!(
        err.contains("does not match the pinned anchor count"),
        "{err}"
    );
}
