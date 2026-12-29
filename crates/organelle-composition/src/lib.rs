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
//!   production surfaces must not enable;
//! - `wg`/`wp`/`ts` are Zone B proprietary (wreck-govern,
//!   wreck-ports, ref-truth-store) behind the default-off
//!   `proprietary-wreck` cargo feature (wave11 client boundary).
//!   Client build (feature off): Full36 registers the 215 client
//!   codons and reports `wg`/`wp`/`ts` explicitly unavailable/DENY
//!   via [`unavailable_codons`] plus a startup log line — never a
//!   stub, never counted. Estate build (feature on, private
//!   overlay deps declared): Full36 registers all 218 estate
//!   codons. Denominators are labelled client (215) vs estate
//!   (218) everywhere; a bare count is not a claim.

use organelle_host::{quarantine_path, EgressPolicy, Host, HostRef, RecoveryOutcome};

mod provisioning;
mod slop;
pub mod summary;
mod workflow;

/// Host provisioning enrollment for the fail-closed shells
/// (`cb`/`cs`/`m0`/`ml`/`dd`); see `provisioning` module docs for
/// the env seams. Absent enrollment = fail-closed shell;
/// present-but-bad enrollment refuses startup.
pub use provisioning::Provisioning;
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
    ///     `wg`/`wp`/`ts` register only with the `proprietary-wreck`
    ///     feature (estate build, 218 codons); without it (client
    ///     build, 215 codons) they are unavailable/DENY, see
    ///     [`unavailable_codons`].
    Full36,
    /// The 13 organelles the MCP stdio bin shipped with (12 original +
    /// ontology judge).
    Mcp13,
}

/// Codons registered by [`Profile::Mcp13`], in registration order.
pub const MCP13_CODONS: [&str; 13] = [
    "kv", "hf", "tt", "jv", "hs", "to", "gp", "la", "nt", "se", "mc", "fc", "oj",
];

/// Zone B proprietary codons, registered only with the
/// `proprietary-wreck` feature (estate build). In the client build
/// they are unavailable/DENY: not registered, not stubbed, not
/// counted in any client denominator.
pub const PROPRIETARY_WRECK_CODONS: [&str; 3] = ["wg", "wp", "ts"];

/// Whether this build carries the Zone B proprietary organelles.
pub const PROPRIETARY_WRECK_ENABLED: bool = cfg!(feature = "proprietary-wreck");

/// Full36 denominator, estate build (proprietary-wreck on).
pub const FULL36_ESTATE_CODON_COUNT: usize = 218;
/// Full36 denominator, client build (proprietary-wreck off):
/// estate 218 minus wg/wp/ts. Labelled counts only — never report
/// a Full36 count without naming client vs estate.
pub const FULL36_CLIENT_CODON_COUNT: usize = 215;

