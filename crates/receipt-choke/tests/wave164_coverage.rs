// Wave164: receipt-choke 29 -> 35. Composition: 1 guard + 5 defect.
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
    assert_eq!(witness_verify("", &reg_text()).unwrap(), 0);
    let mut c = choke();
    assert!(matches!(c.ingest(req(&c, b"A")), Outcome::Appended(_)));
    assert!(matches!(c.ingest(req(&c, b"B")), Outcome::Appended(_)));
    let exported = c.export_redacted();
    assert_eq!(witness_verify(&exported, &reg_text()).unwrap(), 2);
    assert_eq!(
        witness_verify_pinned(&exported, &reg_text(), 2, Some(c.head())).unwrap(),
        2
    );
}

#[test]
fn extended_invisible_echoes_sanitized() {
    // Variation selectors supplement (U+E0100..U+E01EF) leaked
    // verbatim through chain field-name echoes.
    let line = "seq\u{e0100}=0|epoch=1|profile=1|evidence=exhibit_anchor|state=claimed|payload=00|prev=00|hash=00";
    let e = Entry::parse_line(line).unwrap_err();
    assert!(!e.contains('\u{e0100}'), "echo leaked invisible: {e}");
    // Registry comments carrying invisibles/controls are not
    // canonical registry bytes either.
    for bad in [
        format!("# note\u{e0100}\n{}", reg_text()),
        format!("# note\u{202e}\n{}", reg_text()),
        format!("   \n{}", reg_text()),
        format!("#note\n{}", reg_text()),
    ] {
        assert!(Registry::parse(&bad).is_err(), "registry {bad:?} accepted");
    }
}

#[test]
fn registry_and_chain_framing_canonical() {
    // Registry entries are LF-terminated; a missing final newline
    // verified as canonical. Chain framing: one trailing newline
    // is the pinned file form, leading/double framing is not.
    let mut c = choke();
    c.ingest(req(&c, b"A"));
    let exported = c.export_redacted();
    assert_eq!(
        witness_verify(&format!("{exported}\n"), &reg_text()).unwrap(),
        1
    );
    for bad in [format!("{exported}\n\n"), format!("\n{exported}")] {
        assert!(
            witness_verify(&bad, &reg_text()).is_err(),
            "non-canonical chain framing accepted"
        );
    }
    let reg_no_final = reg_text().trim_end_matches('\n').to_string();
    assert!(Registry::parse(&reg_no_final).is_err());
    assert!(Registry::parse(&reg_text()).is_ok());
    assert!(Registry::parse("").is_ok());
}

#[test]
fn quarantine_cache_respects_external_clear() {
    // The repeat-fork cache answered Quarantined from memory even
    // after the stored quarantine was externally cleared: the
    // outcome claimed quarantine evidence that no longer exists.
    let mut c = choke();
    c.ingest(req(&c, b"A"));
    let mut fork = req(&c, b"fork");
    fork.claimed_prev = [0; 32];
    assert!(matches!(c.ingest(fork), Outcome::Quarantined(_)));
    assert_eq!(c.quarantine.len(), 1);
    c.quarantine.clear();
    let mut fork = req(&c, b"fork");
    fork.claimed_prev = [0; 32];
    assert!(matches!(c.ingest(fork), Outcome::Quarantined(_)));
    assert_eq!(
        c.quarantine.len(),
        1,
        "cached fork outcome stored no quarantine evidence"
    );
}

#[test]
fn atomic_write_refuses_nonregular_destination() {
    // Rename silently replaced a FIFO (or other non-regular)
    // destination with a regular file, destroying the special
    // file the caller never named as a ledger.
    let dir = std::env::temp_dir().join(format!("rc164-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(dir.join("subdir")).unwrap();
    assert!(atomic_write(&dir.join("subdir"), b"new\n").is_err());
    #[cfg(unix)]
    {
        let fifo = dir.join("chain.txt");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(
            atomic_write(&fifo, b"new\n").is_err(),
            "FIFO destination replaced"
        );
        use std::os::unix::fs::FileTypeExt;
        assert!(
            std::fs::symlink_metadata(&fifo)
                .unwrap()
                .file_type()
                .is_fifo(),
            "FIFO was replaced by a regular file"
        );
    }
    // No tmp litter left behind.
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["chain.txt".to_string(), "subdir".to_string()]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn witness_cli_echoes_and_pins_strict() {
    // CLI argument echoes kept variation selectors supplement
    // verbatim; a head pin on an empty chain verified vacuously
    // against the zero head instead of failing.
    let dir = std::env::temp_dir().join(format!("rc164-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let chain = dir.join("chain.txt");
    let registry = dir.join("registry.txt");
    std::fs::write(&chain, "").unwrap();
    std::fs::write(&registry, reg_text()).unwrap();
    let bin = env!("CARGO_BIN_EXE_witness-verify");
    let out = std::process::Command::new(bin)
        .arg(&chain)
        .arg(&registry)
        .arg("--expect-head")
        .arg("0".repeat(64))
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "zero head pin on empty chain verified: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let out = std::process::Command::new(bin)
        .arg("--bogus\u{e0100}")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !stderr.contains('\u{e0100}'),
        "cli echo leaked invisible: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
