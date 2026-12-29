//! pl as an organelle (Tier A native migration).
//!
//! One organelle (`pl`, codon `pl`) exposing the 13 `pl` subcommands as
//! organelle ops, plus `audit_reprobe` (the probe-executing audit mode
//! split out so its ExternalEffect class gates separately from read-only
//! audit). Every op delegates to the same `pl` library the CLI uses —
//! the organelle is a new calling surface, not a reimplementation.
//!
//! Capability units and their real seams (see organelles/MAPPING.md):
//!   claim, assert, checkpoint, repair  — Write (pl.write): PL-1 evidence
//!     records with typed invariants (I7 dup-text, I4 orphan-assertion)
//!   verify, audit_reprobe              — ExternalEffect (pl.probe): probe
//!     execution spawns subprocesses; Http probes egress
//!   status, history, audit, export,
//!   inspect, envelope                  — ReadOnly
//!   bundle, project                    — Write (pl.write), conservative:
//!     read-only sub-ops (bundle verify, project check, envelope verify)
//!     inherit the Write gate rather than splitting the op
//!
//! Execution personality: fs = the PL_LEDGER ledger file + per-call
//! paths (bundle out=/file=, envelope file=, project ledger=/out=);
//! network none for the organelle core (verify/audit_reprobe inherit the
//! probe contract's network behavior, not the organelle's); no secrets.
//! State is file-backed: suspend = no-op; kill = abort in-flight probe.
//! Resource envelope: 2 cpu / 1024 MB / 300 s wall-time.

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MANIFEST_SCHEMA_VERSION, MutationClass, OrganelleManifest,
    RECEIPT_ALGORITHM, ReceiptPolicy, Transport, Valence,
};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::{audit, bundle, checkpoint, envelope, ledger, model, probe, projection, time};

fn obj_schema(props: Value, required: &[&str]) -> Value {
    let mut m = serde_json::Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("properties".into(), props);
    if !required.is_empty() {
        m.insert(
            "required".into(),
            json!(required.iter().collect::<Vec<_>>()),
        );
    }
    Value::Object(m)
}

fn str_prop() -> Value {
    json!({"type": "string"})
}