/// Const-filter the proprietary codons out of a declared codon
/// array, preserving registration order. Panics at compile time
/// if the output length does not match exactly.
const fn without_proprietary_codons<const N: usize, const M: usize>(
    src: [&'static str; N],
) -> [&'static str; M] {
    let mut out = [""; M];
    let mut i = 0;
    let mut j = 0;
    while i < N {
        let codon = src[i];
        let b = codon.as_bytes();
        let proprietary = b.len() == 2
            && ((b[0] == b'w' && (b[1] == b'g' || b[1] == b'p')) || (b[0] == b't' && b[1] == b's'));
        if !proprietary {
            out[j] = codon;
            j += 1;
        }
        i += 1;
    }
    assert!(j == M);
    out
}

/// Codons registered by [`Profile::Full36`] in the estate build
/// (proprietary-wreck on), in registration order. The client
/// build's set is this minus [`PROPRIETARY_WRECK_CODONS`].
const FULL36_CODONS_ESTATE: [&str; 218] = [
    "kv", "hf", "tt", "jv", "hs", "to", "gp", "la", "nt", "se", "mc", "fc", // original 12
    "ks", "cb", "ml", "ev", "eg", "cv", // lane-9 credential + integrity-gate shells
    "bq", "cs", "cg", "dd", "ew", "es", "gs", "gd", "ht", "lq", "m0", "ot", "ps", "pg", "rr", "tj",
    "vc", // lane-6 remaining 17
    "cr", // claim-reconciler: membrane-bound (per-operator write roots)
    "pl", // pl: gated organelle_with_ledger only, never legacy env form
    "pf", // publication fence (guardwire-graph), shared ledger path, per-call approval
    "wg", // WRECK governor: decide()/complete_merge() authority, sealed verdicts
    "wp", // WRECK ports: git workspaces + token custody, capability-gated ops
    "ts", // truth-store: content-hash-ID upsert/read (was unregistered)
    "pr", "ss", "rf", "uf", "cu",
    "kc", // algo batch1: pagerank/string-sim/rank-fusion/union-find/cusum/kcore
    "ld", "bw", "br", "vf", "pe", "au", "bo", "ce", "ep",
    "cc", // algo batch2: leiden/betweenness/bridges/vf2/pelt/auc/bocpd/cpd-ensemble/episodes/components
    "lp", "mo", "t3", "re", "mh", "hd", "ho",
    "ba", // algo batch3: linkpred/motifs/3hop/retrieval-eval/minhash/hdc/hoeffding/bandit
    "en", "gi", "by", "fd", "dc", "nl", "sw", "dp", "mt", "vo", "rg", "si", "pd",
    "sn", // algo batch4: entropy/gini/bayes/fold-change/doomsday/nlms/sparse-wta/pruning/mincost-tree/voronoi/regret/ssim/perceptual-dedupe/semantic-neighbors
    "wf", // workflow dial presets (Q4: organelle-mcp island folded into host)
    "sl", // slop-scan (Q6: was bin-only, zero revdeps)
    "oj", "bc", "ca", "ch", "ck", "cf", "le", "fi", "hb", "it", "ph", "po", "rs", "rc", "sr", "tm",
    "tn",
    "lf", // algo batch5: bayes-claim/capybara/chelydrid/cockpit/counterfactual/leader-election/fisher/honeybee/infotaxis/physarum/possum/rsa/runtime-caps/serpentina/temporal-motifs/thanatosis/label-foundry
    "mp", "pk", "rb", "wa", "dh", "ec", "sh", "xg", "eb", "iv", "pz", "ta", "td", "tr", "hu", "sg",
    "tl", "ga", // ga: capability-gap (lane W, capability 297)
    // algo batch6 cont.: // algo batch6: model-pool/poikilotherm/rbf-surrogate/workshare/decision-hygiene/epistemic/shap/xgboost/endpoint-breaker/indy-vector/pathsig-sheaf/lens-audit/tri-conduit/lens-router/hard-truth/path-signature/ttt-linear
    "cp", "da", "df", "fh", "je", "ka", "lt", "lc", "mi", "pb", "fx", "rl", "sc", "sd", "mb", "tp",
    "ve", // algo batch7: caputo/dense-assoc/diffusion/fractional-hdc/jepa/kan/liquid-time/ltc/mistletoe/perceptual-rbf/rectified-flow/rlct/sheaf-cohomology/state-space/tropical-belief/tropical-maxplus/vfe
    "kt", "pm", "kb", "tu", "om", "kh", "py", "cl", "pc", "ko", "gr", "sv", "ed", "rt", "et", "eh",
    "dn", // algo batch8: korpus-text/pheromone/krampus-brainmap/ternary-router/omni-sprint/krampus-chrono/percyphon/clifford-voronoi/percyphon-comms/koopman/ga-ttt/ssim-vfe/entropic-damper/rete-gate/evolved-caputo-tree/evolved-hoeffding-gini/dendritic
    "ge", "gc", "dg", "pa", "wc", "dx", "do", "ha", "gu", "bl", "qv", "gt", "o4", "gl", "ag", "ar",
    "cx",
    "ek", // algo batch9: groq-env/groq-catalog/groq-delegate/patternalysis/workorder-compiler/seen-dedup/domain-pack/hammer-audit/gauntlet/batch-launcher/quorum-vote/groq-tool/ontology-414/gliner-fallback/algebra/ai-router/compute-router/eventd-kernels
    "lv", "gx", "p6", "e6", "rw", "gm", "mx", "ab", "st",
    "vm", // algo batch10 final: layer-view/graph-diff/p6-dedup/etl-flows/repo-scanner/groq-chat/mass-extraction/abba-discipline/krampus-stickers/model-vram
    "cy", "sm", "bt", // wave2 lane3 cap298-300
    "tg", "sx", "ds", // wave3 laneA cap301-303: trigram-search/simhash/dempster-shafer
    "bm", "bf", "al", // wave4 cap304-306: bm25/benford/allen-interval
    "lx", "cn", "uv", "mg",
    "tw", // pn143: vendored lucidota-core/canon/validator/recursive-repr/twotier
    "hi", "lo", "sj", // wave5 cap307-309: hits/lof/subjective-logic
    "de", // night lane W rows49/50: fabric-dispatch durable effects + orphan recovery
    "gk", // night lane X rows56-60: graphapp engine/classes/selfcorrect/governor
    "dk", // night lane Y rows281/288: ref-guards decision-kernel pure primitives
    "if", "fs", "od", // wave6 cap310-312: isolation-forest/fellegi-sunter/log-odds
    "sa", "co",
    "te", // wave7 cap313-315: beta-record-linkage/collective-resolution/temporal-network
    "sp", "lb", "kz", // wave8 cap316-318: simrank/label-propagation/katz
    "l1", "l2", "l3", "l4",
    "fg", // wave6 registry residual: luci2ota core/layer2/layer3-policy/layer4/forge (rows 170-174/191/193-partial/194/192)
    "fr",
    "fv", // wave7 registry residual: fabric-records row51 / fabric-verify row54 (fabric-types divergence was rustfmt+additive only)
    "bb", "lw",
    "ci", // wave8 registry residual: babel row184 / lowland row188 / router-capindex row182 (recovered source byte-identical to scratch)
];

/// Codons registered by [`Profile::Full36`] in THIS build, in
/// registration order: 218 estate (proprietary-wreck on) or 215
/// client (off, wg/wp/ts unavailable/DENY).
#[cfg(feature = "proprietary-wreck")]
pub const FULL36_CODONS: [&str; 218] = FULL36_CODONS_ESTATE;
#[cfg(not(feature = "proprietary-wreck"))]
pub const FULL36_CODONS: [&str; 215] = without_proprietary_codons(FULL36_CODONS_ESTATE);

/// The declared profile delta: codons Full36 registers that Mcp13
/// does not, estate build (205; client build 202, wg/wp/ts out).
/// The codon-set equality test pins
/// `registered(Full36) - registered(Mcp13) == FULL_ONLY_CODONS`
/// in whichever build it runs.
const FULL_ONLY_CODONS_ESTATE: [&str; 205] = [
    "ks", "cb", "ml", "ev", "eg", "cv", "bq", "cs", "cg", "dd", "ew", "es", "gs", "gd", "ht", "lq",
    "m0", "ot", "ps", "pg", "rr", "tj", "vc", "cr", "pl", "pf", "wg", "wp", "ts", "pr", "ss", "rf",
    "uf", "cu", "kc", "ld", "bw", "br", "vf", "pe", "au", "bo", "ce", "ep", "cc", "lp", "mo", "t3",
    "re", "mh", "hd", "ho", "ba", "wf", "sl", "en", "gi", "by", "fd", "dc", "nl", "sw", "dp", "mt",
    "vo", "rg", "si", "pd", "sn", "bc", "ca", "ch", "ck", "cf", "le", "fi", "hb", "it", "ph", "po",
    "rs", "rc", "sr", "tm", "tn", "lf", "mp", "pk", "rb", "wa", "dh", "ec", "sh", "xg", "eb", "iv",
    "pz", "ta", "td", "tr", "hu", "sg", "tl", "ga", "cp", "da", "df", "fh", "je", "ka", "lt", "lc",
    "mi", "pb", "fx", "rl", "sc", "sd", "mb", "tp", "ve", "kt", "pm", "kb", "tu", "om", "kh", "py",
    "cl", "pc", "ko", "gr", "sv", "ed", "rt", "et", "eh", "dn", "ge", "gc", "dg", "pa", "wc", "dx",
    "do", "ha", "gu", "bl", "qv", "gt", "o4", "gl", "ag", "ar", "cx", "ek", "lv", "gx", "p6", "e6",
    "rw", "gm", "mx", "ab", "st", "vm", "cy", "sm",
    "bt", // wave2 lane3 cap298-300: periodicity/subsequence-mining/bounded-capture
    "tg", "sx", "ds", // wave3 laneA cap301-303
    "bm", "bf", "al", // wave4 cap304-306
    "lx", "cn", "uv", "mg", "tw", // pn143 vendored real implementations
    "hi", "lo", "sj", // wave5 cap307-309
    "de", // night lane W rows49/50
    "gk", // night lane X rows56-60
    "dk", // night lane Y rows281/288
    "if", "fs", "od", // wave6 cap310-312
    "sa", "co", "te", // wave7 cap313-315
    "sp", "lb", "kz", // wave8 cap316-318
    "l1", "l2", "l3", "l4", "fg", // wave6 registry residual luci2ota
    "fr", "fv", // wave7 registry residual fabric-records/verify rows 51/54
    "bb", "lw",
    "ci", // wave8 registry residual babel/lowland/router-capindex rows 184/188/182
];

/// Profile delta in THIS build: 205 estate / 202 client.
#[cfg(feature = "proprietary-wreck")]
pub const FULL_ONLY_CODONS: [&str; 205] = FULL_ONLY_CODONS_ESTATE;
#[cfg(not(feature = "proprietary-wreck"))]
pub const FULL_ONLY_CODONS: [&str; 202] = without_proprietary_codons(FULL_ONLY_CODONS_ESTATE);

/// The declared codon set for a profile in THIS build, in
/// registration order (Full36: 218 estate / 215 client).
pub fn profile_codons(profile: Profile) -> &'static [&'static str] {
    match profile {
        Profile::Full36 => &FULL36_CODONS,
        Profile::Mcp13 => &MCP13_CODONS,
    }
}

