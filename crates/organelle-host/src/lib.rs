//! org-002 — parkwreck-organelle-host rebuild.
//!
//! The host is the membrane: it loads manifests, routes calls to organelles
//! (the proteins), and enforces fail-closed semantics on every path.
//!
//! Also implements, as host behaviors with their own test suites:
//! - org-008 fail-closed behavior suite (see `tests/fail_closed.rs`)
//! - org-009 profile activation (+ rollback, receipted)
//! - org-010 content-addressed, hash-chained receipts (offline verifiable)
//! - org-011 authority boundary enforcement (organelle -> organelle calls)
//! - org-012 hot-swap organelle versions (pin / latest / split, rollback)
//! - lifecycle: suspend / checkpoint / kill with receipted checkpoints.
//!
//! Design rules:
//! - Every `call` emits exactly one receipt, including denials and rejections.
//!   There is no silent pass. Lifecycle actions are receipted too: suspend
//!   emits a Suspend receipt plus a Checkpoint receipt carrying the sha256 of
//!   the checkpoint bytes; kill is suspend-first and emits a Kill receipt as
//!   the organelle's final receipt. There is no silent kill.
//! - The dispatch lock is never held across `handle()` — or across the
//!   lifecycle hooks `suspend()` / `kill()`: an organelle calling back into
//!   the host cannot deadlock it.
//! - `Host` is `Send + Sync` behind interior mutability so all four transport
//!   surfaces can share one `Arc<Host>`.

use organelle_manifest::painprev;
use organelle_manifest::{
    canonical_json_checked, canonical_total_value, hash_value_checked, hash_value_total,
    sha256_hex, utc_now_iso, validate_annotations, validate_manifest_json, ContractAnnotations,
    ExecutionModel, ManifestAnnotations, ManifestError, MutationClass, OrganelleManifest,
    ToolIdentity, ToolIdentityPin, Transport, Valence,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, RwLock,
};

mod authority;
pub use authority::{
    FileReplayStore, GrantAuthority, GrantError, GrantErrorKind, MemoryReplayStore, ReplayStore,
    VerifiedGrant,
};
mod policy;
pub use policy::{EgressPolicy, HostPattern};
mod receipt_log;
pub use receipt_log::{
    quarantine_path, EffectStateLog, HostEffectState, ReceiptAnchor, RecoveryOutcome,
};

// ---------------------------------------------------------------------------
// Organelle trait (the protein side of the membrane)
// ---------------------------------------------------------------------------

/// Error returned by an organelle's `handle`.
#[derive(Debug, Clone)]
pub struct OrganelleError {
    pub code: &'static str,
    pub message: String,
}

impl OrganelleError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        OrganelleError {
            code,
            message: message.into(),
        }
    }
    pub fn failed(message: impl Into<String>) -> Self {
        Self::new("failed", message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("not_found", message)
    }
    pub fn denied(message: impl Into<String>) -> Self {
        Self::new("denied", message)
    }
}

impl std::fmt::Display for OrganelleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

/// Who is calling, and with what authority.
#[derive(Debug, Clone)]
pub struct CallContext {
    pub caller: String,
    pub capabilities: Vec<String>,
    pub trace_id: String,
    /// §7 AM-06: the execution model of the *calling* surface — how
    /// this caller drives the calls it makes. `new` defaults to
    /// `Sync`: every estate surface today dispatches synchronously,
    /// so an op whose annotations declare an Async or Streaming
    /// execution model is refused at `authorize` (composition
    /// mismatch named, pre-execution) instead of being silently
    /// driven with the wrong model. A surface that genuinely drives
    /// async/streaming calls declares it via
    /// [`CallContext::with_execution_model`].
    pub execution_model: ExecutionModel,
    /// §7 AM-06: for a `Streaming` caller, whether it declares a
    /// consumer for streamed results. A streaming callee composed
    /// under a streaming caller with no declared consumer is refused
    /// (the stream would have nowhere to go).
    pub stream_consumer: bool,
}

impl CallContext {
    pub fn new(caller: impl Into<String>, capabilities: Vec<String>) -> Self {
        static CTR: AtomicU64 = AtomicU64::new(1);
        let n = CTR.fetch_add(1, Ordering::SeqCst);
        CallContext {
            caller: caller.into(),
            capabilities,
            trace_id: format!("t{n:016x}"),
            execution_model: ExecutionModel::Sync,
            stream_consumer: false,
        }
    }

    /// §7 AM-06: declare the calling surface's execution model (and,
    /// for a streaming caller, whether it consumes streamed results).
    /// Composition with each callee's declared model is checked at
    /// `authorize` by `painprev::check_execution_model`.
    pub fn with_execution_model(mut self, model: ExecutionModel, stream_consumer: bool) -> Self {
        self.execution_model = model;
        self.stream_consumer = stream_consumer;
        self
    }

    pub fn has(&self, cap: &str) -> bool {
        self.capabilities.iter().any(|c| c == cap)
    }
}

/// What an organelle may ask of the host. Deliberately narrow: the outward
/// calls are (1) to another organelle, authority-checked (org-011), and
/// (2) P1 lane 3 side-effect policy approvals — a filesystem write path or
/// an outbound network egress. Organelles never decide these for
/// themselves; the host answers from the deployment's declared policy.
/// This is the membrane's outbound channel.
///
/// `caller_trace` is the trace id of the invocation that is currently
/// executing the caller: the host re-resolves the caller's *routed*
/// implementation version from it (P1: the same routing policy that
/// executed the caller, so the boundary check consults the caller's real
/// version, not blindly the latest).
pub trait HostRef: Send + Sync {
    fn call_organelle(
        &self,
        caller_codon: &str,
        caller_trace: &str,
        codon: &str,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError>;

    /// Ask the host to approve a filesystem write path. Returns the
    /// canonical absolute path the organelle MUST write to — never re-derive
    /// a path from the raw input after approval, which would reopen the
    /// check/use gap. Denied when no write roots are configured (default
    /// deny) or the resolved path escapes every approved root (`..` and
    /// symlink escapes included).
    fn approve_write_path(&self, raw: &str) -> Result<PathBuf, OrganelleError>;

    /// Caller-scoped variant of [`HostRef::approve_write_path`]
    /// (Sun Eater P9 / DR-3 Option A: per-operator write roots). The
    /// caller identity comes from the host-bound `CallContext`, never
    /// from organelle input. Default: hosts that keep no per-caller
    /// roots answer exactly as the unscoped membrane — the caller's
    /// identity neither widens nor narrows the shared policy.
    fn approve_write_path_for(&self, _caller: &str, raw: &str) -> Result<PathBuf, OrganelleError> {
        self.approve_write_path(raw)
    }

    /// Ask the host whether egress to `url` is allowed under the
    /// deployment's outbound network policy. Default-deny: an empty
    /// allowlist denies everything. The denial names only the URL's host,
    /// never the full URL (query strings may carry secrets).
    fn approve_egress(&self, url: &str) -> Result<(), OrganelleError>;

    /// Record the typed-layer outcome for the invocation running under
    /// `trace_id` (GO-50 Phase 1, family F3). Called by a typed
    /// organelle's erased adapter after successful typed execution;
    /// `typed` is `{"truth": ..., "provenance": ...}` with claim truth
    /// and payload provenance as separate fields. The host attaches it
    /// to the invocation receipt. Default: no-op, so existing `HostRef`
    /// implementations (test fakes, other hosts) keep compiling; the
    /// real host stores it for `invoke_resolved` to consume.
    fn record_typed_outcome(&self, _trace_id: &str, _typed: Value) {}
}

/// The organelle contract, mirroring `ToolOrganelle::handle`.
///
/// Lifecycle hooks are optional: both have default impls, so existing
/// organelles keep compiling untouched. Stateful organelles override
/// `suspend()` to serialize their state into the checkpoint bytes; the
/// default is an ephemeral (empty) checkpoint.
pub trait Organelle: Send + Sync {
    fn manifest(&self) -> OrganelleManifest;
    fn handle(
        &self,
        ctx: &CallContext,
        host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError>;

    /// Quiesce and capture state. The host records the checkpoint bytes'
    /// hash on a Checkpoint receipt. Default: ephemeral, nothing to save.
    fn suspend(&self) -> Checkpoint {
        Checkpoint {
            codon: self.manifest().codon,
            ts: utc_now_iso(),
            bytes: Vec::new(),
            ephemeral: true,
        }
    }

    /// Release resources after suspend. Called by `Host::kill` between
    /// the suspend/checkpoint receipts and the final Kill receipt.
    /// Default: no-op.
    fn kill(&self) {}
}

/// Serializable checkpoint captured by `Organelle::suspend`. `ephemeral`
/// checkpoints carry no bytes; stateful organelles fill `bytes` with their
/// serialized state (the host receipt holds the sha256 of `bytes`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    pub codon: String,
    pub ts: String,
    pub bytes: Vec<u8>,
    pub ephemeral: bool,
}

// ---------------------------------------------------------------------------
// Invocation binding (P1: identity + version + authority, bound once)
// ---------------------------------------------------------------------------

/// The (caller identity, organelle id, implementation version, granted
/// capabilities, arrival transport) tuple bound to one invocation.
///
/// Established exactly once per invocation — at resolution time, before
/// any authorization decision and before execution — and immutable
/// afterwards: it is moved by value through the authorize -> execute ->
/// receipt phases, never re-derived. The authorization decision and the
/// execution below both consume THIS binding, so a version skew (authorize
/// one implementation, execute another) is structurally impossible.
/// Any failure to establish the binding is a fail-closed denial.
#[derive(Debug, Clone)]
pub struct InvocationBinding {
    pub caller: String,
    pub codon: String,
    pub op: String,
    /// Implementation version, resolved exactly once from the routing
    /// policy. Both the capability check and `handle()` use this version's
    /// manifest and implementation.
    pub version: String,
    /// The capabilities this invocation is authorized with: from the
    /// verified grant (external surfaces), the caller's own context
    /// (native surface), the calling organelle's manifest (membrane) — or,
    /// for a nested call under a live grant (P1 lane 3), the intersection
    /// of the manifest grants and the grant's capability domain, so the
    /// grant cannot be escalated through the nested call.
    pub granted_capabilities: Vec<String>,
    /// Transport the invocation arrived over. `None` = internal membrane
    /// action (organelle->organelle, lifecycle, control-plane), which is
    /// not a surface arrival and skips transport restriction.
    pub transport: Option<Transport>,
}

impl InvocationBinding {
    /// Binding for control-plane / lifecycle receipts: not an organelle
    /// invocation, so no capabilities and no arrival transport.
    fn synthetic(caller: &str, codon: &str, op: &str, version: &str) -> Self {
        InvocationBinding {
            caller: caller.to_string(),
            codon: codon.to_string(),
            op: op.to_string(),
            version: version.to_string(),
            granted_capabilities: Vec::new(),
            transport: None,
        }
    }
}

/// One codon resolution, captured once per invocation: the manifest, the
/// implementation, and the binding. The lock is never held across
/// `handle()`; the `Arc` keeps the exact resolved implementation alive
/// for execution even if the registry changes underneath.
struct ResolvedCall {
    binding: InvocationBinding,
    manifest: OrganelleManifest,
    organelle: Arc<dyn Organelle>,
    /// §7 pain-prevention annotations resolved for this call's op at
    /// authorization time (same single resolution as the manifest —
    /// post-call guards in `invoke_resolved` consume exactly this
    /// snapshot, never a re-lookup).
    annotations: Option<ContractAnnotations>,
}

// ---------------------------------------------------------------------------
// Receipts (org-010)
// ---------------------------------------------------------------------------

/// Terminal verdict of one call. `Ok` only when the organelle ran and
/// returned output; everything else is an explicit, receipted refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallVerdict {
    Ok,
    Denied,
    Rejected,
    Failed,
}

/// Kind of receipt. Invocations dominate; control-plane actions are receipted
/// too so the chain is a complete audit trail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptKind {
    Invocation,
    ProfileActivate,
    ProfileRollback,
    RouteChange,
    RouteRollback,
    Registration,
    Suspend,
    Checkpoint,
    Kill,
}

/// One content-addressed, hash-chained receipt per host action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    /// sha256 hex over the canonical JSON of every other field.
    pub id: String,
    pub ts: String,
    pub seq: u64,
    pub kind: ReceiptKind,
    pub codon: String,
    pub op: String,
    pub manifest_version: String,
    pub caller: String,
    /// Granted capabilities bound to this invocation, established
    /// pre-execution from the invocation binding (P1). Covered by the
    /// receipt id hash; empty for control-plane receipts.
    pub granted_capabilities: Vec<String>,
    /// Transport the invocation arrived over (P1). `None` for internal
    /// membrane actions (organelle->organelle calls, lifecycle,
    /// control-plane). Covered by the receipt id hash.
    pub transport: Option<Transport>,
    pub input_hash: String,
    /// sha256 of canonical output, or `denied:<reason>` / `rejected:<reason>`
    /// / `failed:<code>` for non-Ok verdicts (still content-addressed).
    pub output_hash: String,
    pub verdict: CallVerdict,
    pub valence: Valence,
    /// Typed-layer outcome (GO-50 Phase 1, family F3):
    /// `{"truth": ..., "provenance": ...}` as recorded by a typed
    /// organelle's erased adapter via `HostRef::record_typed_outcome`.
    /// `None` for untyped invocations and all pre-F3 receipts. Claim
    /// truth and payload provenance are separate fields inside this
    /// value, never collapsed into one valence. Covered by the receipt
    /// id hash when present (see `body_json`: absent when `None`, so
    /// pre-F3 receipt ids recompute exactly).
    #[serde(default)]
    pub typed_outcome: Option<Value>,
    /// Previous receipt id, or "GENESIS".
    pub prev: String,
    pub note: Option<String>,
}

impl Receipt {
    fn body_json(&self) -> Value {
        let mut body = serde_json::json!({
            "ts": self.ts, "seq": self.seq, "kind": self.kind,
            "codon": self.codon, "op": self.op,
            "manifest_version": self.manifest_version,
            "caller": self.caller,
            "granted_capabilities": self.granted_capabilities,
            "transport": self.transport,
            "input_hash": self.input_hash,
            "output_hash": self.output_hash, "verdict": self.verdict,
            "valence": self.valence, "prev": self.prev,
            "note": self.note,
        });
        // The typed outcome is hashed only when present: pre-F3
        // receipts (`None`) keep their exact original body, so old
        // chains still verify after this field lands.
        if let Some(t) = &self.typed_outcome {
            body["typed_outcome"] = t.clone();
        }
        body
    }

    /// Recompute the content-addressed id from the canonical body.
    /// Public so an offline verifier consumer (e2e-consumer `verify`)
    /// can check a durable ORL1 record without trusting the host
    /// process (spec F5/row 229). Golden-vector pinned downstream.
    pub fn compute_id(&self) -> String {
        // Body fields are strings/ints by construction; the one
        // arbitrary field (typed_outcome) is total-encoded at
        // attach time (wave6), so new receipts are in-domain.
        // Legacy receipts carrying a raw float typed_outcome still
        // recompute here for old-chain verification only.
        sha256_hex(
            canonical_json_checked(&self.body_json())
                .unwrap_or_else(|_| organelle_manifest::canonical_json(&self.body_json()))
                .as_bytes(),
        )
    }
}

/// A cross-boundary denial that is logged separately for audit (org-011).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoundaryDenial {
    pub ts: String,
    pub caller_codon: String,
    pub target_codon: String,
    pub op: String,
    pub reason: String,
    pub receipt_id: String,
}

// ---------------------------------------------------------------------------
// Call errors (fail-closed results)
// ---------------------------------------------------------------------------

/// What the caller gets when the host refuses or the organelle fails.
/// Always carries the receipt id — refusal without a receipt is a bug.
#[derive(Debug, Clone)]
pub struct CallError {
    pub verdict: CallVerdict,
    pub reason: String,
    pub receipt_id: String,
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:?}: {} (receipt {})",
            self.verdict, self.reason, self.receipt_id
        )
    }
}

impl std::error::Error for CallError {}

/// Successful invocation result: the organelle's output AND the exact
/// receipt id emitted for THIS invocation.
///
/// P1 (invocation-specific receipts): the id is produced by the receipt
/// emission at invocation time and travels out with the result, so
/// callers (surfaces, integrators) never do a global "latest receipt"
/// read to answer "which receipt was my invocation's". Under concurrency
/// a global read can return another invocation's receipt; this id is
/// bound to exactly the receipt this invocation's emission created.
#[derive(Debug, Clone)]
pub struct CallOk {
    pub output: Value,
    pub receipt_id: String,
}

/// The output payload is the primary value of a successful call: deref to
/// it so callers can use the `serde_json::Value` surface (`get`, `as_array`,
/// indexing, …) directly on a `CallOk` without dropping the receipt id
/// binding. Field access (`.output`, `.receipt_id`) is unaffected.
impl std::ops::Deref for CallOk {
    type Target = Value;

    fn deref(&self) -> &Value {
        &self.output
    }
}

// ---------------------------------------------------------------------------
// Routing (org-012 hot-swap)
// ---------------------------------------------------------------------------

/// How traffic to one codon is split across registered versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoutePolicy {
    /// All traffic to this implementation version.
    Pinned(String),
    /// All traffic to the highest semver registered.
    Latest,
    /// `v2_percent`% of traces to the latest version, rest to the previous.
    /// Deterministic per trace_id.
    Split { v2_percent: u8 },
}

fn semver_key(v: &str) -> (u64, u64, u64) {
    let mut it = v.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    )
}

// ---------------------------------------------------------------------------
// Host
// ---------------------------------------------------------------------------

struct VersionedEntry {
    manifest: OrganelleManifest,
    organelle: Arc<dyn Organelle>,
}

