//! Wave96 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
//! No manifest/binary in this crate; composition-side schema UNKNOWN.
use wreck_protocol::{
    ChangeClaim, ChangeStatus, Claim, ClaimKind, ConflictKind, ConflictRef, DecisionRecord,
    Evidence, EvidenceKind, PolicyResult, ProvenanceEntry, ProvenanceKind, ScopeItem, Sha, Verdict,
};

fn sha(c: char) -> Sha {
    Sha::new(&c.to_string().repeat(40)).unwrap()
}
fn claim() -> ChangeClaim {
    let mut c =
        ChangeClaim::propose("wreck-96", "agent-a", "task-1", sha('a'), sha('b'), "do it").unwrap();
    c.scope.push(ScopeItem::File {
        path: "src/x.rs".into(),
    });
    c.claims.push(Claim {
        id: "C1".into(),
        statement: "preserves API".into(),
        kind: ClaimKind::PreservesApi,
    });
    c.evidence.push(Evidence {
        id: "E1".into(),
        kind: EvidenceKind::Test,
        reference: "cargo test".into(),
        digest: "sha256:abc".into(),
    });
    c
}
fn draft(verdict: Verdict, pass: bool) -> Result<DecisionRecord, String> {
    DecisionRecord::draft(
        &claim(),
        verdict,
        vec![],
        vec![],
        1,
        1,
        1,
        vec![],
        PolicyResult {
            pass,
            rule: "default-allow".into(),
        },
        "GENESIS",
    )
}
const KEY: &[u8] = b"test-authority-key-32-bytes-long!!!!";

#[test]
fn valid_claim_decision_seal_preserved_wave96() {
    let c = claim();
    let back = ChangeClaim::from_trailer(&c.to_trailer()).unwrap();
    assert_eq!(back.change_id, "wreck-96");
    assert_eq!(back.status, ChangeStatus::Proposed);
    let mut d = draft(Verdict::Accept, true)
        .unwrap()
        .with_merge(sha('c'), "local-git")
        .unwrap();
    d.seal(KEY, "governor-test", "2026-12-29T00:00:00Z")
        .unwrap();
    d.verify_receipt_with(KEY).unwrap();
    // Empty ts is the historical absent-field default; preserved.
    let mut d = draft(Verdict::Accept, true).unwrap();
    d.seal(KEY, "governor-test", "").unwrap();
    d.verify_receipt_with(KEY).unwrap();
}

#[test]
fn seal_revalidates_and_sealed_record_is_immutable() {
    // Pub fields / deserialization bypass draft(); seal() checked only
    // actor/ts/hash-freshness, so a garbage record sealed as
    // "established". And with_merge/with_provenance/re-seal after
    // sealing silently replaced the sealed body.
    let mut d = draft(Verdict::Accept, true).unwrap();
    d.verdict = Verdict::Blocked { by: vec![] };
    d.policy.rule = " ".into();
    d.change_id = "../../evil".into();
    d.decision_hash = String::new();
    assert!(
        d.seal(KEY, "governor-test", "2026-12-29T00:00:00Z")
            .is_err(),
        "garbage sealed"
    );

    let mut d = draft(Verdict::Accept, true).unwrap();
    d.seal(KEY, "governor-test", "2026-12-29T00:00:00Z")
        .unwrap();
    assert!(
        d.clone().with_merge(sha('c'), "local-git").is_err(),
        "merge after seal"
    );
    assert!(
        d.clone()
            .with_provenance(vec![ProvenanceEntry {
                kind: ProvenanceKind::Blob,
                id: "blob-1".into(),
                hash: "abc".into(),
            }])
            .is_err(),
        "provenance after seal"
    );
    assert!(
        d.seal(KEY, "governor-test", "2026-12-29T00:01:00Z")
            .is_err(),
        "re-seal"
    );
}

#[test]
fn verdict_policy_merge_consistency_enforced() {
    // Accept + failed policy sealed as "established"; a merge outcome
    // attached to a non-Accept verdict; Blocked by itself.
    assert!(
        draft(Verdict::Accept, false).is_err(),
        "accept with failed policy"
    );
    let rejected = draft(
        Verdict::Reject {
            reason: "no".into(),
            rule: "R".into(),
        },
        false,
    )
    .unwrap();
    assert!(
        rejected.with_merge(sha('c'), "local-git").is_err(),
        "merge on reject"
    );
    assert!(
        draft(
            Verdict::Blocked {
                by: vec!["wreck-96".into()]
            },
            true
        )
        .is_err(),
        "blocked by itself"
    );
}

