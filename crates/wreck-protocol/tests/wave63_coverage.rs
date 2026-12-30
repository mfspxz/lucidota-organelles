//! Wave63 coverage: serde-boundary validation (Sha, unknown fields),
//! trailer authority, decision validation, verify binds record (HOLD Jan1).
use wreck_protocol::{
    ChangeClaim, ChangeStatus, Claim, ClaimKind, ConflictKind, ConflictRef, DecisionRecord,
    Evidence, EvidenceKind, PolicyResult, ProvenanceEntry, ProvenanceKind, ScopeItem, Sha, Verdict,
};

fn sha(c: char) -> Sha {
    Sha::new(&c.to_string().repeat(40)).unwrap()
}
fn claim() -> ChangeClaim {
    let mut c =
        ChangeClaim::propose("wreck-63", "agent-a", "task-1", sha('a'), sha('b'), "do it").unwrap();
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
fn draft(verdict: Verdict) -> Result<DecisionRecord, String> {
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
            pass: true,
            rule: "default-allow".into(),
        },
        "GENESIS",
    )
}

#[test]
fn valid_semantics_preserved() {
    let c = claim();
    let msg = format!("do it\n\n{}", c.to_trailer());
    let back = ChangeClaim::from_trailer(&msg).unwrap();
    assert_eq!(back.change_id, "wreck-63");
    assert_eq!(back.status, ChangeStatus::Proposed);
    assert_eq!(Sha::new(&"A".repeat(40)).unwrap().as_str(), "a".repeat(40));
    let key = b"test-authority-key-32-bytes-long!!!!";
    let mut d = draft(Verdict::Accept).unwrap();
    d.seal(key, "governor-test", "2026-12-29T00:00:00Z")
        .unwrap();
    d.verify_receipt_with(key).unwrap();
    assert!(ChangeClaim::from_trailer("no trailer").is_none());
}

#[test]
fn sha_deserialize_validated_and_normalized() {
    // Derived Deserialize bypassed Sha::new: any string was a "Sha",
    // uppercase was not normalized, trailers carried garbage base/head.
    assert!(serde_json::from_str::<Sha>("\"abc\"").is_err());
    assert!(serde_json::from_str::<Sha>(&format!("\"{}\"", "z".repeat(40))).is_err());
    let s: Sha = serde_json::from_str(&format!("\"{}\"", "A".repeat(40))).unwrap();
    assert_eq!(s.as_str(), "a".repeat(40));
    let mut v = serde_json::to_value(claim()).unwrap();
    v["base"] = serde_json::json!("not-a-sha");
    let msg = format!("Wreck-Claim: {}", v);
    assert!(ChangeClaim::from_trailer(&msg).is_none());
}

#[test]
fn unknown_fields_rejected_on_deserialize() {
    // Typo'd/extra fields were silently ignored at every struct boundary.
    let mut v = serde_json::to_value(claim()).unwrap();
    v["dependecies"] = serde_json::json!([]);
    assert!(serde_json::from_value::<ChangeClaim>(v).is_err());
    let mut v = serde_json::to_value(claim()).unwrap();
    v["claims"][0]["statment"] = serde_json::json!("x");
    assert!(serde_json::from_value::<ChangeClaim>(v).is_err());
    let mut v = serde_json::to_value(claim()).unwrap();
    v["evidence"][0]["digset"] = serde_json::json!("x");
    assert!(serde_json::from_value::<ChangeClaim>(v).is_err());
    let mut v = serde_json::to_value(draft(Verdict::Accept).unwrap()).unwrap();
    v["verdict2"] = serde_json::json!("accept");
    assert!(serde_json::from_value::<DecisionRecord>(v).is_err());
    let mut v = serde_json::to_value(draft(Verdict::Accept).unwrap()).unwrap();
    v["policy"]["rules"] = serde_json::json!("x");
    assert!(serde_json::from_value::<DecisionRecord>(v).is_err());
}

