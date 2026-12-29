//! M40-E2 acceptance: codon-set equality across profiles, durable-log
//! startup, and fail-closed composition. These pin the properties
//! whose absence M40-DE E1 / M40-FG-TRACE measured: divergent
//! registration sets per surface and a production bin with no durable
//! receipts.

use organelle_composition::{
    build_production_host, profile_codons, unavailable_codons, EvidenceStore, ProductionConfig,
    Profile, FULL36_CLIENT_CODON_COUNT, FULL36_ESTATE_CODON_COUNT, FULL_ONLY_CODONS,
    PROPRIETARY_WRECK_CODONS, PROPRIETARY_WRECK_ENABLED,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static CTR: AtomicU64 = AtomicU64::new(0);

fn tmpdir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "org-composition-{}-{}-{}",
        std::process::id(),
        CTR.fetch_add(1, Ordering::SeqCst),
        tag
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn cleanup(p: &Path) {
    let _ = std::fs::remove_dir_all(p);
}

fn config(dir: &Path, profile: Profile) -> ProductionConfig {
    ProductionConfig {
        grant_key: None,
        profile,
        outbox_dir: dir.join("outbox").to_string_lossy().into_owned(),
        cas_dir: dir.join("cas").to_string_lossy().into_owned(),
        write_roots: vec![dir.to_path_buf()],
        egress_allowlist: Vec::new(),
        receipt_log_path: dir.join("receipts.log"),
        replay_log_path: dir.join("replay.log"),
        effect_log_path: dir.join("effects.jsonl"),
        allow_unreconciled_effects: false,
        pl_ledger_path: Some(dir.join("pl-ledger.jsonl")),
        wreck_seal_key: Some([0xab; 32]),
        vc_trust: None,
        provisioning: organelle_composition::Provisioning::default(),
        evidence_store: EvidenceStore::Empty,
    }
}

fn sorted(codons: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = codons.iter().map(|c| c.to_string()).collect();
    v.sort();
    v
}

#[test]
fn mcp13_codon_set_matches_declared() {
    let dir = tmpdir("mcp13");
    let host = build_production_host(config(&dir, Profile::Mcp13)).unwrap();
    assert_eq!(
        host.registered_codons(),
        sorted(profile_codons(Profile::Mcp13))
    );
    cleanup(&dir);
}

#[test]
fn full36_codon_set_matches_declared_and_delta_is_the_declared_53() {
    let dir_full = tmpdir("full36");
    let dir_mcp = tmpdir("delta-mcp13");
    let full = build_production_host(config(&dir_full, Profile::Full36)).unwrap();
    let mcp = build_production_host(config(&dir_mcp, Profile::Mcp13)).unwrap();
    assert_eq!(
        full.registered_codons(),
        sorted(profile_codons(Profile::Full36))
    );
    let full_set: BTreeSet<String> = full.registered_codons().into_iter().collect();
    let mcp_set: BTreeSet<String> = mcp.registered_codons().into_iter().collect();
    let delta: Vec<String> = full_set.difference(&mcp_set).cloned().collect();
    assert_eq!(delta, sorted(&FULL_ONLY_CODONS));
    assert!(
        mcp_set.is_subset(&full_set),
        "Mcp13 must be a strict subset of Full36"
    );
    cleanup(&dir_full);
    cleanup(&dir_mcp);
}

#[test]
fn production_startup_attaches_durable_logs_before_registration() {
    let dir = tmpdir("durable");
    let host = build_production_host(config(&dir, Profile::Mcp13)).unwrap();
    // Both logs attached and present on disk.
    let receipt_log = host.receipt_log_path().expect("receipt log attached");
    let effect_log = host.effect_log_path().expect("effect log attached");
    assert!(receipt_log.exists());
    assert!(effect_log.exists());
    // Registration receipts are durable: the log file is non-empty
    // before any invocation, and the in-memory chain verifies.
    assert!(std::fs::metadata(&receipt_log).unwrap().len() > 0);
    assert!(!host.receipts().is_empty());
    assert!(host.verify_chain().is_ok());
    // Policy is installed, not membrane defaults.
    assert!(!host.write_roots().is_empty());
    cleanup(&dir);
}

#[test]
fn startup_refuses_receipt_log_outside_write_roots() {
    let dir = tmpdir("outside");
    let mut cfg = config(&dir, Profile::Mcp13);
    cfg.receipt_log_path = dir.join("..").join("escape-receipts.log");
    let err = build_production_host(cfg).err().expect("must refuse");
    assert!(!err.is_empty());
    cleanup(&dir);
}

#[test]
fn startup_refuses_empty_write_roots() {
    let dir = tmpdir("noroots");
    let mut cfg = config(&dir, Profile::Mcp13);
    cfg.write_roots = Vec::new();
    assert!(build_production_host(cfg).is_err());
    cleanup(&dir);
}

#[test]
fn startup_refuses_malformed_egress_allowlist() {
    let dir = tmpdir("egress");
    let mut cfg = config(&dir, Profile::Mcp13);
    cfg.egress_allowlist = vec!["bad host".to_string()];
    assert!(build_production_host(cfg).is_err());
    cleanup(&dir);
}

#[test]
fn startup_refuses_unreconciled_unknown_effects_unless_explicitly_allowed() {
    let dir = tmpdir("unknown");
    // Simulate a previous process that reserved an effect and crashed
    // before confirming: one reserve record, no confirm.
    std::fs::write(
        dir.join("effects.jsonl"),
        "{\"op\":\"reserve\",\"key\":\"host:kv:put:t0:1\",\"reserved_ms\":1}\n",
    )
    .unwrap();
    let err = build_production_host(config(&dir, Profile::Mcp13))
        .err()
        .expect("unreconciled UNKNOWN must refuse startup");
    assert!(err.contains("UNKNOWN"), "error names the cause: {err}");

    let mut cfg = config(&dir, Profile::Mcp13);
    cfg.allow_unreconciled_effects = true;
    let host = build_production_host(cfg).unwrap();
    assert_eq!(host.unknown_effect_keys().len(), 1);
    cleanup(&dir);
}

#[test]
fn startup_refuses_torn_receipt_tail_and_unknown_effect_unless_explicitly_allowed() {
    // Row 227: enable_receipt_log's RecoveryOutcome was discarded, so
    // a torn receipt tail was quarantined + truncated and the host
    // served over the crash artifact silently. Now torn/quarantine
    // recovery gates startup exactly like UNKNOWN effects (the
    // unknown-only case is pinned by the test above; this seeds
    // both and asserts the torn gate fires and is durable).
    use std::io::Write;
    let dir = tmpdir("torn-unknown");
    // Clean first start: durable logs + registration receipts.
    let host = build_production_host(config(&dir, Profile::Mcp13)).unwrap();
    assert!(host.verify_chain().is_ok());
    drop(host);
    // Crash artifacts: torn receipt frame tail + reserved-never-
    // confirmed effect from the "previous process".
    let torn: &[u8] = b"ORL1\x40\x00\x00\x00\x00\x00\x00\x00partial-body-never-finished";
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join("receipts.log"))
        .unwrap();
    f.write_all(torn).unwrap();
    f.sync_all().unwrap();
    drop(f);
    std::fs::write(
        dir.join("effects.jsonl"),
        "{\"op\":\"reserve\",\"key\":\"host:kv:put:torn:1\",\"reserved_ms\":1}\n",
    )
    .unwrap();

    let err = build_production_host(config(&dir, Profile::Mcp13))
        .err()
        .expect("torn receipt tail must refuse startup");
    assert!(err.contains("torn"), "error names torn tail: {err}");
    assert!(err.contains("quarantine"), "error names quarantine: {err}");
    assert!(
        std::fs::metadata(dir.join("receipts.log.quarantine"))
            .unwrap()
            .len()
            > 0,
        "torn bytes preserved in quarantine sidecar"
    );
    // Durable, not one-shot: the refused start already truncated the
    // tail, so a second start must still refuse on the quarantine
    // evidence rather than serving over it.
    let err = build_production_host(config(&dir, Profile::Mcp13))
        .err()
        .expect("quarantine evidence must keep refusing startup");
    assert!(err.contains("quarantine"), "second refusal: {err}");

    // Explicit allow serves, with both artifacts visible.
    let mut cfg = config(&dir, Profile::Mcp13);
    cfg.allow_unreconciled_effects = true;
    let host = build_production_host(cfg).unwrap();
    assert_eq!(host.unknown_effect_keys().len(), 1);
    assert!(host.verify_chain().is_ok());
    cleanup(&dir);
}