struct HostInner {
    /// Operator-held tool identity pins (C6), keyed by lowercased
    /// fully qualified name (`name@version`). A manifest whose
    /// identity is pinned registers only if its derived digest
    /// matches the pin — fail-closed at the registration boundary,
    /// before any invocation can route to it.
    identity_pins: HashMap<String, ToolIdentityPin>,
    organelles: HashMap<String, Vec<VersionedEntry>>,
    /// Order-up index -> codon. Only non-zero manifest indices are
    /// entered; uniqueness is enforced in `register`, so dispatch
    /// by number resolves to exactly one codon or fails closed.
    indices: HashMap<u16, String>,
    routes: HashMap<String, RoutePolicy>,
    route_history: HashMap<String, Vec<RoutePolicy>>,
    profiles: HashMap<String, Vec<String>>,
    active_profile: Option<String>,
    profile_history: Vec<Option<String>>,
    receipts: Vec<Receipt>,
    boundary_denials: Vec<BoundaryDenial>,
    receipt_seq: u64,
    /// Durable receipt log (P2). `None` = persistence not enabled: the
    /// chain is process-integrity only and dies with the process. When
    /// `Some`, every emission is appended + fsync'd BEFORE the receipt id
    /// is returned, so a returned id is always durable against process
    /// crash (machine-crash safety is modulo the OS honoring fsync).
    receipt_log: Option<receipt_log::ReceiptLog>,
    /// Durable effect-state log (M40-E2). `None` = reserve/confirm not
    /// enabled: receipts remain post-effect only and a crash inside
    /// `handle()` leaves no UNKNOWN marker. When `Some`, every
    /// authorized invocation reserves intent (fsync'd) BEFORE the
    /// handler runs and confirms against its receipt id after.
    effect_log: Option<receipt_log::EffectStateLog>,
    /// Monotonic per-process invocation counter for effect keys;
    /// combined with codon/op/trace it makes each reservation unique
    /// even when trace ids are reused.
    effect_seq: u64,
    /// Patch 0009 (lane5 PROVEN #1): random per-Host boot nonce in
    /// every effect key. Trace counter and effect_seq both restart
    /// at fixed values, so without this the first same codon/op
    /// call after a restart regenerated the identical key —
    /// spurious already-PROVEN refusal, or UNKNOWN conflation
    /// under allow-unreconciled.
    boot_id: String,
    /// Sole issuer/verifier of capability grants (P0: unforgeable authority).
    authority: authority::GrantAuthority,
    /// Approved filesystem write roots, canonicalized at set time.
    /// Empty = deny all writes (P1 lane 3, default deny).
    write_roots: Vec<PathBuf>,
    /// Per-caller (per-operator) write roots, canonicalized at set time
    /// (Sun Eater P9 / DR-3 Option A). A caller present here is confined
    /// to exactly its own roots; a caller absent here falls back to the
    /// shared `write_roots` but is denied any path inside another
    /// caller's roots. Empty map = legacy shared-root behaviour.
    caller_write_roots: HashMap<String, Vec<PathBuf>>,
    /// Outbound network policy. Default: deny all (P1 lane 3).
    egress: EgressPolicy,
    /// Live grant-confined invocations: trace_id -> the grant's capability
    /// domain. A nested (organelle->organelle) call under one of these
    /// traces may exercise at most the intersection of the calling
    /// organelle's manifest grants and this domain — a grant for capability
    /// X cannot be escalated to capability Y through a nested call (P1
    /// lane 3). A leaked entry (panic in a handler — F6-H4-adjacent,
    /// deferred) can only narrow a later call under a reused trace id,
    /// never widen it: the domain is consulted as an intersection, so
    /// a stale entry over-restricts, it cannot authorize.
    grant_domains: HashMap<String, Vec<String>>,
    /// Typed-outcome stash (GO-50 Phase 1, family F3): trace_id ->
    /// `{"truth": ..., "provenance": ...}` recorded by a typed
    /// organelle's erased adapter during `handle()`; consumed by
    /// `invoke_resolved` when it emits the invocation receipt. Entries
    /// are taken (removed) on every path out of `invoke_resolved`,
    /// including a handler panic — a `TypedOutcomeGuard` removes the
    /// entry on unwind (F6-H4). Without the guard, a panic after
    /// recording leaked the entry, and trace ids ARE reusable on the
    /// native path (the dispatcher honors caller-supplied trace ids),
    /// so a later call could pick up another invocation's truth and
    /// provenance.
    typed_outcomes: HashMap<String, Value>,
    /// §7 pain-prevention annotation sets (C3 sidecar, extended by
    /// the AM lane): each is bound to a registered manifest by its
    /// C6 identity pin and validated at registration
    /// (`register_annotations`). Dispatch consults the set bound to
    /// the *resolved* manifest — the same single resolution execution
    /// consumes — for the AM-02 availability preflight and the
    /// AM-04/AM-07/AM-11 post-call guards.
    annotations: Vec<ManifestAnnotations>,
    /// §7 AM-03: version-pinned API surface registry, populated by
    /// `register` from each registered manifest's real contract op
    /// set (codon@version → op names — the provider's actual
    /// surface, mechanically derived, never hand-listed). Consulted
    /// at dispatch when the codon's route is `RoutePolicy::Pinned`
    /// (a call to a symbol the pinned version removed is refused
    /// pre-execution, naming symbol and version) and by composers
    /// via `Host::check_surface_pin` before execution.
    surfaces: painprev::SurfaceRegistry,
    /// §7 AM-10: (codon, version) pairs whose backing store is still
    /// fresh — registered with this host and no successful
    /// Write-classified call since. An op whose annotations declare
    /// a state contract with `read_before_write = reject` may not
    /// read a fresh store; the first successful write clears the
    /// pair. Freshness is per registered version: a newly registered
    /// version starts fresh (its store is the new instance's).
    state_fresh: HashSet<(String, String)>,
    /// F6: canonical paths of host-owned audit infrastructure
    /// (receipt log, effect log, durable replay store + quarantine
    /// sidecars). Organelle writes resolving to these are denied in
    /// `approve_write_path*` even under an approved root with a
    /// legitimate grant: a `ledger.write` holder must not append
    /// into the audit logs it is audited by.
    protected_paths: Vec<PathBuf>,
    /// F2: durable replay store attached (startup-only, once).
    durable_replay: bool,
}

/// F6-H4: removes the typed-outcome stash entry for one trace id
/// when dropped — including on unwind. Created in `invoke_resolved`
/// before `handle()` runs; on the normal path the explicit remove
/// below takes the entry first and the guard's drop is a no-op. The
/// drop never unwraps the lock: a poisoned lock must not turn a
/// panic into an abort.
struct TypedOutcomeGuard<'a> {
    host: &'a Host,
    trace_id: String,
}

impl Drop for TypedOutcomeGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.host.inner.write() {
            inner.typed_outcomes.remove(&self.trace_id);
        }
    }
}

/// parkwreck-organelle-host. Share via `Arc<Host>`; all methods take `&self`.
pub struct Host {
    inner: RwLock<HostInner>,
}

/// Random boot nonce (patch 0009): 8 bytes from /dev/urandom, hex.
/// Entropy failure must not silently degrade to a predictable key:
/// fall back to pid + nanosecond clock + a process counter, which
/// still differs across restarts in practice, and never to a
/// constant.
fn boot_nonce() -> String {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_ok()
    {
        return buf.iter().map(|b| format!("{b:02x}")).collect();
    }
    static CTR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = CTR.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("fb{:08x}{:016x}{:04x}", std::process::id(), nanos, n)
}

impl Host {
    fn with_authority(authority: authority::GrantAuthority) -> Arc<Self> {
        Arc::new(Host {
            inner: RwLock::new(HostInner {
                identity_pins: HashMap::new(),
                organelles: HashMap::new(),
                indices: HashMap::new(),
                routes: HashMap::new(),
                route_history: HashMap::new(),
                profiles: HashMap::new(),
                active_profile: None,
                profile_history: Vec::new(),
                receipts: Vec::new(),
                boundary_denials: Vec::new(),
                receipt_seq: 0,
                receipt_log: None,
                effect_log: None,
                effect_seq: 0,
                boot_id: boot_nonce(),
                authority,
                write_roots: Vec::new(),
                caller_write_roots: HashMap::new(),
                egress: EgressPolicy::deny_all(),
                grant_domains: HashMap::new(),
                typed_outcomes: HashMap::new(),
                annotations: Vec::new(),
                surfaces: painprev::SurfaceRegistry::new(),
                state_fresh: HashSet::new(),
                protected_paths: Vec::new(),
                durable_replay: false,
            }),
        })
    }

    pub fn new() -> Arc<Self> {
        Self::with_authority(authority::GrantAuthority::new())
    }

    /// Build a host with an operator-provided grant key. Grants minted under
    /// a stable key verify across restarts; the operator owns the key's
    /// secrecy, distribution, and rotation (secret-freeze: this host never
    /// logs or exposes it).
    pub fn with_grant_key(key: [u8; 32]) -> Arc<Self> {
        Self::with_authority(authority::GrantAuthority::with_key(key))
    }

    // -- receipts --------------------------------------------------------

