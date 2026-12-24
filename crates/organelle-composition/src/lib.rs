//! organelle-composition — the one production host constructor.
//!
//! Before this crate, three divergent compositions existed (M40-DE E1):
//! the equivalence harness registered 36 organelles with write roots +
//! localhost egress + a fixture evidence store; the shipped MCP stdio
//! bin registered 13 with no write roots, no egress policy, and no
//! durable receipt log; REST/unix registered 0. Every surface now
//! composes through [`build_production_host`] with an explicit
//! [`ProductionConfig`]; the profile choice (Full36 vs Mcp13) is the
//! operator's, made in config, never a per-surface accident.
//!
//! Fail-closed rules enforced here, in the constructor, not per surface:
//! - write roots must be non-empty and canonicalizable;
//! - the durable receipt log is REQUIRED in production config and is
//!   attached (under an approved write root) before any organelle is
//!   registered, so registration receipts are durable too;
//! - startup refuses over unreconciled recovery — UNKNOWN effects,
//!   a torn receipt/effect tail repaired at attach, or a non-empty
//!   quarantine sidecar — unless `allow_unreconciled_effects` is
//!   explicitly set (row 227; the gate is durable, not one-shot:
//!   repair truncates the tail but the quarantine evidence keeps
//!   refusing until archived or explicitly allowed);
//! - egress is deny-all unless the config names an allowlist;
//! - `vc` (verified-context, row 30) registers via
//!   `organelle_with_trust` only when host config enrolls a
//!   [`VerifiedContextTrust`] (env/file, see
//!   [`production_config_from_env`]); absent enrollment registers
//!   the fail-closed shell that refuses every verification, and
//!   malformed/stale enrollment refuses startup — never a silent
//!   downgrade to the shell, never caller-supplied trust;
//! - the ontology judge's evidence store is `Empty` (fail-closed) or
//!   `Provisioned` — a fixture store is unrepresentable in
//!   [`ProductionConfig`]. The harness fixture path lives behind the
//!   `fixture-store` cargo feature ([`FixtureConfig`]), which
//!   production surfaces must not enable.

use organelle_host::{quarantine_path, EgressPolicy, Host, HostRef, RecoveryOutcome};
use std::path::PathBuf;
use std::sync::Arc;

/// Host-enrolled trust root for `vc` bound-verdict verification
/// (row 30): pinned role/pubkey + expected binding + host clock.
/// Re-exported so config constructors name one type. Custody:
/// `docs/VC-TRUST-CUSTODY.md` in this repo.
pub use ref_verified_context::HostVerdictTrust as VerifiedContextTrust;

/// Which registration set the host carries. The 25-codon delta between
/// the profiles is exactly the set that was previously reachable
/// only through the equivalence harness (lane-6/lane-9 + cr + pl).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// All 41 organelles (12 original + lane-9 6 + lane-6 17
    ///   + claim-reconciler + pl + pf + WRECK wg/wp + ontology judge).
    ///     Profile name/env `full36` retained for compatibility; the
    ///     declared codon set is authority. `pl` registers only in its
    ///     gated form (`organelle_with_ledger`, lane3e) with an explicit
    ///     ledger path under an approved write root (patch 0011).
    ///     `wg` registers only via `govern_organelle_with_key` with an
    ///     explicit seal key from controlled custody (sovereignty
    ///     build 1); no env/default key fallback in composition.
    Full36,
    /// The 13 organelles the MCP stdio bin shipped with (12 original +
    /// ontology judge).
    Mcp13,
}

/// Codons registered by [`Profile::Mcp13`], in registration order.
pub const MCP13_CODONS: [&str; 13] = [
    "kv", "hf", "tt", "jv", "hs", "to", "gp", "la", "nt", "se", "mc", "fc", "oj",
];

/// Codons registered by [`Profile::Full36`], in registration order.
pub const FULL36_CODONS: [&str; 41] = [
    "kv", "hf", "tt", "jv", "hs", "to", "gp", "la", "nt", "se", "mc", "fc", // original 12
    "ks", "cb", "ml", "ev", "eg", "cv", // lane-9 credential + integrity-gate shells
    "bq", "cs", "cg", "dd", "ew", "es", "gs", "gd", "ht", "lq", "m0", "ot", "ps", "pg", "rr", "tj",
    "vc", // lane-6 remaining 17
    "cr", // claim-reconciler: membrane-bound (per-operator write roots)
    "pl", // pl: gated organelle_with_ledger only, never legacy env form
    "pf", // publication fence (guardwire-graph), shared ledger path, per-call approval
    "wg", // WRECK governor: decide()/complete_merge() authority, sealed verdicts
    "wp", // WRECK ports: git workspaces + token custody, capability-gated ops
    "oj",
];

/// The declared profile delta: codons Full36 registers that Mcp13 does
/// not. The codon-set equality test pins
/// `registered(Full36) - registered(Mcp13) == FULL_ONLY_CODONS`.
pub const FULL_ONLY_CODONS: [&str; 28] = [
    "ks", "cb", "ml", "ev", "eg", "cv", "bq", "cs", "cg", "dd", "ew", "es", "gs", "gd", "ht", "lq",
    "m0", "ot", "ps", "pg", "rr", "tj", "vc", "cr", "pl", "pf", "wg", "wp",
];