#[test]
fn full36_refuses_missing_pl_ledger_and_mcp13_does_not_need_one() {
    // Patch 0011: pl registers only gated on an explicit ledger;
    // Full36 without one refuses, Mcp13 (no pl) composes without.
    let dir = tmpdir("pl-missing");
    let mut cfg = config(&dir, Profile::Full36);
    cfg.pl_ledger_path = None;
    let err = build_production_host(cfg).err().expect("must refuse");
    assert!(err.contains("pl_ledger_path"), "error names cause: {err}");
    let mut cfg = config(&dir, Profile::Mcp13);
    cfg.pl_ledger_path = None;
    let host = build_production_host(cfg).unwrap();
    assert!(!host.registered_codons().iter().any(|c| c == "pl"));
    cleanup(&dir);
}

#[test]
fn full36_refuses_pl_ledger_outside_write_roots() {
    let dir = tmpdir("pl-outside");
    for bad in [
        dir.join("..").join("escape-pl-ledger.jsonl"),
        PathBuf::from("/etc/pl-ledger.jsonl"),
    ] {
        let mut cfg = config(&dir, Profile::Full36);
        cfg.pl_ledger_path = Some(bad);
        let err = build_production_host(cfg).err().expect("must refuse");
        assert!(err.contains("pl ledger"), "error names cause: {err}");
    }
    // A supplied path is validated even in Mcp13: never silently
    // ignored just because pl does not register there.
    let mut cfg = config(&dir, Profile::Mcp13);
    cfg.pl_ledger_path = Some(PathBuf::from("/etc/pl-ledger.jsonl"));
    assert!(build_production_host(cfg).is_err());
    cleanup(&dir);
}

