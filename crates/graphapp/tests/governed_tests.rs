//! GOVERNED acceptance tests — task 2.7 (WIRING-DESIGN §2, §7).
//!
//! Compiled only under `--features governed`; in the default build
//! this file is empty and the crate's dependency tree stays empty.
//! These tests prove the Governor's DecisionRecord export follows
//! the ref-guards kernel's records chain law (admission, seal,
//! verification) and claims state law (construction, promotability,
//! defeat) — and that the adoption is a transcription: the exported
//! records name the Governor's own seal digests, and tampering or
//! field-smuggling is caught by the kernel law itself.

#![cfg(feature = "governed")]

use graphapp::kernel_export::{decision_claim, export_decision_chain, verify_decision_chain};
use graphapp::merge::{
    Governor, GovernorPolicy, GraphSnapshot, MergeKind, MergeProposal, NodeSnapshot,
    ProposalPayload, PropositionContext, Verdict, HOST_PROPOSER,
};
use graphapp::util::hex32;
use ref_guards::claims::ClaimState;
use std::collections::BTreeSet;

fn snap() -> GraphSnapshot {
    GraphSnapshot {
        nodes: vec![
            NodeSnapshot {
                value: 0,
                version: 0,
                deps: vec![],
            },
            NodeSnapshot {
                value: 0,
                version: 0,
                deps: vec![],
            },
        ],
    }
}

fn correct(target: u32, value: i64) -> MergeProposal {
    MergeProposal::new(
        HOST_PROPOSER,
        MergeKind::CorrectEvidence,
        target,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value: value },
        0,
        None,
        Vec::new(),
        Vec::new(),
    )
}

/// Two corrections contend for node 0: one Accept, one NeedsRebase.
fn contention_governor() -> Governor {
    let mut gov = Governor::new(GovernorPolicy::default());
    gov.submit(1, correct(0, 10));
    gov.submit(1, correct(0, 20));
    gov.select(1, &snap(), &BTreeSet::new());
    gov
}

#[test]
fn exported_chain_verifies_under_kernel_records_law() {
    let gov = contention_governor();
    let decisions = gov.journal().decisions();
    assert_eq!(decisions.len(), 2);

    let chain = gov.kernel_decision_chain().unwrap();
    assert_eq!(chain.len(), decisions.len());
    assert_eq!(verify_decision_chain(&chain), Ok(2));

    // Genesis linkage and transcription fidelity: each exported
    // record names the Governor's own seal digest of its source.
    assert_eq!(chain[0]["prev_hash"], "GENESIS");
    assert_eq!(chain[1]["prev_hash"], chain[0]["hash"]);
    for (entry, d) in chain.iter().zip(decisions.iter()) {
        assert_eq!(entry["kind"], "decision");
        assert_eq!(entry["decision_digest"], hex32(&d.digest));
        assert_eq!(entry["proposal_id"], hex32(&d.proposal_id));
        assert_eq!(entry["policy_digest"], hex32(&d.policy_digest));
        assert_eq!(entry["tick"], 1);
    }
    let verdicts: Vec<&str> = chain
        .iter()
        .map(|e| e["verdict"].as_str().unwrap())
        .collect();
    assert!(verdicts.contains(&"Accept") && verdicts.contains(&"NeedsRebase"));
}

#[test]
fn claims_law_governs_exported_decisions() {
    // Contention: the winner's claim is a promotable Claim; the
    // loser's outcome is an Observation (an attested fact).
    let gov = contention_governor();
    let claims = gov.kernel_decision_claims().unwrap();
    assert_eq!(claims.len(), 2);
    let winner = claims
        .iter()
        .find(|c| matches!(c.state(), ClaimState::Claim))
        .expect("the accepted decision asserts a Claim");
    assert!(winner.promotable());
    assert!(winner.provenance()[0].starts_with("decision:"));
    assert!(winner.provenance()[1].starts_with("policy:"));
    let loser = claims
        .iter()
        .find(|c| matches!(c.state(), ClaimState::Observation))
        .expect("the rebased decision asserts an Observation");
    assert!(!loser.text().is_empty());

    // Supersession: B supersedes pending A (merge T2 mechanics).
    // A's claim is defeated in place under kernel law and can
    // never promote; B's stands as a Claim.
    let mut gov = Governor::new(GovernorPolicy::default());
    let a = correct(0, 111);
    let b = MergeProposal::new(
        HOST_PROPOSER,
        MergeKind::CorrectEvidence,
        0,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value: 222 },
        0,
        Some(a.proposal_id),
        Vec::new(),
        Vec::new(),
    );
    let b_id = b.proposal_id;
    gov.submit(1, a.clone());
    gov.submit(1, b);
    gov.select(1, &snap(), &BTreeSet::new());

    let da = gov.journal().decision_for(&a.proposal_id).unwrap();
    assert_eq!(da.verdict, Verdict::Superseded { by: b_id });
    let claim_a = decision_claim(da).unwrap();
    match claim_a.state() {
        ClaimState::SupersededByBypass { by } => {
            assert_eq!(by, &hex32(&b_id), "defeat names the superseding proposal");
        }
        other => panic!("superseded decision must land in SupersededByBypass, got {other:?}"),
    }
    assert!(
        !claim_a.promotable(),
        "a defeated claim never promotes again"
    );
    assert!(
        claim_a
            .provenance()
            .iter()
            .any(|p| p.starts_with("superseded-by:")),
        "the defeat itself is receipted in the claim's provenance"
    );
}

#[test]
fn tampered_export_fails_kernel_verification() {
    let gov = contention_governor();
    let mut chain = export_decision_chain(gov.journal()).unwrap();
    chain[0]["tick"] = serde_json::json!(999);
    let err = verify_decision_chain(&chain).unwrap_err();
    assert!(
        err.contains("hash mismatch"),
        "kernel chain law names the break: {err}"
    );
}

#[test]
fn smuggled_field_fails_admission_even_when_resealed() {
    let gov = contention_governor();
    let mut chain = export_decision_chain(gov.journal()).unwrap();
    // Smuggle a fake "verified" flag into the first record, then
    // reseal the whole chain so every hash is internally
    // consistent. §56 admission must still refuse it: the field is
    // not on the allowlist.
    chain[0].insert("verified".to_string(), serde_json::json!(true));
    let mut head: Option<String> = None;
    for e in chain.iter_mut() {
        let mut m = e.clone();
        m.remove("prev_hash");
        m.remove("hash");
        let sealed = ref_guards::records::seal(m, head.as_deref()).unwrap();
        head = sealed["hash"].as_str().map(str::to_string);
        *e = sealed;
    }
    // The chain is hash-consistent (records::verify_chain alone
    // passes) — it is the admission law that refuses it.
    assert!(ref_guards::records::verify_chain(&chain).is_ok());
    let err = verify_decision_chain(&chain).unwrap_err();
    assert!(
        err.contains("not allowed"),
        "admission names the field: {err}"
    );
}
