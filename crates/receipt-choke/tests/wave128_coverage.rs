// Wave128: receipt-choke 23 -> 29. Composition: 1 guard + 5 defect.
use ontology_core::{EpistemicState, EvidenceClass};
use receipt_choke::{
    ChokePoint, Entry, Ingest, Outcome, Registry, atomic_write, hex, sha256, witness_verify,
    witness_verify_pinned,
};

fn reg_text() -> String {
    format!(
        "1|0|{}\n2|1|{}\n",
        hex(&sha256(b"world-v1")),
        hex(&sha256(b"world-v1"))
    )
}

fn choke() -> ChokePoint {
    ChokePoint::new(Registry::parse(&reg_text()).unwrap())
}

fn req(c: &ChokePoint, payload: &[u8]) -> Ingest {
    Ingest {
        epoch: 1,
        profile: 1,
        evidence: EvidenceClass::ExhibitAnchor,
        state: EpistemicState::Claimed,
        payload: payload.to_vec(),
        claimed_prev: c.head(),
    }
}

#[test]
fn guard_valid_semantics_preserved() {
    // Empty chain is a vacuous prefix (pinned wave60); empty
    // payload is a legitimate exhibit; pins verify exactly.
    assert_eq!(witness_verify("", &reg_text()).unwrap(), 0);
    let mut c = choke();
    assert!(matches!(c.ingest(req(&c, b"")), Outcome::Appended(_)));
    assert!(matches!(c.ingest(req(&c, b"B")), Outcome::Appended(_)));
    let exported = c.export_redacted();
    assert_eq!(witness_verify(&exported, &reg_text()).unwrap(), 2);
    assert_eq!(
        witness_verify_pinned(&exported, &reg_text(), 2, Some(c.head())).unwrap(),
        2
    );
}

#[test]
fn crlf_chain_and_registry_rejected() {
    // lines() silently stripped \r, so CRLF-malleated chain and
    // registry bytes verified as canonical.
    let mut c = choke();
    c.ingest(req(&c, b"A"));
    let exported = c.export_redacted();
    let crlf_chain = format!("{}\r\n", exported);
    assert!(
        witness_verify(&crlf_chain, &reg_text()).is_err(),
        "CRLF chain accepted"
    );
    let crlf_reg = reg_text().replace('\n', "\r\n");
    assert!(
        Registry::parse(&crlf_reg).is_err(),
        "CRLF registry accepted"
    );
    assert!(witness_verify(&exported, &crlf_reg).is_err());
    // A lone \r inside a registry comment is not canonical either.
    assert!(Registry::parse(&format!("# note\rx\n{}", reg_text())).is_err());
}

#[test]
fn exact_replay_of_last_append_is_idempotent() {
    // A caller retrying an append whose outcome it never saw
    // (same claimed_prev, same everything) was quarantined as a
    // fork instead of learning the entry it already appended.
    let mut c = choke();
    let first = match c.ingest(req(&c, b"A")) {
        Outcome::Appended(e) => e,
        other => panic!("first ingest: {other:?}"),
    };
    let mut replay = req(&c, b"A");
    replay.claimed_prev = [0; 32];
    match c.ingest(replay) {
        Outcome::Appended(e) => assert_eq!(e, first),
        other => panic!("exact replay not idempotent: {other:?}"),
    }
    assert_eq!(c.chain.len(), 1);
    assert_eq!(c.quarantine.len(), 0);
    // Same payload claimed on the new head is a genuine second
    // exhibit and still appends.
    assert!(matches!(c.ingest(req(&c, b"A")), Outcome::Appended(_)));
    assert_eq!(c.chain.len(), 2);
    // A different payload on the stale head is still a fork.
    let mut fork = req(&c, b"fork");
    fork.claimed_prev = [0; 32];
    assert!(matches!(c.ingest(fork), Outcome::Quarantined(_)));
}

#[test]
fn atomic_write_refuses_symlinked_destination() {
    // Rename silently replaced a symlinked destination (and
    // copied the target's permissions); the truth store refuses
    // symlinked paths, the ledger writer must too.
    let dir = std::env::temp_dir().join(format!("rc128-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("target.txt");
    std::fs::write(&target, b"original\n").unwrap();
    let link = dir.join("chain.txt");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(
            atomic_write(&link, b"new\n").is_err(),
            "symlinked destination replaced"
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "original\n");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "symlink was replaced by a regular file"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quarantine_dedup_not_quadratic_in_fork_spam() {
    // Dedup was a linear contains() over up to 1024 stored
    // messages per fork: distinct-then-repeated fork spam made
    // every ingest scan the whole quarantine.
    let mut c = choke();
    c.ingest(req(&c, b"A"));
    for i in 0..1024u64 {
        let mut fork = req(&c, b"fork");
        fork.claimed_prev = sha256(&i.to_le_bytes());
        assert!(matches!(c.ingest(fork), Outcome::Quarantined(_)));
    }
    assert_eq!(c.quarantine.len(), 1024);
    let claimed: Vec<_> = (0..1024u64).map(|i| sha256(&i.to_le_bytes())).collect();
    let start = std::time::Instant::now();
    for i in 0..200_000usize {
        let mut fork = req(&c, b"fork");
        fork.claimed_prev = claimed[i % 1024];
        assert!(matches!(c.ingest(fork), Outcome::Quarantined(_)));
    }
    assert_eq!(c.quarantine.len(), 1024);
    assert!(
        start.elapsed() < std::time::Duration::from_secs(2),
        "fork-spam dedup took {:?}",
        start.elapsed()
    );
}

#[test]
fn extended_invisible_echoes_sanitized() {
    // Field-name echoes kept variation selectors / Hangul
    // fillers / tag chars verbatim.
    let line = "seq\u{fe0f}\u{3164}=0|epoch=1|profile=1|evidence=exhibit_anchor|state=claimed|payload=00|prev=00|hash=00";
    let e = Entry::parse_line(line).unwrap_err();
    assert!(
        !e.contains('\u{fe0f}') && !e.contains('\u{3164}'),
        "echo leaked invisibles: {e}"
    );
}