    fn emit_receipt(&self, mut r: Receipt) -> String {
        let mut inner = self.inner.write().unwrap();
        inner.receipt_seq += 1;
        r.seq = inner.receipt_seq;
        r.prev = inner
            .receipts
            .last()
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "GENESIS".to_string());
        r.id = r.compute_id();
        // P2 durability: the record is appended AND fsync'd BEFORE the id
        // is returned or the receipt enters the in-memory chain. A caller
        // holding a receipt id therefore holds a durable record (process-
        // crash safe; machine-crash modulo the OS honoring fsync).
        //
        // Fail-closed: if the log cannot be written, the audit trail is
        // broken and the host must not keep serving. Panicking while the
        // dispatch write-guard is held poisons the RwLock, so every later
        // operation on this host fails instead of serving receipts that
        // are not durable. Loud death beats silent audit loss.
        if let Some(log) = inner.receipt_log.as_mut() {
            if let Err(e) = log.append(&r) {
                panic!(
                    "receipt log append failed ({e}): refusing to serve without a durable audit trail"
                );
            }
        }
        let id = r.id.clone();
        inner.receipts.push(r);
        id
    }

    /// Group-commit emission (row 4): emit a batch of receipt shells
    /// as one durable group via `ReceiptLog::append_batch` — frames
    /// stream unsynced, ONE `sync_all` commits the group, and ids
    /// are returned (acknowledged) ONLY after that covering sync,
    /// so an acked batch id is exactly as durable as an
    /// `emit_receipt` id. `seq`/`prev`/`id` are assigned here, in
    /// batch order, overwriting whatever the shells carry — the
    /// chain is host-owned, callers supply content only.
    ///
    /// Denial/failure semantics:
    /// - Empty batch: `Err`, nothing written, host unharmed (an ack
    ///   covering nothing would be a vacuous truth).
    /// - No receipt log attached: ids are process-integrity only,
    ///   identical to `emit_receipt` without persistence.
    /// - Log append/sync failure: NO ids are acked and the host
    ///   panics while holding the write lock, poisoning itself —
    ///   the same fail-closed posture as `emit_receipt`, because
    ///   frames before the failing record may already be in the
    ///   file unacked; continuing would reuse their seq/prev and
    ///   fork the chain. Restart and reconcile against recovery
    ///   (complete unacked frames may be present; they were never
    ///   acknowledged).
    pub fn emit_receipts_batch(&self, mut shells: Vec<Receipt>) -> Result<Vec<String>, String> {
        if shells.is_empty() {
            return Err("emit_receipts_batch: empty batch — nothing to acknowledge".to_string());
        }
        let mut inner = self.inner.write().unwrap();
        let mut prev = inner
            .receipts
            .last()
            .map(|p| p.id.clone())
            .unwrap_or_else(|| "GENESIS".to_string());
        for r in &mut shells {
            inner.receipt_seq += 1;
            r.seq = inner.receipt_seq;
            r.prev = prev;
            r.id = r.compute_id();
            prev = r.id.clone();
        }
        if let Some(log) = inner.receipt_log.as_mut() {
            match log.append_batch(&shells) {
                Ok(ack) => {
                    // Ack only what the covering sync made durable:
                    // the ack must cover exactly this batch, head
                    // included, or the audit trail is lying.
                    if ack.count != shells.len()
                        || ack.head_id != shells.last().unwrap().id
                    {
                        panic!(
                            "receipt log batch ack mismatch (count {} vs {}, head {}): refusing to serve without a durable audit trail",
                            ack.count,
                            shells.len(),
                            ack.head_id
                        );
                    }
                }
                Err(e) => panic!(
                    "receipt log batch append failed ({e}): no batch ids acknowledged; refusing to serve without a durable audit trail"
                ),
            }
        }
        let ids: Vec<String> = shells.iter().map(|r| r.id.clone()).collect();
        inner.receipts.extend(shells);
        Ok(ids)
    }

    /// Build a receipt shell from the invocation binding established
    /// pre-execution (P1): the receipt carries the bound tuple, it never
    /// re-derives identity, version, or capabilities.
    fn receipt_shell(
        kind: ReceiptKind,
        binding: &InvocationBinding,
        input: &Value,
        output_hash: String,
        verdict: CallVerdict,
        valence: Valence,
        note: Option<String>,
    ) -> Receipt {
        Receipt {
            id: String::new(),
            ts: utc_now_iso(),
            seq: 0,
            kind,
            codon: binding.codon.clone(),
            op: binding.op.clone(),
            manifest_version: binding.version.clone(),
            caller: binding.caller.clone(),
            granted_capabilities: binding.granted_capabilities.clone(),
            transport: binding.transport,
            input_hash: hash_value_total(input),
            output_hash,
            verdict,
            valence,
            typed_outcome: None,
            prev: String::new(),
            note,
        }
    }

    /// All receipts, oldest first.
    pub fn receipts(&self) -> Vec<Receipt> {
        self.inner.read().unwrap().receipts.clone()
    }

    /// Codons with at least one registered version, sorted. The
    /// composition layer's codon-set equality test compares this
    /// against the declared profile set so registration drift between
    /// surfaces is a test failure, not a deployment surprise.
    pub fn registered_codons(&self) -> Vec<String> {
        let inner = self.inner.read().unwrap();
        let mut codons: Vec<String> = inner.organelles.keys().cloned().collect();
        codons.sort();
        codons
    }

    /// Read only the latest receipt without cloning the entire history.
    pub fn last_receipt(&self) -> Option<Receipt> {
        self.inner.read().unwrap().receipts.last().cloned()
    }

    /// The receipt with this id, if the host has emitted it. The typed
    /// dispatcher (GO-50 F3) uses this to read a typed outcome back
    /// from its invocation's receipt without cloning the whole chain.
    pub fn receipt_by_id(&self, id: &str) -> Option<Receipt> {
        self.inner
            .read()
            .unwrap()
            .receipts
            .iter()
            .find(|r| r.id == id)
            .cloned()
    }

    /// Verify the receipt chain offline: every id recomputes, every `prev`
    /// links, seq is strictly increasing. Returns number of receipts verified.
    pub fn verify_chain(&self) -> Result<usize, String> {
        let inner = self.inner.read().unwrap();
        let mut prev = "GENESIS".to_string();
        for (i, r) in inner.receipts.iter().enumerate() {
            if r.compute_id() != r.id {
                return Err(format!(
                    "receipt {i} (seq {}): id does not recompute",
                    r.seq
                ));
            }
            if r.prev != prev {
                return Err(format!("receipt {i} (seq {}): chain break", r.seq));
            }
            if i > 0 && r.seq <= inner.receipts[i - 1].seq {
                return Err(format!("receipt {i}: seq not increasing"));
            }
            prev = r.id.clone();
        }
        Ok(inner.receipts.len())
    }

    pub fn boundary_denials(&self) -> Vec<BoundaryDenial> {
        self.inner.read().unwrap().boundary_denials.clone()
    }

    // -- receipt persistence + recovery (P2) --------------------------------

    /// Attach the durable receipt log at `raw` (a file path) and run
    /// recovery. The path MUST resolve under an approved write root —
    /// the P1 write-root policy is reused here, so with no roots
    /// configured (default deny) or a path escaping every root this
    /// fails closed and nothing is attached.
    ///
    /// Recovery outcomes:
    /// - log empty + no in-memory receipts: fresh start.
    /// - log empty + in-memory receipts: the in-memory chain is adopted
    ///   (written out, fsync'd). Call this BEFORE registering organelles
    ///   and there is nothing to adopt.
    /// - log non-empty + no in-memory receipts: the chain is rebuilt from
    ///   the log (torn crash tails truncated openly, corruption fails
    ///   closed — the log is NOT attached).
    /// - both non-empty: the chains must be identical, else fail-closed
    ///   (two writers, or a foreign log — refusing to merge).
    ///
    /// Returns what recovery found. After this returns `Ok`, every
    /// emission is fsync'd before its id is returned.
    pub fn enable_receipt_log(&self, raw: &str) -> Result<RecoveryOutcome, String> {
        // Patch 0009 (lane5 PROVEN #4): check BEFORE open, under the
        // write lock held across check+resolve+open+attach. A refused
        // second attach must not create/truncate/repair any file, and
        // two racing attaches cannot both pass the check. Startup-only
        // path; blocking emissions briefly is the honest trade.
        let mut inner = self.inner.write().unwrap();
        if inner.receipt_log.is_some() {
            return Err("receipt log already enabled".to_string());
        }
        let path = policy::resolve_write_path(&inner.write_roots, raw)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("receipt log: cannot create parent dir: {e}"))?;
        }
        let (mut log, recovery) = receipt_log::ReceiptLog::open(&path)?;
        {
            match (&recovery.receipts[..], &inner.receipts[..]) {
                ([], []) => {
                    inner.receipt_log = Some(log);
                }
                ([], mem) => {
                    for r in mem {
                        log.append(r)
                            .map_err(|e| format!("receipt log adopt in-memory chain: {e}"))?;
                    }
                    inner.receipt_log = Some(log);
                }
                (disk, []) => {
                    inner.receipt_seq = disk.iter().map(|r| r.seq).max().unwrap_or(0);
                    inner.receipts = disk.to_vec();
                    inner.receipt_log = Some(log);
                }
                (disk, mem) => {
                    let same = disk.len() == mem.len()
                        && disk.iter().zip(mem.iter()).all(|(a, b)| a.id == b.id);
                    if !same {
                        return Err("receipt log chain does not match in-memory chain \
                             (two writers sharing one log, or a foreign log): \
                             refusing to attach"
                            .to_string());
                    }
                    inner.receipt_seq = disk.iter().map(|r| r.seq).max().unwrap_or(0);
                    inner.receipt_log = Some(log);
                }
            }
        }
        Self::protect_path(&mut inner, &path);
        Ok(recovery.outcome)
    }

    /// Test hook: break the attached receipt log so the next emission's
    /// append fails. The host must then refuse to serve (fail-closed)
    /// instead of handing out receipt ids that are not durable.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn __test_break_receipt_log(&self) {
        if let Some(log) = self.inner.write().unwrap().receipt_log.as_mut() {
            log.__test_break();
        }
    }

    /// Canonical path of the attached receipt log, if persistence is on.
    pub fn receipt_log_path(&self) -> Option<PathBuf> {
        self.inner
            .read()
            .unwrap()
            .receipt_log
            .as_ref()
            .map(|l| l.path.clone())
    }

    /// Attach the durable effect-state log at `raw` (M40-E2), under an
    /// approved write root — same P1 policy as the receipt log, so it
    /// fails closed with no roots configured. Call BEFORE registering
    /// organelles / serving: from then on every authorized invocation
    /// reserves intent durably before `handle()` runs.
    ///
    /// Returns the UNKNOWN keys recovered from the log: effects that
    /// were reserved by a previous process and never confirmed (crash
    /// in handle, or confirm failure). They are the reconciliation
    /// queue; the caller decides whether serving may start with them
    /// outstanding. This method does not reconcile or re-execute them.
    /// A torn tail repaired during recovery is surfaced separately
    /// via [`Host::effect_log_recovered_torn_bytes`] (row 227), and
    /// its bytes are preserved in the quarantine sidecar.
    pub fn enable_effect_log(&self, raw: &str) -> Result<Vec<String>, String> {
        // Patch 0009: check-before-open under the write lock, as
        // enable_receipt_log. Also seed effect_seq past every
        // recovered host key (defense in depth behind the boot
        // nonce: a nonce repeat still cannot regenerate a key).
        let mut inner = self.inner.write().unwrap();
        if inner.effect_log.is_some() {
            return Err("effect log already enabled".to_string());
        }
        let path = policy::resolve_write_path(&inner.write_roots, raw)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("effect log: cannot create parent dir: {e}"))?;
        }
        let log = receipt_log::EffectStateLog::open(&path)?;
        let unknown = log.unknown_keys();
        inner.effect_seq = inner.effect_seq.max(log.max_host_seq());
        inner.effect_log = Some(log);
        Self::protect_path(&mut inner, &path);
        Ok(unknown)
    }

    /// Canonical path of the attached effect-state log, if enabled.
    pub fn effect_log_path(&self) -> Option<PathBuf> {
        self.inner
            .read()
            .unwrap()
            .effect_log
            .as_ref()
            .map(|l| l.path.clone())
    }

    /// F6: register a host-owned path as protected from organelle
    /// writes (exact canonical path + `.quarantine` sidecar).
    fn protect_path(inner: &mut HostInner, path: &Path) {
        for cand in [path.to_path_buf(), receipt_log::quarantine_path(path)] {
            if !inner.protected_paths.contains(&cand) {
                inner.protected_paths.push(cand);
            }
        }
    }

    /// F2: attach the durable single-use replay store at `raw`
    /// (under an approved write root). Startup-only, once, before
    /// serving: spent jtis then survive restart under a stable
    /// grant key. The path becomes F6-protected. Refuses a second
    /// attach rather than silently swapping stores mid-flight.
    pub fn enable_durable_replay(&self, raw: &str) -> Result<PathBuf, String> {
        let mut inner = self.inner.write().unwrap();
        if inner.durable_replay {
            return Err("durable replay store already enabled".to_string());
        }
        let path = policy::resolve_write_path(&inner.write_roots, raw)?;
        let store = authority::FileReplayStore::open(&path)
            .map_err(|e| format!("replay store open {}: {e}", path.display()))?;
        inner.authority.set_replay_store(Box::new(store));
        inner.durable_replay = true;
        Self::protect_path(&mut inner, &path);
        Ok(path)
    }

    /// Whether the durable replay store is attached (F2).
    pub fn durable_replay_enabled(&self) -> bool {
        self.inner.read().unwrap().durable_replay
    }

    /// Torn-tail bytes effect-log recovery quarantined + truncated
    /// at attach (row 227; 0 = clean or log not enabled — the
    /// latter is visible via [`Host::effect_log_path`]).
    pub fn effect_log_recovered_torn_bytes(&self) -> u64 {
        self.inner
            .read()
            .unwrap()
            .effect_log
            .as_ref()
            .map(|l| l.recovered_torn_tail_bytes())
            .unwrap_or(0)
    }

    /// UNKNOWN effect keys currently outstanding (reserved, never
    /// confirmed). Empty when the effect log is not enabled — which is
    /// itself visible via [`Host::effect_log_path`].
    pub fn unknown_effect_keys(&self) -> Vec<String> {
        self.inner
            .read()
            .unwrap()
            .effect_log
            .as_ref()
            .map(|l| l.unknown_keys())
            .unwrap_or_default()
    }

    /// Test hook: break the attached effect log so the next reserve
    /// append fails. The invocation must then be refused BEFORE the
    /// handler runs (fail-closed), never executed unreserved.
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn __test_break_effect_log(&self) {
        if let Some(log) = self.inner.write().unwrap().effect_log.as_mut() {
            log.__test_break();
        }
    }

    /// Reserve effect intent for an authorized invocation, before
    /// `handle()` runs. `Ok(None)` = effect log not enabled (legacy
    /// post-effect-only receipts). `Ok(Some(key))` = durable UNKNOWN
    /// marker fsync'd; the handler may run. `Err` = reservation could
    /// not be made durable (or the key is already PROVEN): the caller
    /// must NOT run the handler.
    ///
    /// The fsync happens under the write lock, briefly blocking other
    /// host operations — the same trade `emit_receipt` already makes.
    /// The lock is never held across `handle()`.
    fn reserve_effect(
        &self,
        binding: &InvocationBinding,
        ctx: &CallContext,
    ) -> Result<Option<String>, String> {
        let mut inner = self.inner.write().unwrap();
        if inner.effect_log.is_none() {
            return Ok(None);
        }
        inner.effect_seq += 1;
        let key = format!(
            "host:{}:{}:{}:{}:{}",
            inner.boot_id, binding.codon, binding.op, ctx.trace_id, inner.effect_seq
        );
        let reserved_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        match inner
            .effect_log
            .as_mut()
            .unwrap()
            .reserve(&key, reserved_ms)?
        {
            receipt_log::HostEffectState::Unknown { .. } => Ok(Some(key)),
            receipt_log::HostEffectState::Proven { .. } => Err(format!(
                "effect {key} already PROVEN: refusing to re-execute"
            )),
        }
    }

    /// Confirm a reserved effect against its durable receipt id.
    fn confirm_effect(&self, key: &str, receipt_id: &str) -> Result<(), String> {
        let mut inner = self.inner.write().unwrap();
        match inner.effect_log.as_mut() {
            None => Ok(()),
            Some(log) => {
                log.confirm(key, receipt_id, None)?;
                Ok(())
            }
        }
    }

    // -- external checkpoints / anchors (P2) -------------------------------

    /// Export an out-of-band checkpoint over the current chain head:
    /// `(seq, head_id, count, ts)`. Publish the result somewhere the host
    /// operator does NOT control (separate store, separate machine); the
    /// anchor is only as trustworthy as its store's independence from the
    /// host. See `verify_against_anchor` and docs/VERIFIER.md for exactly
    /// what an anchor does and does not prove.
    pub fn export_anchor(&self) -> Result<ReceiptAnchor, String> {
        let inner = self.inner.read().unwrap();
        let head = inner
            .receipts
            .last()
            .ok_or_else(|| "no receipts to anchor".to_string())?;
        Ok(ReceiptAnchor {
            format: 1,
            seq: head.seq,
            head_id: head.id.clone(),
            count: inner.receipts.len(),
            ts: utc_now_iso(),
        })
    }

    /// Export the anchor AND write it as JSON to `raw` (under an approved
    /// write root — same P1 policy as the receipt log). The write is atomic
    /// (tmp file + rename) and fsync'd. Returns the canonical path written.
    pub fn write_anchor(&self, raw: &str) -> Result<PathBuf, String> {
        let path = {
            let inner = self.inner.read().unwrap();
            policy::resolve_write_path(&inner.write_roots, raw)?
        };
        let anchor = self.export_anchor()?;
        let bytes =
            serde_json::to_vec_pretty(&anchor).map_err(|e| format!("anchor serialize: {e}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("anchor: cannot create parent dir: {e}"))?;
        }
        let tmp = path.with_extension("anchor.tmp");
        {
            use std::io::Write as _;
            let mut f = std::fs::File::create(&tmp)
                .map_err(|e| format!("anchor write {}: {e}", tmp.display()))?;
            f.write_all(&bytes)
                .map_err(|e| format!("anchor write {}: {e}", tmp.display()))?;
            f.sync_all()
                .map_err(|e| format!("anchor fsync {}: {e}", tmp.display()))?;
        }
        std::fs::rename(&tmp, &path)
            .map_err(|e| format!("anchor rename {}: {e}", path.display()))?;
        Ok(path)
    }

    /// Check the live chain against a previously exported anchor. `Ok`
    /// means the chain still contains the exact `(seq, head_id)` pair the
    /// anchor pinned. `Err` means the chain was truncated/rewound below the
    /// anchor, rewritten at the anchor point, or the anchor is from the
    /// future (not present yet).
    ///
    /// Honest bound: this detects rewinds/rewrites of everything AT OR
    /// BEFORE the anchor. It does NOT detect tail truncation AFTER the
    /// anchor, forks that share the anchored prefix, or anything about
    /// receipts newer than the anchor. Anchors must be exported often and
    /// stored out of the operator's reach to mean anything.
    pub fn verify_against_anchor(&self, anchor: &ReceiptAnchor) -> Result<(), String> {
        let inner = self.inner.read().unwrap();
        let r = inner.receipts.iter().find(|r| r.seq == anchor.seq);
        match r {
            None => Err(format!(
                "anchor seq {} not present (chain head at seq {}): \
                 chain was truncated/rewound below the anchor, or the anchor \
                 is from the future",
                anchor.seq, inner.receipt_seq
            )),
            Some(r) if r.id != anchor.head_id => Err(format!(
                "anchor mismatch at seq {}: anchor pins {}, chain has {}: \
                 chain was rewritten at or before the anchor",
                anchor.seq, anchor.head_id, r.id
            )),
            Some(_) => Ok(()),
        }
    }

    // -- registration ----------------------------------------------------

    /// Pin a tool identity (C6): the operator states the expected
    /// manifest digest for one fully qualified name (`name@version`).
    /// Registration of that identity then fails closed on any
    /// content change. Pins are operator-side state; a manifest can
    /// never pin itself.
    pub fn pin_tool_identity(&self, pin: ToolIdentityPin) {
        let key = pin.fqn.to_lowercase();
        self.inner.write().unwrap().identity_pins.insert(key, pin);
    }

    /// The identity pin in force for a fully qualified name, if any.
    pub fn tool_identity_pin(&self, fqn: &str) -> Option<ToolIdentityPin> {
        self.inner
            .read()
            .unwrap()
            .identity_pins
            .get(&fqn.to_lowercase())
            .cloned()
    }

    /// The routed manifest's versioned tool identity for a codon (C6).
    pub fn tool_identity_of(&self, codon: &str) -> Option<ToolIdentity> {
        self.list_manifests()
            .into_iter()
            .find(|m| m.codon == codon)
            .map(|m| m.tool_identity())
    }

    /// Register a §7/C3 annotation set for an already-registered
    /// manifest. Fail-closed, mirroring C6 pinning: the set's identity
    /// pin must verify against a registered manifest and
    /// `validate_annotations` must find no violations — otherwise
    /// nothing is stored and no dispatch path can consult the set.
    /// Re-registering a set for the same identity replaces it.
    pub fn register_annotations(&self, ann: ManifestAnnotations) -> Result<(), Vec<ManifestError>> {
        let mut inner = self.inner.write().unwrap();
        let bound = inner
            .organelles
            .values()
            .flat_map(|vs| vs.iter())
            .map(|e| &e.manifest)
            .find(|m| m.verify_identity_pin(&ann.identity).is_ok())
            .cloned();
        let Some(manifest) = bound else {
            return Err(vec![ManifestError {
                field: "identity".to_string(),
                message:
                    "annotations bind to no registered manifest (identity pin does not verify)"
                        .to_string(),
            }]);
        };
        let errs = validate_annotations(&manifest, &ann);
        if !errs.is_empty() {
            return Err(errs);
        }
        inner.annotations.retain(|a| a.identity != ann.identity);
        inner.annotations.push(ann);
        Ok(())
    }

    /// §7 AM-03 — composition check against the version-pinned API
    /// surface registry: every symbol in `called` must exist in the
    /// surface of `codon@pinned_version` as registered from its real
    /// manifest. A removed symbol is a composition-time rejection
    /// naming the symbol and the version; an unregistered pin fails
    /// closed. This is the consult a production composer runs before
    /// executing a workflow against a pinned version; dispatch also
    /// enforces it whenever the codon's route is
    /// `RoutePolicy::Pinned` (see `call_with_gate2`).
    pub fn check_surface_pin(
        &self,
        codon: &str,
        pinned_version: &str,
        called: &[&str],
    ) -> Result<(), Vec<painprev::GuardViolation>> {
        let inner = self.inner.read().unwrap();
        inner.surfaces.check_pin(codon, pinned_version, called)
    }

    /// The §7 annotation snapshot for one op of one manifest, from a
    /// held `HostInner`: the set whose identity pin verifies against
    /// the manifest, cloned so dispatch consumes exactly one
    /// resolution. `None` = the manifest carries no annotations.
    fn annotations_snapshot(
        inner: &HostInner,
        manifest: &OrganelleManifest,
        op: &str,
    ) -> Option<ContractAnnotations> {
        inner
            .annotations
            .iter()
            .find(|a| manifest.verify_identity_pin(&a.identity).is_ok())
            .and_then(|a| a.contracts.get(op).cloned())
    }

    /// Register an organelle. Its manifest is re-validated from JSON
    /// (fail-closed: a bad manifest never enters the registry). Same
    /// codon + new version = versioned entry (org-012). Same codon +
    /// same version, or codon owned by a different name = error.
    pub fn register(&self, organelle: Arc<dyn Organelle>) -> Result<(), Vec<ManifestError>> {
        let manifest_value = serde_json::to_value(organelle.manifest()).map_err(|e| {
            vec![ManifestError {
                field: "$".to_string(),
                message: format!("manifest not serializable: {e}"),
            }]
        })?;
        let manifest = validate_manifest_json(&manifest_value)?;
        // C6 identity pinning: an operator pin over this manifest's
        // fully qualified name binds its exact content. A mismatch
        // refuses registration — the tool never enters the registry,
        // so no invocation path can reach it.
        {
            let inner = self.inner.read().unwrap();
            let fqn_key = manifest.tool_identity().fqn.to_lowercase();
            if let Some(pin) = inner.identity_pins.get(&fqn_key) {
                manifest.verify_identity_pin(pin).map_err(|e| vec![e])?;
            }
        }
        let codon = manifest.codon.clone();
        let version = manifest.version.clone();
        let name = manifest.name.clone();
        let index = manifest.index;

        {
            let mut inner = self.inner.write().unwrap();
            let entry = VersionedEntry {
                manifest: manifest.clone(),
                organelle,
            };
            // Order-up index uniqueness, same discipline as codon
            // collision: a non-zero index names exactly one codon
            // in this host, and a numbered organelle cannot be
            // renumbered (or un-numbered) by a later version.
            if index != 0 {
                if let Some(owner) = inner.indices.get(&index) {
                    if owner != &codon {
                        return Err(vec![ManifestError {
                            field: "index".to_string(),
                            message: format!("index {index} already owned by codon {owner}"),
                        }]);
                    }
                }
            }
            if let Some(versions) = inner.organelles.get(&codon) {
                let existing = versions[0].manifest.index;
                if existing != 0 && index != existing {
                    return Err(vec![ManifestError {
                        field: "index".to_string(),
                        message: format!(
                            "codon {codon} is index {existing}; version {version} may not renumber it to {index}"
                        ),
                    }]);
                }
            }
            match inner.organelles.get_mut(&codon) {
                Some(versions) => {
                    if versions.iter().any(|v| v.manifest.name != name) {
                        return Err(vec![ManifestError {
                            field: "codon".to_string(),
                            message: format!(
                                "codon {codon} already owned by {}",
                                versions[0].manifest.name
                            ),
                        }]);
                    }
                    if versions.iter().any(|v| v.manifest.version == version) {
                        return Err(vec![ManifestError {
                            field: "version".to_string(),
                            message: format!("{codon} version {version} already registered"),
                        }]);
                    }
                    versions.push(entry);
                    versions.sort_by_key(|v| semver_key(&v.manifest.version));
                }
                None => {
                    inner.organelles.insert(codon.clone(), vec![entry]);
                    inner.routes.insert(codon.clone(), RoutePolicy::Latest);
                }
            }
            // §7 AM-03: the registered version's real API surface
            // enters the pin registry — the contract op names from
            // the validated manifest itself, never a hand-listed set.
            // §7 AM-10: the new version's backing store starts fresh
            // (no write has reached it through this host).
            inner.surfaces.register_surface(
                codon.clone(),
                version.clone(),
                manifest.contracts.iter().map(|c| c.op.clone()),
            );
            inner.state_fresh.insert((codon.clone(), version.clone()));
            if index != 0 {
                inner.indices.insert(index, codon.clone());
            }
        }

        let binding = InvocationBinding::synthetic("host", &codon, "register", &version);
        let r = Self::receipt_shell(
            ReceiptKind::Registration,
            &binding,
            &manifest_value,
            hash_value_total(&manifest_value),
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!("registered {name} {version}")),
        );
        self.emit_receipt(r);
        Ok(())
    }

    /// Active routed manifest per codon (what the surfaces advertise).
    pub fn list_manifests(&self) -> Vec<OrganelleManifest> {
        let inner = self.inner.read().unwrap();
        let mut out: Vec<OrganelleManifest> = inner
            .organelles
            .keys()
            .filter_map(|codon| self.resolve_locked(&inner, codon, "t0000000000000000").ok())
            .map(|(_, e)| e.manifest.clone())
            .collect();
        out.sort_by(|a, b| a.codon.cmp(&b.codon));
        out
    }

    fn resolve_locked<'a>(
        &self,
        inner: &'a HostInner,
        codon: &str,
        trace_id: &str,
    ) -> Result<(usize, &'a VersionedEntry), String> {
        let versions = inner
            .organelles
            .get(codon)
            .ok_or_else(|| format!("unknown organelle codon \"{codon}\""))?;
        let policy = inner
            .routes
            .get(codon)
            .cloned()
            .unwrap_or(RoutePolicy::Latest);
        let idx = match policy {
            RoutePolicy::Latest => versions.len() - 1,
            RoutePolicy::Pinned(v) => versions
                .iter()
                .position(|e| e.manifest.version == v)
                .ok_or_else(|| format!("pinned version {v} not registered for {codon}"))?,
            RoutePolicy::Split { v2_percent } => {
                if versions.len() < 2 || v2_percent == 0 {
                    0
                } else if v2_percent >= 100 {
                    versions.len() - 1
                } else {
                    let h = sha256_hex(format!("{codon}:{trace_id}").as_bytes());
                    let bucket = u8::from_str_radix(&h[..2], 16).unwrap_or(0) % 100;
                    if bucket < v2_percent {
                        versions.len() - 1
                    } else {
                        versions.len() - 2
                    }
                }
            }
        };
        Ok((idx, &versions[idx]))
    }

    // -- suspend / checkpoint / kill (lifecycle) ---------------------------

    /// Resolve a codon to its routed organelle (no lock held on return).
    fn resolve_for_lifecycle(&self, codon: &str) -> Result<(Arc<dyn Organelle>, String), String> {
        let inner = self.inner.read().unwrap();
        match self.resolve_locked(&inner, codon, "t0000000000000000") {
            Ok((_, e)) => Ok((e.organelle.clone(), e.manifest.version.clone())),
            Err(reason) => Err(reason),
        }
    }

    /// Emit a fail-closed lifecycle refusal receipt and return the error
    /// string (carries the receipt id, like `CallError`).
    fn lifecycle_denied(&self, kind: ReceiptKind, codon: &str, op: &str, reason: String) -> String {
        let binding = InvocationBinding::synthetic("host", codon, op, "-");
        let rid = self.emit_receipt(Self::receipt_shell(
            kind,
            &binding,
            &serde_json::json!({"codon": codon}),
            format!("denied:{reason}"),
            CallVerdict::Denied,
            Valence::Candidate,
            Some(reason.clone()),
        ));
        format!("{reason} (receipt {rid})")
    }

    /// Suspend an organelle: quiesce it, capture its checkpoint, and receipt
    /// both. Emits a `Suspend` receipt followed by a `Checkpoint` receipt
    /// whose `output_hash` is the sha256 of the checkpoint bytes — so the
    /// chain commits to the exact captured state. Returns the checkpoint.
    ///
    /// The organelle's `suspend()` hook runs outside the dispatch lock.
    /// Unknown codon is fail-closed: error + denial receipt, no checkpoint.
    pub fn suspend(&self, codon: &str) -> Result<Checkpoint, String> {
        let (organelle, version) = match self.resolve_for_lifecycle(codon) {
            Ok(v) => v,
            Err(reason) => {
                return Err(self.lifecycle_denied(ReceiptKind::Suspend, codon, "suspend", reason))
            }
        };
        let checkpoint = organelle.suspend();
        let checkpoint_hash = sha256_hex(&checkpoint.bytes);
        self.emit_receipt(Self::receipt_shell(
            ReceiptKind::Suspend,
            &InvocationBinding::synthetic("host", codon, "suspend", &version),
            &serde_json::json!({"codon": codon}),
            checkpoint_hash.clone(),
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!(
                "suspended {codon} (ephemeral: {})",
                checkpoint.ephemeral
            )),
        ));
        self.emit_receipt(Self::receipt_shell(
            ReceiptKind::Checkpoint,
            &InvocationBinding::synthetic("host", codon, "checkpoint", &version),
            &serde_json::json!({"codon": codon}),
            checkpoint_hash,
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!(
                "checkpoint for {codon}: {} bytes, ephemeral: {}",
                checkpoint.bytes.len(),
                checkpoint.ephemeral
            )),
        ));
        Ok(checkpoint)
    }

    /// Kill an organelle. Suspend-first: the checkpoint is captured before
    /// anything is torn down, then the organelle's `kill()` hook runs, then
    /// a `Kill` receipt is emitted as that organelle's final receipt. There
    /// is no silent kill. Unknown codon fails cleanly with a denial receipt.
    pub fn kill(&self, codon: &str) -> Result<(), String> {
        let (organelle, version) = match self.resolve_for_lifecycle(codon) {
            Ok(v) => v,
            Err(reason) => {
                return Err(self.lifecycle_denied(ReceiptKind::Kill, codon, "kill", reason))
            }
        };
        // Suspend-first: never silent-kill. Propagate the suspend error.
        let checkpoint = self.suspend(codon)?;
        organelle.kill();
        self.emit_receipt(Self::receipt_shell(
            ReceiptKind::Kill,
            &InvocationBinding::synthetic("host", codon, "kill", &version),
            &serde_json::json!({"codon": codon}),
            sha256_hex(&checkpoint.bytes),
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!(
                "killed {codon}; final checkpoint {} bytes",
                checkpoint.bytes.len()
            )),
        ));
        Ok(())
    }

    // -- the call path (fail-closed) --------------------------------------

    /// Invoke an organelle. Every path — ok, denied, rejected, failed —
    /// emits exactly one receipt. There is no silent pass.
    /// (org-003: this `&self` method IS the native in-process surface.)
    ///
    /// P1: the arrival transport is `Native` — the surface is bound by the
    /// entry point, never by caller-supplied data.
    pub fn call(
        &self,
        ctx: &CallContext,
        codon: &str,
        op: &str,
        input: Value,
    ) -> Result<CallOk, CallError> {
        self.call_with_gate2(ctx, codon, op, input, Some(Transport::Native))
    }

    /// Resolve an order-up index to its codon. `None` = no
    /// registered organelle declares that number (including 0,
    /// which is unnumbered by definition).
    pub fn codon_for_index(&self, index: u16) -> Option<String> {
        if index == 0 {
            return None;
        }
        self.inner.read().unwrap().indices.get(&index).cloned()
    }

    /// Invoke by order-up number instead of codon — the native
    /// form of ordering `166` and having it happen. Resolution is
    /// index -> codon, then the identical gated call path; an
    /// unknown number is a receipted denial, never a silent skip.
    pub fn call_by_index(
        &self,
        ctx: &CallContext,
        index: u16,
        op: &str,
        input: Value,
    ) -> Result<CallOk, CallError> {
        match self.codon_for_index(index) {
            Some(codon) => self.call(ctx, &codon, op, input),
            None => Err(self.denied_receipt(
                &ctx.caller,
                &format!("#{index}"),
                op,
                &input,
                Some(Transport::Native),
                format!("unknown organelle index {index}"),
            )),
        }
    }

    /// Grant-gated invoke by order-up number (transport surfaces).
    /// Audience confinement compares against the resolved codon,
    /// exactly as `call_with_grant` does.
    pub fn call_with_grant_by_index(
        &self,
        grant: &str,
        caller_claim: Option<&str>,
        transport: Transport,
        index: u16,
        op: &str,
        input: Value,
    ) -> Result<CallOk, CallError> {
        match self.codon_for_index(index) {
            Some(codon) => self.call_with_grant(grant, caller_claim, transport, &codon, op, input),
            None => Err(self.denied_receipt(
                caller_claim.unwrap_or("unauthenticated"),
                &format!("#{index}"),
                op,
                &input,
                Some(transport),
                format!("unknown organelle index {index}"),
            )),
        }
    }

    /// Run an ordered sequence of numbered steps — order
    /// `1-150-2-2-166-7-14-5` as (index, op, input) triples and
    /// each stage executes through the gated call path in order,
    /// duplicates included. Stops at the first error (fail-closed:
    /// later stages do not run on a broken chain); every executed
    /// or refused stage has already emitted its own receipt.
    pub fn call_order(
        &self,
        ctx: &CallContext,
        steps: &[(u16, &str, Value)],
    ) -> Result<Vec<CallOk>, CallError> {
        let mut out = Vec::with_capacity(steps.len());
        for (index, op, input) in steps {
            out.push(self.call_by_index(ctx, *index, op, input.clone())?);
        }
        Ok(out)
    }

    /// Resolve once and authorize against that same resolution, with
    /// the §7 AM-03 pin gate applied first: under a
    /// `RoutePolicy::Pinned` route, the called op must exist in the
    /// pinned version's registered surface — a symbol the pinned
    /// version removed is refused here, pre-execution, naming the
    /// symbol and the version, instead of surfacing later as an
    /// untyped unknown-op failure at execution time. Shared by both
    /// `call_with_gate2` branches so the gate cannot drift between
    /// the profile and no-profile paths.
    fn resolve_and_authorize(
        &self,
        inner: &HostInner,
        ctx: &CallContext,
        codon: &str,
        op: &str,
        input: &Value,
        arrival: Option<Transport>,
    ) -> Gate2 {
        match self.resolve_locked(inner, codon, &ctx.trace_id) {
            Ok((_, e)) => {
                if let Some(RoutePolicy::Pinned(v)) = inner.routes.get(codon) {
                    if let Err(vs) = inner.surfaces.check_pin(codon, v, &[op]) {
                        return Gate2::Stop {
                            reason: vs
                                .iter()
                                .map(|x| x.describe())
                                .collect::<Vec<_>>()
                                .join("; "),
                        };
                    }
                }
                let ann = Self::annotations_snapshot(inner, &e.manifest, op);
                let state_fresh = inner
                    .state_fresh
                    .contains(&(codon.to_string(), e.manifest.version.clone()));
                self.authorize(
                    &e.manifest,
                    &e.organelle,
                    ctx,
                    op,
                    input,
                    arrival,
                    ann.as_ref(),
                    state_fresh,
                )
            }
            Err(reason) => Gate2::Stop { reason },
        }
    }

    /// Internal dispatch: resolve the codon exactly once, establish the
    /// [`InvocationBinding`] (P1), authorize against that same resolution,
    /// and execute the resolved implementation. `arrival` is the transport
    /// the invocation arrived over (`None` = internal membrane call).
    pub(crate) fn call_with_gate2(
        &self,
        ctx: &CallContext,
        codon: &str,
        op: &str,
        input: Value,
        arrival: Option<Transport>,
    ) -> Result<CallOk, CallError> {
        // Phase 0+1, under one read lock: profile gate, single resolution,
        // binding established, authorization against the SAME resolution.
        // The lock is dropped before any handler runs.
        let resolved: Result<ResolvedCall, (CallVerdict, String)> = {
            let inner = self.inner.read().unwrap();
            let gate: Gate2 = if let Some(active) = &inner.active_profile {
                let ok = inner
                    .profiles
                    .get(active)
                    .is_some_and(|cs| cs.contains(&codon.to_string()));
                if !ok {
                    Gate2::Stop {
                        reason: format!("codon \"{codon}\" not in active profile \"{active}\""),
                    }
                } else {
                    self.resolve_and_authorize(&inner, ctx, codon, op, &input, arrival)
                }
            } else {
                self.resolve_and_authorize(&inner, ctx, codon, op, &input, arrival)
            };
            match gate {
                Gate2::Go {
                    manifest,
                    organelle,
                    version,
                    annotations,
                } => Ok(ResolvedCall {
                    binding: InvocationBinding {
                        caller: ctx.caller.clone(),
                        codon: codon.to_string(),
                        op: op.to_string(),
                        version,
                        granted_capabilities: ctx.capabilities.clone(),
                        transport: arrival,
                    },
                    manifest,
                    organelle,
                    annotations,
                }),
                Gate2::Stop { reason } => Err((CallVerdict::Denied, reason)),
                Gate2::StopRejected { reason } => Err((CallVerdict::Rejected, reason)),
            }
        };

        // The receipt is built from the pre-execution binding. For refusals
        // the binding was never established: synthesize a denial binding
        // carrying the arrival transport so the record still names where
        // the attempt came from.
        let binding = match &resolved {
            Ok(rc) => rc.binding.clone(),
            Err(_) => InvocationBinding {
                caller: ctx.caller.clone(),
                codon: codon.to_string(),
                op: op.to_string(),
                version: "-".to_string(),
                granted_capabilities: ctx.capabilities.clone(),
                transport: arrival,
            },
        };

        match resolved {
            Err((v, reason)) => {
                let tag = match v {
                    CallVerdict::Denied => "denied",
                    CallVerdict::Rejected => "rejected",
                    _ => "stopped",
                };
                let receipt_id = self.emit_receipt(Self::receipt_shell(
                    ReceiptKind::Invocation,
                    &binding,
                    &input,
                    format!("{tag}:{reason}"),
                    v,
                    Valence::Candidate,
                    Some(reason.clone()),
                ));
                Err(CallError {
                    verdict: v,
                    reason,
                    receipt_id,
                })
            }
            Ok(rc) => self.invoke_resolved(ctx, rc, input),
        }
    }

    /// Execute an already-resolved, already-authorized invocation (phase 2).
    /// Consumes the exact [`ResolvedCall`] the binding and the
    /// authorization decision were built from — nothing re-resolves here,
    /// so authorization and execution can never consult different
    /// implementation versions. The lock is never held across `handle()`.
    fn invoke_resolved(
        &self,
        ctx: &CallContext,
        rc: ResolvedCall,
        input: Value,
    ) -> Result<CallOk, CallError> {
        let binding = rc.binding.clone();
        // F6-H4: the stash entry must not outlive this invocation even
        // if handle() panics — the guard removes it on unwind (on the
        // normal path the explicit remove below takes it first).
        let _typed_guard = TypedOutcomeGuard {
            host: self,
            trace_id: ctx.trace_id.clone(),
        };
        // M40-E2 reserve-before-handle: durable UNKNOWN intent marker
        // BEFORE any effect can happen. A crash/panic inside handle()
        // now leaves a reconcilable UNKNOWN record instead of an
        // invisible effect. If the reservation cannot be made durable
        // the handler does NOT run — executing unreserved is exactly
        // the gap this closes. Denied/rejected calls never reach here
        // and reserve nothing (no effect attempted).
        let effect_key = match self.reserve_effect(&binding, ctx) {
            Ok(key) => key,
            Err(reason) => {
                let receipt_id = self.emit_receipt(Self::receipt_shell(
                    ReceiptKind::Invocation,
                    &binding,
                    &input,
                    format!("failed:{reason}"),
                    CallVerdict::Failed,
                    Valence::Disproven,
                    Some(reason.clone()),
                ));
                return Err(CallError {
                    verdict: CallVerdict::Failed,
                    reason,
                    receipt_id,
                });
            }
        };
        let mut panic_payload: Option<Box<dyn std::any::Any + Send>> = None;
        let (mut verdict, mut output_hash, mut valence, mut note, mut result): (
            CallVerdict,
            String,
            Valence,
            Option<String>,
            Result<Value, CallError>,
        ) = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rc.organelle.handle(ctx, self, &binding.op, input.clone())
        })) {
            // Row 2 receipt-omission sweep, adjudicated against
            // M40-E2: a panic mid-effect means outcome UNKNOWN, never
            // Failed/Disproven, and the panic must propagate. When an
            // effect-reserve UNKNOWN marker exists it carries the
            // truth (no receipt, no confirm); when none exists, one
            // Candidate-valence receipt is emitted before resuming
            // the unwind, so no exit path is silent.
            Err(payload) => {
                let msg = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "non-string panic payload".to_string());
                let reason = format!("handler panicked: {msg}");
                panic_payload = Some(payload);
                (
                    CallVerdict::Failed,
                    "failed:panic".to_string(),
                    Valence::Candidate,
                    Some(reason.clone()),
                    Err(CallError {
                        verdict: CallVerdict::Failed,
                        reason,
                        receipt_id: String::new(),
                    }),
                )
            }
            Ok(Ok(output)) => (
                CallVerdict::Ok,
                hash_value_total(&output),
                rc.manifest.authority.declared_valence,
                None,
                Ok(output),
            ),
            Ok(Err(e)) => (
                CallVerdict::Failed,
                format!("failed:{}", e.code),
                Valence::Disproven,
                Some(e.to_string()),
                Err(CallError {
                    verdict: CallVerdict::Failed,
                    reason: e.to_string(),
                    receipt_id: String::new(),
                }),
            ),
        };
        // §7 post-call guards (AM-04 output / AM-07 empty / AM-11
        // acknowledgement): when the resolved op carries annotations,
        // the handler's output is checked BEFORE it is released to
        // the caller or consumed downstream. A violation converts the
        // outcome to Failed with the typed cause in the receipt —
        // the output itself is never delivered. Ops without
        // annotations keep the pre-§7 behaviour exactly.
        if verdict == CallVerdict::Ok {
            if let (Some(ann), Ok(output)) = (&rc.annotations, &result) {
                let mut guard_fail: Option<String> = None;
                if let Some(schema) = &ann.output_schema {
                    if let Err(vs) = painprev::check_output_typed(schema, output) {
                        guard_fail = Some(
                            vs.iter()
                                .map(|v| v.describe())
                                .collect::<Vec<_>>()
                                .join("; "),
                        );
                    }
                }
                if guard_fail.is_none() {
                    if let Some(v) = painprev::classify_empty_result(Some(ann), &binding.op, output)
                    {
                        guard_fail = Some(v.describe());
                    }
                }
                if guard_fail.is_none() {
                    if let Err(vs) =
                        painprev::check_consumption(Some(ann), &binding.op, &input, output)
                    {
                        guard_fail = Some(
                            vs.iter()
                                .map(|v| v.describe())
                                .collect::<Vec<_>>()
                                .join("; "),
                        );
                    }
                }
                if let Some(reason) = guard_fail {
                    verdict = CallVerdict::Failed;
                    output_hash = format!("failed:{reason}");
                    valence = Valence::Disproven;
                    note = Some(reason.clone());
                    result = Err(CallError {
                        verdict: CallVerdict::Failed,
                        reason,
                        receipt_id: String::new(),
                    });
                }
            }
        }
        // GO-50 F3: a typed organelle's adapter records its truth +
        // provenance under this trace id during handle(); attach it to
        // the receipt on success. Taken (removed) on every path so the
        // stash never outlives the invocation; the guard above covers
        // the panic path too (F6-H4). Untyped invocations record
        // nothing and get None, exactly like pre-F3 receipts.
        // A failed invocation never carries a typed outcome: the
        // adapter records only after successful typed execution, and a
        // stale entry (buggy adapter) is dropped, not attached.
        let typed_outcome = {
            let mut inner = self.inner.write().unwrap();
            // §7 AM-10: a successful Write-classified call against a
            // state-contracted op ends the store's freshness — later
            // reads are reads of written state, not of a fresh store.
            // Only annotated ops are tracked; unannotated state ops
            // keep the pre-§7 behaviour exactly.
            if verdict == CallVerdict::Ok
                && rc
                    .annotations
                    .as_ref()
                    .is_some_and(|a| a.state_contract.is_some())
                && rc.manifest.authority_for(&binding.op).0 == MutationClass::Write
            {
                inner
                    .state_fresh
                    .remove(&(binding.codon.clone(), binding.version.clone()));
            }
            inner.typed_outcomes.remove(&ctx.trace_id)
        };
        let mut receipt = Self::receipt_shell(
            ReceiptKind::Invocation,
            &binding,
            &input,
            output_hash,
            verdict,
            valence,
            note,
        );
        if verdict == CallVerdict::Ok {
            // Wave6: total-encode so the receipt-id preimage is
            // always in the canonical number domain, even if a
            // typed adapter recorded float provenance values.
            receipt.typed_outcome = typed_outcome.map(|t| canonical_total_value(&t));
        }
        let receipt_id = if panic_payload.is_some() && effect_key.is_some() {
            // UNKNOWN marker carries the truth; a receipt here would
            // falsely resolve the effect. Propagate below.
            String::new()
        } else {
            self.emit_receipt(receipt)
        };
        if let Some(payload) = panic_payload {
            std::panic::resume_unwind(payload);
        }
        // M40-E2 confirm-after-receipt: bind the effect state to the
        // durable receipt id. If confirm cannot be made durable, the
        // UNKNOWN marker remains (the honest state) and a successful
        // output is withheld rather than released unconfirmed.
        if let Some(key) = &effect_key {
            if let Err(e) = self.confirm_effect(key, &receipt_id) {
                if result.is_ok() {
                    return Err(CallError {
                        verdict: CallVerdict::Failed,
                        reason: format!(
                            "effect confirm failed ({e}): output withheld,                              UNKNOWN marker {key} remains for reconciliation"
                        ),
                        receipt_id,
                    });
                }
            }
        }
        match result {
            Ok(output) => Ok(CallOk { output, receipt_id }),
            Err(mut e) => {
                e.receipt_id = receipt_id;
                Err(e)
            }
        }
    }

    // -- capability grants (P0: unforgeable authority) -----------------------
    //
    // The native `call` above takes a `CallContext` directly: it is the
    // in-process surface, where the caller is code linked into this process.
    // Every EXTERNAL surface (unix socket, MCP stdio, REST) must enter here
    // instead. Capabilities are derived ONLY from a host-issued,
    // HMAC-authenticated grant; caller-supplied capability claims are never
    // read. Fail-closed: any grant problem is a Denied verdict with a
    // receipt, never a default-allow.

    /// Issue a multi-use capability grant for `caller`, valid `ttl_secs`
    /// seconds. This is the control plane: whoever operates the host process
    /// mints grants for its callers out-of-band.
    pub fn issue_grant(&self, caller: &str, capabilities: Vec<String>, ttl_secs: u64) -> String {
        self.inner
            .read()
            .unwrap()
            .authority
            .issue(caller, capabilities, ttl_secs)
    }

    /// Issue a single-use capability grant: honored once, replays denied.
    pub fn issue_single_use_grant(
        &self,
        caller: &str,
        capabilities: Vec<String>,
        ttl_secs: u64,
    ) -> String {
        self.inner
            .read()
            .unwrap()
            .authority
            .issue_single_use(caller, capabilities, ttl_secs)
    }

    /// Issue a grant scoped (audience-bound) to ONE organelle codon (P1
    /// lane 3). Presenting it to any other codon is denied at the host —
    /// the grant's domain cannot escape its intended organelle. Unscoped
    /// grants from [`Host::issue_grant`] keep working (any codon).
    pub fn issue_scoped_grant(
        &self,
        caller: &str,
        codon: &str,
        capabilities: Vec<String>,
        ttl_secs: u64,
    ) -> String {
        self.inner
            .read()
            .unwrap()
            .authority
            .issue_scoped(caller, codon, capabilities, ttl_secs)
    }

    /// Scoped + single-use: one presentation, to the one organelle. For
    /// high-risk or exactly-once flows confined to a single organelle.
    pub fn issue_single_use_scoped_grant(
        &self,
        caller: &str,
        codon: &str,
        capabilities: Vec<String>,
        ttl_secs: u64,
    ) -> String {
        self.inner
            .read()
            .unwrap()
            .authority
            .issue_single_use_scoped(caller, codon, capabilities, ttl_secs)
    }

    // -- side-effect containment policy (P1 lane 3) -------------------------

    /// Declare the approved filesystem write roots. Each root is
    /// canonicalized now (fail-closed: an unresolvable root refuses the
    /// whole update, the previous policy stands). Until this is called
    /// successfully, ALL organelle filesystem writes are denied
    /// (default deny). The operator owns this list; organelles cannot
    /// widen it.
    pub fn set_write_roots(&self, roots: Vec<PathBuf>) -> Result<(), String> {
        let mut canon = Vec::with_capacity(roots.len());
        for r in &roots {
            canon
                .push(r.canonicalize().map_err(|e| {
                    format!("write root {}: cannot canonicalize: {e}", r.display())
                })?);
        }
        self.inner.write().unwrap().write_roots = canon;
        Ok(())
    }

    /// The currently approved write roots (canonicalized). Empty =
    /// default deny.
    pub fn write_roots(&self) -> Vec<PathBuf> {
        self.inner.read().unwrap().write_roots.clone()
    }

    /// Declare ONE caller's (operator's) own write roots
    /// (Sun Eater P9 / DR-3 Option A: per-operator write roots).
    /// Canonicalized now, fail-closed like [`Host::set_write_roots`]:
    /// an unresolvable root refuses the whole update and the previous
    /// policy stands. Once a caller has roots of its own, the shared
    /// roots no longer apply to it — its isolation is exactly this
    /// list. Passing an empty list clears the caller's entry (the
    /// caller returns to shared-root fallback, still fenced out of
    /// every other caller's roots). The operator owns this map;
    /// organelles cannot widen it.
    pub fn set_write_roots_for_caller(
        &self,
        caller: &str,
        roots: Vec<PathBuf>,
    ) -> Result<(), String> {
        let mut canon = Vec::with_capacity(roots.len());
        for r in &roots {
            canon.push(r.canonicalize().map_err(|e| {
                format!(
                    "write root {} for caller {caller}: cannot canonicalize: {e}",
                    r.display()
                )
            })?);
        }
        let mut inner = self.inner.write().unwrap();
        if canon.is_empty() {
            inner.caller_write_roots.remove(caller);
        } else {
            inner.caller_write_roots.insert(caller.to_string(), canon);
        }
        Ok(())
    }

    /// The caller's own approved write roots (canonicalized), if the
    /// operator configured any. `None` = the caller has no roots of its
    /// own and shared-root fallback applies.
    pub fn write_roots_for_caller(&self, caller: &str) -> Option<Vec<PathBuf>> {
        self.inner
            .read()
            .unwrap()
            .caller_write_roots
            .get(caller)
            .cloned()
    }

    /// Install the outbound network policy. The default (never installed)
    /// is deny-all: organelles performing network egress fail closed until
    /// the operator allowlists their hosts.
    pub fn set_egress_policy(&self, policy: EgressPolicy) {
        self.inner.write().unwrap().egress = policy;
    }

    /// Verify a grant token (public so surfaces can pre-check; the call path
    /// below is the enforced entry point).
    pub fn verify_grant(&self, token: &str) -> Result<VerifiedGrant, GrantError> {
        self.inner.write().unwrap().authority.verify(token)
    }

    /// External-surface entry point. Authenticates the grant, binds the
    /// optional claimed caller identity to the grant's subject, builds the
    /// `CallContext` from the grant alone, and dispatches. The denial /
    /// rejection / failure distinction of `call` is preserved; grant
    /// failures are Denied (never Rejected — the request was well-formed,
    /// the authority was not).
    ///
    /// P1: `transport` names the surface this invocation arrived over
    /// (bound by the surface, never by caller-supplied data). It becomes
    /// part of the invocation binding and the organelle's declared
    /// transports are enforced against it: arrival over a non-declared
    /// transport is a fail-closed denial.
    pub fn call_with_grant(
        &self,
        grant: &str,
        caller_claim: Option<&str>,
        transport: Transport,
        codon: &str,
        op: &str,
        input: Value,
    ) -> Result<CallOk, CallError> {
        let caller_label = caller_claim.unwrap_or("unauthenticated");
        let verified = match self.verify_grant(grant) {
            Ok(v) => v,
            Err(e) => {
                return Err(self.denied_receipt(
                    caller_label,
                    codon,
                    op,
                    &input,
                    Some(transport),
                    e.to_string(),
                ))
            }
        };
        if let Some(claim) = caller_claim {
            if claim != verified.caller {
                return Err(self.denied_receipt(
                    caller_label,
                    codon,
                    op,
                    &input,
                    Some(transport),
                    format!("caller claim \"{claim}\" does not match grant subject"),
                ));
            }
        }
        // P1 lane 3 — audience confinement: a grant scoped to organelle A
        // cannot invoke organelle B, even when the capability check would
        // otherwise pass. Unscoped grants (audience None) are unaffected.
        if let Some(aud) = verified.audience.as_deref() {
            if aud != codon {
                return Err(self.denied_receipt(
                    caller_label,
                    codon,
                    op,
                    &input,
                    Some(transport),
                    format!("grant scoped to organelle \"{aud}\": cannot invoke \"{codon}\""),
                ));
            }
        }
        // Capabilities come ONLY from the trusted grant. Whatever the
        // caller claimed on the wire is not even read.
        let grant_caps = verified.capabilities.clone();
        let ctx = CallContext::new(verified.caller, verified.capabilities);
        // P1 lane 3 — register the live grant domain: nested
        // (organelle->organelle) calls under this invocation's trace are
        // confined to the intersection of the calling organelle's manifest
        // grants and these caps (see `call_as_organelle`). Removed when the
        // invocation completes.
        self.inner
            .write()
            .unwrap()
            .grant_domains
            .insert(ctx.trace_id.clone(), grant_caps);
        let result = self.call_with_gate2(&ctx, codon, op, input, Some(transport));
        self.inner
            .write()
            .unwrap()
            .grant_domains
            .remove(&ctx.trace_id);
        result
    }

    /// Emit a fail-closed denial receipt for a grant failure and return the
    /// `CallError` carrying its id (mirrors the Phase1::Stop arm: refusal
    /// without a receipt is a bug). The arrival transport is recorded even
    /// though no binding was established.
    fn denied_receipt(
        &self,
        caller: &str,
        codon: &str,
        op: &str,
        input: &Value,
        transport: Option<Transport>,
        reason: String,
    ) -> CallError {
        let binding = InvocationBinding {
            caller: caller.to_string(),
            codon: codon.to_string(),
            op: op.to_string(),
            version: "-".to_string(),
            granted_capabilities: Vec::new(),
            transport,
        };
        let receipt_id = self.emit_receipt(Self::receipt_shell(
            ReceiptKind::Invocation,
            &binding,
            input,
            format!("denied:{reason}"),
            CallVerdict::Denied,
            Valence::Candidate,
            Some(reason.clone()),
        ));
        CallError {
            verdict: CallVerdict::Denied,
            reason,
            receipt_id,
        }
    }

    /// Authorize op + transport + capability + input schema against the
    /// single resolved manifest. Pure w.r.t. &self. The manifest is the
    /// SAME resolution the execution will consume (P1): authorization
    /// never consults a different implementation version than execution.
    #[allow(clippy::too_many_arguments)]
    fn authorize(
        &self,
        manifest: &OrganelleManifest,
        organelle: &Arc<dyn Organelle>,
        ctx: &CallContext,
        op: &str,
        input: &Value,
        arrival: Option<Transport>,
        ann: Option<&ContractAnnotations>,
        state_fresh: bool,
    ) -> Gate2 {
        let m = manifest;
        let contract = match m.contract(op) {
            Some(c) => c,
            None => {
                return Gate2::Stop {
                    reason: format!("unknown op \"{op}\" for codon \"{}\"", m.codon),
                }
            }
        };
        // P1: declared transport restrictions are enforced at the host.
        // Arrival over a non-declared transport is a Denied verdict, never
        // a default-allow. `arrival == None` is an internal membrane call
        // (organelle->organelle), not a surface arrival: transport
        // restriction does not apply there; granted capabilities do.
        // Note: a manifest with no declared transports can never be
        // registered (fail-closed at manifest validation), so there is no
        // "unrestricted" case — every registered organelle declares >= 1.
        if let Some(t) = arrival {
            if !m.transports.contains(&t) {
                let declared: Vec<&str> = m.transports.iter().map(|x| x.as_str()).collect();
                return Gate2::Stop {
                    reason: format!(
                        "transport \"{}\" not declared for {}@{} (declared: {})",
                        t.as_str(),
                        m.codon,
                        m.version,
                        declared.join(","),
                    ),
                };
            }
        }
        let (mc, cap) = m.authority_for(op);
        if let Some(need) = cap {
            if !ctx.has(need) {
                return Gate2::Stop {
                    reason: format!("missing capability \"{need}\" for {}.{op}", m.codon),
                };
            }
        }
        // §7 AM-02: capability-availability preflight. A surface the
        // probe found Unimplemented is refused here — pre-execution,
        // with the typed kind — instead of crashing inside the run.
        if let Err(v) = painprev::preflight_availability(ann, op) {
            return Gate2::Stop {
                reason: v.describe(),
            };
        }
        // §7 AM-06: execution-model agreement. The callee's declared
        // model (annotation) is checked against the calling surface's
        // declared model (CallContext): an Async or Streaming op
        // composed under a caller that cannot drive it is refused
        // here — pre-execution, naming the mismatch — instead of
        // being driven with the wrong model and producing the
        // corpus's un-awaited-coroutine / streaming-as-unary
        // wrong-or-no-output failures. Unannotated ops are
        // undeclared, not checked (same UNKNOWN discipline as AM-02).
        if let Some(model) = ann.and_then(|a| a.execution_model) {
            if let Err(v) =
                painprev::check_execution_model(ctx.execution_model, model, ctx.stream_consumer)
            {
                return Gate2::Stop {
                    reason: v.describe(),
                };
            }
        }
        // §7 AM-10: state-contract usage gate. For an op whose
        // annotations declare a state contract, this call is
        // classified Write/Read by its effective mutation class and
        // checked against the contract with the store's freshness
        // (tracked by the host: fresh from registration until the
        // first successful Write). A read before any write on a
        // fresh store under `read_before_write = reject` is refused
        // pre-execution — the empty/absent result of such a read is
        // exactly what downstream code misreads as authoritative
        // state (the taxonomy's memory-locus wrong-output cluster).
        if let Some(contract) = ann.and_then(|a| a.state_contract) {
            let usage = if mc == MutationClass::Write {
                painprev::StateOp::Write
            } else {
                painprev::StateOp::Read
            };
            if let Err(v) = painprev::check_state_usage(&contract, &[usage], state_fresh) {
                return Gate2::Stop {
                    reason: v.describe(),
                };
            }
        }
        // §7 AM-01/AM-05: argument-contract validation with typed
        // violations (field, expected, found; value-domain breaches
        // tagged AM-05). Same schema, same fail-closed gate as the
        // previous string check — the rejection now names the typed
        // cause the taxonomy requires.
        if let Err(violations) = painprev::check_args_typed(&contract.input_schema, input) {
            let described: Vec<String> = violations.iter().map(|v| v.describe()).collect();
            return Gate2::StopRejected {
                reason: format!("input rejected: {}", described.join("; ")),
            };
        }
        Gate2::Go {
            manifest: m.clone(),
            organelle: organelle.clone(),
            version: m.version.clone(),
            annotations: ann.cloned(),
        }
    }

    // -- organelle -> organelle (org-011 authority boundary) ---------------

    /// Called by organelles via `HostRef`. The calling organelle's
    /// *granted* capabilities are checked against the callee's required
    /// capability; excess is denied and logged (fail-closed).
    ///
    /// P1: both ends are resolved exactly once, under one lock, through
    /// the same routing policy the surface calls use. The boundary check
    /// and the execution consume the SAME callee resolution — the old
    /// code authorized against `vs.last()` (always the latest registered
    /// version) but executed the routed version, so a pinned/old version
    /// could be authorized under a newer version's policy. The caller's
    /// routed version is re-derived from the outer invocation's
    /// `caller_trace` so split-routed callers keep the version that is
    /// actually executing.
    pub fn call_as_organelle(
        &self,
        caller_codon: &str,
        caller_trace: &str,
        codon: &str,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        let (caller_manifest, callee, confined): (OrganelleManifest, ResolvedCall, bool) = {
            let inner = self.inner.read().unwrap();
            let caller_manifest = match self.resolve_locked(&inner, caller_codon, caller_trace) {
                Ok((_, e)) => e.manifest.clone(),
                Err(reason) => {
                    return Err(OrganelleError::denied(format!(
                        "boundary: unknown caller codon \"{caller_codon}\": {reason}"
                    )))
                }
            };
            let (_, callee_entry) = match self.resolve_locked(&inner, codon, caller_trace) {
                Ok(v) => v,
                Err(reason) => {
                    return Err(OrganelleError::denied(format!(
                        "boundary: unknown callee codon \"{codon}\": {reason}"
                    )))
                }
            };
            // P1 lane 3 — grant-domain confinement for the nested call.
            // When the outer invocation runs under a verified grant (its
            // trace is live in `grant_domains`), the nested call's
            // authority is the intersection of the calling organelle's
            // manifest grants and the grant's capability domain: a grant
            // for capability X cannot be escalated to capability Y through
            // a nested call, even when the organelle's own manifest would
            // allow Y. Invocations that did not arrive under a grant
            // (native surface) keep the org-011 membrane identity model:
            // the organelle's manifest grants govern, unchanged.
            let outer_grant_caps = inner.grant_domains.get(caller_trace).cloned();
            let manifest_grants = caller_manifest.authority.granted_capabilities.clone();
            let (effective_grants, confined) = match outer_grant_caps {
                Some(gcaps) => (
                    manifest_grants
                        .into_iter()
                        .filter(|c| gcaps.iter().any(|g| g == c))
                        .collect::<Vec<_>>(),
                    true,
                ),
                None => (manifest_grants, false),
            };
            // The binding is established HERE, once, before the boundary
            // check: caller identity, callee id, resolved implementation
            // version, and the caller's granted capabilities (the confined
            // intersection when a grant domain is in force — the receipt
            // then records exactly what authority the nested call ran with).
            let callee = ResolvedCall {
                binding: InvocationBinding {
                    caller: format!("organelle:{caller_codon}"),
                    codon: codon.to_string(),
                    op: op.to_string(),
                    version: callee_entry.manifest.version.clone(),
                    granted_capabilities: effective_grants,
                    // Membrane-internal: not a surface arrival, so no
                    // transport restriction applies (granted caps govern).
                    transport: None,
                },
                manifest: callee_entry.manifest.clone(),
                organelle: callee_entry.organelle.clone(),
                annotations: Self::annotations_snapshot(&inner, &callee_entry.manifest, op),
            };
            (caller_manifest, callee, confined)
        };
        // Lock dropped before any handler runs: no registry lock is held
        // across the boundary check's receipt or the callee's handle().

        // Boundary authorization against the SAME resolved callee manifest
        // the execution will use — not the latest, not a second lookup.
        let (_, need) = callee.manifest.authority_for(op);
        if let Some(need) = need {
            if !callee
                .binding
                .granted_capabilities
                .iter()
                .any(|c| c == need)
            {
                let reason = format!(
                    "organelle \"{caller_codon}\" ({}@{}) lacks granted capability \"{need}\" for {}@{}{}",
                    caller_manifest.name,
                    caller_manifest.version,
                    callee.binding.codon,
                    callee.binding.version,
                    // P1 lane 3: when the nested call was grant-confined,
                    // say so — the organelle's manifest may hold the cap
                    // while the live grant domain does not.
                    if confined {
                        " [grant-confined: outer grant domain excludes it]"
                    } else {
                        ""
                    },
                );
                // Log the denial AND receipt it (no silent pass). The
                // receipt carries the established binding: caller identity,
                // callee id, resolved version, granted caps.
                let binding = &callee.binding;
                let rid = self.emit_receipt(Self::receipt_shell(
                    ReceiptKind::Invocation,
                    binding,
                    &input,
                    format!("denied:{reason}"),
                    CallVerdict::Denied,
                    Valence::Candidate,
                    Some(reason.clone()),
                ));
                self.inner
                    .write()
                    .unwrap()
                    .boundary_denials
                    .push(BoundaryDenial {
                        ts: utc_now_iso(),
                        caller_codon: caller_codon.to_string(),
                        target_codon: codon.to_string(),
                        op: op.to_string(),
                        reason: reason.clone(),
                        receipt_id: rid,
                    });
                return Err(OrganelleError::denied(reason));
            }
        }
        // Execute the EXACT resolved entry: no re-resolution, so the
        // version the boundary authorized is the version that runs.
        // Phase-1 gates (profile, op exists, input schema) run against
        // the same resolved manifest; arrival=None because this is a
        // membrane-internal call, not a surface arrival.
        let ctx = CallContext::new(
            format!("organelle:{caller_codon}"),
            callee.binding.granted_capabilities.clone(),
        );
        let gate: Gate2 = {
            let inner = self.inner.read().unwrap();
            if let Some(active) = &inner.active_profile {
                let ok = inner
                    .profiles
                    .get(active)
                    .is_some_and(|cs| cs.contains(&codon.to_string()));
                if !ok {
                    Gate2::Stop {
                        reason: format!("codon \"{codon}\" not in active profile \"{active}\""),
                    }
                } else {
                    let ann = Self::annotations_snapshot(&inner, &callee.manifest, op);
                    let state_fresh = inner
                        .state_fresh
                        .contains(&(codon.to_string(), callee.manifest.version.clone()));
                    self.authorize(
                        &callee.manifest,
                        &callee.organelle,
                        &ctx,
                        op,
                        &input,
                        None,
                        ann.as_ref(),
                        state_fresh,
                    )
                }
            } else {
                let ann = Self::annotations_snapshot(&inner, &callee.manifest, op);
                let state_fresh = inner
                    .state_fresh
                    .contains(&(codon.to_string(), callee.manifest.version.clone()));
                self.authorize(
                    &callee.manifest,
                    &callee.organelle,
                    &ctx,
                    op,
                    &input,
                    None,
                    ann.as_ref(),
                    state_fresh,
                )
            }
        };
        match gate {
            Gate2::Go { .. } => {
                // P1 lane 3 — transitive confinement: when this nested call
                // was grant-confined, its own trace carries the effective
                // caps, so a further nested call from the callee is confined
                // by the same grant domain. Non-confined (native-surface)
                // chains are untouched: nothing is registered.
                if confined {
                    let trace = ctx.trace_id.clone();
                    let caps = ctx.capabilities.clone();
                    self.inner
                        .write()
                        .unwrap()
                        .grant_domains
                        .insert(trace.clone(), caps);
                    let result = self
                        .invoke_resolved(&ctx, callee, input)
                        .map(|ok| ok.output)
                        .map_err(|e| OrganelleError::new("denied", e.reason));
                    self.inner.write().unwrap().grant_domains.remove(&trace);
                    result
                } else {
                    self.invoke_resolved(&ctx, callee, input)
                        .map(|ok| ok.output)
                        .map_err(|e| OrganelleError::new("denied", e.reason))
                }
            }
            Gate2::Stop { reason } => {
                let rid = self.emit_receipt(Self::receipt_shell(
                    ReceiptKind::Invocation,
                    &callee.binding,
                    &input,
                    format!("denied:{reason}"),
                    CallVerdict::Denied,
                    Valence::Candidate,
                    Some(reason.clone()),
                ));
                Err(OrganelleError::denied(format!("{reason} (receipt {rid})")))
            }
            Gate2::StopRejected { reason } => {
                let rid = self.emit_receipt(Self::receipt_shell(
                    ReceiptKind::Invocation,
                    &callee.binding,
                    &input,
                    format!("rejected:{reason}"),
                    CallVerdict::Rejected,
                    Valence::Candidate,
                    Some(reason.clone()),
                ));
                Err(OrganelleError::new(
                    "rejected",
                    format!("{reason} (receipt {rid})"),
                ))
            }
        }
    }

    // -- profiles (org-009) -------------------------------------------------

    /// Define a named organelle set. Codons must all be registered.
    pub fn create_profile(&self, name: &str, codons: Vec<String>) -> Result<(), String> {
        {
            let inner = self.inner.read().unwrap();
            for c in &codons {
                if !inner.organelles.contains_key(c) {
                    return Err(format!("profile \"{name}\": unknown codon \"{c}\""));
                }
            }
        }
        self.inner
            .write()
            .unwrap()
            .profiles
            .insert(name.to_string(), codons);
        Ok(())
    }

    /// Activate a profile; every later call is gated on membership.
    /// Receipted; previous profile is pushed for rollback.
    pub fn activate_profile(&self, name: &str) -> Result<String, String> {
        let codons = {
            let inner = self.inner.read().unwrap();
            inner
                .profiles
                .get(name)
                .cloned()
                .ok_or_else(|| format!("unknown profile \"{name}\""))?
        };
        let prev = {
            let mut inner = self.inner.write().unwrap();
            let prev = inner.active_profile.clone();
            inner.profile_history.push(prev.clone());
            inner.active_profile = Some(name.to_string());
            prev
        };
        let binding = InvocationBinding::synthetic("host", "-", "profile.activate", "-");
        let rid = self.emit_receipt(Self::receipt_shell(
            ReceiptKind::ProfileActivate,
            &binding,
            &serde_json::json!({"profile": name, "codons": codons}),
            hash_value_checked(&serde_json::json!(codons))
                .expect("codon names are canonical strings"),
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!("activated profile \"{name}\" (was {prev:?})")),
        ));
        Ok(rid)
    }

    /// Roll back to the previously active profile. Receipted.
    pub fn rollback_profile(&self) -> Result<String, String> {
        let prev = {
            let mut inner = self.inner.write().unwrap();
            inner
                .profile_history
                .pop()
                .ok_or_else(|| "no profile history to roll back".to_string())?
        };
        {
            let mut inner = self.inner.write().unwrap();
            inner.active_profile = prev.clone();
        }
        let binding = InvocationBinding::synthetic("host", "-", "profile.rollback", "-");
        let rid = self.emit_receipt(Self::receipt_shell(
            ReceiptKind::ProfileRollback,
            &binding,
            &serde_json::json!({"restored": prev}),
            "rolled-back".to_string(),
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!("restored profile {prev:?}")),
        ));
        Ok(rid)
    }

    pub fn active_profile(&self) -> Option<String> {
        self.inner.read().unwrap().active_profile.clone()
    }

    // -- hot-swap routes (org-012) ------------------------------------------

    /// Set the routing policy for a codon. Receipted; history kept.
    pub fn set_route(&self, codon: &str, policy: RoutePolicy) -> Result<String, String> {
        let prev = {
            let mut inner = self.inner.write().unwrap();
            if !inner.organelles.contains_key(codon) {
                return Err(format!("unknown codon \"{codon}\""));
            }
            if let RoutePolicy::Pinned(v) = &policy {
                let ok = inner.organelles[codon]
                    .iter()
                    .any(|e| &e.manifest.version == v);
                if !ok {
                    return Err(format!("version {v} not registered for {codon}"));
                }
            }
            if let RoutePolicy::Split { v2_percent } = &policy {
                if *v2_percent > 100 {
                    return Err("v2_percent must be <= 100".to_string());
                }
                if inner.organelles[codon].len() < 2 {
                    return Err("split routing needs >= 2 versions".to_string());
                }
            }
            let prev = inner
                .routes
                .get(codon)
                .cloned()
                .unwrap_or(RoutePolicy::Latest);
            inner
                .route_history
                .entry(codon.to_string())
                .or_default()
                .push(prev.clone());
            inner.routes.insert(codon.to_string(), policy.clone());
            prev
        };
        let binding = InvocationBinding::synthetic("host", codon, "route.set", "-");
        let rid = self.emit_receipt(Self::receipt_shell(
            ReceiptKind::RouteChange,
            &binding,
            &serde_json::json!({"policy": format!("{policy:?}")}),
            hash_value_checked(&serde_json::json!(format!("{policy:?}")))
                .expect("policy rendering is a canonical string"),
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!("route for {codon}: {prev:?} -> {policy:?}")),
        ));
        Ok(rid)
    }

    /// Roll back the last route change for a codon. Receipted.
    pub fn rollback_route(&self, codon: &str) -> Result<String, String> {
        let prev = {
            let mut inner = self.inner.write().unwrap();
            inner
                .route_history
                .get_mut(codon)
                .and_then(|h| h.pop())
                .ok_or_else(|| format!("no route history for {codon}"))?
        };
        {
            let mut inner = self.inner.write().unwrap();
            inner.routes.insert(codon.to_string(), prev.clone());
        }
        let binding = InvocationBinding::synthetic("host", codon, "route.rollback", "-");
        let rid = self.emit_receipt(Self::receipt_shell(
            ReceiptKind::RouteRollback,
            &binding,
            &serde_json::json!({"restored": format!("{prev:?}")}),
            "rolled-back".to_string(),
            CallVerdict::Ok,
            Valence::Proven,
            Some(format!("route for {codon} restored to {prev:?}")),
        ));
        Ok(rid)
    }
}