/// Codons in the estate profile set that THIS build explicitly
/// does not register: `wg`/`wp`/`ts` unavailable/DENY in the
/// client build (proprietary-wreck off, Full36 only). Empty in
/// the estate build and for Mcp13 (which never carried them).
/// Invocation of an unavailable codon is denied as unregistered;
/// there is no stub organelle behind these names.
pub fn unavailable_codons(profile: Profile) -> &'static [&'static str] {
    match profile {
        Profile::Full36 if !PROPRIETARY_WRECK_ENABLED => &PROPRIETARY_WRECK_CODONS,
        _ => &[],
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
    /// Required iff `profile` is [`Profile::Full36`] AND this is
    /// an estate build (`proprietary-wreck` on): the constructor
    /// refuses estate Full36 without it. No env/default fallback
    /// in composition — the env parser reads `WRECK_SEAL_KEY`
    /// (64 hex) into this field or refuses. Client build
    /// (feature off) registers no `wg`/`wp`: the key is not
    /// required, and a supplied key is logged as unused with
    /// wg/wp/ts unavailable/DENY, never silently dropped.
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
    /// Provisioned variants of the fail-closed shells
    /// (`cb`/`cs`/`m0`/`ml`/`dd`), enrolled from host config by
    /// [`production_config_from_env`] or constructed directly.
    /// `Provisioning::default()` registers every shell fail-closed.
    /// Only meaningful for [`Profile::Full36`]: supplying any
    /// provisioning for Mcp13 refuses startup rather than silently
    /// dropping operator intent.
    pub provisioning: Provisioning,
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
    /// Fixture seal key for `wg` (fixture host is Full36). Only
    /// consumed in estate builds (`proprietary-wreck` on); in the
    /// client build wg/wp/ts are unavailable/DENY and the key is
    /// unused (field kept so harness constructors do not fork).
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
    provisioning: Provisioning,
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
    if PROPRIETARY_WRECK_ENABLED && cfg.profile == Profile::Full36 && cfg.wreck_seal_key.is_none() {
        return Err(
            "production composition: wreck_seal_key is required for profile full36 in estate builds (proprietary-wreck on; wg registers gated on an explicit seal key from controlled custody; WRECK_SEAL_KEY env, no default)"
                .to_string(),
        );
    }
    if cfg.profile == Profile::Full36 && cfg.pl_ledger_path.is_none() {
        return Err(
            "production composition: pl_ledger_path is required for profile full36 (pl registers gated on an explicit ledger under a write root; no env/default fallback)"
                .to_string(),
        );
    }
    if cfg.profile == Profile::Mcp13 && cfg.provisioning.any() {
        return Err(
            "production composition: provisioning supplied but profile mcp13 does not register cb/cs/m0/ml/dd; refusing to silently drop enrollment"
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
        provisioning: cfg.provisioning,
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
        // Fixture host enrolls no provisioning: fail-closed shells,
        // exactly the historical harness behavior.
        provisioning: Provisioning::default(),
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
            provisioning: params.provisioning,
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
    provisioning: Provisioning,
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
        provisioning,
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
        match &provisioning.cb {
            Some(org) => reg!("cb", org.clone()),
            None => reg!("cb", ref_credential_broker::organelle()),
        }
        match &provisioning.ml {
            Some(org) => reg!("ml", org.clone()),
            None => reg!("ml", ref_model_call_live::organelle()),
        }
        reg!("ev", ref_evidence_gate::organelle());
        reg!("eg", ref_epistemic_gate::organelle());
        reg!("cv", ref_contracts_vm::organelle());
        // Lane 6 — the remaining 17.
        reg!("bq", ref_breaker_quota::organelle());
        match &provisioning.cs {
            Some(org) => reg!("cs", org.clone()),
            None => reg!("cs", ref_cf_storage::organelle()),
        }
        reg!("cg", ref_code_graph_parse::organelle());
        match &provisioning.dd {
            Some(org) => reg!("dd", org.clone()),
            None => reg!("dd", ref_device_discovery::organelle()),
        }
        reg!("ew", ref_edge_worker_shell::organelle());
        reg!("es", ref_entropy_source::organelle());
        reg!("gs", ref_graph_store::organelle());
        reg!("gd", ref_gtfs_rt_decode::organelle());
        reg!("ht", ref_https_transport::organelle());
        reg!("lq", ref_lease_queue::organelle());
        match &provisioning.m0 {
            Some(org) => reg!("m0", org.clone()),
            None => reg!("m0", ref_mem0_client::organelle()),
        }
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
        // wg/wp/ts: Zone B proprietary (wave11 client boundary).
        // Estate build only (proprietary-wreck feature + private
        // overlay deps). wg/wp: WRECK change governance + execution
        // ports (sovereignty build 1); wg only via the key-carrying
        // constructor — composition never reads WRECK_SEAL_KEY
        // itself and never defaults a key. wp ops are
        // capability-gated in-manifest (wp.workspace/wp.merge/
        // wp.tokens); workspaces are organelle-owned temp dirs.
        // ts: truth-store, plain organelle (in-memory; upsert is
        // Write+ts.write in-manifest).
        #[cfg(feature = "proprietary-wreck")]
        {
            let seal_key = wreck_seal_key.ok_or_else(|| {
                "composition: wreck_seal_key is required for profile full36 in estate builds (proprietary-wreck on)"
                    .to_string()
            })?;
            reg!("wg", wreck_govern::govern_organelle_with_key(seal_key));
            reg!("wp", wreck_ports::ports_organelle_with_key(seal_key));
            reg!("ts", ref_truth_store::organelle());
        }
        // Client build: wg/wp/ts unavailable/DENY — not registered,
        // no stub, invocation denied as unregistered. Labelled
        // denominator logged at every Full36 startup; a supplied
        // seal key is named unused, never silently dropped.
        #[cfg(not(feature = "proprietary-wreck"))]
        {
            eprintln!(
                "composition: proprietary-wreck OFF (client build): wg/wp/ts unavailable/DENY (Zone B proprietary, not registered); Full36 registers {} client codons (estate denominator {}){}",
                FULL36_CLIENT_CODON_COUNT,
                FULL36_ESTATE_CODON_COUNT,
                if wreck_seal_key.is_some() {
                    "; supplied wreck_seal_key unused"
                } else {
                    ""
                }
            );
        }
        // Algo batch1 (all-night lane E): ReadOnly deterministic
        // algorithm organelles, no caps, no state.
        reg!("pr", ref_pagerank::organelle());
        reg!("ss", ref_string_sim::organelle());
        reg!("rf", ref_rank_fusion::organelle());
        reg!("uf", ref_union_find::organelle());
        reg!("cu", ref_cusum::organelle());
        reg!("kc", ref_kcore::organelle());
        // Algo batch2 (all-night lane L): same ReadOnly shape.
        reg!("ld", ref_leiden::organelle());
        reg!("bw", ref_betweenness::organelle());
        reg!("br", ref_bridges::organelle());
        reg!("vf", ref_vf2::organelle());
        reg!("pe", ref_pelt::organelle());
        reg!("au", ref_auc::organelle());
        reg!("bo", ref_bocpd::organelle());
        reg!("ce", ref_cpd_ensemble::organelle());
        reg!("ep", ref_episodes::organelle());
        reg!("cc", ref_components::organelle());
        // Algo batch3 (all-night lane O): same ReadOnly shape.
        reg!("lp", ref_linkpred::organelle());
        reg!("mo", ref_motifs::organelle());
        reg!("t3", ref_3hop::organelle());
        reg!("re", ref_retrieval_eval::organelle());
        reg!("mh", ref_minhash::organelle());
        reg!("hd", ref_hdc::organelle());
        reg!("ho", ref_hoeffding::organelle());
        reg!("ba", ref_bandit::organelle());
        // Algo batch4 (all-night lane Q): Python ALGOS ports.
        reg!("en", ref_entropy::organelle());
        reg!("gi", ref_gini::organelle());
        reg!("by", ref_bayes::organelle());
        reg!("fd", ref_fold_change::organelle());
        reg!("dc", ref_doomsday::organelle());
        reg!("nl", ref_nlms::organelle());
        reg!("sw", ref_sparse_wta::organelle());
        reg!("dp", ref_pruning::organelle());
        reg!("mt", ref_mincost_tree::organelle());
        reg!("vo", ref_voronoi::organelle());
        reg!("rg", ref_regret::organelle());
        reg!("si", ref_ssim::organelle());
        reg!("pd", ref_perceptual_dedupe::organelle());
        reg!("sn", ref_semantic_neighbors::organelle());
        // Algo batch5 (all-night lane R): Python ALGOS ports.
        reg!("bc", ref_bayes_claim::organelle());
        reg!("ca", ref_capybara::organelle());
        reg!("ch", ref_chelydrid::organelle());
        reg!("ck", ref_cockpit::organelle());
        reg!("cf", ref_counterfactual::organelle());
        reg!("le", ref_leader_election::organelle());
        reg!("fi", ref_fisher::organelle());
        reg!("hb", ref_honeybee::organelle());
        reg!("it", ref_infotaxis::organelle());
        reg!("ph", ref_physarum::organelle());
        reg!("po", ref_possum::organelle());
        reg!("rs", ref_rsa::organelle());
        reg!("rc", ref_runtime_caps::organelle());
        reg!("sr", ref_serpentina::organelle());
        reg!("tm", ref_temporal_motifs::organelle());
        reg!("tn", ref_thanatosis::organelle());
        reg!("lf", ref_label_foundry::organelle());
        // Algo batch6 (all-night lane S): Python ALGOS ports.
        reg!("mp", ref_model_pool::organelle());
        reg!("pk", ref_poikilotherm::organelle());
        reg!("rb", ref_rbf_surrogate::organelle());
        reg!("wa", ref_workshare::organelle());
        reg!("dh", ref_decision_hygiene::organelle());
        reg!("ec", ref_epistemic::organelle());
        reg!("sh", ref_shap::organelle());
        reg!("xg", ref_xgboost::organelle());
        reg!("eb", ref_endpoint_breaker::organelle());
        reg!("iv", ref_indy_vector::organelle());
        reg!("pz", ref_pathsig_sheaf::organelle());
        reg!("ta", ref_lens_audit::organelle());
        reg!("td", ref_tri_conduit::organelle());
        reg!("tr", ref_lens_router::organelle());
        reg!("hu", ref_hard_truth::organelle());
        reg!("sg", ref_path_signature::organelle());
        reg!("tl", ref_ttt_linear::organelle());
        // Algo batch7 (all-night lane X): Python ALGOS ports.
        reg!("cp", ref_caputo::organelle());
        reg!("da", ref_dense_assoc::organelle());
        reg!("df", ref_diffusion::organelle());
        reg!("fh", ref_fractional_hdc::organelle());
        reg!("je", ref_jepa::organelle());
        reg!("ka", ref_kan::organelle());
        reg!("lt", ref_liquid_time::organelle());
        reg!("lc", ref_ltc::organelle());
        reg!("mi", ref_mistletoe::organelle());
        reg!("pb", ref_perceptual_rbf::organelle());
        reg!("fx", ref_rectified_flow::organelle());
        reg!("rl", ref_rlct::organelle());
        reg!("sc", ref_sheaf_cohomology::organelle());
        reg!("sd", ref_state_space::organelle());
        reg!("mb", ref_tropical_belief::organelle());
        reg!("tp", ref_tropical_maxplus::organelle());
        reg!("ve", ref_vfe::organelle());
        // Algo batch8 (all-night lane Z): Python ALGOS ports.
        reg!("kt", ref_korpus_text::organelle());
        reg!("pm", ref_pheromone::organelle());
        reg!("kb", ref_krampus_brainmap::organelle());
        reg!("tu", ref_ternary_router::organelle());
        reg!("om", ref_omni_sprint::organelle());
        reg!("kh", ref_krampus_chrono::organelle());
        reg!("py", ref_percyphon::organelle());
        reg!("cl", ref_clifford_voronoi::organelle());
        reg!("pc", ref_percyphon_comms::organelle());
        reg!("ko", ref_koopman::organelle());
        reg!("gr", ref_ga_ttt::organelle());
        reg!("sv", ref_ssim_vfe::organelle());
        reg!("ed", ref_entropic_damper::organelle());
        reg!("rt", ref_rete_gate::organelle());
        reg!("et", ref_evolved_caputo_tree::organelle());
        reg!("eh", ref_evolved_hoeffding_gini::organelle());
        reg!("dn", ref_dendritic::organelle());
        // Algo batch9 (all-night lane AA): inventory kernels.
        reg!("ge", ref_groq_env::organelle());
        reg!("gc", ref_groq_catalog::organelle());
        reg!("dg", ref_groq_delegate::organelle());
        reg!("pa", ref_patternalysis::organelle());
        reg!("wc", ref_workorder_compiler::organelle());
        reg!("dx", ref_seen_dedup::organelle());
        reg!("do", ref_domain_pack::organelle());
        reg!("ha", ref_hammer_audit::organelle());
        reg!("gu", ref_gauntlet::organelle());
        reg!("bl", ref_batch_launcher::organelle());
        reg!("qv", ref_quorum_vote::organelle());
        reg!("gt", ref_groq_tool::organelle());
        reg!("o4", ref_ontology_414::organelle());
        reg!("gl", ref_gliner_fallback::organelle());
        reg!("ag", ref_algebra::organelle());
        reg!("ar", ref_ai_router::organelle());
        reg!("cx", ref_compute_router::organelle());
        reg!("ek", ref_eventd_kernels::organelle());
        // Algo batch10 final (lane AB): remaining real rows.
        reg!("lv", ref_layer_view::organelle());
        reg!("gx", ref_graph_diff::organelle());
        reg!("p6", ref_p6_dedup::organelle());
        reg!("e6", ref_etl_flows::organelle());
        reg!("rw", ref_repo_scanner::organelle());
        reg!("gm", ref_groq_chat::organelle());
        reg!("mx", ref_mass_extraction::organelle());
        reg!("ab", ref_abba_discipline::organelle());
        reg!("st", ref_krampus_stickers::organelle());
        reg!("vm", ref_model_vram::organelle());
        // ga: capability-gap detection (lane W, capability 297 acquisition).
        reg!("ga", ref_capability_gap::organelle());
        reg!("cy", ref_periodicity::organelle());
        reg!("sm", ref_subsequence_mining::organelle());
        reg!("bt", ref_bounded_capture::organelle());
        reg!("tg", ref_trigram_search::organelle());
        reg!("sx", ref_simhash::organelle());
        reg!("ds", ref_dempster_shafer::organelle());
        reg!("bm", ref_bm25::organelle());
        reg!("bf", ref_benford::organelle());
        reg!("al", ref_allen_interval::organelle());
        // pn143: vendored real implementations (registry rows 38-41,72,205,206,253).
        reg!("lx", lucidota_core::organelle::organelle());
        reg!("cn", canon::organelle::organelle());
        reg!("uv", cute_city_validator::organelle::organelle());
        reg!("mg", recursive_repr::organelle::organelle());
        reg!("tw", twotier::organelle::organelle());
        reg!("hi", ref_hits::organelle());
        reg!("lo", ref_lof::organelle());
        reg!("sj", ref_subjective_logic::organelle());
        reg!("if", ref_isolation_forest::organelle());
        reg!("fs", ref_fellegi_sunter::organelle());
        reg!("od", ref_log_odds::organelle());
        reg!("sa", ref_beta_record_linkage::organelle());
        reg!("co", ref_collective_resolution::organelle());
        reg!("te", ref_temporal_network::organelle());
        reg!("sp", ref_simrank::organelle());
        reg!("lb", ref_label_propagation::organelle());
        reg!("kz", ref_katz::organelle());
        // wf: workflow dial presets behind the host membrane (Q4).
        // Replaces the organelle-mcp island (no grants/receipts);
        // evaluate_preset/preset_list now grant+receipt gated.
        reg!("wf", workflow::organelle());
        // sl: slop-scan behind the membrane (Q6); CLI bin remains
        // for file-based exit-code gating, same scanner.
        reg!("sl", slop::organelle());
        // de: fabric-dispatch durable effect log + orphan recovery
        // (rows 49/50). State files sit beside the host-configured pl
        // ledger (approved write root); every call re-approves them
        // through the host membrane. Write ops gated de.write.
        reg!(
            "de",
            fabric_dispatch::organelle::organelle_with_state_dir(
                fabric_dispatch::organelle::state_dir_beside(pl_ledger),
            )
        );
        // gk: graphapp deterministic engine + classes + self-correction
        // + merge Governor/kernel export (rows 56-60). Pure bounded
        // ReadOnly runs, no state/caps/paths.
        reg!("gk", graphapp::organelle::organelle());
        // dk: ref-guards decision-kernel pure primitives (rows
        // 281/288). Digests/policy/predicate/taint-rule only; no
        // mint/verify/secrets/proof-ledger surface.
        reg!("dk", ref_guards::organelle::organelle());
        // l1/l2/l3/l4/fg: vendored luci2ota closure (lane V) membrane
        // adapters (wave6 registry residual rows 170-174/191/194/192;
        // l3 policy-only, lease broker secret custody pending row193).
        reg!("l1", luci2ota_core::organelle::organelle());
        reg!("l2", luci2ota_layer2::organelle::organelle());
        reg!("l3", luci2ota_layer3::organelle::organelle());
        reg!("l4", luci2ota_layer4::organelle::organelle());
        reg!("fg", luci2ota_forge::organelle::forge_organelle());
        // fr/fv: vendored fabric-records/fabric-verify (wave7 rows
        // 51/54). Pure/stateless-per-call surfaces only; subprocess
        // exec and git-CLI inspection deliberately unexposed.
        reg!("fr", fabric_records::organelle::organelle());
        reg!("fv", fabric_verify::organelle::organelle());
        // bb/lw/ci: vendored babel/lowland/router-capindex (wave8
        // rows 184/188/182; recovered source byte-identical to the
        // scratch copies the registry rows resolved to).
        reg!("bb", babel::organelle::organelle());
        reg!("lw", lowland::organelle::organelle());
        reg!("ci", router_capindex::organelle::organelle());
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
/// `full36` (including defaulted) in an estate build
/// (`proprietary-wreck` on); in the client build it is optional
/// (wg/wp/ts unavailable/DENY, supplied key logged unused at
/// startup). Malformed always refused, including for `mcp13`
/// when present (fail-closed custody).
/// Row-30 `vc` trust (optional enrollment, fail-closed):
/// `ORGANELLE_VC_TRUST_FILE` (path to trust JSON) XOR
/// `ORGANELLE_VC_TRUST_JSON` (inline trust JSON); both set, empty,
/// unreadable, malformed, wrong-version, or stale/not-yet-valid
/// binding all refuse startup in every profile — present-but-bad
/// enrollment never downgrades to the shell. Both absent =
/// no enrollment, `vc` registers as the fail-closed shell.
/// Trust JSON schema + custody: `docs/VC-TRUST-CUSTODY.md`.
/// Shell provisioning (optional enrollment, fail-closed, same
/// discipline): `ORGANELLE_CB_CREDENTIALS_FILE`,
/// `CF_ACCOUNT_ID`+`CF_API_TOKEN` (+ optional `CF_API_BASE`),
/// `ORGANELLE_M0_CONFIG_FILE`, `ORGANELLE_ML_ROUTER_CONFIG_FILE`
/// (+ optional `ORGANELLE_ML_CREDENTIALS_FILE`),
/// `ORGANELLE_DD_KEYSTORE_FILE` +
/// `ORGANELLE_DD_KEYSTORE_PASSPHRASE_FILE` + `ORGANELLE_DD_ROLE`.
/// Absent = the fail-closed shell registers; present-but-bad
/// refuses startup. See the `provisioning` module docs.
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
        None if profile == Profile::Full36 && PROPRIETARY_WRECK_ENABLED => {
            return Err(
                "WRECK_SEAL_KEY is required for profile full36 in estate builds (proprietary-wreck on; wg seal key custody, no silent default)"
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
            provisioning: provisioning::provisioning_from_map(get)?,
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

// ---------------------------------------------------------------------------
// Typed surface mode (Q5): ORGANELLE_TYPED=1 in the surface bins.
// ---------------------------------------------------------------------------

/// Parse `ORGANELLE_TYPED`: unset/`0` = untyped surface (default,
/// unchanged), `1` = typed /v1 projection, anything else refuses
/// startup (fail-closed, no silent fallback to either mode).
pub fn typed_mode_from_env() -> Result<bool, String> {
    match std::env::var("ORGANELLE_TYPED") {
        Err(_) => Ok(false),
        Ok(v) if v.trim() == "0" => Ok(false),
        Ok(v) if v.trim() == "1" => Ok(true),
        Ok(v) => Err(format!(
            "ORGANELLE_TYPED must be 0 or 1, got {v:?} (refusing to guess the surface mode)"
        )),
    }
}

/// Build the typed dispatcher over a production host and register the
/// typed organelles (`th` typed-hash, `tc` typed-commit) — the only
/// typed implementations in the estate. Registration also enrolls
/// th/tc on the host (route-pinned), so typed mode adds those codons
/// to the host; the typed projections (MCP tools/list, unix wire,
/// REST /v1) serve the typed registry, while REST typed mode also
/// keeps the untyped /api routes on the same host. This is the sole
/// production caller of the typed surfaces (Q5); without
/// ORGANELLE_TYPED=1 they remain library/test code by operator choice,
/// not by missing wiring.
pub fn typed_dispatcher(host: Arc<Host>) -> Result<Arc<organelle_typed::TypedDispatcher>, String> {
    // Row 9 production seams (night lane V): operator-configured
    // live role-state / govern-policy files. Unset = unconfigured
    // (grants govern, gap recorded); set-but-malformed = startup
    // refusal, never a silent fallback to unconfigured.
    let role_state = std::env::var_os("ORGANELLE_ROLE_STATE_FILE").map(std::path::PathBuf::from);
    let govern_policy =
        std::env::var_os("ORGANELLE_GOVERN_POLICY_FILE").map(std::path::PathBuf::from);
    typed_dispatcher_with(host, role_state, govern_policy)
}

/// [`typed_dispatcher`] with explicit row-9 production seam files
/// (the env wrapper above is the production caller; tests and
/// embedders pass paths directly).
pub fn typed_dispatcher_with(
    host: Arc<Host>,
    role_state_file: Option<std::path::PathBuf>,
    govern_policy_file: Option<std::path::PathBuf>,
) -> Result<Arc<organelle_typed::TypedDispatcher>, String> {
    let mut d =
        organelle_typed::TypedDispatcher::new(host, organelle_typed::LockRegistry::with_go50());
    if let Some(path) = role_state_file {
        let oracle = organelle_typed::FileRoleStateOracle::new(&path)
            .map_err(|e| format!("ORGANELLE_ROLE_STATE_FILE: {e}"))?;
        d = d.with_oracle(std::sync::Arc::new(oracle));
    }
    if let Some(path) = govern_policy_file {
        let govern = organelle_typed::FileGovernAuthorizer::new(&path)
            .map_err(|e| format!("ORGANELLE_GOVERN_POLICY_FILE: {e}"))?;
        d = d.with_govern(std::sync::Arc::new(govern));
    }
    d.register_typed(ref_typed_hash::TypedHash::new())
        .map_err(|e| format!("typed registration th: {e:?}"))?;
    d.register_typed(ref_typed_commit::TypedCommit::new())
        .map_err(|e| format!("typed registration tc: {e:?}"))?;
    Ok(Arc::new(d))
}