#[test]
fn invisible_identities_rejected_and_error_echoes_bounded() {
    // Invisible/format/bidi lookalikes minted distinct agent/task/claim
    // identities; error echoes carried the whole unbounded input.
    assert!(
        ChangeClaim::propose("wreck-97", "agent\u{200b}-a", "t", sha('a'), sha('b'), "x").is_err()
    );
    assert!(
        ChangeClaim::propose("wreck-97", "a", "task\u{202e}1", sha('a'), sha('b'), "x").is_err()
    );
    assert!(
        ChangeClaim::propose("wreck-97", "a", "t", sha('a'), sha('b'), "\u{200b}\u{feff}").is_err()
    );
    let big = "x".repeat(100_000) + "\u{202e}";
    let e = Sha::new(&big).unwrap_err();
    assert!(
        e.len() <= 200 && !e.contains('\u{202e}'),
        "sha echo: {}",
        e.len()
    );
    let e = ChangeClaim::validate_change_id(&big).unwrap_err();
    assert!(e.len() <= 200 && !e.contains('\u{202e}'), "change_id echo");
    let e = ChangeClaim::propose("wreck-97", &big, "t", sha('a'), sha('b'), "x").unwrap_err();
    assert!(e.len() <= 200 && !e.contains('\u{202e}'), "agent echo");
}

#[test]
fn duplicate_entries_and_list_caps_enforced() {
    // Duplicate scope/canon/contract/conflict/blocked entries were
    // sealed as-is; provenance had no count cap and deduped in O(n^2).
    let mut c = claim();
    c.scope.push(ScopeItem::File {
        path: "src/x.rs".into(),
    });
    assert!(c.validate().is_err(), "duplicate scope item");
    let dup_canon = DecisionRecord::draft(
        &claim(),
        Verdict::Accept,
        vec!["CANON-1".into(), "CANON-1".into()],
        vec![],
        0,
        0,
        0,
        vec![],
        PolicyResult {
            pass: true,
            rule: "r".into(),
        },
        "GENESIS",
    );
    assert!(dup_canon.is_err(), "duplicate canon entry");
    let conflict = ConflictRef {
        with_change: "wreck-1".into(),
        kind: ConflictKind::Textual,
        detail: "same".into(),
    };
    let dup_conflict = DecisionRecord::draft(
        &claim(),
        Verdict::Accept,
        vec![],
        vec![],
        0,
        0,
        0,
        vec![conflict.clone(), conflict],
        PolicyResult {
            pass: true,
            rule: "r".into(),
        },
        "GENESIS",
    );
    assert!(dup_conflict.is_err(), "duplicate conflict");
    assert!(
        draft(
            Verdict::Blocked {
                by: vec!["wreck-1".into(), "wreck-1".into()]
            },
            true
        )
        .is_err(),
        "duplicate blocked-by"
    );
    let many: Vec<ProvenanceEntry> = (0..10_001)
        .map(|i| ProvenanceEntry {
            kind: ProvenanceKind::Blob,
            id: format!("blob-{i}"),
            hash: "abc".into(),
        })
        .collect();
    assert!(
        draft(Verdict::Accept, true)
            .unwrap()
            .with_provenance(many)
            .is_err(),
        "provenance cap"
    );
}

#[test]
fn seal_timestamp_must_be_real_rfc3339() {
    // Any <=256-char text sealed as the decision timestamp.
    for bad in [
        "not-a-date",
        "2026-02-30T00:00:00Z",
        "2026-12-29",
        "2026-12-29T25:00:00Z",
        "2026-12-29T00:00:00+24:00",
        "0000-01-01T00:00:00Z",
    ] {
        let mut d = draft(Verdict::Accept, true).unwrap();
        assert!(
            d.seal(KEY, "governor-test", bad).is_err(),
            "ts {bad} sealed"
        );
    }
    let mut d = draft(Verdict::Accept, true).unwrap();
    d.seal(KEY, "governor-test", "2026-12-29T00:00:00-08:00")
        .unwrap();
    d.verify_receipt_with(KEY).unwrap();
}
