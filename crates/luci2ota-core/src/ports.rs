//! Hexagonal Architecture Trait Ports.
//!
//! Every external concern — Cold CAS, Event Log, Hot Metadata/Entity DB,
//! Vector Index, Regex/GLiNER Entity Extractor, Priority/Intent Classifier,
//! Big LLM Provider, Deterministic Watchers, and UI Stream Sink — sits behind
//! a narrow Rust trait so the core never locks into any vendor, DB, or model.

use crate::clock::{DeviceId, EvidenceId};
use crate::evidence::EvidenceBox;
use crate::hash::ContentDigest;
use crate::lifecycle::LifecycleState;
use crate::policy::{MultiplexFrame, Priority};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Unified error type returned by swappable storage/model adapters.
#[derive(Debug, Error)]
pub enum PortError {
    #[error("storage backend error: {0}")]
    Storage(String),
    #[error("replay rejected: evidence id `{0}` already exists in event log")]
    SequenceReplay(EvidenceId),
    #[error("non-monotonic sequence for device `{device}`: expected {expected}, got {got}")]
    NonMonotonicSequence {
        device: DeviceId,
        expected: u64,
        got: u64,
    },
    #[error("hash chain broken for `{id}`: expected prev_box_digest {expected:?}, got {got:?}")]
    BrokenHashChain {
        id: EvidenceId,
        expected: Option<ContentDigest>,
        got: Option<ContentDigest>,
    },
    #[error("object not found in Cold CAS: {0}")]
    NotFound(ContentDigest),
    #[error("model / classifier adapter unavailable: {0}")]
    ModelUnavailable(String),
}

/// Port 1: Immutable Content-Addressed Cold Storage (Bronze).
/// Swappable across: local FS dir, S3/R2, MinIO, ZFS dataset, IPFS, encrypted SQLite blob store.
pub trait CasStore {
    /// Store raw bytes immutably and return their verified BLAKE3 digest.
    /// Idempotent for identical bytes; NEVER mutates an existing object.
    fn put(&mut self, bytes: &[u8]) -> Result<ContentDigest, PortError>;

    /// Fetch raw bytes by digest and verify digest before returning.
    fn get(&self, digest: &ContentDigest) -> Result<Vec<u8>, PortError>;

    fn contains(&self, digest: &ContentDigest) -> Result<bool, PortError>;
}

/// Port 2: Append-Only, Hash-Chained Event Log (Source of Truth).
/// Swappable across: WAL JSONL, SQLite WAL, PostgreSQL, FoundationDB, NATS JetStream, Redb.
pub trait EventLog {
    /// Append a sealed `EvidenceBox`. MUST reject duplicate or non-monotonic
    /// `(device_id, local_seq)` and MUST verify `prev_box_digest` continuity.
    fn append(&mut self, evidence: EvidenceBox) -> Result<(), PortError>;

    /// Return the latest `(local_seq, box_digest)` recorded for `device_id`.
    fn head_for_device(
        &self,
        device_id: &DeviceId,
    ) -> Result<Option<(u64, ContentDigest)>, PortError>;

    /// Fetch a specific sealed `EvidenceBox` by its offline-safe `EvidenceId`.
    fn get(&self, id: &EvidenceId) -> Result<Option<EvidenceBox>, PortError>;

    /// Return total sealed boxes in the log.
    fn count(&self) -> Result<u64, PortError>;
}

/// Structured entity extracted deterministically (regex) or via local NER (GLiNER).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ExtractedEntity {
    pub kind: EntityKind,
    /// Normalized canonical value (e.g., digits-only E.164 phone, lowercase email).
    pub normalized: String,
    /// Exact verbatim text span observed in the evidence box.
    pub raw_span: String,
    /// Extractor provenance (e.g., `"regex:phone_v1"`, `"gliner:small-v2.1"`).
    pub extractor: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    PhoneNumber,
    Email,
    Url,
    ApiKeyOrSecret,
    PersonName,
    Organization,
    CaseOrMatterRef,
    Ipv4,
    ShaOrHexHash,
    Custom(String),
}

/// Port 3: Rebuildable Hot Working DB / Projection (Silver).
/// Swappable across: SQLite (+FTS5), DuckDB, PostgreSQL, SurrealDB, Tantivy, Redb.
///
/// INVARIANT: Uses an exact UNIQUE index on `(kind, normalized)` — NEVER a bare
/// Bloom filter — so a brand-new phone number/email/key is NEVER falsely dropped.
pub trait HotIndex {
    /// Record or update lifecycle state for an `EvidenceId`.
    fn set_lifecycle(&mut self, id: &EvidenceId, state: LifecycleState) -> Result<(), PortError>;

    /// Query current lifecycle state for an `EvidenceId`.
    fn get_lifecycle(&self, id: &EvidenceId) -> Result<Option<LifecycleState>, PortError>;

    /// Record an extracted entity linked to `evidence_id`.
    /// Returns `true` if this `(kind, normalized)` was NEVER seen before (exact novelty).
    fn upsert_entity(
        &mut self,
        evidence_id: &EvidenceId,
        entity: &ExtractedEntity,
    ) -> Result<bool, PortError>;

    /// Look up all `EvidenceId`s mentioning an exact `(kind, normalized)` entity.
    fn find_by_entity(
        &self,
        kind: &EntityKind,
        normalized: &str,
    ) -> Result<Vec<EvidenceId>, PortError>;
}