// Internal gate type: distinguishes Denied from Rejected (schema failure).
#[allow(clippy::large_enum_variant)] // boxing would churn match sites; variant size accepted on this path
enum Gate2 {
    Go {
        manifest: OrganelleManifest,
        organelle: Arc<dyn Organelle>,
        version: String,
        /// §7 annotation snapshot resolved at authorization time.
        annotations: Option<ContractAnnotations>,
    },
    Stop {
        reason: String,
    },
    StopRejected {
        reason: String,
    },
}

impl HostRef for Host {
    fn call_organelle(
        &self,
        caller_codon: &str,
        caller_trace: &str,
        codon: &str,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        self.call_as_organelle(caller_codon, caller_trace, codon, op, input)
    }

    fn approve_write_path(&self, raw: &str) -> Result<PathBuf, OrganelleError> {
        let (roots, protected) = {
            let inner = self.inner.read().unwrap();
            (inner.write_roots.clone(), inner.protected_paths.clone())
        };
        let resolved = policy::resolve_write_path(&roots, raw).map_err(OrganelleError::denied)?;
        if protected.contains(&resolved) {
            return Err(OrganelleError::denied(format!(
                "write denied: {} is a protected host audit path (F6)",
                resolved.display()
            )));
        }
        Ok(resolved)
    }

