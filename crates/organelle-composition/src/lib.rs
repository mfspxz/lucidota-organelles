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
//! - egress is deny-all unless the config names an allowlist;
//! - the ontology judge's evidence store is `Empty` (fail-closed) or
//!   `Provisioned` — a fixture store is unrepresentable in
//!   [`ProductionConfig`]. The harness fixture path lives behind the
//!   `fixture-store` cargo feature ([`FixtureConfig`]), which
//!   production surfaces must not enable.

use organelle_host::{EgressPolicy, Host};
use std::path::PathBuf;
use std::sync::Arc;

/// Which registration set the host carries. The 23-codon delta between
/// the profiles is exactly the lane-6/lane-9 set that was previously
/// reachable only through the equivalence harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// All 36 reference organelles (12 original + lane-9 6 + lane-6 17
    /// + ontology judge). Parity with the equivalence harness set.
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
pub const FULL36_CODONS: [&str; 36] = [
    "kv", "hf", "tt", "jv", "hs", "to", "gp", "la", "nt", "se", "mc", "fc", // original 12
    "ks", "cb", "ml", "ev", "eg", "cv", // lane-9 credential + integrity-gate shells
    "bq", "cs", "cg", "dd", "ew", "es", "gs", "gd", "ht", "lq", "m0", "ot", "ps", "pg", "rr", "tj",
    "vc", // lane-6 remaining 17
    "oj",
];

/// The declared profile delta: codons Full36 registers that Mcp13 does
/// not. The codon-set equality test pins
/// `registered(Full36) - registered(Mcp13) == FULL_ONLY_CODONS`.
pub const FULL_ONLY_CODONS: [&str; 23] = [
    "ks", "cb", "ml", "ev", "eg", "cv", "bq", "cs", "cg", "dd", "ew", "es", "gs", "gd", "ht", "lq",
    "m0", "ot", "ps", "pg", "rr", "tj", "vc",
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
    /// Serve even if the effect log recovers UNKNOWN (reserved,
    /// never confirmed) effects from a previous process. Default
    /// posture is refuse-to-start until reconciled; setting this is
    /// an explicit operator decision, never a silent default.
    pub allow_unreconciled_effects: bool,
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
    allow_unreconciled_effects: bool,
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
        allow_unreconciled_effects: cfg.allow_unreconciled_effects,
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
        allow_unreconciled_effects: false,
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
    if let Some(path) = &params.receipt_log_path {
        let path_str = path
            .to_str()
            .ok_or_else(|| format!("receipt log path is not UTF-8: {}", path.display()))?;
        host.enable_receipt_log(path_str)?;
    }
    if let Some(path) = &params.effect_log_path {
        let path_str = path
            .to_str()
            .ok_or_else(|| format!("effect log path is not UTF-8: {}", path.display()))?;
        let unknown = host.enable_effect_log(path_str)?;
        if !unknown.is_empty() && !params.allow_unreconciled_effects {
            return Err(format!(
                "effect log recovered {} UNKNOWN effect(s) from a previous                  process ({}): refusing to serve until reconciled, or set                  allow_unreconciled_effects explicitly",
                unknown.len(),
                unknown.join(", ")
            ));
        }
    }
    register_profile(
        &host,
        params.profile,
        &params.outbox_dir,
        &params.cas_dir,
        params.judge_store,
    )?;
    Ok(host)
}

fn register_profile(
    host: &Host,
    profile: Profile,
    outbox_dir: &str,
    cas_dir: &str,
    judge_store: JudgeStore,
) -> Result<(), String> {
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
        reg!("vc", ref_verified_context::organelle());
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
