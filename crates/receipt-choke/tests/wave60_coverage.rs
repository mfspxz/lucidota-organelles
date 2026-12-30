use ontology_core::{EpistemicState, EvidenceClass};
use receipt_choke::{
    ChokePoint, Entry, Ingest, Outcome, Registry, atomic_write, hex, sha256, witness_verify,
    witness_verify_pinned,
};

fn world() -> String {
    hex(&sha256(b"world-v1"))
}
fn reg_text() -> String {
    format!("# registry\n1|0|{}\n2|1|{}\n", world(), world())
}
fn req(c: &ChokePoint, payload: Vec<u8>) -> Ingest {
    Ingest {
        epoch: 1,
        profile: 1,
        evidence: EvidenceClass::ExhibitAnchor,
        state: EpistemicState::Established,
        payload,
        claimed_prev: c.head(),
    }
}

#[test]
fn valid_semantics_preserved() {
    let mut c = ChokePoint::new(Registry::parse(&reg_text()).unwrap());
    assert!(matches!(
        c.ingest(req(&c, b"A".to_vec())),
        Outcome::Appended(_)
    ));
    assert!(matches!(
        c.ingest(req(&c, b"B".to_vec())),
        Outcome::Appended(_)
    ));
    let exported = c.export_redacted();
    assert_eq!(witness_verify(&exported, &reg_text()).unwrap(), 2);
    assert_eq!(
        witness_verify_pinned(&exported, &reg_text(), 2, Some(c.head())).unwrap(),
        2
    );
    // Empty payload is a legitimate exhibit.
    assert!(matches!(c.ingest(req(&c, vec![])), Outcome::Appended(_)));
}

#[test]
fn noncanonical_entry_lines_rejected() {
    let mut c = ChokePoint::new(Registry::parse(&reg_text()).unwrap());
    c.ingest(req(&c, b"A".to_vec()));
    let exported = c.export_redacted();
    // Hash binds the canonical form, so these all verify today even
    // though export never produces them: malleable chain lines.
    for bad in [
        exported.replacen("seq=0", "seq=00", 1),
        exported.replacen("seq=0", "seq=+0", 1),
        exported.replacen("epoch=1", "epoch=01", 1),
        format!("\n{exported}\n\n"),
    ] {
        assert!(witness_verify(&bad, &reg_text()).is_err(), "{bad:?}");
    }
    // Uppercase hex is not the canonical lowercase form.
    let line = exported.lines().next().unwrap();
    let upper = line.to_uppercase();
    if upper != line {
        assert!(Entry::parse_line(&upper).is_err(), "{upper}");
    }
    // Field reordering is not canonical either.
    let mut parts: Vec<&str> = line.split('|').collect();
    parts.swap(0, 1);
    assert!(Entry::parse_line(&parts.join("|")).is_err());
}

#[test]
fn noncanonical_registry_rejected() {
    let w = world();
    for bad in [
        format!("01|0|{w}\n"),
        format!("+1|0|{w}\n"),
        format!("1|0|{}\n", w.to_uppercase()),
        format!("1|0| {w}\n"),
        format!("1| 0|{w}\n"),
        format!("1|0|{w} \n"),
    ] {
        assert!(Registry::parse(&bad).is_err(), "{bad:?}");
    }
    // Canonical form (incl. profile 0 and comments) still parses.
    assert!(Registry::parse(&format!("# c\n0|1|{w}\n")).is_ok());
}

#[test]
fn atomic_write_does_not_follow_planted_tmp_symlink() {
    let dir = std::env::temp_dir().join(format!("rc60-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, "victim").unwrap();
    // Predictable tmp name: .{file}.tmp-{pid}
    let planted = dir.join(format!(".chain.txt.tmp-{}", std::process::id()));
    std::os::unix::fs::symlink(&victim, &planted).unwrap();
    let chain = dir.join("chain.txt");
    atomic_write(&chain, b"new chain\n").unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "victim");
    assert_eq!(std::fs::read_to_string(&chain).unwrap(), "new chain\n");
    assert!(
        !std::fs::symlink_metadata(&chain)
            .unwrap()
            .file_type()
            .is_symlink(),
        "chain.txt must be a regular file, not the planted symlink"
    );
    // Existing file permissions survive the rename.
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&chain, std::fs::Permissions::from_mode(0o600)).unwrap();
    atomic_write(&chain, b"again\n").unwrap();
    let mode = std::fs::metadata(&chain).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "atomic_write widened permissions");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn payload_and_quarantine_caps() {
    let mut c = ChokePoint::new(Registry::parse(&reg_text()).unwrap());
    // Oversize payload refused before hashing/appending.
    assert!(matches!(
        c.ingest(req(&c, vec![b'x'; 1_000_001])),
        Outcome::Rejected(_)
    ));
    assert_eq!(c.export_redacted(), "");
    // At-cap payload still appends.
    assert!(matches!(
        c.ingest(req(&c, vec![b'x'; 1_000_000])),
        Outcome::Appended(_)
    ));
    // Fork spam must not grow quarantine without bound; every fork
    // still reports Quarantined.
    for _ in 0..1030 {
        let mut fork = req(&c, b"fork".to_vec());
        fork.claimed_prev = [0; 32];
        assert!(matches!(c.ingest(fork), Outcome::Quarantined(_)));
    }
    assert!(
        c.quarantine.len() <= 1024,
        "quarantine grew to {}",
        c.quarantine.len()
    );
}

#[test]
fn witness_and_registry_inputs_bounded() {
    // A million blank lines is not a chain; unbounded input must be
    // refused rather than scanned into a vacuous PROVEN.
    let blanks = "\n".repeat(1_000_001);
    assert!(witness_verify(&blanks, &reg_text()).is_err());
    // Registry entry count bounded.
    let mut big = String::new();
    for i in 0..100_001u64 {
        big.push_str(&format!("{i}|0|{}\n", world()));
    }
    assert!(Registry::parse(&big).is_err());
    // Ordinary sizes still verify.
    assert_eq!(witness_verify("", &reg_text()).unwrap(), 0);
}
