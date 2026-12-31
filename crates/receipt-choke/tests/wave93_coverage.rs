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
fn req(
    c: &ChokePoint,
    profile: u64,
    ev: EvidenceClass,
    st: EpistemicState,
    payload: &[u8],
) -> Ingest {
    Ingest {
        epoch: 1,
        profile,
        evidence: ev,
        state: st,
        payload: payload.to_vec(),
        claimed_prev: c.head(),
    }
}

#[test]
fn valid_semantics_preserved() {
    let mut c = ChokePoint::new(Registry::parse(&reg_text()).unwrap());
    assert!(matches!(
        c.ingest(req(
            &c,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Established,
            b"A"
        )),
        Outcome::Appended(_)
    ));
    assert!(matches!(
        c.ingest(req(
            &c,
            2,
            EvidenceClass::FieldProbe,
            EpistemicState::Claimed,
            b"p"
        )),
        Outcome::Appended(_)
    ));
    let exported = c.export_redacted();
    assert_eq!(witness_verify(&exported, &reg_text()).unwrap(), 2);
    assert_eq!(
        witness_verify_pinned(&exported, &reg_text(), 2, Some(c.head())).unwrap(),
        2
    );
    let mut stale = req(
        &c,
        1,
        EvidenceClass::ExhibitAnchor,
        EpistemicState::Claimed,
        b"fork",
    );
    stale.claimed_prev = [0; 32];
    assert!(matches!(c.ingest(stale), Outcome::Quarantined(_)));
    assert_eq!(c.chain.len(), 2);
}

#[test]
fn parse_echoes_and_line_lengths_bounded() {
    let huge_key = format!("{}\u{202e}=0|epoch=1", "k".repeat(100_000));
    let e = Entry::parse_line(&huge_key).unwrap_err();
    assert!(e.len() <= 320, "parse echo {} chars", e.len());
    assert!(!e.contains('\u{202e}'));
    // Oversized registry comment line is not a free-form bypass.
    let reg = format!("#{}\n{}", "x".repeat(100_000), reg_text());
    assert!(Registry::parse(&reg).is_err(), "unbounded registry line");
    // Oversized chain line rejected with a bounded message.
    let chain = format!("seq=0|{}", "x".repeat(100_000));
    let e = witness_verify(&chain, &reg_text()).unwrap_err();
    assert!(e.len() <= 320, "witness echo {} chars", e.len());
}

#[test]
fn atomic_write_new_file_private_existing_preserved() {
    let dir = std::env::temp_dir().join(format!("rc93-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("chain.txt");
    atomic_write(&p, b"a\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "new ledger file mode {mode:o}");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o640)).unwrap();
        atomic_write(&p, b"b\n").unwrap();
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640, "existing permissions not preserved: {mode:o}");
    }
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "b\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chain_cap_aligns_with_witness() {
    let mut c = ChokePoint::new(Registry::parse(&reg_text()).unwrap());
    for _ in 0..1_000_000 {
        let out = c.ingest(req(
            &c,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Claimed,
            b"x",
        ));
        assert!(matches!(out, Outcome::Appended(_)));
    }
    let out = c.ingest(req(
        &c,
        1,
        EvidenceClass::ExhibitAnchor,
        EpistemicState::Claimed,
        b"x",
    ));
    assert!(
        matches!(out, Outcome::Rejected(_)),
        "chain grew past witness line cap"
    );
    assert_eq!(c.chain.len(), 1_000_000);
}

#[test]
fn quarantine_identical_fork_spam_deduped() {
    // Identical fork spam filled the 1024-message quarantine,
    // evicting distinct fork evidence. Stored messages dedup.
    let mut c = ChokePoint::new(Registry::parse(&reg_text()).unwrap());
    c.ingest(req(
        &c,
        1,
        EvidenceClass::ExhibitAnchor,
        EpistemicState::Claimed,
        b"A",
    ));
    for _ in 0..2000 {
        let mut stale = req(
            &c,
            1,
            EvidenceClass::ExhibitAnchor,
            EpistemicState::Claimed,
            b"fork",
        );
        stale.claimed_prev = [0; 32];
        assert!(matches!(c.ingest(stale), Outcome::Quarantined(_)));
    }
    assert_eq!(
        c.quarantine.len(),
        1,
        "identical fork spam stored repeatedly"
    );
    // A distinct fork is still recorded.
    let mut stale = req(
        &c,
        2,
        EvidenceClass::FieldProbe,
        EpistemicState::Claimed,
        b"fork2",
    );
    stale.claimed_prev = [9; 32];
    assert!(matches!(c.ingest(stale), Outcome::Quarantined(_)));
    assert_eq!(c.quarantine.len(), 2);
}

#[test]
fn witness_cli_canonical_pins_and_bounded_echo() {
    let dir = std::env::temp_dir().join(format!("rc93-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut c = ChokePoint::new(Registry::parse(&reg_text()).unwrap());
    c.ingest(req(
        &c,
        1,
        EvidenceClass::ExhibitAnchor,
        EpistemicState::Claimed,
        b"A",
    ));
    let chain_path = dir.join("chain.txt");
    let reg_path = dir.join("reg.txt");
    std::fs::write(&chain_path, c.export_redacted()).unwrap();
    std::fs::write(&reg_path, reg_text()).unwrap();
    let bin = env!("CARGO_BIN_EXE_witness-verify");
    let run = |extra: &[&str]| {
        std::process::Command::new(bin)
            .arg(&chain_path)
            .arg(&reg_path)
            .args(extra)
            .output()
            .unwrap()
    };
    // Leading-zero count is a non-canonical pin: UNKNOWN (2), not PROVEN.
    assert_eq!(run(&["--expect-count", "01"]).status.code(), Some(2));
    assert_eq!(run(&["--expect-count", "+1"]).status.code(), Some(2));
    // Uppercase head hex is non-canonical.
    let head = hex(&c.head()).to_uppercase();
    assert_eq!(run(&["--expect-head", &head]).status.code(), Some(2));
    // Unknown flag echo bounded.
    let huge = format!("--{}", "x".repeat(5000));
    let out = run(&[&huge]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stderr.len() <= 512, "stderr {} bytes", out.stderr.len());
    let _ = std::fs::remove_dir_all(&dir);
}