/// The declared codon set for a profile, in registration order.
pub fn profile_codons(profile: Profile) -> &'static [&'static str] {
    match profile {
        Profile::Full36 => &FULL36_CODONS,
        Profile::Mcp13 => &MCP13_CODONS,
    }
}

/// Ontology-judge evidence store for a production host. There is
/// deliberately no `Fixture` variant: a fixture store cannot be
/// expressed in production config, so it cannot leak into a deployment
/// by a config typo. (Type-level gate; see also the `fixture-store`
/// feature note in Cargo.toml.)
pub enum EvidenceStore {
    /// Fail-closed empty store: every pointer withholds
    /// `unresolved-pointer` until a provisioning seam exists.
    Empty,
    /// Operator-provisioned resolver.
    Provisioned(Arc<dyn ref_ontology_judge::EvidenceResolver>),
}

/// Explicit production composition. Every field is operator-supplied;
/// the constructor invents no defaults. A surface that cannot produce
/// this config must refuse to start.
pub struct ProductionConfig {
    /// Operator grant key; `None` = fresh random key per process
    /// (grants do not survive restarts — the surface must say so).
    pub grant_key: Option<[u8; 32]>,
    pub profile: Profile,
    /// Notify outbox dir (must resolve under a write root for notify
    /// writes to be approved).
    pub outbox_dir: String,
    /// File-CAS dir (same write-root requirement).
    pub cas_dir: String,
    /// Approved filesystem write roots. Must be non-empty.
    pub write_roots: Vec<PathBuf>,
    /// Egress allowlist patterns (`example.com` / `*.example.com`).
    /// Empty = deny all egress, explicitly.
    pub egress_allowlist: Vec<String>,
    /// Durable receipt log path; must resolve under a write root.
    /// Required: a production host without durable receipts does not
    /// start.
    pub receipt_log_path: PathBuf,
    /// Durable effect-state log path; must resolve under a write
    /// root. Required: production invocations reserve intent before
    /// `handle()` and confirm after the receipt (M40-E2).
    pub effect_log_path: PathBuf,
    /// Durable single-use grant replay store path; must resolve
    /// under a write root. Required (F2): with a stable grant key,
    /// a spent single-use grant must stay spent across restarts.
    pub replay_log_path: PathBuf,
    /// Serve even if startup recovery is unreconciled: the effect
    /// log recovers UNKNOWN (reserved, never confirmed) effects, a
    /// torn receipt/effect tail was quarantined + truncated at
    /// attach, or a non-empty quarantine sidecar from an earlier
    /// repair is still present (row 227 — one explicit operator
    /// decision covers all three crash-artifact classes; a separate
    /// field would break every out-of-crate `ProductionConfig`
    /// constructor for no semantic gain). Default posture is
    /// refuse-to-start until reconciled (confirm/archive the
    /// quarantine evidence); setting this is an explicit operator
    /// decision, never a silent default, and serving under it logs
    /// loudly what was overridden.
    pub allow_unreconciled_effects: bool,
    /// Explicit `pl` ledger path. Required iff `profile` is
    /// [`Profile::Full36`] (the only profile registering `pl`): the
    /// constructor refuses Full36 without it, and refuses any
    /// supplied path that does not resolve under an approved write
    /// root. There is no env/default fallback — the legacy `pl`
    /// form (`PL_LEDGER` env / compiled-in default, unapproved
    /// probes) is unrepresentable in production composition.
    /// Mcp13 does not register `pl` and may leave this `None`.
    pub pl_ledger_path: Option<PathBuf>,
    /// WRECK governor (`wg`) seal key from controlled custody.
    /// Required iff `profile` is [`Profile::Full36`]: the
    /// constructor refuses Full36 without it. No env/default
    /// fallback in composition — the env parser reads
    /// `WRECK_SEAL_KEY` (64 hex) into this field or refuses.
    /// Mcp13 does not register `wg`/`wp` and may leave `None`.
    pub wreck_seal_key: Option<[u8; 32]>,
    /// Row-30 `vc` trust enrollment. `Some` registers
    /// `organelle_with_trust` (positive verification path); `None`
    /// registers the fail-closed shell (every verification
    /// refused). Only meaningful for [`Profile::Full36`] (the only
    /// profile registering `vc`): supplying it for Mcp13 refuses
    /// startup rather than silently dropping operator intent.
    /// The pinned pubkey is public; the binding is a short-lived
    /// authorization scope — see custody spec.
    pub vc_trust: Option<VerifiedContextTrust>,
    pub evidence_store: EvidenceStore,
}

/// Harness-only composition: the equivalence fixture store, no durable
/// receipt log (preserving the harness's historical behavior exactly).
/// Gated behind the `fixture-store` feature so production builds do
/// not contain this type at all.
#[cfg(feature = "fixture-store")]
pub struct FixtureConfig {
    pub outbox_dir: String,
    pub cas_dir: String,
    /// Explicit `pl` ledger path (fixture host is Full36, so `pl`
    /// registers gated exactly as in production); must resolve
    /// under a write root or composition refuses.
    pub pl_ledger_path: PathBuf,
    /// Fixture seal key for `wg` (fixture host is Full36).
    pub wreck_seal_key: [u8; 32],
    pub write_roots: Vec<PathBuf>,
    pub egress_allowlist: Vec<String>,
    pub fixture_store: Arc<dyn ref_ontology_judge::EvidenceResolver>,
}