    fn approve_write_path_for(&self, caller: &str, raw: &str) -> Result<PathBuf, OrganelleError> {
        let (global, own, foreign) = {
            let inner = self.inner.read().unwrap();
            let own = inner.caller_write_roots.get(caller).cloned();
            let foreign: Vec<PathBuf> = inner
                .caller_write_roots
                .iter()
                .filter(|(c, _)| c.as_str() != caller)
                .flat_map(|(_, roots)| roots.iter().cloned())
                .collect();
            (inner.write_roots.clone(), own, foreign)
        };
        let resolved = policy::resolve_write_path_scoped(&global, own.as_deref(), &foreign, raw)
            .map_err(OrganelleError::denied)?;
        if self
            .inner
            .read()
            .unwrap()
            .protected_paths
            .contains(&resolved)
        {
            return Err(OrganelleError::denied(format!(
                "write denied: {} is a protected host audit path (F6)",
                resolved.display()
            )));
        }
        Ok(resolved)
    }

    fn approve_egress(&self, url: &str) -> Result<(), OrganelleError> {
        let host = policy::egress_host_of(url).map_err(OrganelleError::denied)?;
        let allowed = self.inner.read().unwrap().egress.allows(&host);
        if allowed {
            Ok(())
        } else {
            Err(OrganelleError::denied(format!(
                "egress denied: host \"{host}\" not in allowlist"
            )))
        }
    }