#[test]
fn trailer_authority_and_identity_validation() {
    // A trailer is agent-influenced: it arrived with status MERGED, or
    // two conflicting trailers (first silently won), duplicate claim /
    // evidence ids, self-dependency, invalid dependency ids.
    let mut v = serde_json::to_value(claim()).unwrap();
    v["status"] = serde_json::json!("MERGED");
    assert!(ChangeClaim::from_trailer(&format!("Wreck-Claim: {}", v)).is_none());
    let t = claim().to_trailer();
    assert!(ChangeClaim::from_trailer(&format!("{t}\n{t}")).is_none());
    let mut c = claim();
    c.claims.push(c.claims[0].clone());
    assert!(ChangeClaim::from_trailer(&c.to_trailer()).is_none());
    let mut c = claim();
    c.evidence.push(c.evidence[0].clone());
    assert!(ChangeClaim::from_trailer(&c.to_trailer()).is_none());
    let mut c = claim();
    c.dependencies = vec!["wreck-63".into()];
    assert!(ChangeClaim::from_trailer(&c.to_trailer()).is_none());
    let mut c = claim();
    c.dependencies = vec!["../../evil".into()];
    assert!(ChangeClaim::from_trailer(&c.to_trailer()).is_none());
    let mut c = claim();
    c.dependencies = vec!["wreck-1".into(), "wreck-1".into()];
    assert!(ChangeClaim::from_trailer(&c.to_trailer()).is_none());
    // A valid dependency still parses.
    let mut c = claim();
    c.dependencies = vec!["wreck-1".into()];
    assert!(ChangeClaim::from_trailer(&c.to_trailer()).is_some());
}

#[test]
fn decision_and_propose_validation() {
    // Vacuous/blank verdicts and identities were sealed as-is.
    assert!(draft(Verdict::Blocked { by: vec![] }).is_err());
    assert!(draft(Verdict::Reject {
        reason: " ".into(),
        rule: "R".into()
    })
    .is_err());
    assert!(draft(Verdict::Reject {
        reason: "x".into(),
        rule: "".into()
    })
    .is_err());
    assert!(draft(Verdict::NeedsRebase {
        onto: "not-a-sha".into()
    })
    .is_err());
    assert!(draft(Verdict::NeedsRebase {
        onto: "c".repeat(40)
    })
    .is_ok());
    let bad_policy = DecisionRecord::draft(
        &claim(),
        Verdict::Accept,
        vec![],
        vec![],
        0,
        0,
        0,
        vec![],
        PolicyResult {
            pass: true,
            rule: " ".into(),
        },
        "GENESIS",
    );
    assert!(bad_policy.is_err());
    let bad_conflict = DecisionRecord::draft(
        &claim(),
        Verdict::Accept,
        vec![],
        vec![],
        0,
        0,
        0,
        vec![ConflictRef {
            with_change: " ".into(),
            kind: ConflictKind::Textual,
            detail: "x".into(),
        }],
        PolicyResult {
            pass: true,
            rule: "r".into(),
        },
        "GENESIS",
    );
    assert!(bad_conflict.is_err());
    let d = draft(Verdict::Accept).unwrap();
    assert!(d
        .clone()
        .with_provenance(vec![ProvenanceEntry {
            kind: ProvenanceKind::Blob,
            id: " ".into(),
            hash: "abc".into(),
        }])
        .is_err());
    assert!(draft(Verdict::Accept)
        .unwrap()
        .with_provenance(vec![ProvenanceEntry {
            kind: ProvenanceKind::Blob,
            id: "blob-1".into(),
            hash: "".into(),
        }])
        .is_err());
    assert!(draft(Verdict::Accept)
        .unwrap()
        .with_merge(sha('c'), " ")
        .is_err());
    assert!(ChangeClaim::propose("wreck-64", " ", "t", sha('a'), sha('b'), "x").is_err());
    assert!(ChangeClaim::propose("wreck-64", "a", "t", sha('a'), sha('b'), " ").is_err());
    assert!(ChangeClaim::propose("wreck-64", "a\nb", "t", sha('a'), sha('b'), "x").is_err());
}

#[test]
fn verify_binds_current_record_not_just_envelope() {
    // Mutating the record after sealing still verified: verify checked
    // only the envelope, never that the record matches what was sealed.
    let key = b"test-authority-key-32-bytes-long!!!!";
    let mut d = draft(Verdict::Accept).unwrap();
    d.seal(key, "governor-test", "2026-12-29T00:00:00Z")
        .unwrap();
    d.verify_receipt_with(key).unwrap();
    let mut mutated = d.clone();
    mutated.tests = 999;
    assert!(mutated.verify_receipt_with(key).is_err());
    let mut mutated = d.clone();
    mutated.verdict = Verdict::Reject {
        reason: "x".into(),
        rule: "R".into(),
    };
    assert!(mutated.verify_receipt_with(key).is_err());
    let mut mutated = d;
    mutated.decision_hash = "0".repeat(64);
    assert!(mutated.verify_receipt_with(key).is_err());
}