/// Internal judge-store selection, including the fixture variant that
/// production config cannot name.
enum JudgeStore {
    Empty,
    Provisioned(Arc<dyn ref_ontology_judge::EvidenceResolver>),
    #[cfg(feature = "fixture-store")]
    Fixture(Arc<dyn ref_ontology_judge::EvidenceResolver>),
}

struct BuildParams {
    grant_key: Option<[u8; 32]>,
    profile: Profile,
    outbox_dir: String,
    cas_dir: String,
    write_roots: Vec<PathBuf>,
    egress_allowlist: Vec<String>,
    receipt_log_path: Option<PathBuf>,
    effect_log_path: Option<PathBuf>,
    replay_log_path: Option<PathBuf>,
    allow_unreconciled_effects: bool,
    pl_ledger_path: Option<PathBuf>,
    wreck_seal_key: Option<[u8; 32]>,
    vc_trust: Option<VerifiedContextTrust>,
    judge_store: JudgeStore,
}

/// Build the production host. Order is load-bearing: policy first
/// (write roots, egress), durable receipt log attached before
/// registration (registration receipts are durable), then the profile
/// registration set. Any failure refuses the whole composition —
/// there is no partially-configured host.
pub fn build_production_host(cfg: ProductionConfig) -> Result<Arc<Host>, String> {
    if cfg.write_roots.is_empty() {
        return Err(
            "production composition: write_roots must be non-empty (receipt log \
             and organelle writes need an approved root)"
                .to_string(),
        );
    }
    if cfg.profile == Profile::Full36 && cfg.wreck_seal_key.is_none() {
        return Err(
            "production composition: wreck_seal_key is required for profile full36 (wg registers gated on an explicit seal key from controlled custody; WRECK_SEAL_KEY env, no default)"
                .to_string(),
        );
    }
    if cfg.profile == Profile::Full36 && cfg.pl_ledger_path.is_none() {
        return Err(
            "production composition: pl_ledger_path is required for profile full36 (pl registers gated on an explicit ledger under a write root; no env/default fallback)"
                .to_string(),
        );
    }
    if cfg.profile == Profile::Mcp13 && cfg.vc_trust.is_some() {
        return Err(
            "production composition: vc_trust supplied but profile mcp13 does not register vc; refusing to silently drop trust enrollment"
                .to_string(),
        );
    }
    let judge_store = match cfg.evidence_store {
        EvidenceStore::Empty => JudgeStore::Empty,
        EvidenceStore::Provisioned(store) => JudgeStore::Provisioned(store),
    };
    build(BuildParams {
        grant_key: cfg.grant_key,
        profile: cfg.profile,
        outbox_dir: cfg.outbox_dir,
        cas_dir: cfg.cas_dir,
        write_roots: cfg.write_roots,
        egress_allowlist: cfg.egress_allowlist,
        receipt_log_path: Some(cfg.receipt_log_path),
        effect_log_path: Some(cfg.effect_log_path),
        replay_log_path: Some(cfg.replay_log_path),
        allow_unreconciled_effects: cfg.allow_unreconciled_effects,
        pl_ledger_path: cfg.pl_ledger_path,
        wreck_seal_key: cfg.wreck_seal_key,
        vc_trust: cfg.vc_trust,
        judge_store,
    })
}

/// Harness fixture host: Full36, fixture evidence store, no durable
/// receipt log. Equivalence `build_host` is a thin wrapper over this.
#[cfg(feature = "fixture-store")]
pub fn build_fixture_host(cfg: FixtureConfig) -> Result<Arc<Host>, String> {
    build(BuildParams {
        grant_key: None,
        profile: Profile::Full36,
        outbox_dir: cfg.outbox_dir,
        cas_dir: cfg.cas_dir,
        write_roots: cfg.write_roots,
        egress_allowlist: cfg.egress_allowlist,
        receipt_log_path: None,
        effect_log_path: None,
        replay_log_path: None,
        allow_unreconciled_effects: false,
        pl_ledger_path: Some(cfg.pl_ledger_path),
        wreck_seal_key: Some(cfg.wreck_seal_key),
        // Fixture host enrolls no vc trust: fail-closed shell,
        // exactly the historical harness behavior.
        vc_trust: None,
        judge_store: JudgeStore::Fixture(cfg.fixture_store),
    })
}

