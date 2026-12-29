//! Row 10 — comparator mutation negative controls.
//!
//! The equivalence harness is only as honest as its comparator. These
//! tests mutation-test the comparator itself with stub transports:
//! mutate one surface's output → harness must FAIL; drop a receipt →
//! FAIL; reorder granted caps → PASS (canonical sort); change the cap
//! set → FAIL. A comparator that cannot fail proves nothing.

use organelle_equivalence::{
    receipt_payload, run_equivalence, run_typed_equivalence, Expectation, HostileCase, Scenario,
    TransportAdapter,
};
use organelle_host::{CallVerdict, Receipt, ReceiptKind};
use organelle_manifest::{Transport, Valence};
use serde_json::Value;

struct Stub {
    name: &'static str,
    arrival: Transport,
    output: Value,
    receipt: Option<Receipt>,
    called: bool,
}

impl TransportAdapter for Stub {
    fn name(&self) -> &'static str {
        self.name
    }
    fn call(
        &mut self,
        _caller: &str,
        _caps: &[String],
        _codon: &str,
        _op: &str,
        _input: Value,
    ) -> Result<Value, String> {
        self.called = true;
        Ok(self.output.clone())
    }
    fn hostile_call(&mut self, _case: &HostileCase) -> Result<Value, String> {
        Err("stub: no hostile surface".into())
    }
    fn arrival(&self) -> Transport {
        self.arrival
    }
    fn last_receipt(&self) -> Option<Receipt> {
        // Receipt exists only after the call, like a real host.
        if self.called {
            self.receipt.clone()
        } else {
            None
        }
    }
}

fn receipt(id: &str, transport: Transport, caps: Vec<&str>) -> Receipt {
    Receipt {
        id: id.into(),
        ts: "2026-12-24T00:00:00Z".into(),
        seq: 1,
        kind: ReceiptKind::Invocation,
        codon: "kv".into(),
        op: "get".into(),
        manifest_version: "1.0.0".into(),
        caller: "equivalence".into(),
        granted_capabilities: caps.into_iter().map(String::from).collect(),
        transport: Some(transport),
        input_hash: "aa".repeat(32),
        output_hash: "bb".repeat(32),
        verdict: CallVerdict::Ok,
        valence: Valence::Candidate,
        chat: None,
        typed_outcome: None,
        prev: "GENESIS".into(),
        note: None,
    }
}

fn scenario() -> Vec<Scenario> {
    vec![Scenario {
        name: "mutation-probe",
        codon: "kv",
        op: "get",
        input: serde_json::json!({"key": "k"}),
        capabilities: vec![],
        expect: Expectation::Exact(serde_json::json!({"value": 1})),
    }]
}

fn pair(b_output: Value, b_receipt: Option<Receipt>) -> Vec<Box<dyn TransportAdapter>> {
    vec![
        Box::new(Stub {
            name: "native",
            arrival: Transport::Native,
            output: serde_json::json!({"value": 1}),
            receipt: Some(receipt(
                "r-native",
                Transport::Native,
                vec!["kv.read", "kv.write"],
            )),
            called: false,
        }),
        Box::new(Stub {
            name: "unix",
            arrival: Transport::UnixSocket,
            output: b_output,
            receipt: b_receipt,
            called: false,
        }),
    ]
}

#[test]
fn control_identical_surfaces_pass() {
    let mut adapters = pair(
        serde_json::json!({"value": 1}),
        Some(receipt(
            "r-unix",
            Transport::UnixSocket,
            vec!["kv.read", "kv.write"],
        )),
    );
    let report = run_typed_equivalence(&scenario(), &mut adapters);
    assert!(report.all_green(), "{}", report.summary());
}

#[test]
fn mutated_output_field_fails() {
    let mut adapters = pair(
        serde_json::json!({"value": 2}),
        Some(receipt(
            "r-unix",
            Transport::UnixSocket,
            vec!["kv.read", "kv.write"],
        )),
    );
    let report = run_equivalence(&scenario(), &mut adapters);
    assert!(!report.all_green(), "mutated output must fail the harness");
    assert!(
        !report.cross_transport_diffs.is_empty(),
        "cross-transport diff must name the mutation: {}",
        report.summary()
    );
}

#[test]
fn dropped_receipt_fails() {
    let mut adapters = pair(serde_json::json!({"value": 1}), None);
    let report = run_typed_equivalence(&scenario(), &mut adapters);
    assert!(!report.all_green(), "dropped receipt must fail the harness");
    assert!(
        report.receipt_diffs.iter().any(|d| d.contains("missing")),
        "receipt diff must name the drop: {}",
        report.summary()
    );
}

#[test]
fn cap_reorder_passes_cap_set_change_fails() {
    // Reorder: canonical sort makes payloads equal.
    let a = receipt("r1", Transport::Native, vec!["kv.write", "kv.read"]);
    let b = receipt(
        "r2",
        Transport::UnixSocket,
        vec!["kv.read", "kv.write", "kv.read"],
    );
    assert_eq!(receipt_payload(&a), receipt_payload(&b));

    // Set change: one extra granted cap must diff, end to end.
    let mut adapters = pair(
        serde_json::json!({"value": 1}),
        Some(receipt(
            "r-unix",
            Transport::UnixSocket,
            vec!["kv.read", "kv.write", "admin"],
        )),
    );
    let report = run_typed_equivalence(&scenario(), &mut adapters);
    assert!(!report.all_green(), "cap set change must fail the harness");
    assert!(!report.receipt_diffs.is_empty(), "{}", report.summary());
}

#[test]
fn mutated_receipt_field_fails() {
    let mut bad = receipt("r-unix", Transport::UnixSocket, vec!["kv.read", "kv.write"]);
    bad.output_hash = "cc".repeat(32);
    let mut adapters = pair(serde_json::json!({"value": 1}), Some(bad));
    let report = run_typed_equivalence(&scenario(), &mut adapters);
    assert!(!report.all_green(), "mutated receipt field must fail");
    assert!(!report.receipt_diffs.is_empty(), "{}", report.summary());
}
