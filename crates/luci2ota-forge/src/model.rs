//! Pro-grade data model for `luci2ota-forge`: all 4 layers, packaging modes
//! (SingleBinary vs SideBySideModular), System-Zero target spines (Linux,
//! Android APK, Cloudflare), and deterministic bundle output.

use luci2ota_core::{ContentDigest, PrincipalKind};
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeploymentBundle {
    pub fleet_name: String,
    /// Reproducible BLAKE3 digest over the canonical serialized `files` map.
    pub bundle_digest: ContentDigest,
    /// Relative path -> exact file content (deterministic BTreeMap ordering).
    pub files: BTreeMap<String, String>,
    pub mesh_sync_peers: Vec<(String, String)>,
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