fn build(params: BuildParams) -> Result<Arc<Host>, String> {
    let host = match params.grant_key {
        Some(key) => Host::with_grant_key(key),
        None => Host::new(),
    };
    host.set_write_roots(params.write_roots)?;
    let egress = if params.egress_allowlist.is_empty() {
        EgressPolicy::deny_all()
    } else {
        let patterns: Vec<&str> = params.egress_allowlist.iter().map(|s| s.as_str()).collect();
        EgressPolicy::allowlist(&patterns)?
    };
    host.set_egress_policy(egress);
    // Patch 0011: `pl` ledger must resolve under an approved write
    // root before anything registers. Validation uses the same
    // membrane resolution the gated organelle re-runs per call
    // (canonicalized, `..`/symlink escapes denied); the canonical
    // returned path — never the raw config string — is what gets
    // registered. A supplied path is validated in every profile
    // (fail-closed, never silently ignored); Full36 without one
    // refuses here too, not only in build_production_host.
    let pl_ledger_path = match (&params.pl_ledger_path, params.profile) {
        (Some(path), _) => {
            let path_str = path
                .to_str()
                .ok_or_else(|| format!("pl ledger path is not UTF-8: {}", path.display()))?;
            Some(
                host.approve_write_path(path_str)
                    .map_err(|e| format!("pl ledger path refused: {e}"))?,
            )
        }
        (None, Profile::Full36) => return Err(
            "composition: pl_ledger_path is required for profile full36 (no env/default fallback)"
                .to_string(),
        ),
        (None, Profile::Mcp13) => None,
    };
    // Row 227 startup gate: recovery outcomes are never discarded.
    // A torn tail repaired at attach (quarantined + truncated) and a
    // pre-existing non-empty quarantine sidecar are unreconciled
    // crash artifacts exactly like UNKNOWN effects: refuse unless
    // the operator explicitly allows, and log loudly when allowed.
    // Checking the sidecar (not only this attach's outcome) makes
    // the gate durable — the first refused start already truncated
    // the tail, so an outcome-only gate would be one-shot and the
    // second start would serve over unexamined evidence.
    let gate = |problems: Vec<String>| -> Result<(), String> {
        if problems.is_empty() {
            return Ok(());
        }
        let detail = problems.join("; ");
        if params.allow_unreconciled_effects {
            eprintln!(
                "composition: WARNING serving over unreconciled recovery                  (allow_unreconciled_effects explicitly set): {detail}"
            );
            Ok(())
        } else {
            Err(format!(
                "unreconciled recovery ({detail}): refusing to serve until                  reconciled (archive the quarantine evidence / confirm the                  effects), or set allow_unreconciled_effects explicitly"
            ))
        }
    };
    let quarantine_problem = |log_path: Option<PathBuf>, kind: &str| -> Option<String> {
        let qpath = quarantine_path(&log_path?);
        match std::fs::metadata(&qpath) {
            Ok(m) if m.len() > 0 => Some(format!(
                "{kind} log quarantine sidecar {} present ({} bytes of                  torn-tail evidence)",
                qpath.display(),
                m.len()
            )),
            _ => None,
        }
    };
    if let Some(path) = &params.receipt_log_path {
        let path_str = path
            .to_str()
            .ok_or_else(|| format!("receipt log path is not UTF-8: {}", path.display()))?;
        let outcome = host.enable_receipt_log(path_str)?;
        let mut problems = Vec::new();
        if let RecoveryOutcome::Repaired {
            count,
            dropped_tail_bytes,
        } = outcome
        {
            problems.push(format!(
                "receipt log recovered torn tail: {dropped_tail_bytes} byte(s)                  quarantined + truncated, {count} receipt(s) loaded"
            ));
        }
        if let Some(p) = quarantine_problem(host.receipt_log_path(), "receipt") {
            problems.push(p);
        }
        gate(problems)?;
    }
    if let Some(path) = &params.effect_log_path {
        let path_str = path
            .to_str()
            .ok_or_else(|| format!("effect log path is not UTF-8: {}", path.display()))?;
        let unknown = host.enable_effect_log(path_str)?;
        let mut problems = Vec::new();
        if !unknown.is_empty() {
            problems.push(format!(
                "effect log recovered {} UNKNOWN effect(s) from a previous                  process ({})",
                unknown.len(),
                unknown.join(", ")
            ));
        }
        let torn = host.effect_log_recovered_torn_bytes();
        if torn > 0 {
            problems.push(format!(
                "effect log recovered torn tail: {torn} byte(s) quarantined + truncated"
            ));
        }
        if let Some(p) = quarantine_problem(host.effect_log_path(), "effect") {
            problems.push(p);
        }
        gate(problems)?;
    }
    if let Some(path) = &params.replay_log_path {
        let path_str = path
            .to_str()
            .ok_or_else(|| format!("replay log path is not UTF-8: {}", path.display()))?;
        host.enable_durable_replay(path_str)?;
    }
    register_profile(
        &host,
        RegisterParams {
            profile: params.profile,
            outbox_dir: &params.outbox_dir,
            cas_dir: &params.cas_dir,
            pl_ledger_path: pl_ledger_path.as_deref(),
            wreck_seal_key: params.wreck_seal_key,
            vc_trust: params.vc_trust,
            judge_store: params.judge_store,
        },
    )?;
    Ok(host)
}

struct RegisterParams<'a> {
    profile: Profile,
    outbox_dir: &'a str,
    cas_dir: &'a str,
    pl_ledger_path: Option<&'a std::path::Path>,
    wreck_seal_key: Option<[u8; 32]>,
    vc_trust: Option<VerifiedContextTrust>,
    judge_store: JudgeStore,
}

