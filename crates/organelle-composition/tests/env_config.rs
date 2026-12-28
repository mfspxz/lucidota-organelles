//! Patch 0006 — shared env parser: fail-closed, profile default
//! explicit, no surface drift.
use organelle_composition::{production_config_from_map, Profile, PROPRIETARY_WRECK_ENABLED};
use std::collections::HashMap;

fn base() -> HashMap<String, String> {
    HashMap::from([
        ("ORGANELLE_WRITE_ROOTS".into(), "/tmp/root".into()),
        (
            "ORGANELLE_RECEIPT_LOG".into(),
            "/tmp/root/receipts.log".into(),
        ),
        (
            "ORGANELLE_EFFECT_LOG".into(),
            "/tmp/root/effects.log".into(),
        ),
        (
            "ORGANELLE_REPLAY_LOG".into(),
            "/tmp/root/replay.log".into(),
        ),
        ("ORGANELLE_EGRESS_ALLOWLIST".into(), "none".into()),
        ("NOTIFY_OUTBOX".into(), "/tmp/root/outbox".into()),
        ("FILE_CAS_DIR".into(), "/tmp/root/cas".into()),
        (
            "ORGANELLE_PL_LEDGER".into(),
            "/tmp/root/pl-ledger.jsonl".into(),
        ),
        ("WRECK_SEAL_KEY".into(), "ab".repeat(32)),
    ])
}

fn parse(
    m: &HashMap<String, String>,
    default: Option<Profile>,
) -> Result<organelle_composition::EnvConfig, String> {
    production_config_from_map(default, &|n| m.get(n).cloned())
}

#[test]
fn profile_required_when_no_default() {
    assert!(parse(&base(), None).is_err());
}

#[test]
fn full36_default_is_flagged_not_silent() {
    let env = parse(&base(), Some(Profile::Full36)).unwrap();
    assert!(env.profile_was_defaulted);
    assert_eq!(env.config.profile, Profile::Full36);
    assert!(env.grant_key_was_random);
    assert!(env.config.egress_allowlist.is_empty());
}

#[test]
fn explicit_mcp13_not_defaulted() {
    let mut m = base();
    m.insert("ORGANELLE_PROFILE".into(), "mcp13".into());
    let env = parse(&m, Some(Profile::Full36)).unwrap();
    assert!(!env.profile_was_defaulted);
    assert_eq!(env.config.profile, Profile::Mcp13);
}

#[test]
fn bad_profile_and_missing_required_refused() {
    let mut m = base();
    m.insert("ORGANELLE_PROFILE".into(), "full37".into());
    assert!(parse(&m, Some(Profile::Full36)).is_err());
    for key in [
        "ORGANELLE_WRITE_ROOTS",
        "ORGANELLE_RECEIPT_LOG",
        "ORGANELLE_EFFECT_LOG",
        "ORGANELLE_REPLAY_LOG",
        "ORGANELLE_EGRESS_ALLOWLIST",
        "NOTIFY_OUTBOX",
        "FILE_CAS_DIR",
        "ORGANELLE_PL_LEDGER",
    ] {
        let mut m = base();
        m.remove(key);
        assert!(parse(&m, Some(Profile::Full36)).is_err(), "{key}");
    }
}

#[test]
fn egress_empty_is_not_none_and_grant_malformed_fatal() {
    let mut m = base();
    m.insert("ORGANELLE_EGRESS_ALLOWLIST".into(), "".into());
    assert!(parse(&m, Some(Profile::Full36)).is_err());
    let mut m = base();
    m.insert("ORGANELLE_GRANT_KEY".into(), "zz".into());
    assert!(parse(&m, Some(Profile::Full36)).is_err());
    let mut m = base();
    m.insert("ORGANELLE_GRANT_KEY".into(), "ab".repeat(32));
    let env = parse(&m, Some(Profile::Full36)).unwrap();
    assert!(!env.grant_key_was_random);
}

#[test]
fn egress_none_only_as_sole_literal() {
    // Patch 0009: none,evil.com and None must fail closed, never
    // become exact-host allowlist entries.
    for bad in [
        "none,evil.com",
        "None",
        "NONE",
        "evil.com,none",
        " none , evil.com",
    ] {
        let mut m = base();
        m.insert("ORGANELLE_EGRESS_ALLOWLIST".into(), bad.into());
        assert!(parse(&m, Some(Profile::Full36)).is_err(), "{bad}");
    }
    let mut m = base();
    m.insert("ORGANELLE_EGRESS_ALLOWLIST".into(), "evil.com".into());
    let env = parse(&m, Some(Profile::Full36)).unwrap();
    assert_eq!(env.config.egress_allowlist, ["evil.com"]);
}

#[test]
fn pl_ledger_required_for_full36_including_defaulted() {
    // Patch 0011: pl has no env/default ledger fallback, so the
    // env parser must refuse full36 without ORGANELLE_PL_LEDGER —
    // explicit and surface-defaulted alike. Mcp13 may omit it.
    let mut m = base();
    m.remove("ORGANELLE_PL_LEDGER");
    assert!(parse(&m, Some(Profile::Full36)).is_err());
    m.insert("ORGANELLE_PROFILE".into(), "full36".into());
    assert!(parse(&m, None).is_err());
    m.insert("ORGANELLE_PROFILE".into(), "mcp13".into());
    let env = parse(&m, None).unwrap();
    assert_eq!(env.config.pl_ledger_path, None);
    // Empty is refused in every profile, never treated as unset.
    m.insert("ORGANELLE_PL_LEDGER".into(), "  ".into());
    assert!(parse(&m, None).is_err());
    // Supplied path is carried through verbatim for the
    // constructor's write-root check.
    let env = parse(&base(), Some(Profile::Full36)).unwrap();
    assert_eq!(
        env.config.pl_ledger_path,
        Some(std::path::PathBuf::from("/tmp/root/pl-ledger.jsonl"))
    );
}

#[test]
fn wreck_seal_key_required_for_full36_and_malformed_refused() {
    // Required for full36 only in estate builds (proprietary-wreck
    // on); client builds compose Full36 without it (wg/wp/ts
    // unavailable/DENY). Malformed is refused in every build.
    let mut m = base();
    m.remove("WRECK_SEAL_KEY");
    if PROPRIETARY_WRECK_ENABLED {
        assert!(parse(&m, Some(Profile::Full36)).is_err());
    } else {
        let env = parse(&m, Some(Profile::Full36)).unwrap();
        assert_eq!(env.config.wreck_seal_key, None);
    }
    m.insert("ORGANELLE_PROFILE".into(), "mcp13".into());
    assert!(parse(&m, None).is_ok());
    m.insert("WRECK_SEAL_KEY".into(), "not-hex".into());
    assert!(parse(&m, None).is_err());
    let env = parse(&base(), Some(Profile::Full36)).unwrap();
    assert_eq!(env.config.wreck_seal_key, Some([0xab; 32]));
}