/// Port 4: Entity Extractor (Fast Regex + Optional Local GLiNER / ONNX NER).
pub trait EntityExtractor {
    fn extract(&self, text: &str) -> Vec<ExtractedEntity>;
}

/// Port 5: Vector Embedding Provider (Slow Lane — local ONNX/candle/llama.cpp or remote API).
pub trait VectorEmbedder {
    fn model_id(&self) -> &str;
    fn dims(&self) -> usize;
    fn embed(&self, text: &str) -> Result<Vec<f32>, PortError>;
}

/// Routing recommendation produced by a cheap local classifier (or deterministic rules).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriageDecision {
    pub priority: Priority,
    pub intent: String,
    /// Whether this box should wake the expensive reasoning LLM.
    pub escalate_to_llm: bool,
    /// Optional matched case/matter tag for predictive working-set prefetching.
    pub matter_hint: Option<String>,
    /// Short human-readable rationale logged in provenance.
    pub rationale: String,
}

/// Port 6: Small Priority / Intent / Relevance Classifier (Fast Lane gatekeeper).
/// Swappable across: rule table, FastText, ModernBERT/DeBERTa via ONNX/candle, small local SLM.
pub trait PriorityClassifier {
    fn classify(
        &self,
        evidence: &EvidenceBox,
        text_preview: Option<&str>,
        new_entities: &[ExtractedEntity],
    ) -> Result<TriageDecision, PortError>;
}

/// Outcome of a deterministic watcher inspecting a freshly sealed EvidenceBox.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatcherAction {
    pub watcher_name: String,
    pub workflow_id: String,
    pub priority: Priority,
    pub summary: String,
    pub payload: serde_json::Value,
    // NOTE (Lane D deletion D9): there is deliberately no
    // `completes_workflow` flag. A watcher returns a CLAIM; it cannot
    // declare completion. The engine submits watcher claims to its
    // ReceiptIssuer and completion happens only in `gate::Gate::complete`.
}

/// Port 7: Deterministic Watcher / CEP Rule (Fast Lane — zero LLM).
/// Example: "Attachment matches Email Draft #19 awaiting PDF -> route immediately."
pub trait DeterministicWatcher {
    fn name(&self) -> &str;
    fn inspect(
        &self,
        evidence: &EvidenceBox,
        text_preview: Option<&str>,
        entities: &[ExtractedEntity],
    ) -> Option<WatcherAction>;
}

/// Port 8: Frontier / Reasoning LLM Provider (STRICTLY OPTIONAL & SWAPPABLE).
/// Swappable across: Anthropic, OpenAI, Gemini, local llama.cpp/Ollama, vLLM, or None (offline).
pub trait LlmProvider {
    fn model_id(&self) -> &str;
    fn respond(&self, prompt_context: &str, parent_ids: &[EvidenceId])
        -> Result<String, PortError>;
}

/// Port 9: Multiplexed Output Stream Sink back to UI / CLI / WebSocket / SSE.
pub trait StreamSink {
    fn emit(&mut self, frame: MultiplexFrame) -> Result<(), PortError>;
}

/// An execution intent: the commitment, written BEFORE an execution
/// starts, that a terminal observation will exist for it
/// (EMPIRICAL-MEMORY-DESIGN §4 — the anti-survivorship journal). The
/// store's denominator is executions begun (intents), never executions
/// someone remembered to log: an intent with no observation is a
/// queryable defect, not a silent gap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentRecord {
    /// The gate/runtime execution identity this intent opens.
    pub execution_id: String,
    /// Groups retries/fallback attempts of one logical task.
    pub execution_group_id: String,
    /// The routing problem class the execution belongs to.
    pub problem_class: String,
    /// sha256/blake3 hex of the canonical structural form of the
    /// problem (types, shape, constraint signature), instance VALUES
    /// removed — the structural-equivalence key.
    pub structure_digest: String,
    /// ISO-8601 UTC instant the intent was written.
    pub intended_at: String,
}

/// Port 10: Empirical Observation Sink (Order 005, Empirical Memory
/// Addendum). The runtime's lifecycle transition points write through
/// this port and nothing else: an intent before the execution starts,
/// the selection once routing completes, and exactly one terminal
/// observation per execution — success, failure, timeout, cancellation
/// and inconclusive alike. The production implementation is the
/// append-only SQLite empirical store (`router-empirical`); tests use
/// an in-memory sink. The observation crosses the port as its
/// canonical JSON record (EMPIRICAL-MEMORY-DESIGN §1.1, seal included)
/// so the port stays storage- and schema-agnostic: the sink parses,
/// validates, content-addresses and persists it.
pub trait ObservationSink {
    /// Open the intent journal entry for an execution. MUST fail if an
    /// intent for `execution_id` already exists (intents are written
    /// once, before start).
    fn write_intent(&mut self, intent: &IntentRecord) -> Result<(), PortError>;

    /// Record the strategy the router selected for an intented
    /// execution. Set-once: re-selecting a different strategy MUST
    /// fail; repeating the same selection is a no-op.
    fn set_intent_selection(
        &mut self,
        execution_id: &str,
        strategy_id: &str,
    ) -> Result<(), PortError>;

    /// Write the terminal observation for an execution, as canonical
    /// JSON (the §1.1 record, gate seal included when sealed). MUST
    /// fail if no intent exists for the record's execution, and if a
    /// *different* observation was already recorded for it (identical
    /// re-writes are idempotent).
    fn write_observation(&mut self, record_json: &str) -> Result<(), PortError>;
}