fn register_profile(host: &Host, params: RegisterParams) -> Result<(), String> {
    let RegisterParams {
        profile,
        outbox_dir,
        cas_dir,
        pl_ledger_path,
        wreck_seal_key,
        vc_trust,
        judge_store,
    } = params;
    macro_rules! reg {
        ($codon:expr, $organelle:expr) => {
            host.register($organelle)
                .map_err(|errs| format!("register {}: {errs:?}", $codon))?
        };
    }
    // Original 12 — every profile.
    reg!("kv", ref_kv_store::organelle());
    reg!("hf", ref_http_fetch::organelle());
    reg!("tt", ref_text_transform::organelle());
    reg!("jv", ref_json_validate::organelle());
    reg!("hs", ref_hash_seal::organelle());
    reg!("to", ref_time_oracle::organelle());
    reg!("gp", ref_geo_point::organelle());
    reg!("la", ref_ledger_append::organelle());
    reg!(
        "nt",
        ref_notify::organelle_with_outbox(outbox_dir.to_string())
    );
    reg!("se", ref_scrape_extract::organelle());
    reg!("mc", ref_model_call::organelle());
    reg!("fc", ref_file_cas::organelle_with_dir(cas_dir.to_string()));
    if profile == Profile::Full36 {
        // Lane 9 clean re-derivation shells (fail-closed defaults;
        // provisioned variants are deployment compositions, not host
        // defaults).
        reg!("ks", ref_keystore::organelle());
        reg!("cb", ref_credential_broker::organelle());
        reg!("ml", ref_model_call_live::organelle());
        reg!("ev", ref_evidence_gate::organelle());
        reg!("eg", ref_epistemic_gate::organelle());
        reg!("cv", ref_contracts_vm::organelle());
        // Lane 6 — the remaining 17.
        reg!("bq", ref_breaker_quota::organelle());
        reg!("cs", ref_cf_storage::organelle());
        reg!("cg", ref_code_graph_parse::organelle());
        reg!("dd", ref_device_discovery::organelle());
        reg!("ew", ref_edge_worker_shell::organelle());
        reg!("es", ref_entropy_source::organelle());
        reg!("gs", ref_graph_store::organelle());
        reg!("gd", ref_gtfs_rt_decode::organelle());
        reg!("ht", ref_https_transport::organelle());
        reg!("lq", ref_lease_queue::organelle());
        reg!("m0", ref_mem0_client::organelle());
        reg!("ot", ref_ontology_terms::organelle());
        reg!("ps", ref_payout_split::organelle());
        reg!("pg", ref_policy_gate::organelle());
        reg!("rr", ref_replay_registry::organelle());
        reg!("tj", ref_template_engine::organelle());
        // Row 30: host-enrolled trust or fail-closed shell. Trust
        // arrives by construction from host config only; the op
        // surface refuses caller-supplied pin/binding/clock.
        match vc_trust {
            Some(trust) => reg!("vc", ref_verified_context::organelle_with_trust(trust)),
            None => reg!("vc", ref_verified_context::organelle()),
        }
        // Claim reconciler: membrane-bound already (open-store approves
        // path under caller write roots, grant tokens, Candidate valence).
        reg!("cr", claim_reconciler::organelle());
        // pl: gated form only (lane3e) — explicit ledger threaded
        // through every op, per-call write-root approval, Http probes
        // need egress approval, subprocess probes denied. The legacy
        // env/default `pl::organelle::organelle()` must never register here.
        let pl_ledger = pl_ledger_path.ok_or_else(|| {
            "composition: pl_ledger_path is required for profile full36".to_string()
        })?;
        reg!(
            "pl",
            pl::organelle::organelle_with_ledger(pl_ledger.to_path_buf())
        );
        // pf: publication fence on the same host-configured ledger.
        // ReadOnly manifest, but handle approves the ledger path per
        // call (sidecar index rebuild is a write) and uses only the
        // canonical approved path.
        reg!(
            "pf",
            guardwire_graph::fence::organelle(pl_ledger.to_path_buf())
        );
        // wg/wp: WRECK change governance + execution ports
        // (sovereignty build 1). wg only via the key-carrying
        // constructor — composition never reads WRECK_SEAL_KEY
        // itself and never defaults a key. wp ops are
        // capability-gated in-manifest (wp.workspace/wp.merge/
        // wp.tokens); workspaces are organelle-owned temp dirs.
        let seal_key = wreck_seal_key.ok_or_else(|| {
            "composition: wreck_seal_key is required for profile full36".to_string()
        })?;
        reg!("wg", wreck_govern::govern_organelle_with_key(seal_key));
        reg!("wp", wreck_ports::ports_organelle());
    }
    // Ontology judge last in both profiles. Production: empty or
    // provisioned store. Fixture only via build_fixture_host.
    let judge = match judge_store {
        JudgeStore::Empty => ref_ontology_judge::organelle(),
        JudgeStore::Provisioned(store) => ref_ontology_judge::organelle_with_store(store),
        #[cfg(feature = "fixture-store")]
        JudgeStore::Fixture(store) => ref_ontology_judge::organelle_with_store(store),
    };
    reg!("oj", judge);
    Ok(())
}

/// Result of parsing production config from the environment: the
/// config plus whether the grant key fell back to fresh random
/// (surface must warn: grants then do not survive restarts).
pub struct EnvConfig {
    pub config: ProductionConfig,
    pub grant_key_was_random: bool,
    /// True when ORGANELLE_PROFILE was unset and the surface's
    /// declared default profile was applied (surface must log it:
    /// a defaulted profile is explicit in the log, never silent).
    pub profile_was_defaulted: bool,
}