#[test]
fn full36_registers_pl_and_mcp13_does_not() {
    let dir_full = tmpdir("pl-full");
    let dir_mcp = tmpdir("pl-mcp");
    let full = build_production_host(config(&dir_full, Profile::Full36)).unwrap();
    let mcp = build_production_host(config(&dir_mcp, Profile::Mcp13)).unwrap();
    assert!(full.registered_codons().iter().any(|c| c == "pl"));
    assert!(full.registered_codons().iter().any(|c| c == "pf"));
    // Wave11 client boundary: wg/wp/ts register only in estate
    // builds (proprietary-wreck on, 218); client builds report
    // them unavailable/DENY and register 215. Labelled counts.
    if PROPRIETARY_WRECK_ENABLED {
        for codon in PROPRIETARY_WRECK_CODONS {
            assert!(
                full.registered_codons().iter().any(|c| c == codon),
                "estate build must register {codon}"
            );
        }
        assert_eq!(full.registered_codons().len(), FULL36_ESTATE_CODON_COUNT);
        assert!(unavailable_codons(Profile::Full36).is_empty());
    } else {
        for codon in PROPRIETARY_WRECK_CODONS {
            assert!(
                !full.registered_codons().iter().any(|c| c == codon),
                "client build must not register {codon}"
            );
        }
        assert_eq!(full.registered_codons().len(), FULL36_CLIENT_CODON_COUNT);
        assert_eq!(
            unavailable_codons(Profile::Full36),
            &PROPRIETARY_WRECK_CODONS
        );
    }
    assert!(unavailable_codons(Profile::Mcp13).is_empty());
    assert!(!mcp.registered_codons().iter().any(|c| c == "pl"));
    assert_eq!(mcp.registered_codons().len(), 13);
    cleanup(&dir_full);
    cleanup(&dir_mcp);
}