fn opt_str(input: &Value, key: &str) -> String {
    input
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

fn req_str(input: &Value, key: &str) -> Result<String, OrganelleError> {
    let s = opt_str(input, key);
    if s.is_empty() {
        return Err(OrganelleError::failed(format!(
            "missing required input: {key}"
        )));
    }
    Ok(s)
}

/// Fresh run id per probe execution, mirroring main.rs: 16 bytes of OS
/// entropy, hex. Panics on entropy failure — fail-closed, same as the CLI.
fn run_id() -> String {
    let mut b = [0u8; 16];
    rand::TryRng::try_fill_bytes(&mut rand::rngs::SysRng, &mut b)
        .expect("run_id: OS entropy failure");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The organelle's manifest (also serialized to organelles/pl.manifest.json).
pub fn manifest() -> OrganelleManifest {
    let probe_props = json!({
        "probe_kind": {"type": "string"},
        "probe_exec": {"type": "string"},
        "probe_url": {"type": "string"},
        "probe_method": {"type": "string"},
        "probe_expect_status": {"type": "integer"},
        "probe_expect_body": {"type": "string"},
        "probe_script": {"type": "string"},
        "probe_path": {"type": "string"},
        "probe_hash": {"type": "string"},
        "probe_min_size": {"type": "integer"},
        "probe_send": {"type": "string"},
        "probe_expect": {"type": "string"},
        "probe_expect_json": {"type": "string"},
    });
    let mut assert_props = serde_json::Map::new();
    assert_props.insert("id".into(), str_prop());
    assert_props.insert("state".into(), str_prop());
    assert_props.insert("evidence".into(), str_prop());
    assert_props.insert("target".into(), str_prop());
    for (k, v) in probe_props.as_object().unwrap() {
        assert_props.insert(k.clone(), v.clone());
    }

    let ro = || Contract {
        op: String::new(),
        description: String::new(),
        input_schema: json!({}),
        mutation_class: Some(MutationClass::ReadOnly),
        required_capability: None,
    };
    let wr = || Contract {
        op: String::new(),
        description: String::new(),
        input_schema: json!({}),
        mutation_class: Some(MutationClass::Write),
        required_capability: Some("pl.write".to_string()),
    };
    let mut contracts: Vec<Contract> = Vec::new();
    let mut push = |mut c: Contract, op: &str, desc: &str, schema: Value| {
        c.op = op.to_string();
        c.description = desc.to_string();
        c.input_schema = schema;
        contracts.push(c);
    };

    push(
        wr(),
        "claim",
        "record a claim (I7: dup id with different text rejected)",
        obj_schema(
            json!({"id": {"type": "string"}, "subject": {"type": "string"},
                   "text": {"type": "string"}, "tags": {"type": "string"}}),
            &["id"],
        ),
    );
    push(
        wr(),
        "assert",
        "record an assertion against a claim (I4: orphan assertions rejected; optional probe contract)",
        obj_schema(Value::Object(assert_props), &["id", "state", "evidence"]),
    );
    push(
        Contract {
            op: String::new(),
            description: String::new(),
            input_schema: json!({}),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("pl.probe".to_string()),
        },
        "verify",
        "§22 flow: chain-verify, resolve probe contract, execute, append verification record",
        obj_schema(
            {
                let mut p = serde_json::Map::new();
                p.insert("id".into(), str_prop());
                p.insert("state".into(), str_prop());
                for (k, v) in probe_props.as_object().unwrap() {
                    p.insert(k.clone(), v.clone());
                }
                Value::Object(p)
            },
            &["id"],
        ),
    );
    push(
        ro(),
        "status",
        "audit-gated claim fold: refuses to fold when the ledger fails audit",
        obj_schema(json!({"id": {"type": "string"}}), &[]),
    );
    push(
        ro(),
        "history",
        "per-claim timeline of claim/assertion/verification records",
        obj_schema(json!({"id": {"type": "string"}}), &["id"]),
    );
    push(
        ro(),
        "audit",
        "run audit gates: integrity|semantics|evidence|full (read-only)",
        obj_schema(
            json!({"mode": {"type": "string",
                            "enum": ["integrity", "semantics", "evidence", "full"]}}),
            &[],
        ),
    );
    push(
        Contract {
            op: String::new(),
            description: String::new(),
            input_schema: json!({}),
            mutation_class: Some(MutationClass::ExternalEffect),
            required_capability: Some("pl.probe".to_string()),
        },
        "audit_reprobe",
        "deep binding check: re-execute every verification probe (explicit opt-in, deterministic probes only)",
        obj_schema(json!({}), &[]),
    );
    push(
        ro(),
        "export",
        "dump all ledger entries as a JSON array",
        obj_schema(json!({}), &[]),
    );
    push(
        ro(),
        "inspect",
        "all records for a claim id, as JSON",
        obj_schema(json!({"id": {"type": "string"}}), &["id"]),
    );
    push(
        wr(),
        "checkpoint",
        "append a chain-root checkpoint record",
        obj_schema(json!({}), &[]),
    );
    push(
        ro(),
        "envelope",
        "RECEIPT-ENVELOPE v1: sub=wrap builds an envelope, sub=verify checks a chain",
        obj_schema(
            json!({"sub": {"type": "string", "enum": ["wrap", "verify"]},
                   "actor": {"type": "string"}, "claim_id": {"type": "string"},
                   "status": {"type": "string"}, "payload": {"type": "object"},
                   "prev": {"type": "string"}, "file": {"type": "string"}}),
            &["sub"],
        ),
    );
    push(
        wr(),
        "repair",
        "amputate a truncated tail and append the repair record",
        obj_schema(json!({}), &[]),
    );
    push(
        wr(),
        "bundle",
        "sub=create packages a claim's records (writes file); sub=verify checks a bundle file (read-only sub-op inherits the Write gate)",
        obj_schema(
            json!({"sub": {"type": "string", "enum": ["create", "verify"]},
                   "id": {"type": "string"}, "out": {"type": "string"},
                   "file": {"type": "string"}}),
            &["sub"],
        ),
    );
    push(
        wr(),
        "project",
        "sub=build materializes the RFC 6902 projection (writes file); sub=check verifies it (read-only sub-op inherits the Write gate)",
        obj_schema(
            json!({"sub": {"type": "string", "enum": ["build", "check"]},
                   "ledger": {"type": "string"}, "out": {"type": "string"},
                   "dump_patches": {"type": "string"},
                   "no_full_fallback": {"type": "boolean"},
                   "force_full": {"type": "boolean"}}),
            &["sub"],
        ),
    );

    OrganelleManifest {
        index: 0,
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "pl".to_string(),
        codon: "pl".to_string(),
        version: "0.1.0".to_string(),
        description: "Proof Ledger Protocol PL-1: evidence-protocol ledger with probe verification (organelle)".to_string(),
        contracts,
        authority: Authority {
            mutation_class: MutationClass::Write,
            declared_valence: Valence::Candidate, // stateful ledger + subprocess probes
            required_capability: Some("pl.write".to_string()),
            granted_capabilities: vec!["pl.write".to_string(), "pl.probe".to_string()],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}

pub struct Pl {
    manifest: OrganelleManifest,
    /// Explicit ledger path (gated production mode). `None` = legacy
    /// standalone mode: `PL_LEDGER` env / compiled-in default, no host
    /// approval. Production composition must use
    /// [`organelle_with_ledger`] and must not register the legacy form.
    ledger_path: Option<PathBuf>,
}

/// Legacy standalone organelle (CLI/tests): env/default ledger path,
/// probes unapproved. NOT for production registration (lane3d: pl is
/// not membrane-bound in this form). Row 48: compiled out unless the
/// `legacy-ungated` feature is explicitly enabled (crate tests enable it
/// via dev-dependency self-reference), so production composition cannot
/// register the ungated form by accident — it does not exist to call.
#[cfg(any(test, feature = "legacy-ungated"))]
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Pl {
        manifest: manifest(),
        ledger_path: None,
    })
}

/// Gated production organelle (lane3e): explicit ledger path threaded
/// through every op. Each `handle()` first asks the host to approve
/// the ledger path under its write roots and uses the canonical
/// returned path; Http probes require `approve_egress`; Command/Shell
/// subprocess probes are denied (no host approval primitive exists);
/// File/Contract/UnixSocket probe paths and per-call file paths must
/// resolve under an approved write root. Env/default ledger fallback
/// is unreachable in this mode.
pub fn organelle_with_ledger(path: impl Into<PathBuf>) -> Arc<dyn Organelle> {
    Arc::new(Pl {
        manifest: manifest(),
        ledger_path: Some(path.into()),
    })
}

/// Per-call resolved ledger context.
struct Ctx {
    ledger: String,
    gated: bool,
}

fn load(ctx: &Ctx) -> Result<Vec<Map<String, Value>>, OrganelleError> {
    ledger::read_strict_at(&ctx.ledger)
        .map_err(|e| OrganelleError::failed(format!("ledger read: {e}")))
}

fn append(ctx: &Ctx, m: Map<String, Value>) -> Result<(), OrganelleError> {
    ledger::append_at(&ctx.ledger, m).map_err(|e| OrganelleError::failed(format!("append: {e}")))
}

/// Gated-mode path confinement: approve under host write roots and
/// return the canonical path that must be used (never re-derive).
fn approve_path(ctx: &Ctx, host: &dyn HostRef, raw: &str) -> Result<String, OrganelleError> {
    if !ctx.gated {
        return Ok(raw.to_string());
    }
    let canon = host.approve_write_path(raw)?;
    canon
        .to_str()
        .map(|s| s.to_string())
        .ok_or_else(|| OrganelleError::denied("approved path is not UTF-8"))
}

/// Gated-mode probe approval, checked BEFORE any execution.
fn approve_probe(
    ctx: &Ctx,
    host: &dyn HostRef,
    def: &probe::ProbeDef,
) -> Result<(), OrganelleError> {
    if !ctx.gated {
        return Ok(());
    }
    match def {
        probe::ProbeDef::Http { url, .. } => host.approve_egress(url),
        probe::ProbeDef::Command { .. } | probe::ProbeDef::Shell { .. } => {
            Err(OrganelleError::denied(
                "subprocess probes are denied in gated pl mode: no host approval primitive",
            ))
        }
        probe::ProbeDef::File { path, .. }
        | probe::ProbeDef::Contract { path, .. }
        | probe::ProbeDef::UnixSocket { path, .. } => approve_path(ctx, host, path).map(|_| ()),
    }
}

fn read_gates(entries: &[Map<String, Value>], rep: &mut audit::Report) {
    audit::integrity(entries, rep);
    if rep.ok() {
        audit::semantics(entries, rep);
    }
    if rep.ok() {
        audit::freshness(entries, rep);
    }
}

fn probe_from_input(input: &Value) -> Result<probe::ProbeDef, OrganelleError> {
    let mut kv = BTreeMap::new();
    for (k, v) in input.as_object().cloned().unwrap_or_default() {
        if let Some(s) = v.as_str() {
            kv.insert(k, s.to_string());
        } else if let Some(n) = v.as_i64() {
            kv.insert(k, n.to_string());
        }
    }
    probe::from_kv(&kv).map_err(OrganelleError::failed)
}

fn op_claim(ctx: &Ctx, input: &Value) -> Result<Value, OrganelleError> {
    let id = req_str(input, "id")?;
    let entries = load(ctx)?;
    for e in &entries {
        if e.get("kind").and_then(|v| v.as_str()) == Some("claim")
            && e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
        {
            let same = e.get("text").and_then(|v| v.as_str()).unwrap_or("")
                == opt_str(input, "text").as_str();
            if !same {
                return Err(OrganelleError::failed(format!(
                    "claim {id} exists with different text: open a new claim"
                )));
            }
            return Ok(json!({"id": id, "duplicate": true}));
        }
    }
    let mut m = Map::new();
    m.insert("kind".into(), json!("claim"));
    m.insert("id".into(), json!(id));
    m.insert("subject".into(), json!(opt_str(input, "subject")));
    m.insert("text".into(), json!(opt_str(input, "text")));
    if let Some(t) = input.get("tags") {
        m.insert("tags".into(), t.clone());
    }
    append(ctx, m)?;
    Ok(json!({"id": id, "claimed": true}))
}

fn op_assert(ctx: &Ctx, input: &Value) -> Result<Value, OrganelleError> {
    let id = req_str(input, "id")?;
    let state = req_str(input, "state")?;
    let evidence = req_str(input, "evidence")?;
    if !model::DIMS.contains(&state.as_str()) {
        return Err(OrganelleError::failed(format!(
            "state must be one of {:?}",
            model::DIMS
        )));
    }
    let entries = load(ctx)?;
    let known = entries.iter().any(|e| {
        e.get("kind").and_then(|v| v.as_str()) == Some("claim")
            && e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
    });
    if !known {
        return Err(OrganelleError::failed(format!(
            "orphan assertion: claim {id} does not exist"
        )));
    }
    let mut m = Map::new();
    m.insert("kind".into(), json!("assertion"));
    m.insert("claim_id".into(), json!(id));
    m.insert("state".into(), json!(state));
    m.insert("evidence".into(), json!(evidence));
    if input.get("probe_kind").and_then(|v| v.as_str()).is_some() {
        let d = probe_from_input(input)?;
        m.insert("probe".into(), probe::to_value(&d));
    }
    if let Some(t) = input.get("target") {
        m.insert("target".into(), t.clone());
    }
    append(ctx, m)?;
    Ok(json!({"claim_id": id, "state": state, "asserted": true}))
}

fn op_verify(ctx: &Ctx, host: &dyn HostRef, input: &Value) -> Result<Value, OrganelleError> {
    let id = req_str(input, "id")?;
    let state = opt_str(input, "state");
    let state = if state.is_empty() {
        "proven".to_string()
    } else {
        state
    };
    if !model::DIMS.contains(&state.as_str()) {
        return Err(OrganelleError::failed(format!(
            "state must be one of {:?}",
            model::DIMS
        )));
    }
    let entries = load(ctx)?;
    // never probe a corrupt ledger
    ledger::verify_chain(&entries)
        .map_err(|e| OrganelleError::failed(format!("refusing to probe: {e}")))?;
    let known = entries.iter().any(|e| {
        e.get("kind").and_then(|v| v.as_str()) == Some("claim")
            && e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
    });
    if !known {
        return Err(OrganelleError::failed(format!("unknown claim {id}")));
    }
    // latest assertion for (claim, state) carries the probe contract
    let mut contract: Option<Value> = None;
    let mut target: Option<String> = None;
    for e in &entries {
        if e.get("kind").and_then(|v| v.as_str()) == Some("assertion")
            && e.get("claim_id").and_then(|v| v.as_str()) == Some(id.as_str())
            && e.get("state").and_then(|v| v.as_str()) == Some(state.as_str())
        {
            if let Some(p) = e.get("probe") {
                contract = Some(p.clone());
            }
            if let Some(t) = e.get("target").and_then(|v| v.as_str()) {
                target = Some(t.to_string());
            }
        }
    }
    // explicit probe input overrides the stored contract
    let def = if input.get("probe_kind").and_then(|v| v.as_str()).is_some() {
        probe_from_input(input)?
    } else if let Some(c) = contract {
        probe::parse(&c)
            .map_err(|e| OrganelleError::failed(format!("stored probe contract invalid: {e}")))?
    } else {
        return Err(OrganelleError::failed(format!(
            "no probe contract for {id}:{state} — assert with probe_kind first"
        )));
    };
    approve_probe(ctx, host, &def)?;
    let observed_at = time::now_iso();
    let outcome = probe::execute(&def);
    let mut m = Map::new();
    m.insert("kind".into(), json!("verification"));
    m.insert("claim_id".into(), json!(id));
    m.insert("state".into(), json!(state));
    m.insert("result".into(), json!(outcome.result));
    m.insert("exit_code".into(), json!(outcome.exit_code));
    m.insert("stdout_digest".into(), json!(outcome.stdout_digest));
    m.insert("stderr_digest".into(), json!(outcome.stderr_digest));
    m.insert("duration_ms".into(), json!(outcome.duration_ms));
    m.insert("probe".into(), probe::to_value(&def));
    if let Some(t) = target {
        m.insert("target".into(), json!(t));
    }
    m.insert("observed_at".into(), json!(observed_at));
    m.insert("run_id".into(), json!(run_id()));
    append(ctx, m)?;
    Ok(json!({
        "claim_id": id,
        "state": state,
        "result": outcome.result,
        "exit_code": outcome.exit_code,
        "duration_ms": outcome.duration_ms,
    }))
}

fn op_status(ctx: &Ctx, input: &Value) -> Result<Value, OrganelleError> {
    let entries = load(ctx)?;
    ledger::verify_chain(&entries).map_err(|e| OrganelleError::failed(format!("chain: {e}")))?;
    // evidence boundary: a ledger that fails audit must NOT fold claims
    let mut rep = audit::Report::default();
    read_gates(&entries, &mut rep);
    if !rep.ok() {
        return Err(OrganelleError::failed(format!(
            "status refused: ledger fails audit — no claims folded: {}",
            rep.failures.join("; ")
        )));
    }
    let claims =
        model::fold(&entries).map_err(|e| OrganelleError::failed(format!("semantics: {e}")))?;
    let filter = opt_str(input, "id");
    let mut arr = vec![];
    for (cid, c) in &claims {
        if !filter.is_empty() && filter != *cid {
            continue;
        }
        arr.push(json!({
            "claim_id": cid,
            "implemented": c.dims["implemented"].lower(),
            "deployed": c.dims["deployed"].lower(),
            "proven": c.dims["proven"].lower(),
            "overall": c.overall().to_lowercase().replace(' ', "_"),
        }));
    }
    Ok(json!(arr))
}

fn op_history(ctx: &Ctx, input: &Value) -> Result<Value, OrganelleError> {
    let id = req_str(input, "id")?;
    let entries = load(ctx)?;
    let mut arr = vec![];
    for e in &entries {
        let mine = e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
            || e.get("claim_id").and_then(|v| v.as_str()) == Some(id.as_str());
        if !mine {
            continue;
        }
        let kind = e.get("kind").and_then(|v| v.as_str()).unwrap_or("?");
        let at = e.get("recorded_at").and_then(|v| v.as_str()).unwrap_or("?");
        let detail = match kind {
            "claim" => e
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            "assertion" => format!(
                "{} ASSERTED: {}",
                e.get("state").and_then(|v| v.as_str()).unwrap_or("?"),
                e.get("evidence").and_then(|v| v.as_str()).unwrap_or("")
            ),
            "verification" => format!(
                "{} {} ({}ms)",
                e.get("state").and_then(|v| v.as_str()).unwrap_or("?"),
                e.get("result")
                    .and_then(|v| v.as_str())
                    .unwrap_or("?")
                    .to_uppercase(),
                e.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(0)
            ),
            _ => kind.to_string(),
        };
        arr.push(json!({"at": at, "kind": kind, "detail": detail}));
    }
    Ok(json!(arr))
}

fn run_audit(ctx: &Ctx, host: &dyn HostRef, mode: &str) -> Result<Value, OrganelleError> {
    let entries = load(ctx)?;
    let mut rep = audit::Report::default();
    match mode {
        "integrity" => audit::integrity(&entries, &mut rep),
        "semantics" => read_gates(&entries, &mut rep),
        "evidence" | "full" => {
            read_gates(&entries, &mut rep);
            if rep.ok() {
                audit::evidence(&entries, &mut rep);
            }
        }
        "reprobe" => {
            // Gated: approve every stored probe BEFORE audit::reprobe
            // executes any of them (egress/subprocess gate).
            if ctx.gated {
                for e in &entries {
                    if e.get("kind").and_then(|v| v.as_str()) == Some("verification")
                        && let Some(p) = e.get("probe")
                    {
                        let def = probe::parse(p).map_err(|m| {
                            OrganelleError::failed(format!("stored probe invalid: {m}"))
                        })?;
                        approve_probe(ctx, host, &def)?;
                    }
                }
            }
            read_gates(&entries, &mut rep);
            if rep.ok() {
                audit::evidence(&entries, &mut rep);
            }
            if rep.ok() {
                audit::reprobe(&entries, &mut rep);
            }
        }
        _ => {
            return Err(OrganelleError::failed(
                "mode must be integrity|semantics|evidence|full|reprobe".to_string(),
            ));
        }
    }
    Ok(json!({
        "mode": mode,
        "ok": rep.ok(),
        "checked": rep.checked,
        "failures": rep.failures,
        "warnings": rep.warnings,
    }))
}

fn op_inspect(ctx: &Ctx, input: &Value) -> Result<Value, OrganelleError> {
    let id = req_str(input, "id")?;
    let entries = load(ctx)?;
    let mut arr = vec![];
    for e in &entries {
        let mine = e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
            || e.get("claim_id").and_then(|v| v.as_str()) == Some(id.as_str());
        if mine {
            arr.push(Value::Object(e.clone()));
        }
    }
    if arr.is_empty() {
        return Err(OrganelleError::failed(format!("unknown claim {id}")));
    }
    Ok(json!(arr))
}

fn op_checkpoint(ctx: &Ctx) -> Result<Value, OrganelleError> {
    if ctx.gated && (checkpoint::ed_key_configured() || checkpoint::key_path().is_some()) {
        return Err(OrganelleError::denied(
            "signed checkpoint via env key is denied in gated pl mode: key path is not host-approved config",
        ));
    }
    let entries = load(ctx)?;
    ledger::verify_chain(&entries).map_err(|e| OrganelleError::failed(format!("chain: {e}")))?;
    let root = entries
        .last()
        .and_then(|e| e.get("hash"))
        .and_then(|v| v.as_str())
        .unwrap_or("GENESIS");
    // Phase 8 v2 (Sun Eater P4): Ed25519 host checkpoint key
    // ($PL_CHECKPOINT_KEY_HEX) takes precedence when configured —
    // publicly verifiable checkpoints. A configured but malformed
    // key fails closed.
    if checkpoint::ed_key_configured() {
        let sk = checkpoint::read_ed_key().map_err(OrganelleError::failed)?;
        let kid = checkpoint::ed_key_id(&sk.verifying_key());
        let records = entries.len();
        let m = checkpoint::build_signed_record_v3(&sk, &entries);
        append(ctx, m)?;
        return Ok(json!({"root": root, "signed": true, "records": records,
                         "sig_alg": "ed25519", "signer_key_id": kid}));
    }
    // Phase 8 (Sun Eater P4): sign when a checkpoint key is
    // configured ($PL_CKPT_KEY); a configured but unreadable key
    // fails closed. Unconfigured keeps the legacy unsigned shape.
    if checkpoint::key_path().is_some() {
        let key = checkpoint::read_key().map_err(OrganelleError::failed)?;
        let records = entries.len();
        let m = checkpoint::build_signed_record(&key, &entries);
        append(ctx, m)?;
        return Ok(json!({"root": root, "signed": true, "records": records}));
    }
    let mut m = Map::new();
    m.insert("kind".into(), json!("checkpoint"));
    m.insert("root".into(), json!(root));
    m.insert("algorithm".into(), json!("sha256"));
    m.insert("signed".into(), json!(false));
    m.insert(
        "note".into(),
        json!("unsigned checkpoint; set PL_CHECKPOINT_KEY_HEX (Ed25519) or PL_CKPT_KEY (HS256) for a signed checkpoint"),
    );
    append(ctx, m)?;
    Ok(json!({"root": root, "signed": false}))
}

fn op_envelope(ctx: &Ctx, host: &dyn HostRef, input: &Value) -> Result<Value, OrganelleError> {
    let sub = req_str(input, "sub")?;
    match sub.as_str() {
        "wrap" => {
            let actor = req_str(input, "actor")?;
            let claim_id = req_str(input, "claim_id")?;
            let status = req_str(input, "status")?;
            let payload = input
                .get("payload")
                .and_then(|v| v.as_object())
                .cloned()
                .ok_or_else(|| {
                    OrganelleError::failed("payload must be a JSON object".to_string())
                })?;
            let prev = opt_str(input, "prev");
            let prev = if prev.is_empty() {
                envelope::GENESIS.to_string()
            } else {
                prev
            };
            let env = envelope::wrap(&actor, &claim_id, &status, payload, &prev, &time::now_iso())
                .map_err(OrganelleError::failed)?;
            Ok(Value::Object(env))
        }
        "verify" => {
            let file = approve_path(ctx, host, &req_str(input, "file")?)?;
            let text = std::fs::read_to_string(&file)
                .map_err(|e| OrganelleError::failed(format!("read {file}: {e}")))?;
            let mut envs = Vec::new();
            for (i, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(t) {
                    Ok(Value::Object(m)) => envs.push(m),
                    _ => {
                        return Err(OrganelleError::failed(format!(
                            "line {}: not a JSON object",
                            i + 1
                        )));
                    }
                }
            }
            envelope::verify_chain(&envs)
                .map_err(|e| OrganelleError::failed(format!("envelope chain: {e}")))?;
            Ok(json!({"ok": true, "envelopes": envs.len()}))
        }
        _ => Err(OrganelleError::failed(
            "sub must be wrap|verify".to_string(),
        )),
    }
}

fn op_repair(ctx: &Ctx) -> Result<Value, OrganelleError> {
    let r = ledger::repair_at(&ctx.ledger)
        .map_err(|e| OrganelleError::failed(format!("repair: {e}")))?;
    Ok(json!({
        "truncated_at_line": r.truncated_at_line,
        "removed_bytes": r.removed_bytes,
        "removed_sha256": r.removed_sha256,
        "kept_records": r.kept_records,
        "head_hash": r.head_hash,
        "reason": r.reason,
    }))
}

fn op_bundle(ctx: &Ctx, host: &dyn HostRef, input: &Value) -> Result<Value, OrganelleError> {
    let sub = req_str(input, "sub")?;
    match sub.as_str() {
        "create" => {
            let id = req_str(input, "id")?;
            let out = approve_path(ctx, host, &req_str(input, "out")?)?;
            let entries = load(ctx)?;
            let b = bundle::create(&entries, &id)
                .map_err(|e| OrganelleError::failed(format!("bundle create: {e}")))?;
            std::fs::write(&out, serde_json::to_string_pretty(&b).unwrap())
                .map_err(|e| OrganelleError::failed(format!("write {out}: {e}")))?;
            Ok(json!({
                "id": id,
                "out": out,
                "record_count": b["record_count"],
                "bundle_hash": b["bundle_hash"],
            }))
        }
        "verify" => {
            let file = approve_path(ctx, host, &req_str(input, "file")?)?;
            let text = std::fs::read_to_string(&file)
                .map_err(|e| OrganelleError::failed(format!("read {file}: {e}")))?;
            let v: Value = serde_json::from_str(&text)
                .map_err(|e| OrganelleError::failed(format!("bundle: invalid JSON: {e}")))?;
            let vd = bundle::verify_bundle(&v)
                .map_err(|e| OrganelleError::failed(format!("bundle verify: {e}")))?;
            Ok(json!({
                "ok": true,
                "claim_id": vd.claim_id,
                "record_count": vd.record_count,
                "overall": vd.overall,
            }))
        }
        _ => Err(OrganelleError::failed(
            "sub must be create|verify".to_string(),
        )),
    }
}

fn op_project(ctx: &Ctx, host: &dyn HostRef, input: &Value) -> Result<Value, OrganelleError> {
    let sub = req_str(input, "sub")?;
    let ledger_in = opt_str(input, "ledger");
    // Gated: default to the approved ledger; any explicit path must
    // still resolve under an approved write root.
    let ledger = if ledger_in.is_empty() {
        if ctx.gated {
            ctx.ledger.clone()
        } else {
            "ledger.jsonl".to_string()
        }
    } else {
        approve_path(ctx, host, &ledger_in)?
    };
    let out_in = opt_str(input, "out");
    let out = if out_in.is_empty() {
        approve_path(ctx, host, "projection.json")?
    } else {
        approve_path(ctx, host, &out_in)?
    };
    match sub.as_str() {
        "build" => {
            let dump_in = opt_str(input, "dump_patches");
            let dump = if dump_in.is_empty() {
                String::new()
            } else {
                approve_path(ctx, host, &dump_in)?
            };
            let opts = projection::BuildOptions {
                no_full_fallback: input
                    .get("no_full_fallback")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                force_full: input
                    .get("force_full")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            };
            let rep = projection::build_incremental(
                std::path::Path::new(&ledger),
                std::path::Path::new(&out),
                &time::now_iso(),
                if dump.is_empty() {
                    None
                } else {
                    Some(std::path::Path::new(&dump))
                },
                &opts,
            )
            .map_err(|e| OrganelleError::failed(format!("project build: {e}")))?;
            let doc = &rep.doc;
            Ok(json!({
                "out": out,
                "mode": format!("{:?}", rep.mode),
                "applied": rep.applied,
                "ledger_records": doc.get("_meta").and_then(|m| m.get("ledger_records")),
                "ledger_hash": doc.get("_meta").and_then(|m| m.get("ledger_hash")),
            }))
        }
        "check" => {
            let outcome =
                projection::check(std::path::Path::new(&ledger), std::path::Path::new(&out))
                    .map_err(|e| OrganelleError::failed(format!("project check: {e}")))?;
            Ok(json!({
                "exit_code": outcome.status.exit_code(),
                "report": outcome.report,
            }))
        }
        _ => Err(OrganelleError::failed(
            "sub must be build|check".to_string(),
        )),
    }
}

impl Organelle for Pl {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _call: &CallContext,
        host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        // Gated mode: host approves the explicit ledger path under its
        // write roots on EVERY call; the canonical returned path is
        // the only ledger this invocation may touch.
        let ctx = match &self.ledger_path {
            Some(path) => {
                let raw = path
                    .to_str()
                    .ok_or_else(|| OrganelleError::denied("pl ledger path is not UTF-8"))?;
                let canon = host.approve_write_path(raw)?;
                Ctx {
                    ledger: canon
                        .to_str()
                        .ok_or_else(|| OrganelleError::denied("approved ledger path is not UTF-8"))?
                        .to_string(),
                    gated: true,
                }
            }
            None => Ctx {
                ledger: ledger::ledger_path(),
                gated: false,
            },
        };
        match op {
            "claim" => op_claim(&ctx, &input),
            "assert" => op_assert(&ctx, &input),
            "verify" => op_verify(&ctx, host, &input),
            "status" => op_status(&ctx, &input),
            "history" => op_history(&ctx, &input),
            "audit" => run_audit(&ctx, host, &{
                let m = opt_str(&input, "mode");
                if m.is_empty() { "full".to_string() } else { m }
            }),
            "audit_reprobe" => run_audit(&ctx, host, "reprobe"),
            "export" => Ok(json!(load(&ctx)?)),
            "inspect" => op_inspect(&ctx, &input),
            "checkpoint" => op_checkpoint(&ctx),
            "envelope" => op_envelope(&ctx, host, &input),
            "repair" => op_repair(&ctx),
            "bundle" => op_bundle(&ctx, host, &input),
            "project" => op_project(&ctx, host, &input),
            _ => Err(OrganelleError::not_found(format!("unknown op {op}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;
    use organelle_manifest::validate_manifest_json;

    fn manifest_json() -> Value {
        let txt = include_str!("../organelles/pl.manifest.json");
        serde_json::from_str(txt).expect("manifest JSON parses")
    }

    #[test]
    fn static_manifest_validates() {
        let v = manifest_json();
        let m = validate_manifest_json(&v).expect("static manifest must validate");
        assert_eq!(m.name, "pl");
        assert_eq!(m.codon, "pl");
        // Write/ExternalEffect ops must carry a capability gate
        for c in &m.contracts {
            let mc = c.mutation_class.unwrap_or(m.authority.mutation_class);
            match mc {
                MutationClass::Write | MutationClass::ExternalEffect => {
                    assert!(
                        c.required_capability.is_some(),
                        "op {} needs a capability gate",
                        c.op
                    );
                }
                MutationClass::ReadOnly => {}
            }
        }
    }

    #[test]
    fn rust_manifest_matches_static_json() {
        let from_rust = serde_json::to_value(manifest()).unwrap();
        let from_file = manifest_json();
        assert_eq!(
            from_rust, from_file,
            "Rust manifest() and organelles/*.json must agree"
        );
    }

    /// Full lifecycle through the host: claim -> assert (with file-probe
    /// contract) -> verify (deterministic File probe, no subprocess,
    /// no network) -> status/history/inspect/export -> checkpoint ->
    /// envelope wrap/verify -> bundle create/verify -> project build/check
    /// -> audit -> verify_chain.
    #[test]
    fn registers_and_runs_full_lifecycle_with_receipts() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "pl-organelle-test-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger_p = dir.join("ledger.jsonl");
        unsafe { std::env::set_var("PL_LEDGER", &ledger_p) };
        // Hermetic envelope authority key: CI has no ~/workspace/keys.
        // Test-only fixed key, never a production secret.
        let sig_key_p = dir.join("PL_SIG_KEY.test");
        std::fs::write(
            &sig_key_p,
            "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
        )
        .unwrap();
        unsafe { std::env::set_var("PL_SIG_KEY", &sig_key_p) };

        let host = Host::new();
        host.register(organelle())
            .expect("registration must succeed");
        let ctx = CallContext::new(
            "organelle-test",
            vec!["pl.write".to_string(), "pl.probe".to_string()],
        );
        let call = |op: &str, input: Value| host.call(&ctx, "pl", op, input).expect(op).output;

        // claim -> assert with a deterministic File-probe contract
        let r = call(
            "claim",
            json!({"id": "ORG-1", "subject": "organelle", "text": "pl is an organelle"}),
        );
        assert_eq!(r["claimed"], true);
        // I7: dup id + different text rejected
        assert!(
            host.call(
                &ctx,
                "pl",
                "claim",
                json!({"id": "ORG-1", "text": "different"})
            )
            .is_err()
        );
        // idempotent same-text re-claim ok
        let r = call(
            "claim",
            json!({"id": "ORG-1", "text": "pl is an organelle"}),
        );
        assert_eq!(r["duplicate"], true);

        let probe_target = dir.join("probe-target.txt");
        std::fs::write(&probe_target, b"hello").unwrap();
        let r = call(
            "assert",
            json!({"id": "ORG-1", "state": "implemented", "evidence": "organelle.rs exists",
                   "probe_kind": "file", "probe_path": probe_target.to_str().unwrap()}),
        );
        assert_eq!(r["asserted"], true);
        // I4: orphan assertion rejected
        assert!(
            host.call(
                &ctx,
                "pl",
                "assert",
                json!({"id": "NOPE", "state": "implemented", "evidence": "x"})
            )
            .is_err()
        );

        // verify: File probe is deterministic (path exists, no subprocess)
        let r = call("verify", json!({"id": "ORG-1", "state": "implemented"}));
        assert_eq!(r["result"], "pass");

        // reads
        let s = call("status", json!({}));
        assert!(
            s.as_array()
                .unwrap()
                .iter()
                .any(|c| c["claim_id"] == "ORG-1")
        );
        let h = call("history", json!({"id": "ORG-1"}));
        assert!(h.as_array().unwrap().len() >= 3);
        let e = call("export", json!({}));
        assert!(e.as_array().unwrap().len() >= 3);
        let i = call("inspect", json!({"id": "ORG-1"}));
        assert!(!i.as_array().unwrap().is_empty());

        // checkpoint
        let r = call("checkpoint", json!({}));
        assert_eq!(r["signed"], false);

        // envelope wrap + verify
        let env = call(
            "envelope",
            json!({"sub": "wrap", "actor": "test", "claim_id": "ORG-1",
                   "status": "claimed", "payload": {"n": 1}}),
        );
        assert!(env.get("manifest_hash").is_some() || env.get("payload").is_some());
        let env_file = dir.join("env.jsonl");
        std::fs::write(&env_file, serde_json::to_string(&env).unwrap() + "\n").unwrap();
        let r = call(
            "envelope",
            json!({"sub": "verify", "file": env_file.to_str().unwrap()}),
        );
        assert_eq!(r["ok"], true);

        // bundle create + verify
        let bundle_file = dir.join("bundle.json");
        let r = call(
            "bundle",
            json!({"sub": "create", "id": "ORG-1", "out": bundle_file.to_str().unwrap()}),
        );
        assert!(r["bundle_hash"].is_string());
        let r = call(
            "bundle",
            json!({"sub": "verify", "file": bundle_file.to_str().unwrap()}),
        );
        assert_eq!(r["ok"], true);

        // project build + check against this ledger
        let proj_out = dir.join("projection.json");
        let r = call(
            "project",
            json!({"sub": "build",
                   "ledger": ledger_p.to_str().unwrap(),
                   "out": proj_out.to_str().unwrap()}),
        );
        assert!(r["ledger_records"].as_u64().unwrap_or(0) > 0);
        let r = call(
            "project",
            json!({"sub": "check",
                   "ledger": ledger_p.to_str().unwrap(),
                   "out": proj_out.to_str().unwrap()}),
        );
        assert_eq!(r["exit_code"], 0);

        // audit (read-only modes)
        let r = call("audit", json!({"mode": "full"}));
        assert_eq!(r["ok"], true);

        // repair: truncate the tail, then repair must amputate it
        use std::io::Write as _;
        {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&ledger_p)
                .unwrap();
            f.write_all(b"{\"kind\": \"claim\", \"broken\": ").unwrap();
        }
        let r = call("repair", json!({}));
        assert!(r["kept_records"].as_u64().unwrap_or(0) > 0);
        assert!(r["removed_bytes"].as_u64().unwrap_or(0) > 0);
        // ledger is healthy again
        let e = call("export", json!({}));
        assert!(!e.as_array().unwrap().is_empty());

        // unknown op -> clean failure, still receipted
        assert!(host.call(&ctx, "pl", "bogus", json!({})).is_err());

        // every path emitted a receipt; chain verifies
        let n = host.verify_chain().expect("receipt chain must verify");
        assert!(n >= 15, "register + calls = >=15 receipts, got {n}");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// Gated mode (lane3e): explicit ledger under an approved root
    /// works with no PL_LEDGER; ledger outside roots is denied on
    /// every call; Http probe egress denied by default policy;
    /// Command subprocess probe denied outright.
    #[test]
    fn gated_ledger_and_probe_approval() {
        let dir = std::env::temp_dir().join(format!("pl-gated-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ledger_p = dir.join("ledger.jsonl");
        let host = Host::new();
        host.set_write_roots(vec![dir.clone()]).unwrap();
        // Egress defaults deny-all.
        host.register(organelle_with_ledger(ledger_p.clone()))
            .expect("gated registration");
        let ctx = CallContext::new(
            "organelle-test",
            vec!["pl.write".to_string(), "pl.probe".to_string()],
        );
        let r = host
            .call(&ctx, "pl", "claim", json!({"id": "G-1", "text": "gated"}))
            .expect("claim under approved root")
            .output;
        assert_eq!(r["claimed"], true);
        assert!(
            ledger_p.exists(),
            "explicit ledger written, no env fallback"
        );
        // Http probe: egress denied before execution.
        host.call(
            &ctx,
            "pl",
            "assert",
            json!({"id": "G-1", "state": "proven", "evidence": "x",
                   "probe_kind": "http", "probe_url": "http://example.com/health"}),
        )
        .expect("assert records contract");
        assert!(
            host.call(
                &ctx,
                "pl",
                "verify",
                json!({"id": "G-1", "state": "proven"})
            )
            .is_err(),
            "http probe must be egress-denied in gated mode"
        );
        // Command probe: subprocess denied outright.
        assert!(
            host.call(
                &ctx,
                "pl",
                "verify",
                json!({"id": "G-1", "state": "proven",
                       "probe_kind": "command", "probe_exec": "true"}),
            )
            .is_err(),
            "command probe must be denied in gated mode"
        );
        // Ledger outside approved roots: every call denied.
        let host2 = Host::new();
        host2.set_write_roots(vec![dir.clone()]).unwrap();
        host2
            .register(organelle_with_ledger("/etc/pl-ledger.jsonl"))
            .expect("registration itself is inert");
        assert!(
            host2
                .call(&ctx, "pl", "claim", json!({"id": "G-2", "text": "escape"}))
                .is_err(),
            "ledger outside write roots must be denied"
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