/// Shared explicit env configuration for every production surface
/// bin (MCP stdio, REST, unix). One parser, so surfaces cannot
/// drift on what "explicit, fail-closed" means (patch 0006).
///
/// Required, no silent defaults: `ORGANELLE_WRITE_ROOTS`
/// (colon-separated), `ORGANELLE_RECEIPT_LOG`,
/// `ORGANELLE_EFFECT_LOG`, `ORGANELLE_REPLAY_LOG` (F2 durable
/// single-use replay), `ORGANELLE_EGRESS_ALLOWLIST`
/// (comma-separated patterns or literal `none` = deny-all).
/// `ORGANELLE_PROFILE`: `full36`|`mcp13`; when unset,
/// `default_profile` applies — `None` makes it required (MCP stdio,
/// historical behavior), `Some(Full36)` is the REST/unix canonical
/// default (operator ruling 2026-12-24: Full36 canonical, Mcp13
/// compatibility), reported via `profile_was_defaulted` for logging.
/// Optional: `ORGANELLE_ALLOW_UNRECONCILED_EFFECTS=1` (serve over
/// UNKNOWN effects / torn-tail quarantine evidence, row 227),
/// `ORGANELLE_GRANT_KEY` (64 hex; absent = random + flag, malformed
/// = fatal). `NOTIFY_OUTBOX`/`FILE_CAS_DIR` required (patch 0010:
/// no silent temp-dir defaults in production).
/// `ORGANELLE_PL_LEDGER` required iff the resolved profile is
/// `full36` — including when full36 came from the surface default
/// (patch 0011: `pl` has no env/default ledger fallback); optional
/// for `mcp13`, empty always refused. The constructor additionally
/// refuses a ledger path outside the write roots.
/// `WRECK_SEAL_KEY` (64 hex) required iff resolved profile is
/// `full36` including defaulted; malformed always refused,
/// including for `mcp13` when present (fail-closed custody).
/// Row-30 `vc` trust (optional enrollment, fail-closed):
/// `ORGANELLE_VC_TRUST_FILE` (path to trust JSON) XOR
/// `ORGANELLE_VC_TRUST_JSON` (inline trust JSON); both set, empty,
/// unreadable, malformed, wrong-version, or stale/not-yet-valid
/// binding all refuse startup in every profile — present-but-bad
/// enrollment never downgrades to the shell. Both absent =
/// no enrollment, `vc` registers as the fail-closed shell.
/// Trust JSON schema + custody: `docs/VC-TRUST-CUSTODY.md`.
pub fn production_config_from_env(default_profile: Option<Profile>) -> Result<EnvConfig, String> {
    production_config_from_map(default_profile, &|name| std::env::var(name).ok())
}