    fn record_typed_outcome(&self, trace_id: &str, typed: Value) {
        self.inner
            .write()
            .unwrap()
            .typed_outcomes
            .insert(trace_id.to_string(), typed);
    }
}

// ---------------------------------------------------------------------------
// Unit tests — org-002 (20+), plus coverage for 009/010/011/012 behaviors.
// org-008's dedicated suite lives in tests/fail_closed.rs.
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_manifest::{
        Authority, Contract, MutationClass, ReceiptPolicy, Transport, MANIFEST_SCHEMA_VERSION,
        RECEIPT_ALGORITHM,
    };

    fn test_manifest(codon: &str, version: &str, granted: Vec<String>) -> OrganelleManifest {
        OrganelleManifest {
            index: 0,
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: format!("test-{codon}"),
            codon: codon.to_string(),
            version: version.to_string(),
            description: "test organelle".to_string(),
            contracts: vec![
                Contract {
                    op: "echo".to_string(),
                    description: "echo input back".to_string(),
                    input_schema: serde_json::json!({"type": "object"}),
                    mutation_class: None,
                    required_capability: None,
                },
                Contract {
                    op: "sealed".to_string(),
                    description: "gated op".to_string(),
                    input_schema: serde_json::json!({"type": "object"}),
                    mutation_class: Some(MutationClass::Write),
                    required_capability: Some("te.write".to_string()),
                },
                Contract {
                    op: "boom".to_string(),
                    description: "always fails".to_string(),
                    input_schema: serde_json::json!({"type": "object"}),
                    mutation_class: None,
                    required_capability: None,
                },
            ],
            authority: Authority {
                mutation_class: MutationClass::ReadOnly,
                declared_valence: Valence::Candidate,
                required_capability: None,
                granted_capabilities: granted,
            },
            transports: vec![Transport::Native],
            receipt_policy: ReceiptPolicy {
                content_addressed: true,
                algorithm: RECEIPT_ALGORITHM.to_string(),
                chain: true,
            },
        }
    }

    // -- C6: identity pinning at the registration boundary -------------

    #[test]
    fn identity_pin_gates_registration() {
        let manifest = test_manifest("pi", "1.0.0", vec![]);
        let id = manifest.tool_identity();
        let echo = Echo {
            manifest: manifest.clone(),
            tag: "pi".to_string(),
        };

        // No pin: registration proceeds, identity is reported.
        let host = Host::new();
        host.register(Arc::new(Echo {
            manifest: manifest.clone(),
            tag: "pi".to_string(),
        }))
        .expect("unpinned registration");
        let reported = host.tool_identity_of("pi").expect("identity reported");
        assert_eq!(reported.fqn, "test-pi@1.0.0");
        assert_eq!(reported.digest, id.digest);

        // A correct pin admits the same manifest.
        let host = Host::new();
        host.pin_tool_identity(ToolIdentityPin {
            fqn: id.fqn.clone(),
            digest: id.digest.clone(),
        });
        host.register(Arc::new(echo))
            .expect("pin-matching registration");

        // A pin whose digest does not match refuses registration —
        // the tool never enters the registry.
        let host = Host::new();
        host.pin_tool_identity(ToolIdentityPin {
            fqn: id.fqn.clone(),
            digest: "0".repeat(64),
        });
        let err = host
            .register(Arc::new(Echo {
                manifest: manifest.clone(),
                tag: "pi".to_string(),
            }))
            .unwrap_err();
        assert!(err.iter().any(|e| e.field == "identity.digest"), "{err:?}");
        assert!(host.tool_identity_of("pi").is_none());

        // A pin for a different identity does not gate this one.
        let host = Host::new();
        host.pin_tool_identity(ToolIdentityPin {
            fqn: "other-tool@9.9.9".to_string(),
            digest: "0".repeat(64),
        });
        host.register(Arc::new(Echo {
            manifest,
            tag: "pi".to_string(),
        }))
        .expect("unrelated pin does not gate");
    }

    struct Echo {
        manifest: OrganelleManifest,
        tag: String,
    }

    impl Organelle for Echo {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }
        fn handle(
            &self,
            _ctx: &CallContext,
            _host: &dyn HostRef,
            op: &str,
            input: Value,
        ) -> Result<Value, OrganelleError> {
            match op {
                "echo" => Ok(serde_json::json!({"tag": self.tag, "input": input})),
                "sealed" => Ok(serde_json::json!({"sealed": true})),
                "boom" => Err(OrganelleError::failed("deliberate failure")),
                _ => Err(OrganelleError::not_found(format!("no such op {op}"))),
            }
        }
    }

    /// Organelle that calls another organelle through the host (org-011).
    /// P1: threads the outer invocation's trace id so the host resolves
    /// the caller's routed version (not blindly the latest).
    struct Caller {
        manifest: OrganelleManifest,
        target_codon: String,
        target_op: String,
    }

    impl Organelle for Caller {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }
        fn handle(
            &self,
            ctx: &CallContext,
            host: &dyn HostRef,
            op: &str,
            input: Value,
        ) -> Result<Value, OrganelleError> {
            assert_eq!(op, "relay");
            // P1: thread the outer invocation's trace id so the host
            // re-resolves the caller's routed version, not blindly latest.
            host.call_organelle(
                &self.manifest.codon,
                &ctx.trace_id,
                &self.target_codon,
                &self.target_op,
                input,
            )
        }
    }

    fn caller(codon: &str, granted: Vec<String>, target_codon: &str, target_op: &str) -> Caller {
        Caller {
            manifest: caller_manifest(codon, granted),
            target_codon: target_codon.to_string(),
            target_op: target_op.to_string(),
        }
    }

    fn caller_manifest(codon: &str, granted: Vec<String>) -> OrganelleManifest {
        let mut m = test_manifest(codon, "1.0.0", granted);
        m.name = format!("test-{codon}");
        m.contracts = vec![Contract {
            op: "relay".to_string(),
            description: "relay to te.sealed".to_string(),
            input_schema: serde_json::json!({"type": "object"}),
            mutation_class: None,
            required_capability: None,
        }];
        m
    }

    fn echo_host() -> Arc<Host> {
        let h = Host::new();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "1.0.0", vec![]),
            tag: "v1".into(),
        }))
        .unwrap();
        h
    }

    fn ctx() -> CallContext {
        CallContext::new("test", vec![])
    }

    fn ctx_with(caps: &[&str]) -> CallContext {
        CallContext::new("test", caps.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn register_valid_ok() {
        let h = echo_host();
        assert_eq!(h.list_manifests().len(), 1);
        assert_eq!(h.list_manifests()[0].codon, "te");
    }

    #[test]
    fn register_invalid_manifest_rejected() {
        // Write authority, no capability anywhere -> fail-closed at registration.
        let h = Host::new();
        let mut m = test_manifest("xx", "1.0.0", vec![]);
        m.authority.mutation_class = MutationClass::Write;
        m.authority.required_capability = None;
        for c in &mut m.contracts {
            c.mutation_class = Some(MutationClass::Write);
            c.required_capability = None;
        }
        let e = Echo {
            manifest: m,
            tag: "x".into(),
        };
        assert!(h.register(Arc::new(e)).is_err());
        assert_eq!(h.list_manifests().len(), 0);
    }

    #[test]
    fn register_duplicate_version_rejected() {
        let h = echo_host();
        let dup = Echo {
            manifest: test_manifest("te", "1.0.0", vec![]),
            tag: "dup".into(),
        };
        assert!(h.register(Arc::new(dup)).is_err());
    }

    #[test]
    fn register_codon_collision_rejected() {
        let h = echo_host();
        let mut m = test_manifest("te", "1.0.0", vec![]);
        m.name = "different-name".to_string();
        let e = Echo {
            manifest: m,
            tag: "x".into(),
        };
        assert!(h.register(Arc::new(e)).is_err());
    }

    fn numbered(codon: &str, version: &str, index: u16) -> Echo {
        let mut m = test_manifest(codon, version, vec![]);
        m.index = index;
        Echo {
            manifest: m,
            tag: codon.to_string(),
        }
    }

    #[test]
    fn index_collision_rejected_same_codon_version_ok() {
        let h = Host::new();
        h.register(Arc::new(numbered("aa", "1.0.0", 166))).unwrap();
        // A different codon claiming 166 is refused, naming the owner.
        let err = h
            .register(Arc::new(numbered("bb", "1.0.0", 166)))
            .unwrap_err();
        assert!(err.iter().any(|e| e.field == "index"), "{err:?}");
        assert_eq!(h.codon_for_index(166).as_deref(), Some("aa"));
        // Same codon, new version, same number: legal versioning.
        h.register(Arc::new(numbered("aa", "2.0.0", 166))).unwrap();
        // Renumbering (or un-numbering) by a later version: refused.
        assert!(h.register(Arc::new(numbered("aa", "3.0.0", 167))).is_err());
        assert!(h.register(Arc::new(numbered("aa", "3.0.0", 0))).is_err());
        assert_eq!(h.codon_for_index(0), None);
        assert_eq!(h.codon_for_index(999), None);
    }

    #[test]
    fn call_by_index_and_order_sequence_dispatch_native() {
        let h = Host::new();
        h.register(Arc::new(numbered("aa", "1.0.0", 1))).unwrap();
        h.register(Arc::new(numbered("bb", "1.0.0", 2))).unwrap();
        h.register(Arc::new(numbered("cc", "1.0.0", 166))).unwrap();
        let out = h
            .call_by_index(&ctx(), 166, "echo", serde_json::json!({"x": 1}))
            .unwrap();
        assert_eq!(out.output["tag"], serde_json::json!("cc"));
        // Order with duplicates: 1-2-2-166 happens, in order.
        let steps: Vec<(u16, &str, Value)> = [1u16, 2, 2, 166]
            .iter()
            .map(|i| (*i, "echo", serde_json::json!({})))
            .collect();
        let outs = h.call_order(&ctx(), &steps).unwrap();
        let tags: Vec<&str> = outs
            .iter()
            .map(|o| o.output["tag"].as_str().unwrap())
            .collect();
        assert_eq!(tags, vec!["aa", "bb", "bb", "cc"]);
        // Unknown number: receipted denial, chain stops there.
        let e = h
            .call_by_index(&ctx(), 150, "echo", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(
            e.reason.contains("unknown organelle index 150"),
            "{}",
            e.reason
        );
        assert!(!e.receipt_id.is_empty());
        let bad: Vec<(u16, &str, Value)> = vec![
            (1, "echo", serde_json::json!({})),
            (150, "echo", serde_json::json!({})),
            (2, "echo", serde_json::json!({})),
        ];
        assert!(h.call_order(&ctx(), &bad).is_err());
    }

    #[test]
    fn call_ok_emits_receipt() {
        let h = echo_host();
        let out = h
            .call(&ctx(), "te", "echo", serde_json::json!({"a": 1}))
            .unwrap();
        assert_eq!(out.output["tag"], serde_json::json!("v1"));
        let rs = h.receipts();
        assert_eq!(rs.len(), 2); // registration + invocation
        let r = rs.last().unwrap();
        assert_eq!(r.verdict, CallVerdict::Ok);
        assert_eq!(r.codon, "te");
        assert_eq!(r.output_hash, hash_value_total(&out.output));
        assert!(!r.id.is_empty());
        // P1: the result carries the EXACT receipt id of this invocation —
        // no global "latest receipt" read is needed or used.
        assert_eq!(out.receipt_id, r.id);
    }

    #[test]
    fn call_unknown_codon_denied_and_receipted() {
        let h = echo_host();
        let e = h
            .call(&ctx(), "zz", "echo", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(!e.receipt_id.is_empty());
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.id, e.receipt_id);
        assert_eq!(r.verdict, CallVerdict::Denied);
        assert!(r.output_hash.starts_with("denied:"));
    }

    #[test]
    fn call_unknown_op_denied_and_receipted() {
        let h = echo_host();
        let e = h
            .call(&ctx(), "te", "nope", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("unknown op"));
        assert!(!e.receipt_id.is_empty());
    }

    #[test]
    fn call_missing_capability_denied_and_receipted() {
        let h = echo_host();
        let e = h
            .call(&ctx(), "te", "sealed", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("te.write"));
        // With the capability it passes.
        let out = h
            .call(
                &ctx_with(&["te.write"]),
                "te",
                "sealed",
                serde_json::json!({}),
            )
            .unwrap();
        assert_eq!(out.output["sealed"], serde_json::json!(true));
    }

    // -- P0: call_with_grant — authority only from trusted grants --------

    fn grant_ctx_caps(h: &Host, caller: &str, caps: &[&str]) -> String {
        h.issue_grant(caller, caps.iter().map(|s| s.to_string()).collect(), 300)
    }

    #[test]
    fn grant_call_derives_caps_from_grant_only() {
        let h = echo_host();
        // Grant confers te.write -> gated op passes.
        let g = grant_ctx_caps(&h, "ext", &["te.write"]);
        let out = h
            .call_with_grant(
                &g,
                Some("ext"),
                Transport::Native,
                "te",
                "sealed",
                serde_json::json!({}),
            )
            .unwrap();
        assert_eq!(out.output["sealed"], serde_json::json!(true));
        // Grant without the capability -> denied by the host's authorize().
        let g2 = grant_ctx_caps(&h, "ext", &[]);
        let e = h
            .call_with_grant(
                &g2,
                Some("ext"),
                Transport::Native,
                "te",
                "sealed",
                serde_json::json!({}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("te.write"));
        assert!(!e.receipt_id.is_empty());
    }

    #[test]
    fn grant_call_tampered_denied_and_receipted() {
        let h = echo_host();
        let g = grant_ctx_caps(&h, "ext", &["te.write"]);
        let (payload_hex, tag) = g.split_once('.').unwrap();
        let mut chars: Vec<char> = payload_hex.chars().collect();
        chars[0] = if chars[0] == '0' { '1' } else { '0' };
        let forged = format!("{}.{}", chars.into_iter().collect::<String>(), tag);
        let e = h
            .call_with_grant(
                &forged,
                Some("ext"),
                Transport::Native,
                "te",
                "echo",
                serde_json::json!({}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("signature"));
        assert!(!e.receipt_id.is_empty());
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.id, e.receipt_id);
        assert_eq!(r.verdict, CallVerdict::Denied);
    }

    #[test]
    fn grant_call_wrong_caller_denied() {
        let h = echo_host();
        let g = grant_ctx_caps(&h, "alice", &["te.write"]);
        let e = h
            .call_with_grant(
                &g,
                Some("mallory"),
                Transport::Native,
                "te",
                "sealed",
                serde_json::json!({}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("does not match grant subject"));
    }

    #[test]
    fn grant_call_missing_denied_receipt_never_allowed() {
        let h = echo_host();
        for grant in ["", "garbage", "a.b"] {
            let e = h
                .call_with_grant(
                    grant,
                    Some("ext"),
                    Transport::Native,
                    "te",
                    "echo",
                    serde_json::json!({}),
                )
                .unwrap_err();
            assert_eq!(e.verdict, CallVerdict::Denied, "grant {grant:?}");
        }
    }

    #[test]
    fn grant_call_single_use_replay_denied() {
        let h = echo_host();
        let g = h.issue_single_use_grant("ext", vec!["te.write".to_string()], 300);
        assert!(h
            .call_with_grant(
                &g,
                Some("ext"),
                Transport::Native,
                "te",
                "sealed",
                serde_json::json!({})
            )
            .is_ok());
        let e = h
            .call_with_grant(
                &g,
                Some("ext"),
                Transport::Native,
                "te",
                "sealed",
                serde_json::json!({}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("replay"));
    }

    #[test]
    fn grant_expired_denied() {
        let h = echo_host();
        let g = h.issue_grant("ext", vec!["te.write".to_string()], 0);
        let e = h
            .call_with_grant(
                &g,
                Some("ext"),
                Transport::Native,
                "te",
                "sealed",
                serde_json::json!({}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("expired"));
    }

    #[test]
    fn call_bad_input_rejected_not_denied() {
        let h = Host::new();
        let mut m = test_manifest("sj", "1.0.0", vec![]);
        m.contracts[0].input_schema = serde_json::json!({"type": "object", "required": ["key"], "properties": {"key": {"type": "string"}}});
        h.register(Arc::new(Echo {
            manifest: m,
            tag: "s".into(),
        }))
        .unwrap();
        let e = h
            .call(&ctx(), "sj", "echo", serde_json::json!({"wrong": 1}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Rejected);
        assert!(e.reason.contains("rejected"));
        let r = h.receipts().last().unwrap().clone();
        assert!(r.output_hash.starts_with("rejected:"));
    }

    #[test]
    fn call_organelle_failure_failed_and_receipted() {
        let h = echo_host();
        let e = h
            .call(&ctx(), "te", "boom", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Failed);
        assert!(e.reason.contains("deliberate failure"));
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.valence, Valence::Disproven);
        assert!(r.output_hash.starts_with("failed:"));
    }

    #[test]
    fn no_silent_pass_every_call_receipted() {
        let h = echo_host();
        let before = h.receipts().len();
        let _ = h.call(&ctx(), "te", "echo", serde_json::json!({}));
        let _ = h.call(&ctx(), "zz", "echo", serde_json::json!({}));
        let _ = h.call(&ctx(), "te", "nope", serde_json::json!({}));
        let _ = h.call(&ctx(), "te", "sealed", serde_json::json!({}));
        let _ = h.call(&ctx(), "te", "boom", serde_json::json!({}));
        assert_eq!(h.receipts().len(), before + 5);
    }

    #[test]
    fn receipt_chain_verifies() {
        let h = echo_host();
        let _ = h.call(&ctx(), "te", "echo", serde_json::json!({}));
        let _ = h.call(&ctx(), "zz", "echo", serde_json::json!({}));
        assert!(h.verify_chain().unwrap() >= 3);
    }

    #[test]
    fn receipt_ids_are_content_addresses() {
        let h = echo_host();
        let _ = h
            .call(&ctx(), "te", "echo", serde_json::json!({"a": 1}))
            .unwrap();
        let r = h.receipts().last().unwrap().clone();
        // Recompute: same body -> same id.
        let again = r.compute_id();
        assert_eq!(again, r.id);
    }

    #[test]
    fn emit_receipts_batch_differential_vs_individual_append() {
        // Row 4: group commit through the host must be
        // indistinguishable from per-receipt emission — same ids,
        // same seq/prev chain, same head, byte-identical log file —
        // differing only in sync count. Identical shells (fixed ts)
        // into two fresh hosts with durable logs.
        fn shell(i: usize) -> Receipt {
            Receipt {
                id: String::new(),
                ts: "2026-01-01T00:00:00Z".to_string(),
                seq: 0,
                kind: ReceiptKind::Checkpoint,
                codon: "te".to_string(),
                op: format!("batch-{i}"),
                manifest_version: "1.0.0".to_string(),
                caller: "test".to_string(),
                granted_capabilities: Vec::new(),
                transport: None,
                input_hash: "in".to_string(),
                output_hash: "out".to_string(),
                verdict: CallVerdict::Ok,
                valence: Valence::Candidate,
                typed_outcome: None,
                prev: String::new(),
                note: Some(format!("n{i}")),
            }
        }
        fn host_with_log(tag: &str) -> (Arc<Host>, PathBuf) {
            let dir =
                std::env::temp_dir().join(format!("org-host-batch-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let host = Host::new();
            host.set_write_roots(vec![dir.clone()]).unwrap();
            let log = dir.join("receipts.log");
            let outcome = host.enable_receipt_log(log.to_str().unwrap()).unwrap();
            assert_eq!(outcome, RecoveryOutcome::Fresh);
            (host, dir)
        }
        let shells: Vec<Receipt> = (0..16).map(shell).collect();

        let (individual, dir_a) = host_with_log("individual");
        // Empty batch is a denial, not a vacuous ack, and writes nothing.
        assert!(individual.emit_receipts_batch(Vec::new()).is_err());
        assert!(individual.receipts().is_empty());
        let ids_a: Vec<String> = shells
            .iter()
            .cloned()
            .map(|r| individual.emit_receipt(r))
            .collect();

        let (batch, dir_b) = host_with_log("batch");
        let ids_b = batch.emit_receipts_batch(shells).unwrap();

        assert_eq!(ids_a, ids_b, "batch ack ids == individual ids");
        let chain = |h: &Host| {
            h.receipts()
                .iter()
                .map(|r| (r.seq, r.prev.clone(), r.id.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(chain(&individual), chain(&batch));
        assert_eq!(
            individual.last_receipt().unwrap().id,
            batch.last_receipt().unwrap().id,
            "identical chain head"
        );
        assert_eq!(individual.verify_chain().unwrap(), 16);
        assert_eq!(batch.verify_chain().unwrap(), 16);
        assert_eq!(
            std::fs::read(dir_a.join("receipts.log")).unwrap(),
            std::fs::read(dir_b.join("receipts.log")).unwrap(),
            "durable log bytes identical: batch framing == append framing"
        );
        // Both logs reload clean with the same head (acked = durable).
        drop(individual);
        drop(batch);
        for dir in [&dir_a, &dir_b] {
            let host = Host::new();
            host.set_write_roots(vec![dir.clone()]).unwrap();
            let outcome = host
                .enable_receipt_log(dir.join("receipts.log").to_str().unwrap())
                .unwrap();
            assert_eq!(outcome, RecoveryOutcome::Loaded { count: 16 });
            assert_eq!(host.last_receipt().unwrap().id, *ids_a.last().unwrap());
        }
        let _ = std::fs::remove_dir_all(&dir_a);
        let _ = std::fs::remove_dir_all(&dir_b);
    }

    #[test]
    fn profile_gates_calls() {
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("aa", "1.0.0", vec![]),
            tag: "a".into(),
        }))
        .unwrap();
        h.create_profile("small", vec!["te".to_string()]).unwrap();
        h.activate_profile("small").unwrap();
        assert_eq!(h.active_profile().as_deref(), Some("small"));
        assert!(h.call(&ctx(), "te", "echo", serde_json::json!({})).is_ok());
        let e = h
            .call(&ctx(), "aa", "echo", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("profile"));
    }

    #[test]
    fn profile_rollback_restores() {
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("aa", "1.0.0", vec![]),
            tag: "a".into(),
        }))
        .unwrap();
        h.create_profile("small", vec!["te".to_string()]).unwrap();
        h.activate_profile("small").unwrap();
        assert!(h.call(&ctx(), "aa", "echo", serde_json::json!({})).is_err());
        h.rollback_profile().unwrap();
        assert_eq!(h.active_profile(), None);
        assert!(h.call(&ctx(), "aa", "echo", serde_json::json!({})).is_ok());
        // Control-plane actions are receipted too.
        assert!(h
            .receipts()
            .iter()
            .any(|r| r.kind == ReceiptKind::ProfileActivate));
        assert!(h
            .receipts()
            .iter()
            .any(|r| r.kind == ReceiptKind::ProfileRollback));
    }

    #[test]
    fn profile_errors() {
        let h = echo_host();
        assert!(h.create_profile("bad", vec!["zz".to_string()]).is_err());
        assert!(h.activate_profile("nope").is_err());
        assert!(h.rollback_profile().is_err());
    }

    #[test]
    fn two_versions_coexist_and_latest_wins() {
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "2.0.0", vec![]),
            tag: "v2".into(),
        }))
        .unwrap();
        let out = h.call(&ctx(), "te", "echo", serde_json::json!({})).unwrap();
        assert_eq!(out.output["tag"], serde_json::json!("v2"));
    }

    #[test]
    fn route_pinned_selects_version() {
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "2.0.0", vec![]),
            tag: "v2".into(),
        }))
        .unwrap();
        h.set_route("te", RoutePolicy::Pinned("1.0.0".to_string()))
            .unwrap();
        let out = h.call(&ctx(), "te", "echo", serde_json::json!({})).unwrap();
        assert_eq!(out.output["tag"], serde_json::json!("v1"));
    }

    #[test]
    fn route_split_is_deterministic() {
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "2.0.0", vec![]),
            tag: "v2".into(),
        }))
        .unwrap();
        h.set_route("te", RoutePolicy::Split { v2_percent: 0 })
            .unwrap();
        for _ in 0..5 {
            let out = h.call(&ctx(), "te", "echo", serde_json::json!({})).unwrap();
            assert_eq!(out.output["tag"], serde_json::json!("v1"));
        }
        h.set_route("te", RoutePolicy::Split { v2_percent: 100 })
            .unwrap();
        for _ in 0..5 {
            let out = h.call(&ctx(), "te", "echo", serde_json::json!({})).unwrap();
            assert_eq!(out.output["tag"], serde_json::json!("v2"));
        }
        assert!(h
            .set_route("te", RoutePolicy::Split { v2_percent: 101 })
            .is_err());
    }

    #[test]
    fn route_rollback_restores_previous() {
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "2.0.0", vec![]),
            tag: "v2".into(),
        }))
        .unwrap();
        h.set_route("te", RoutePolicy::Pinned("1.0.0".to_string()))
            .unwrap();
        let t0 = std::time::Instant::now();
        h.rollback_route("te").unwrap();
        let dt = t0.elapsed();
        assert!(dt.as_secs() < 60, "rollback must be < 60s");
        let out = h.call(&ctx(), "te", "echo", serde_json::json!({})).unwrap();
        assert_eq!(out.output["tag"], serde_json::json!("v2")); // back to Latest
        assert!(h
            .receipts()
            .iter()
            .any(|r| r.kind == ReceiptKind::RouteRollback));
    }

    #[test]
    fn set_route_errors() {
        let h = echo_host();
        assert!(h.set_route("zz", RoutePolicy::Latest).is_err());
        assert!(h
            .set_route("te", RoutePolicy::Pinned("9.9.9".to_string()))
            .is_err());
        assert!(h.rollback_route("te").is_err());
    }

    #[test]
    fn organelle_to_organelle_granted_ok() {
        let h = echo_host();
        h.register(Arc::new(caller(
            "ca",
            vec!["te.write".to_string()],
            "te",
            "sealed",
        )))
        .unwrap();
        let out = h
            .call(&ctx_with(&[]), "ca", "relay", serde_json::json!({}))
            .unwrap();
        assert_eq!(out.output["sealed"], serde_json::json!(true));
        assert!(h.boundary_denials().is_empty());
    }

    #[test]
    fn organelle_to_organelle_denied_and_logged() {
        let h = echo_host();
        h.register(Arc::new(caller("cb", vec![], "te", "sealed")))
            .unwrap();
        let e = h
            .call(&ctx(), "cb", "relay", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Failed); // relay itself failed: boundary denial inside
        assert!(e.reason.contains("lacks granted capability"));
        let denials = h.boundary_denials();
        assert_eq!(denials.len(), 1);
        assert_eq!(denials[0].caller_codon, "cb");
        assert_eq!(denials[0].target_codon, "te");
        assert!(!denials[0].receipt_id.is_empty());
    }

    #[test]
    fn list_manifests_returns_routed_version() {
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "2.0.0", vec![]),
            tag: "v2".into(),
        }))
        .unwrap();
        let ms = h.list_manifests();
        assert_eq!(ms.len(), 1);
        assert_eq!(ms[0].version, "2.0.0");
        h.set_route("te", RoutePolicy::Pinned("1.0.0".to_string()))
            .unwrap();
        assert_eq!(h.list_manifests()[0].version, "1.0.0");
    }

    #[test]
    fn host_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Host>();
        let h = echo_host();
        let h2 = h.clone();
        let t = std::thread::spawn(move || {
            h2.call(&ctx(), "te", "echo", serde_json::json!({}))
                .unwrap()
        });
        t.join().unwrap();
        assert!(h.verify_chain().is_ok());
    }

    // -- lifecycle: suspend / checkpoint / kill ---------------------------

    /// Stateful organelle with overridden lifecycle hooks.
    struct Counter {
        manifest: OrganelleManifest,
        count: std::sync::atomic::AtomicU64,
        killed: std::sync::atomic::AtomicBool,
    }

    impl Organelle for Counter {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }
        fn handle(
            &self,
            _ctx: &CallContext,
            _host: &dyn HostRef,
            op: &str,
            input: Value,
        ) -> Result<Value, OrganelleError> {
            match op {
                "inc" => {
                    let n = self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    Ok(serde_json::json!({"count": n, "input": input}))
                }
                _ => Err(OrganelleError::not_found(format!("no such op {op}"))),
            }
        }
        fn suspend(&self) -> Checkpoint {
            let n = self.count.load(std::sync::atomic::Ordering::SeqCst);
            Checkpoint {
                codon: self.manifest().codon,
                ts: utc_now_iso(),
                bytes: serde_json::to_vec(&serde_json::json!({"count": n})).unwrap(),
                ephemeral: false,
            }
        }
        fn kill(&self) {
            self.killed.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn counter_host() -> (Arc<Host>, Arc<Counter>) {
        let h = Host::new();
        let mut m = test_manifest("ct", "1.0.0", vec![]);
        m.contracts.push(Contract {
            op: "inc".to_string(),
            description: "increment counter".to_string(),
            input_schema: serde_json::json!({"type": "object"}),
            mutation_class: None,
            required_capability: None,
        });
        let c = Arc::new(Counter {
            manifest: m,
            count: std::sync::atomic::AtomicU64::new(0),
            killed: std::sync::atomic::AtomicBool::new(false),
        });
        h.register(c.clone()).unwrap();
        (h, c)
    }

    #[test]
    fn suspend_captures_checkpoint_and_receipts_it() {
        let (h, _) = counter_host();
        // Mutate state so the checkpoint is non-trivial.
        for _ in 0..3 {
            h.call(&ctx(), "ct", "inc", serde_json::json!({})).unwrap();
        }
        let before = h.receipts().len();
        let cp = h.suspend("ct").unwrap();
        // Checkpoint bytes round-trip: state survives serialization.
        assert!(!cp.ephemeral);
        let body: Value = serde_json::from_slice(&cp.bytes).unwrap();
        assert_eq!(body["count"], serde_json::json!(3));
        assert_eq!(cp.codon, "ct");
        // Exactly 2 receipts: Suspend then Checkpoint.
        let new = &h.receipts()[before..];
        assert_eq!(new.len(), 2);
        assert_eq!(new[0].kind, ReceiptKind::Suspend);
        assert_eq!(new[0].verdict, CallVerdict::Ok);
        assert_eq!(new[1].kind, ReceiptKind::Checkpoint);
        // Checkpoint receipt commits to the exact checkpoint bytes.
        assert_eq!(new[1].output_hash, sha256_hex(&cp.bytes));
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn kill_is_suspend_first_with_final_kill_receipt() {
        let (h, c) = counter_host();
        let _ = h.call(&ctx(), "ct", "inc", serde_json::json!({})).unwrap();
        let before = h.receipts().len();
        h.kill("ct").unwrap();
        // The organelle's kill hook ran (not a silent host-side teardown).
        assert!(c.killed.load(std::sync::atomic::Ordering::SeqCst));
        // 3 receipts: Suspend, Checkpoint (from the suspend-first), Kill last.
        let new = &h.receipts()[before..];
        assert_eq!(new.len(), 3);
        assert_eq!(new[0].kind, ReceiptKind::Suspend);
        assert_eq!(new[1].kind, ReceiptKind::Checkpoint);
        assert_eq!(new[2].kind, ReceiptKind::Kill);
        assert_eq!(new[2].verdict, CallVerdict::Ok);
        assert_eq!(new[2].codon, "ct");
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn kill_unknown_codon_errors_cleanly_with_receipt() {
        let h = echo_host();
        let before = h.receipts().len();
        let e = h.kill("zz").unwrap_err();
        assert!(e.contains("unknown organelle codon"), "got: {e}");
        assert!(
            e.contains("receipt"),
            "error must carry the receipt id: {e}"
        );
        // Fail-closed: exactly one denial receipt, chain still green.
        let new = &h.receipts()[before..];
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].kind, ReceiptKind::Kill);
        assert_eq!(new[0].verdict, CallVerdict::Denied);
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn suspend_unknown_codon_errors_cleanly_with_receipt() {
        let h = echo_host();
        let before = h.receipts().len();
        let e = h.suspend("zz").unwrap_err();
        assert!(e.contains("unknown organelle codon"), "got: {e}");
        assert!(
            e.contains("receipt"),
            "error must carry the receipt id: {e}"
        );
        let new = &h.receipts()[before..];
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].kind, ReceiptKind::Suspend);
        assert_eq!(new[0].verdict, CallVerdict::Denied);
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn default_lifecycle_hooks_are_ephemeral_and_noop() {
        // Echo overrides neither hook: existing organelles compile untouched
        // and suspend as ephemeral.
        let h = echo_host();
        let before = h.receipts().len();
        let cp = h.suspend("te").unwrap();
        assert!(cp.ephemeral);
        assert!(cp.bytes.is_empty());
        h.kill("te").unwrap(); // default kill(): no-op, still receipted
        let new = &h.receipts()[before..];
        assert_eq!(new.len(), 2 + 3); // suspend(2) + kill(3)
        assert_eq!(new[4].kind, ReceiptKind::Kill);
        assert!(h.verify_chain().is_ok());
    }

    // -- P1: bind identity, version, authority to each invocation --------

    /// Manifest helper for the version-skew tests: the "sealed" op
    /// requires `sealed_cap` (`None` = read-only, no cap required).
    fn skew_manifest(codon: &str, version: &str, sealed_cap: Option<&str>) -> OrganelleManifest {
        let mut m = test_manifest(codon, version, vec![]);
        for c in &mut m.contracts {
            if c.op == "sealed" {
                c.required_capability = sealed_cap.map(|s| s.to_string());
                if sealed_cap.is_none() {
                    // Write with no capability is fail-closed at
                    // registration; drop to the inherited ReadOnly.
                    c.mutation_class = None;
                }
            }
        }
        m
    }

    fn skew_host() -> Arc<Host> {
        let h = Host::new();
        // v1 (will be pinned/routed): sealed requires "te.v1cap".
        h.register(Arc::new(Echo {
            manifest: skew_manifest("sk", "1.0.0", Some("te.v1cap")),
            tag: "v1".into(),
        }))
        .unwrap();
        // v2 (latest): sealed requires nothing.
        h.register(Arc::new(Echo {
            manifest: skew_manifest("sk", "2.0.0", None),
            tag: "v2".into(),
        }))
        .unwrap();
        h.set_route("sk", RoutePolicy::Pinned("1.0.0".to_string()))
            .unwrap();
        h
    }

    #[test]
    fn version_skew_boundary_and_execution_use_same_version() {
        // The attack: authorize one implementation, execute another. The
        // old code authorized organelle->organelle calls against
        // `vs.last()` (always the latest, here v2 with no capability
        // requirement) but executed the routed version (v1, which requires
        // "te.v1cap") — the boundary passed while execution ran under a
        // stricter policy. Post-fix both consult the single resolved v1.
        let h = skew_host();
        h.register(Arc::new(caller("ca", vec![], "sk", "sealed")))
            .unwrap();
        let e = h
            .call(&ctx(), "ca", "relay", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Failed); // relay failed: boundary denial inside
        assert!(
            e.reason.contains("lacks granted capability"),
            "got: {}",
            e.reason
        );
        // The boundary denied against the ROUTED version's policy and
        // logged it (pre-fix: no boundary denial — it passed on v2).
        let denials = h.boundary_denials();
        assert_eq!(denials.len(), 1);
        assert!(
            denials[0].reason.contains("te.v1cap"),
            "got: {}",
            denials[0].reason
        );
        assert!(
            denials[0].reason.contains("1.0.0"),
            "got: {}",
            denials[0].reason
        );
        // The denial receipt carries the established binding: the resolved
        // version is 1.0.0 (not "-"), caller identity is bound, and the
        // membrane-internal call records no surface transport.
        let r = h
            .receipts()
            .iter()
            .find(|r| r.id == denials[0].receipt_id)
            .unwrap()
            .clone();
        assert_eq!(r.manifest_version, "1.0.0");
        assert_eq!(r.caller, "organelle:ca");
        assert_eq!(r.codon, "sk");
        assert!(r.granted_capabilities.is_empty());
        assert_eq!(r.transport, None);
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn version_skew_authorize_and_execute_agree_on_routed_version() {
        // Positive control: with the v1 capability granted, the boundary
        // authorizes on v1's policy AND v1 executes — one version, one
        // binding, end to end.
        let h = skew_host();
        h.register(Arc::new(caller(
            "cb",
            vec!["te.v1cap".to_string()],
            "sk",
            "sealed",
        )))
        .unwrap();
        let out = h
            .call(&ctx(), "cb", "relay", serde_json::json!({}))
            .unwrap();
        assert_eq!(out.output["sealed"], serde_json::json!(true));
        assert!(h.boundary_denials().is_empty());
        let r = h
            .receipts()
            .iter()
            .find(|r| r.kind == ReceiptKind::Invocation && r.codon == "sk")
            .unwrap()
            .clone();
        assert_eq!(r.verdict, CallVerdict::Ok);
        assert_eq!(r.manifest_version, "1.0.0");
        assert_eq!(r.caller, "organelle:cb");
        assert_eq!(r.granted_capabilities, vec!["te.v1cap".to_string()]);
        assert_eq!(r.transport, None); // membrane-internal, not a surface arrival
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn version_bound_once_authorize_and_execute_agree() {
        // Surface path: pinned route — the authorized version IS the
        // executed version, and the receipt says so.
        let h = echo_host();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "2.0.0", vec![]),
            tag: "v2".into(),
        }))
        .unwrap();
        h.set_route("te", RoutePolicy::Pinned("1.0.0".to_string()))
            .unwrap();
        let out = h.call(&ctx(), "te", "echo", serde_json::json!({})).unwrap();
        assert_eq!(out.output["tag"], serde_json::json!("v1")); // executed v1
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.manifest_version, "1.0.0"); // authorized v1
        assert_eq!(r.transport, Some(Transport::Native));
        assert_eq!(r.caller, "test");
        assert!(r.granted_capabilities.is_empty());
    }

    fn rest_only_manifest(codon: &str, version: &str) -> OrganelleManifest {
        let mut m = test_manifest(codon, version, vec![]);
        m.transports = vec![Transport::Rest];
        m
    }

    #[test]
    fn transport_restriction_native_denied_when_not_declared() {
        let h = Host::new();
        h.register(Arc::new(Echo {
            manifest: rest_only_manifest("ro", "1.0.0"),
            tag: "r".into(),
        }))
        .unwrap();
        let e = h
            .call(&ctx(), "ro", "echo", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("not declared"), "got: {}", e.reason);
        assert!(e.reason.contains("native"), "got: {}", e.reason);
        // The refusal is receipted with the arrival transport recorded.
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.verdict, CallVerdict::Denied);
        assert_eq!(r.transport, Some(Transport::Native));
        assert_eq!(r.manifest_version, "-"); // refused before a binding was established
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn transport_restriction_declared_surface_ok() {
        let h = Host::new();
        h.register(Arc::new(Echo {
            manifest: rest_only_manifest("ro", "1.0.0"),
            tag: "r".into(),
        }))
        .unwrap();
        let g = h.issue_grant("ext", vec![], 300);
        let out = h
            .call_with_grant(
                &g,
                Some("ext"),
                Transport::Rest,
                "ro",
                "echo",
                serde_json::json!({"a": 1}),
            )
            .unwrap();
        assert_eq!(out.output["tag"], serde_json::json!("r"));
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.verdict, CallVerdict::Ok);
        // P1: invocation-specific receipt id rides with the result.
        assert_eq!(out.receipt_id, r.id);
        assert_eq!(r.transport, Some(Transport::Rest));
        assert_eq!(r.manifest_version, "1.0.0");
        assert_eq!(r.caller, "ext");
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn transport_restriction_wrong_external_surface_denied() {
        let h = Host::new();
        h.register(Arc::new(Echo {
            manifest: rest_only_manifest("ro", "1.0.0"),
            tag: "r".into(),
        }))
        .unwrap();
        let g = h.issue_grant("ext", vec![], 300);
        let e = h
            .call_with_grant(
                &g,
                Some("ext"),
                Transport::Mcp,
                "ro",
                "echo",
                serde_json::json!({}),
            )
            .unwrap_err();
        assert_eq!(e.verdict, CallVerdict::Denied);
        assert!(e.reason.contains("not declared"), "got: {}", e.reason);
        assert!(e.reason.contains("mcp"), "got: {}", e.reason);
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.transport, Some(Transport::Mcp));
        assert!(!e.receipt_id.is_empty());
    }

    #[test]
    fn manifest_without_transports_rejected_at_registration() {
        // Decision (also documented in authorize()): there is no
        // "unrestricted" manifest. Empty `transports` is fail-closed at
        // registration, so enforcement never faces an ambiguous case.
        let h = Host::new();
        let mut m = test_manifest("nt", "1.0.0", vec![]);
        m.transports = vec![];
        let errs = h
            .register(Arc::new(Echo {
                manifest: m,
                tag: "x".into(),
            }))
            .unwrap_err();
        assert!(
            errs.iter().any(|x| x.field == "transports"),
            "got: {errs:?}"
        );
        assert_eq!(h.list_manifests().len(), 0);
    }

    #[test]
    fn invocation_binding_carried_on_receipt() {
        // The receipt carries the full bound tuple: caller identity,
        // organelle id, resolved version, granted capabilities, transport.
        let h = echo_host();
        let g = h.issue_grant("ext", vec!["te.write".to_string()], 300);
        let out = h
            .call_with_grant(
                &g,
                Some("ext"),
                Transport::Native,
                "te",
                "sealed",
                serde_json::json!({}),
            )
            .unwrap();
        assert_eq!(out.output["sealed"], serde_json::json!(true));
        let r = h.receipts().last().unwrap().clone();
        assert_eq!(r.caller, "ext");
        assert_eq!(r.codon, "te");
        assert_eq!(r.op, "sealed");
        assert_eq!(r.manifest_version, "1.0.0");
        assert_eq!(r.granted_capabilities, vec!["te.write".to_string()]);
        assert_eq!(r.transport, Some(Transport::Native));
        // The receipt id commits to the binding fields.
        assert_eq!(r.compute_id(), r.id);
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn receipt_binding_immutable_and_tamper_evident() {
        // The binding is established pre-execution and immutable after:
        // fetched receipts are clones, and any tampering with the bound
        // fields breaks the content address (verify_chain would fail).
        let h = echo_host();
        let g = h.issue_grant("ext", vec!["te.write".to_string()], 300);
        h.call_with_grant(
            &g,
            Some("ext"),
            Transport::Native,
            "te",
            "sealed",
            serde_json::json!({}),
        )
        .unwrap();
        let stored = h.receipts().last().unwrap().clone();
        // A hostile mutation of a fetched copy is evident: the id no
        // longer recomputes over the tampered body.
        let mut forged = stored.clone();
        forged.granted_capabilities = vec!["admin.*".to_string()];
        forged.manifest_version = "9.9.9".to_string();
        assert_ne!(forged.compute_id(), forged.id);
        // The stored record is untouched and the chain stays green.
        let again = h.receipts().last().unwrap().clone();
        assert_eq!(again.granted_capabilities, vec!["te.write".to_string()]);
        assert_eq!(again.manifest_version, "1.0.0");
        assert_eq!(again.transport, Some(Transport::Native));
        assert!(h.verify_chain().is_ok());
    }

    // -- GO-50 F3: typed-outcome receipt extension -------------------------

    /// Organelle that records a typed outcome during handle(), the way
    /// the typed fabric's erased adapter does.
    struct TypedRecorder {
        manifest: OrganelleManifest,
    }

    impl Organelle for TypedRecorder {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }
        fn handle(
            &self,
            ctx: &CallContext,
            host: &dyn HostRef,
            op: &str,
            input: Value,
        ) -> Result<Value, OrganelleError> {
            match op {
                "echo" => {
                    host.record_typed_outcome(
                        &ctx.trace_id,
                        serde_json::json!({
                            "truth": {"status": "proven", "basis": "test"},
                            "provenance": {
                                "source": "computed_locally",
                                "input_hash": "aa",
                                "produced_by": "tr@1.0.0",
                                "produced_at": "2026-11-18T00:00:00.000000Z"
                            }
                        }),
                    );
                    Ok(input)
                }
                "boom" => Err(OrganelleError::failed("deliberate failure")),
                _ => Err(OrganelleError::not_found(format!("no such op {op}"))),
            }
        }
    }

    #[test]
    fn typed_outcome_attached_to_receipt() {
        let h = Host::new();
        h.register(Arc::new(TypedRecorder {
            manifest: test_manifest("tr", "1.0.0", vec![]),
        }))
        .unwrap();
        let ctx = CallContext::new("test", vec![]);
        let ok = h
            .call(&ctx, "tr", "echo", serde_json::json!({"x": 1}))
            .unwrap();
        let receipt = h.receipt_by_id(&ok.receipt_id).unwrap();
        let typed = receipt.typed_outcome.as_ref().expect("typed outcome");
        assert_eq!(typed["truth"]["status"], serde_json::json!("proven"));
        assert_eq!(
            typed["provenance"]["produced_by"],
            serde_json::json!("tr@1.0.0")
        );
        // The typed outcome is covered by the receipt id hash: tampering
        // with it breaks the content address.
        let mut forged = receipt.clone();
        forged.typed_outcome = Some(serde_json::json!({"truth": {"status": "disproven"}}));
        assert_ne!(forged.compute_id(), forged.id);
        assert!(h.verify_chain().is_ok());
    }

    #[test]
    fn untyped_receipts_have_no_typed_outcome() {
        let h = echo_host();
        let ctx = CallContext::new("test", vec![]);
        let ok = h.call(&ctx, "te", "echo", serde_json::json!({})).unwrap();
        let receipt = h.receipt_by_id(&ok.receipt_id).unwrap();
        assert!(receipt.typed_outcome.is_none());
        // Old-shape receipts (no typed_outcome key at all) still
        // deserialize and still verify: the field defaults to None.
        let old_json = serde_json::json!({
            "id": receipt.id, "ts": receipt.ts, "seq": receipt.seq,
            "kind": "invocation", "codon": "te", "op": "echo",
            "manifest_version": "1.0.0", "caller": "test",
            "granted_capabilities": [], "transport": "native",
            "input_hash": receipt.input_hash,
            "output_hash": receipt.output_hash, "verdict": "ok",
            "valence": "candidate", "prev": receipt.prev, "note": null
        });
        let old: Receipt = serde_json::from_value(old_json).unwrap();
        assert!(old.typed_outcome.is_none());
        assert_eq!(old.compute_id(), old.id);
    }

    #[test]
    fn failed_invocation_carries_no_typed_outcome() {
        let h = Host::new();
        h.register(Arc::new(TypedRecorder {
            manifest: test_manifest("tr", "1.0.0", vec![]),
        }))
        .unwrap();
        let ctx = CallContext::new("test", vec![]);
        let err = h
            .call(&ctx, "tr", "boom", serde_json::json!({}))
            .unwrap_err();
        assert_eq!(err.verdict, CallVerdict::Failed);
        let receipt = h.receipt_by_id(&err.receipt_id).unwrap();
        assert!(receipt.typed_outcome.is_none());
        assert!(h.verify_chain().is_ok());
    }

    // -- F6: hostile review ----------------------------------------------

    /// Organelle that records a typed outcome and then panics — the
    /// F3-G6 stash-leak vector: the stash entry is removed only after
    /// handle() returns, so a panic leaves it behind for a later
    /// call to pick up.
    struct PanicRecorder {
        manifest: OrganelleManifest,
    }

    impl Organelle for PanicRecorder {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }
        fn handle(
            &self,
            ctx: &CallContext,
            host: &dyn HostRef,
            _op: &str,
            _input: Value,
        ) -> Result<Value, OrganelleError> {
            host.record_typed_outcome(
                &ctx.trace_id,
                serde_json::json!({
                    "truth": {"status": "proven", "basis": "test"},
                    "provenance": {
                        "source": "computed_locally",
                        "input_hash": "aa",
                        "produced_by": "pr@1.0.0",
                        "produced_at": "2026-11-18T00:00:00.000000Z"
                    }
                }),
            );
            panic!("f6: handler panics after recording a typed outcome");
        }
    }

    /// F6-H4: a handler that records a typed outcome and then panics
    /// must not leak the stash entry. Trace ids are caller-controlled
    /// on the native path (the dispatcher honors envelope.trace_id),
    /// so a later call reusing the same trace id would pick up the
    /// stale outcome — cross-attributing one invocation's truth and
    /// provenance to another invocation's receipt.
    #[test]
    fn f6_panic_after_record_does_not_leak_stash_entry() {
        let h = Host::new();
        h.register(Arc::new(PanicRecorder {
            manifest: test_manifest("pr", "1.0.0", vec![]),
        }))
        .unwrap();
        h.register(Arc::new(Echo {
            manifest: test_manifest("te", "1.0.0", vec![]),
            tag: "v1".into(),
        }))
        .unwrap();
        let trace = "f6-reused-trace-id".to_string();
        let mut ctx1 = CallContext::new("test", vec![]);
        ctx1.trace_id = trace.clone();
        // The panic still propagates (host behavior preserved); the
        // test only catches it to keep running.
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            h.call(&ctx1, "pr", "echo", serde_json::json!({}))
        }));
        assert!(r.is_err(), "the handler panic must propagate");
        // Same trace id, untyped call: its receipt must carry NO
        // typed outcome (the stale entry must be gone).
        let mut ctx2 = CallContext::new("test", vec![]);
        ctx2.trace_id = trace;
        let ok = h
            .call(&ctx2, "te", "echo", serde_json::json!({"x": 1}))
            .unwrap();
        let receipt = h.receipt_by_id(&ok.receipt_id).unwrap();
        assert!(
            receipt.typed_outcome.is_none(),
            "stale typed outcome leaked across a reused trace id: {:?}",
            receipt.typed_outcome
        );
        assert!(h.verify_chain().is_ok());
    }
}