#[test]
fn full36_refuses_without_wreck_seal_key() {
    // Estate build: seal key required, refusal names it. Client
    // build: no wg/wp to seal, Full36 composes without a key and
    // wg/wp/ts are unavailable/DENY (wave11 client boundary).
    let dir = tmpdir("wg-nokey");
    let mut cfg = config(&dir, Profile::Full36);
    cfg.wreck_seal_key = None;
    if PROPRIETARY_WRECK_ENABLED {
        let err = build_production_host(cfg).err().expect("must refuse");
        assert!(err.contains("wreck_seal_key"), "{err}");
    } else {
        let host = build_production_host(cfg).unwrap();
        assert_eq!(host.registered_codons().len(), FULL36_CLIENT_CODON_COUNT);
        for codon in PROPRIETARY_WRECK_CODONS {
            assert!(!host.registered_codons().iter().any(|c| c == codon));
        }
    }
    let dir_mcp = tmpdir("wg-mcp13");
    let mut cfg = config(&dir_mcp, Profile::Mcp13);
    cfg.wreck_seal_key = None;
    let host = build_production_host(cfg).unwrap();
    assert!(!host.registered_codons().iter().any(|c| c == "wg"));
    assert!(!host.registered_codons().iter().any(|c| c == "wp"));
    cleanup(&dir);
    cleanup(&dir_mcp);
}

#[test]
fn text_summary_projects_counts_into_seal() {
    use organelle_composition::summary::{summarize_text, SummaryError};
    use organelle_host::CallContext;
    use organelle_manifest::hash_value_checked;
    use serde_json::json;

    let dir = tmpdir("text-summary");
    let host = build_production_host(config(&dir, Profile::Full36)).unwrap();
    let ctx = CallContext::new("test", vec![]);
    let start = host.receipts().len();
    for bad in ["", &"é".repeat(4097)] {
        assert!(matches!(
            summarize_text(&host, &ctx, bad),
            Err(SummaryError::InputSize)
        ));
    }
    assert_eq!(host.receipts().len(), start);
    for (text, lines, words, trigrams, expected) in [
        (
            "Moss clay\nClay vessel\nAir dry",
            3,
            6,
            25,
            "ed80aa13f4e97c7515a90425b6a6bfb6e59bd9facb71259b839aa6738cbe31ce",
        ),
        (
            "Møss\nMØSS",
            2,
            2,
            5,
            "92267946ec45cbb4846e3e7e54565e3fc50700ba5ede8528213561907a06940f",
        ),
    ] {
        let result = summarize_text(&host, &ctx, text).unwrap();
        assert_eq!(
            (result.lines, result.words, result.trigrams),
            (lines, words, trigrams)
        );
        assert_eq!(result.fingerprint, expected);
        let [l, w, t, s] = result.receipts.map(|id| host.receipt_by_id(&id).unwrap());
        assert!(l.seq < w.seq && w.seq < t.seq && t.seq < s.seq);
        for (r, mode, n) in [(&l, "lines", lines), (&w, "words", words)] {
            assert_eq!(
                r.input_hash,
                hash_value_checked(&json!({"text":text,"mode":mode})).unwrap()
            );
            assert_eq!(
                r.output_hash,
                hash_value_checked(&json!({"mode":mode,"result":n})).unwrap()
            );
        }
        assert_eq!(
            t.input_hash,
            hash_value_checked(&json!({"text":text})).unwrap()
        );
        let chars: Vec<_> = text.to_lowercase().chars().collect();
        let grams: BTreeSet<String> = chars.windows(3).map(|w| w.iter().collect()).collect();
        assert_eq!(
            t.output_hash,
            hash_value_checked(&json!({"count":trigrams,"trigrams":grams})).unwrap()
        );
        assert_eq!(
            s.input_hash,
            hash_value_checked(&json!({"data":{"lines":lines,"words":words,"trigrams":trigrams}}))
                .unwrap()
        );
    }
    cleanup(&dir);
}