/// [`production_config_from_env`] over an injectable lookup, so the
/// parser is unit-testable without mutating process env.
pub fn production_config_from_map(
    default_profile: Option<Profile>,
    get: &dyn Fn(&str) -> Option<String>,
) -> Result<EnvConfig, String> {
    let required =
        |name: &str| get(name).ok_or_else(|| format!("{name} is required (no silent default)"));
    let (profile, profile_was_defaulted) = match get("ORGANELLE_PROFILE") {
        Some(v) => (
            match v.as_str() {
                "full36" => Profile::Full36,
                "mcp13" => Profile::Mcp13,
                other => {
                    return Err(format!(
                        "ORGANELLE_PROFILE must be full36 or mcp13, got {other:?}"
                    ))
                }
            },
            false,
        ),
        None => match default_profile {
            Some(p) => (p, true),
            None => return Err("ORGANELLE_PROFILE is required (no silent default)".into()),
        },
    };
    let write_roots: Vec<PathBuf> = required("ORGANELLE_WRITE_ROOTS")?
        .split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    if write_roots.is_empty() {
        return Err("ORGANELLE_WRITE_ROOTS must name at least one root".into());
    }
    let egress_raw = required("ORGANELLE_EGRESS_ALLOWLIST")?;
    // Patch 0009 (lane5 PROVEN #6): `none` is deny-all ONLY as the
    // sole literal. `none,evil.com` previously installed an exact
    // host named "none" plus evil.com, and `None` silently became
    // an exact host — deny-all intent lost. Any none-like token in
    // any other shape is a config error, fail-closed.
    let egress_tokens: Vec<String> = egress_raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let egress_allowlist: Vec<String> = if egress_tokens == ["none"] {
        Vec::new()
    } else if egress_tokens.iter().any(|t| t.eq_ignore_ascii_case("none")) {
        return Err(
            "ORGANELLE_EGRESS_ALLOWLIST: none is deny-all only as the sole literal none".into(),
        );
    } else {
        egress_tokens
    };
    if egress_allowlist.is_empty() && egress_raw.trim() != "none" {
        return Err(
            "ORGANELLE_EGRESS_ALLOWLIST must be comma-separated patterns or the literal none"
                .into(),
        );
    }
    // Patch 0009: NOTIFY_OUTBOX / FILE_CAS_DIR are required explicit
    // config in production — no silent temp-dir defaults (the
    // organelle library defaults remain for non-production use).
    let outbox_dir = required("NOTIFY_OUTBOX")?;
    if outbox_dir.trim().is_empty() {
        return Err("NOTIFY_OUTBOX must name a directory".into());
    }
    let cas_dir = required("FILE_CAS_DIR")?;
    if cas_dir.trim().is_empty() {
        return Err("FILE_CAS_DIR must name a directory".into());
    }
    let pl_ledger_path = match get("ORGANELLE_PL_LEDGER") {
        Some(v) if !v.trim().is_empty() => Some(PathBuf::from(v)),
        Some(_) => return Err("ORGANELLE_PL_LEDGER must name a ledger file".into()),
        None if profile == Profile::Full36 => {
            return Err(
                "ORGANELLE_PL_LEDGER is required for profile full36 (no silent default)".into(),
            )
        }
        None => None,
    };
    let wreck_seal_key = match get("WRECK_SEAL_KEY") {
        Some(v) => {
            let bytes = hex::decode(v.trim())
                .map_err(|_| "WRECK_SEAL_KEY must be 64 hex chars (32 bytes)".to_string())?;
            if bytes.len() != 32 {
                return Err("WRECK_SEAL_KEY must be 64 hex chars (32 bytes)".into());
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            Some(key)
        }
        None if profile == Profile::Full36 => {
            return Err(
                "WRECK_SEAL_KEY is required for profile full36 (wg seal key custody, no silent default)"
                    .into(),
            )
        }
        None => None,
    };
    let vc_trust = match (
        get("ORGANELLE_VC_TRUST_FILE"),
        get("ORGANELLE_VC_TRUST_JSON"),
    ) {
        (Some(_), Some(_)) => {
            return Err(
                "ORGANELLE_VC_TRUST_FILE and ORGANELLE_VC_TRUST_JSON are mutually exclusive".into(),
            )
        }
        (Some(path), None) => {
            if path.trim().is_empty() {
                return Err("ORGANELLE_VC_TRUST_FILE must name a trust file".into());
            }
            Some(verified_context_trust_from_file(std::path::Path::new(
                path.trim(),
            ))?)
        }
        (None, Some(json)) => {
            if json.trim().is_empty() {
                return Err("ORGANELLE_VC_TRUST_JSON must contain trust JSON".into());
            }
            Some(verified_context_trust_from_json(&json)?)
        }
        (None, None) => None,
    };
    let (grant_key, grant_key_was_random) = match get("ORGANELLE_GRANT_KEY") {
        None => (None, true),
        Some(hex_key) => {
            let bytes = hex::decode(hex_key.trim())
                .map_err(|_| "ORGANELLE_GRANT_KEY must be 64 hex chars (32 bytes)".to_string())?;
            if bytes.len() != 32 {
                return Err("ORGANELLE_GRANT_KEY must be 64 hex chars (32 bytes)".into());
            }
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            (Some(key), false)
        }
    };
    Ok(EnvConfig {
        config: ProductionConfig {
            grant_key,
            profile,
            outbox_dir,
            cas_dir,
            write_roots,
            egress_allowlist,
            receipt_log_path: PathBuf::from(required("ORGANELLE_RECEIPT_LOG")?),
            effect_log_path: PathBuf::from(required("ORGANELLE_EFFECT_LOG")?),
            replay_log_path: PathBuf::from(required("ORGANELLE_REPLAY_LOG")?),
            allow_unreconciled_effects: get("ORGANELLE_ALLOW_UNRECONCILED_EFFECTS")
                .map(|v| v == "1")
                .unwrap_or(false),
            pl_ledger_path,
            wreck_seal_key,
            vc_trust,
            evidence_store: EvidenceStore::Empty,
        },
        grant_key_was_random,
        profile_was_defaulted,
    })
}

// ---------------------------------------------------------------------------
// Row-30 vc trust enrollment (host config file / inline JSON)
// ---------------------------------------------------------------------------

/// On-disk / inline trust enrollment. `deny_unknown_fields`: a typo'd
/// field is a refused enrollment, not a silently ignored one. There
/// is deliberately no secret field — the pin is a public key; any
/// private-key material in this file is a custody violation and,
/// being an unknown field, refuses startup.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct VcTrustFile {
    version: u32,
    pinned_role: ref_keystore::KeyRole,
    pinned_pubkey_hex: String,
    expected_binding: ref_verified_context::VerdictBinding,
}

/// Clock-skew allowance for `issued_at` at enrollment (seconds).
const VC_TRUST_SKEW_SECS: u64 = 300;
/// Trust files are small; anything larger is not a trust file.
const VC_TRUST_MAX_BYTES: u64 = 64 * 1024;

