//! Wave131 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
//! No manifest/binary in this crate; composition-side schema UNKNOWN.
use wreck_protocol::{
    ChangeClaim, ClaimKind, ConflictKind, ConflictRef, DecisionRecord, PolicyResult,
    ProvenanceEntry, ProvenanceKind, ScopeItem, Sha, Verdict,
};

fn sha(c: char) -> Sha {
    Sha::new(&c.to_string().repeat(40)).unwrap()
}
fn claim() -> ChangeClaim {
    ChangeClaim::propose(
        "wreck-131",
        "agent-a",
        "task-1",
        sha('a'),
        sha('b'),
        "do it",
    )
    .unwrap()
}
fn draft(conflicts: Vec<ConflictRef>) -> Result<DecisionRecord, String> {
    DecisionRecord::draft(
        &claim(),
        Verdict::Accept,
        vec![],
        vec![],
        1,
        1,
        1,
        conflicts,
        PolicyResult {
            pass: true,
            rule: "default-allow".into(),
        },
        "GENESIS",
    )
}
const KEY: &[u8] = b"test-authority-key-32-bytes-long!!!!";

#[test]
fn valid_claim_decision_seal_preserved_wave131() {
    let c = claim();
    let back = ChangeClaim::from_trailer(&c.to_trailer()).unwrap();
    assert_eq!(back.change_id, "wreck-131");
    let mut d = draft(vec![]).unwrap();
    d.seal(KEY, "governor-test", "2026-12-29T00:00:00Z")
        .unwrap();
    d.verify_receipt_with(KEY).unwrap();
}

#[test]
fn extended_invisibles_rejected_and_echo_marked() {
    for bad in ["agent\u{e0100}a", "agent\u{3164}a", "agent\u{2800}a"] {
        assert!(
            ChangeClaim::propose("wreck-131", bad, "task-1", sha('a'), sha('b'), "x").is_err(),
            "{bad:?} accepted as agent_id"
        );
    }
    let long = format!("{}\u{e0100}", "z".repeat(100));
    let e = Sha::new(&long).unwrap_err();
    assert!(!e.contains('\u{e0100}'), "invisible leaked: {e:?}");
    assert!(e.contains('\u{2026}'), "no truncation marker: {e}");
}

#[test]
fn unknown_fields_in_enum_variants_rejected() {
    // Structs carry deny_unknown_fields, but enum variant payloads
    // silently dropped unknown fields on deserialize.
    let scope: Result<ScopeItem, _> =
        serde_json::from_str(r#"{"kind":"file","path":"src/x.rs","evil":1}"#);
    assert!(scope.is_err(), "ScopeItem extra field accepted: {scope:?}");
    let kind: Result<ClaimKind, _> =
        serde_json::from_str(r#"{"passes_invariant":{"invariant":"i","evil":1}}"#);
    assert!(kind.is_err(), "ClaimKind extra field accepted: {kind:?}");
    let verdict: Result<Verdict, _> =
        serde_json::from_str(r#"{"verdict":"reject","reason":"r","rule":"x","evil":1}"#);
    assert!(
        verdict.is_err(),
        "Verdict extra field accepted: {verdict:?}"
    );
    // Valid spellings still parse.
    assert!(serde_json::from_str::<ScopeItem>(r#"{"kind":"file","path":"src/x.rs"}"#).is_ok());
    assert!(serde_json::from_str::<Verdict>(r#"{"verdict":"accept"}"#).is_ok());
}

#[test]
fn seal_rejects_duplicate_conflicts_and_provenance_bypass() {
    // draft() rejects duplicate conflicts and with_provenance dedupes,
    // but pub-field mutation after hashing bypassed both at seal time.
    let conflict = ConflictRef {
        with_change: "wreck-other".into(),
        kind: ConflictKind::Textual,
        detail: "same file".into(),
    };
    let mut d = draft(vec![conflict.clone()]).unwrap();
    d.conflicts.push(conflict);
    d.decision_hash = d.compute_hash().unwrap();
    assert!(
        d.seal(KEY, "governor-test", "2026-12-29T00:00:00Z")
            .is_err(),
        "duplicate conflicts sealed"
    );
    let entry = ProvenanceEntry {
        kind: ProvenanceKind::Blob,
        id: "src/x.rs".into(),
        hash: "abc123".into(),
    };
    let mut d = draft(vec![]).unwrap();
    d.provenance = vec![entry.clone(), entry];
    d.decision_hash = d.compute_hash().unwrap();
    assert!(
        d.seal(KEY, "governor-test", "2026-12-29T00:00:00Z")
            .is_err(),
        "duplicate provenance sealed"
    );
}

#[test]
fn seal_ts_sign_spellings_rejected() {
    // Rust u32 parsing accepts a leading '+', so "+026-12-29T..." and
    // "2026-12-29T+0:00:00Z" passed the RFC3339 check and sealed.
    // (Duplicate trailer JSON keys were checked first: serde derive
    // already rejects them, so that sub-assertion is a guard.)
    let dup = concat!(
        "Wreck-Claim: {\"change_id\":\"wreck-131\",\"change_id\":\"wreck-999\",",
        "\"agent_id\":\"a\",\"task_id\":\"t\",",
        "\"base\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",",
        "\"head\":\"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\",",
        "\"intent\":\"x\",\"scope\":[],\"claims\":[],\"evidence\":[],",
        "\"dependencies\":[],\"status\":\"Proposed\"}"
    );
    assert!(
        ChangeClaim::from_trailer(dup).is_none(),
        "dup keys accepted"
    );
    for bad in [
        "+026-12-29T00:00:00Z",
        "2026-+2-29T00:00:00Z",
        "2026-12-29T+0:00:00Z",
        "2026-12-29T00:+0:00Z",
    ] {
        let mut d = draft(vec![]).unwrap();
        assert!(d.seal(KEY, "governor-test", bad).is_err(), "{bad} sealed");
    }
}

#[test]
fn self_conflict_rejected() {
    // A decision could list its own change as its conflict partner.
    let conflict = ConflictRef {
        with_change: "wreck-131".into(),
        kind: ConflictKind::Semantic,
        detail: "conflicts with itself".into(),
    };
    assert!(draft(vec![conflict]).is_err(), "self-conflict drafted");
    // Pub-field bypass at seal time too.
    let mut d = draft(vec![]).unwrap();
    d.conflicts.push(ConflictRef {
        with_change: "wreck-131".into(),
        kind: ConflictKind::Semantic,
        detail: "conflicts with itself".into(),
    });
    d.decision_hash = d.compute_hash().unwrap();
    assert!(
        d.seal(KEY, "governor-test", "2026-12-29T00:00:00Z")
            .is_err(),
        "self-conflict sealed"
    );
}
