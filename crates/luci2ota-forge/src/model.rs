//! Pro-grade data model for `luci2ota-forge`: all 4 layers, packaging modes
//! (SingleBinary vs SideBySideModular), System-Zero target spines (Linux,
//! Android APK, Cloudflare), and deterministic bundle output.

use luci2ota_core::{to_canonical_bytes, ContentDigest, PrincipalKind};
use luci2ota_layer2::{OntologyError, OntologyPreset};
use luci2ota_layer3::{DefaultDenyPolicy, PolicyError};
use luci2ota_layer4::DocError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Target platform / hardware tier of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    LinuxLaptop,
    ConstrainedVm,
    AndroidDevice,
    LinuxWorkstationGpu,
    LinuxServer,
    CloudflareWorkersPaid,
}

/// Packaging layout: single self-contained binary vs side-by-side modular binaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackagingMode {
    /// One static/self-contained binary (or single APK) — zero extra daemons.
    SingleBinary,
    /// Separate side-by-side service binaries communicating over local Unix sockets / HTTP.
    SideBySideModular,
}

/// Physical or cloud resource budget for one node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeHardware {
    pub name: String,
    pub kind: NodeKind,
    /// Physical RAM in MiB (ignored for serverless Cloudflare Workers).
    pub ram_mb: u32,
    /// Local storage capacity in GiB.
    pub disk_gb: u32,
    pub has_gpu: bool,
    pub always_online: bool,
    /// False on shared/delegated-agent hosts — forbids Operator private keys.
    pub trusted_host: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CasBackend {
    LocalFsE2ee,
    LocalFsPlusR2S3E2ee,
    CloudflareR2Native,
    WriteOnlyDropboxR2E2ee,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventLogBackend {
    Redb,
    SqliteWal,
    CloudflareDurableObjectSqlite,
    Postgres,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotIndexBackend {
    RedbPlusTantivy,
    SqliteFts5,
    CloudflareDoSqliteFts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VectorBackend {
    Disabled,
    OffloadToCloudVectorize,
    RedbQuantizedI8,
    SqliteVec,
    CloudflareVectorizeNative,
    Qdrant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NerBackend {
    RegexOnly,
    RegexPlusLocalGlinerOnnx,
    RegexPlusCloudWorkersAi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WasmRuntime {
    WasmiFuelMetered,
    CloudflareWorkerIsolate,
}

/// Layer 4 swappable capability / domain packs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityPack {
    CodingChangeGate,
    ContradictionAnalysis,
    DeterministicAlgorithms,
    DualRecallDocForge,
    AudioBriefing,
    MultiModelCouncil,
    LegalAuthorityPack,
    OffGridGisPack,
    SandboxedToolSynthesis,
    DataPersonaProfiles,
}

/// Complete 4-layer configuration for a single fleet node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDeploymentSpec {
    pub hardware: NodeHardware,
    pub profile_kind: String, // "linux-node" | "android-apk" | "cloudflare-worker"
    pub packaging: PackagingMode,
    pub node_principal: PrincipalKind,
    // Layer 1: Intake, Storage & Surfaces
    pub cas: CasBackend,
    pub event_log: EventLogBackend,
    pub hot_index: HotIndexBackend,
    pub vectors: VectorBackend,
    pub ner: NerBackend,
    pub wasm_runtime: WasmRuntime,
    pub working_set_mb: u32,
    pub cas_cache_gb: u32,
    pub ready_queue_cap: usize,
    pub enable_operator_chat_ws: bool,
    pub enable_allowlisted_mcp: bool,
    pub enable_rest_api: bool,
    // Layer 2: Ontology, Memory & 95/5 Workflows
    pub ontology: OntologyPreset,
    pub enable_provenance_graph: bool,
    pub enable_workflow_95_5: bool,
    // Layer 3: Default-Deny Security, Auth Lease Broker & Verification Gate
    pub enable_lease_broker: bool,
    pub enable_mutation_gate: bool,
    pub enable_redteam_gate: bool,
    pub policies: Vec<DefaultDenyPolicy>,
    // Layer 4: Capabilities & Unified Dual-Recall Docs
    pub capabilities: Vec<CapabilityPack>,
    /// Estimated steady-state RAM footprint in MiB (OOM safety guard).
    pub estimated_ram_mb: u32,
}

/// Multi-node fleet specification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FleetSpec {
    pub fleet_name: String,
    pub nodes: Vec<NodeDeploymentSpec>,
}

/// Deterministically generated deployment bundle (sorted file map + BLAKE3 digest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeploymentBundle {
    pub fleet_name: String,
    /// Reproducible BLAKE3 digest over the canonical serialized `files` map.
    pub bundle_digest: ContentDigest,
    /// Relative path -> exact file content (deterministic BTreeMap ordering).
    pub files: BTreeMap<String, String>,
    pub mesh_sync_peers: Vec<(String, String)>,
}

/// Wave165: derived Deserialize accepted forged bundles as
/// forge-issued — tampered files under the original digest,
/// traversal paths, duplicate mesh peers. Recompute the digest
/// and validate every path/peer on the way in.
impl<'de> Deserialize<'de> for DeploymentBundle {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Raw {
            fleet_name: String,
            bundle_digest: ContentDigest,
            files: BTreeMap<String, String>,
            mesh_sync_peers: Vec<(String, String)>,
        }
        fn invisible(c: char) -> bool {
            matches!(c,
                '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
                | '\u{202f}' | '\u{205f}' | '\u{3000}'
                | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
                | '\u{e0100}'..='\u{e01ef}')
        }
        let raw = Raw::deserialize(deserializer)?;
        let bad = |m: &str| serde::de::Error::custom(m.to_string());
        if raw.fleet_name.is_empty()
            || raw.fleet_name.chars().count() > 128
            || raw.fleet_name.trim() != raw.fleet_name
            || raw
                .fleet_name
                .chars()
                .any(|c| c.is_control() || c == '`' || invisible(c))
        {
            return Err(bad("bundle fleet_name is not canonical"));
        }
        if raw.files.is_empty() || raw.files.len() > 4096 {
            return Err(bad("bundle files must be 1..=4096 entries"));
        }
        for path in raw.files.keys() {
            let shape_ok = !path.is_empty()
                && path.len() <= 4096
                && !path.contains('\\')
                && !path.chars().any(|c| c.is_control() || invisible(c))
                && path
                    .split('/')
                    .all(|c| !c.is_empty() && c != "." && c != "..");
            if !shape_ok {
                return Err(bad("bundle file path is not a canonical relative path"));
            }
        }
        let mut peers = std::collections::BTreeSet::new();
        for (a, b) in &raw.mesh_sync_peers {
            let name_ok = |n: &str| {
                !n.is_empty()
                    && n.chars().count() <= 64
                    && n.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
                    && n.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                    && !n.ends_with('.')
                    && !n.contains("..")
            };
            if !name_ok(a) || !name_ok(b) || a == b || !peers.insert((a.clone(), b.clone())) {
                return Err(bad("bundle mesh_sync_peers are not canonical/unique"));
            }
        }
        let canonical =
            to_canonical_bytes(&raw.files).map_err(|_| bad("bundle files do not canonicalize"))?;
        if ContentDigest::hash_domain(b"luci2ota.bundle.v1", &canonical) != raw.bundle_digest {
            return Err(bad("bundle digest does not match its files"));
        }
        Ok(DeploymentBundle {
            fleet_name: raw.fleet_name,
            bundle_digest: raw.bundle_digest,
            files: raw.files,
            mesh_sync_peers: raw.mesh_sync_peers,
        })
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ForgeError {
    #[error("policy validation failed: {0}")]
    Policy(#[from] PolicyError),
    #[error("ontology validation failed: {0}")]
    Ontology(#[from] OntologyError),
    #[error("documentation build failed: {0}")]
    Doc(#[from] DocError),
    #[error(
        "untrusted host `{node}` cannot be provisioned with Operator keys or master chat control"
    )]
    UntrustedHostOperatorKey { node: String },
    #[error("memory budget exceeded on `{node}`: working_set={working_set_mb} MiB, est={estimated_ram_mb} MiB > RAM={ram_mb} MiB")]
    MemoryBudgetExceeded {
        node: String,
        working_set_mb: u32,
        estimated_ram_mb: u32,
        ram_mb: u32,
    },
    #[error("fleet must contain at least one node")]
    EmptyFleet,
    #[error("invalid fleet spec: {0}")]
    Invalid(String),
}