/// Parse + validate a row-30 trust enrollment from JSON text.
/// Fail-closed: wrong version, bad pubkey, empty/widened binding
/// fields, non-digest state binding, expired binding, or
/// not-yet-valid binding (beyond skew) all refuse. The returned
/// trust verifies against the host system clock.
pub fn verified_context_trust_from_json(json: &str) -> Result<VerifiedContextTrust, String> {
    let parsed: VcTrustFile = serde_json::from_str(json)
        .map_err(|e| format!("vc trust enrollment is not valid trust JSON: {e}"))?;
    if parsed.version != 1 {
        return Err(format!(
            "vc trust enrollment version must be 1, got {}",
            parsed.version
        ));
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let binding = &parsed.expected_binding;
    if binding.expires_at <= now {
        return Err(
            "vc trust enrollment binding is expired (stale enrollment refuses startup; re-enroll a current binding)"
                .into(),
        );
    }
    if binding.issued_at > now.saturating_add(VC_TRUST_SKEW_SECS) {
        return Err(
            "vc trust enrollment binding is not yet valid (issued_at beyond clock-skew allowance)"
                .into(),
        );
    }
    VerifiedContextTrust::new(
        parsed.pinned_role,
        parsed.pinned_pubkey_hex,
        parsed.expected_binding,
    )
    .map_err(|e| format!("vc trust enrollment refused: {e}"))
}

/// Load a row-30 trust enrollment from a host config file.
/// Integrity custody (the pin is public, but whoever can write this
/// file chooses the trust root), wave6 hardened against the
/// check-then-open TOCTOU the wave5 audit proved: the file is
/// opened ONCE with O_NOFOLLOW|O_NONBLOCK (symlink/FIFO cannot
/// redirect or block), every check runs on the opened fd's fstat
/// (regular file, size cap, group/world-writable refused, owner
/// must be root or the effective uid), the parent directory must
/// be root/euid-owned and not world-writable unless sticky
/// (rename protection, e.g. /tmp; group-writable operator dirs
/// remain a documented residual — private-group custody is the
/// operator's call), and the read itself is bounded
/// to the cap from that same fd. The object checked is the object
/// read.
pub fn verified_context_trust_from_file(
    path: &std::path::Path,
) -> Result<VerifiedContextTrust, String> {
    use std::io::Read;
    let unreadable =
        |e: std::io::Error| format!("vc trust file {} unreadable: {e}", path.display());
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NOFOLLOW | O_NONBLOCK per OS (wave7: never guess flags on
        // an unlisted unix — a wrong bit silently drops the symlink
        // fence; unknown unix fails closed below).
        #[cfg(target_os = "linux")]
        const FLAGS: i32 = 0o400000 | 0o4000;
        #[cfg(any(
            target_os = "macos",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly"
        ))]
        const FLAGS: i32 = 0x0100 | 0x0004;
        #[cfg(not(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly"
        )))]
        compile_error!(
            "vc trust file custody: O_NOFOLLOW value unknown for this unix; \
             add the OS with its verified flag values instead of guessing"
        );
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FLAGS)
            .open(path)
            .map_err(|e| {
                if e.raw_os_error() == Some(40) || e.raw_os_error() == Some(62) {
                    format!(
                        "vc trust file {} is a symlink; enrollment must be a regular file under operator custody",
                        path.display()
                    )
                } else {
                    unreadable(e)
                }
            })?
    };
    #[cfg(not(unix))]
    #[allow(unused_mut)]
    let mut file = {
        // Wave7: no silent downgrade. Without O_NOFOLLOW/owner/mode
        // checks the file path cannot honour trust-root custody;
        // enroll via ORGANELLE_VC_TRUST_JSON on non-unix instead.
        let _ = path;
        return Err(
            "vc trust file custody requires unix (O_NOFOLLOW/owner/mode); \
             use ORGANELLE_VC_TRUST_JSON on this platform"
                .to_string(),
        );
    };
    let meta = file.metadata().map_err(unreadable)?;
    if !meta.is_file() {
        return Err(format!(
            "vc trust file {} is not a regular file",
            path.display()
        ));
    }
    if meta.len() > VC_TRUST_MAX_BYTES {
        return Err(format!(
            "vc trust file {} exceeds {VC_TRUST_MAX_BYTES} bytes",
            path.display()
        ));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        if meta.permissions().mode() & 0o022 != 0 {
            return Err(format!(
                "vc trust file {} is group/world-writable; trust-root custody requires owner-only write",
                path.display()
            ));
        }
        if let Some(euid) = effective_uid() {
            if meta.uid() != 0 && meta.uid() != euid {
                return Err(format!(
                    "vc trust file {} is owned by uid {}, not root or the effective uid {euid}; trust-root custody requires operator ownership",
                    path.display(),
                    meta.uid()
                ));
            }
            // Parent directory: its owner can rename/replace the
            // enrollment regardless of file mode, and a writable
            // non-sticky parent lets anyone do so.
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."));
            let pmeta = std::fs::metadata(parent).map_err(unreadable)?;
            let pmode = pmeta.permissions().mode();
            if pmeta.uid() != 0 && pmeta.uid() != euid {
                return Err(format!(
                    "vc trust file {} parent directory is owned by uid {}, not root or the effective uid {euid}",
                    path.display(),
                    pmeta.uid()
                ));
            }
            if pmode & 0o002 != 0 && pmode & 0o1000 == 0 {
                return Err(format!(
                    "vc trust file {} parent directory is world-writable without the sticky bit; enrollment could be replaced",
                    path.display()
                ));
            }
        }
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(VC_TRUST_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > VC_TRUST_MAX_BYTES {
        return Err(format!(
            "vc trust file {} exceeds {VC_TRUST_MAX_BYTES} bytes",
            path.display()
        ));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("vc trust file {} is not UTF-8", path.display()))?;
    verified_context_trust_from_json(&text)
}

/// Effective uid via geteuid(2) — every unix, no /proc dependency
/// (wave7: the /proc read silently skipped owner checks on
/// macOS/BSD). Direct extern, no libc crate edge for one call;
/// geteuid cannot fail.
#[cfg(unix)]
fn effective_uid() -> Option<u32> {
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: geteuid takes no arguments, touches no memory, and
    // POSIX specifies it always succeeds.
    Some(unsafe { geteuid() })
}
