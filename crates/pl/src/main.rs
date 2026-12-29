//! pl — Proof Ledger Protocol, PL-1.
//! Evidence protocol, not a status tracker. Exit codes:
//! 0 success/verified, 1 verification failed, 2 usage, 3 integrity failure,
//! 4 schema/evidence failure, 5 probe execution error.
#[cfg(not(target_arch = "wasm32"))]
use pl::wsign;
use pl::{audit, bundle, envelope, ledger, model, probe, projection, time};

use clap::{Parser, Subcommand};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::process::ExitCode;

/// Proof Ledger Protocol, PL-1. Evidence protocol, not a status tracker.
/// Exit codes: 0 success/verified, 1 verification failed, 2 usage,
/// 3 integrity failure, 4 schema/evidence failure, 5 probe execution error.
#[derive(Parser)]
#[command(name = "pl", version, about)]
struct Cli {
    /// machine-readable JSON output (status only)
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Command,
}

/// Every subcommand takes trailing `k=v` pairs (or `--flags` for audit),
/// exactly as the hand-rolled parser did — clap only replaces the dispatch,
/// not the argument grammar.
#[derive(Subcommand)]
enum Command {
    Claim {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    Assert {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    Verify {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    Status {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    History {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    Audit {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        flags: Vec<String>,
    },
    Export,
    Inspect {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    Checkpoint,
    Envelope {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    Repair,
    Bundle {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    Project {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
    /// Mandatory Ed25519 work-signing: wsign op=keygen|sign|verify ...
    Wsign {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        kv: Vec<String>,
    },
}

/// JSON structured logs on stderr. stdout stays machine-clean for `--json`
/// output and envelope dumps. Silent below warn unless RUST_LOG is set
/// (spans are DEBUG by default); RUST_LOG=info|debug to observe.
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .json()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .try_init();
}

fn kv_map(args: &[String]) -> BTreeMap<String, String> {
    args.iter()
        .filter_map(|a| {
            a.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
        })
        .collect()
}

/// Parse a boolean k=v CLI flag, fail-closed: 1/true/yes -> true,
/// 0/false/no -> false, absent -> false (the library default), anything
/// else is a usage error. Never guess at a flag value.
fn kv_flag(kv: &BTreeMap<String, String>, key: &str) -> Result<bool, ExitCode> {
    match kv.get(key).map(|s| s.to_ascii_lowercase()).as_deref() {
        None => Ok(false),
        Some("1") | Some("true") | Some("yes") => Ok(true),
        Some("0") | Some("false") | Some("no") => Ok(false),
        Some(_) => {
            eprintln!("{} must be one of 0|1|true|false|yes|no", key);
            Err(ExitCode::from(2))
        }
    }
}

fn load() -> Result<Vec<Map<String, Value>>, ExitCode> {
    ledger::read_strict().map_err(|e| {
        eprintln!("{}", e);
        ExitCode::from(3)
    })
}

/// Fresh run id per probe execution: 16 bytes of OS entropy, hex.
/// Stamped on every verification record by `pl verify`. The audit's
/// replay detector uses it to tell a genuine re-verification (two runs,
/// two ids) from a copied record (one run, duplicated).
/// OsRng failure panics — fail-closed, consistent with the crate's
/// philosophy (the old code silently fell back to zeros on read failure).
#[cfg(not(target_arch = "wasm32"))]
fn run_id() -> String {
    let mut b = [0u8; 16];
    // rand 0.10: OsRng is now SysRng, behind the fallible TryRng trait.
    // Entropy failure panics — fail-closed, consistent with the crate's
    // philosophy (the old code silently fell back to zeros on failure).
    rand::TryRng::try_fill_bytes(&mut rand::rngs::SysRng, &mut b)
        .expect("run_id: OS entropy failure");
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

/// wasm32: the WASM core never executes probes; keep the legacy
/// /dev/urandom-or-zeros behavior (read always fails -> zeros).
#[cfg(target_arch = "wasm32")]
fn run_id() -> String {
    let b = std::fs::read("/dev/urandom").unwrap_or_else(|_| vec![0u8; 16]);
    let mut b = b;
    b.truncate(16);
    while b.len() < 16 {
        b.push(0);
    }
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

/// Run the read-side audit gates (integrity + semantics + freshness).
/// Used by `status` and the audit modes: a ledger that fails audit must
/// not fold claims to VERIFIED.
fn read_gates(entries: &[Map<String, Value>], rep: &mut audit::Report) {
    audit::integrity(entries, rep);
    if rep.ok() {
        audit::semantics(entries, rep);
    }
    if rep.ok() {
        audit::freshness(entries, rep);
    }
}

fn cmd_claim(kv: &BTreeMap<String, String>) -> ExitCode {
    let id = kv.get("id").cloned().unwrap_or_default();
    if id.is_empty() {
        eprintln!("claim requires id=");
        return ExitCode::from(2);
    }
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    // duplicate claim id with different text is illegal (I7)
    for e in &entries {
        if e.get("kind").and_then(|v| v.as_str()) == Some("claim")
            && e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
        {
            let same = e.get("text").and_then(|v| v.as_str()).unwrap_or("")
                == kv.get("text").cloned().unwrap_or_default().as_str();
            if !same {
                eprintln!("claim {} exists with different text: open a new claim", id);
                return ExitCode::from(4);
            }
            println!("claim {} already recorded", id);
            return ExitCode::from(0);
        }
    }
    let mut m = Map::new();
    m.insert("kind".into(), json!("claim"));
    m.insert("id".into(), json!(id));
    m.insert(
        "subject".into(),
        json!(kv.get("subject").cloned().unwrap_or_default()),
    );
    m.insert(
        "text".into(),
        json!(kv.get("text").cloned().unwrap_or_default()),
    );
    if let Some(t) = kv.get("tags") {
        m.insert("tags".into(), json!(t));
    }
    match ledger::append(m) {
        Ok(()) => {
            println!("claimed {}", kv.get("id").cloned().unwrap_or_default());
            ExitCode::from(0)
        }
        Err(e) => {
            eprintln!("{}", e);
            ExitCode::from(3)
        }
    }
}

fn cmd_assert(kv: &BTreeMap<String, String>) -> ExitCode {
    let id = kv.get("id").cloned().unwrap_or_default();
    let state = kv.get("state").cloned().unwrap_or_default();
    let evidence = kv.get("evidence").cloned().unwrap_or_default();
    if id.is_empty() || state.is_empty() || evidence.is_empty() {
        eprintln!("assert requires id= state= evidence=");
        return ExitCode::from(2);
    }
    if !model::DIMS.contains(&state.as_str()) {
        eprintln!("state must be one of {:?}", model::DIMS);
        return ExitCode::from(2);
    }
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    // I4: no orphan assertions — checked now, not just at audit
    let known = entries.iter().any(|e| {
        e.get("kind").and_then(|v| v.as_str()) == Some("claim")
            && e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
    });
    if !known {
        eprintln!("orphan assertion: claim {} does not exist", id);
        return ExitCode::from(4);
    }
    let mut m = Map::new();
    m.insert("kind".into(), json!("assertion"));
    m.insert("claim_id".into(), json!(id.clone()));
    m.insert("state".into(), json!(state.clone()));
    m.insert("evidence".into(), json!(evidence));
    if kv.contains_key("probe_kind") {
        match probe::from_kv(kv) {
            Ok(d) => {
                m.insert("probe".into(), probe::to_value(&d));
            }
            Err(e) => {
                eprintln!("bad probe: {}", e);
                return ExitCode::from(2);
            }
        }
    }
    if let Some(t) = kv.get("target") {
        m.insert("target".into(), json!(t));
    }
    match ledger::append(m) {
        Ok(()) => {
            println!("{}: {} ASSERTED", id, state);
            ExitCode::from(0)
        }
        Err(e) => {
            eprintln!("{}", e);
            ExitCode::from(3)
        }
    }
}

/// verify: §22 flow. Load strict -> chain -> claim -> probe contract ->
/// execute -> append verification event -> report. Never probes a corrupt ledger.
fn cmd_verify(kv: &BTreeMap<String, String>) -> ExitCode {
    let id = kv.get("id").cloned().unwrap_or_default();
    let state = kv.get("state").cloned().unwrap_or("proven".to_string());
    if id.is_empty() {
        eprintln!("verify requires id=");
        return ExitCode::from(2);
    }
    if !model::DIMS.contains(&state.as_str()) {
        eprintln!("state must be one of {:?}", model::DIMS);
        return ExitCode::from(2);
    }
    // 1-3: load strict + chain (load does both: read_strict parses, then verify)
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    if let Err(e) = ledger::verify_chain(&entries) {
        eprintln!("refusing to probe: {}", e);
        return ExitCode::from(3);
    }
    // 4: locate claim
    let known = entries.iter().any(|e| {
        e.get("kind").and_then(|v| v.as_str()) == Some("claim")
            && e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
    });
    if !known {
        eprintln!("unknown claim {}", id);
        return ExitCode::from(4);
    }
    // 5: locate probe contract — latest assertion for (claim, state)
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
    // CLI-supplied probe overrides the contract (explicit, still typed)
    let def = if kv.contains_key("probe_kind") {
        match probe::from_kv(kv) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("bad probe: {}", e);
                return ExitCode::from(2);
            }
        }
    } else if let Some(c) = contract {
        match probe::parse(&c) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("stored probe contract invalid: {}", e);
                return ExitCode::from(4);
            }
        }
    } else {
        eprintln!(
            "no probe contract for {}:{} — assert with probe_kind= first",
            id, state
        );
        return ExitCode::from(4);
    };
    // 6: execute; 7: capture
    let observed_at = time::now_iso();
    let outcome = probe::execute(&def);
    if outcome.result == "error" {
        // probe execution error is distinct from verification failure
        let mut m = Map::new();
        m.insert("kind".into(), json!("verification"));
        m.insert("claim_id".into(), json!(id.clone()));
        m.insert("state".into(), json!(state.clone()));
        m.insert("result".into(), json!("error"));
        m.insert("exit_code".into(), json!(outcome.exit_code));
        m.insert("stdout_digest".into(), json!(outcome.stdout_digest));
        m.insert("stderr_digest".into(), json!(outcome.stderr_digest));
        m.insert("duration_ms".into(), json!(outcome.duration_ms));
        m.insert("probe".into(), probe::to_value(&def));
        m.insert("observed_at".into(), json!(observed_at));
        m.insert("run_id".into(), json!(run_id()));
        let _ = ledger::append(m);
        eprintln!("{}:{} probe ERROR (exit 5)", id, state);
        return ExitCode::from(5);
    }
    // 8: append immutable verification event; 9: fsync inside append
    let mut m = Map::new();
    m.insert("kind".into(), json!("verification"));
    m.insert("claim_id".into(), json!(id.clone()));
    m.insert("state".into(), json!(state.clone()));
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
    if let Err(e) = ledger::append(m) {
        eprintln!("{}", e);
        return ExitCode::from(3);
    }
    // 10: report
    match outcome.result {
        "pass" => {
            println!("{}:{} VERIFIED ({}ms)", id, state, outcome.duration_ms);
            ExitCode::from(0)
        }
        _ => {
            println!(
                "{}:{} FAILED ({}, exit {})",
                id, state, outcome.result, outcome.exit_code
            );
            ExitCode::from(1)
        }
    }
}

fn cmd_status(kv: &BTreeMap<String, String>, json_out: bool) -> ExitCode {
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    if let Err(e) = ledger::verify_chain(&entries) {
        eprintln!("{}", e);
        return ExitCode::from(3);
    }
    // Evidence boundary: a ledger that fails audit must NOT fold claims
    // to VERIFIED. (Closes the `pl status` half of RT-2026-10-08-STALE-EXEC:
    // the replayed verification fails the freshness/replay gate here.)
    let mut rep = audit::Report::default();
    read_gates(&entries, &mut rep);
    if !rep.ok() {
        for f in &rep.failures {
            eprintln!("FAIL {}", f);
        }
        eprintln!("status refused: ledger fails audit — no claims folded");
        return ExitCode::from(4);
    }
    let claims = match model::fold(&entries) {
        Ok(c) => c,
        Err(m) => {
            eprintln!("semantics: {}", m);
            return ExitCode::from(4);
        }
    };
    let filter = kv.get("id").cloned();
    if json_out {
        let mut arr = vec![];
        for (id, c) in &claims {
            if let Some(f) = &filter
                && f != id
            {
                continue;
            }
            arr.push(json!({
                "claim_id": id,
                "implemented": c.dims["implemented"].lower(),
                "deployed": c.dims["deployed"].lower(),
                "proven": c.dims["proven"].lower(),
                "overall": c.overall().to_lowercase().replace(' ', "_"),
            }));
        }
        println!("{}", serde_json::to_string(&arr).unwrap());
        return ExitCode::from(0);
    }
    for (id, c) in &claims {
        if let Some(f) = &filter
            && f != id
        {
            continue;
        }
        println!("CLAIM {}", id);
        println!("  {}", c.text.chars().take(80).collect::<String>());
        for d in model::DIMS {
            println!("  {:12} {}", d, c.dims[d].as_str());
        }
        println!("  overall    {}", c.overall());
        println!();
    }
    ExitCode::from(0)
}

fn cmd_history(kv: &BTreeMap<String, String>) -> ExitCode {
    let id = kv.get("id").cloned().unwrap_or_default();
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    for (i, e) in entries.iter().enumerate() {
        let mine = e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
            || e.get("claim_id").and_then(|v| v.as_str()) == Some(id.as_str());
        if mine {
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
                    &e.get("evidence").and_then(|v| v.as_str()).unwrap_or("")[..80.min(
                        e.get("evidence")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .len()
                    )]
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
            println!(
                "[{}] {} {}",
                at,
                kind,
                detail.chars().take(100).collect::<String>()
            );
            let _ = i;
        }
    }
    ExitCode::from(0)
}

fn cmd_audit(args: &[String]) -> ExitCode {
    let mode = args
        .iter()
        .find(|a| a.starts_with("--"))
        .map(|s| s.as_str())
        .unwrap_or("--full");
    let entries = match ledger::read_strict() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("{}", e);
            return ExitCode::from(3);
        }
    };
    let mut rep = audit::Report::default();
    match mode {
        "--integrity" => audit::integrity(&entries, &mut rep),
        "--semantics" => {
            read_gates(&entries, &mut rep);
        }
        "--evidence" => {
            read_gates(&entries, &mut rep);
            if rep.ok() {
                audit::evidence(&entries, &mut rep);
            }
        }
        "--reprobe" => {
            // Deep binding check: re-execute every verification probe and
            // require the recorded stdout_digest to match a real run.
            // Explicit opt-in — only deterministic probes belong here.
            read_gates(&entries, &mut rep);
            if rep.ok() {
                audit::evidence(&entries, &mut rep);
            }
            if rep.ok() {
                audit::reprobe(&entries, &mut rep);
            }
        }
        "--full" => {
            read_gates(&entries, &mut rep);
            if rep.ok() {
                audit::evidence(&entries, &mut rep);
            }
        }
        _ => {
            eprintln!("audit mode must be --integrity|--semantics|--evidence|--reprobe|--full");
            return ExitCode::from(2);
        }
    }
    for w in &rep.warnings {
        println!("WARN {}", w);
    }
    if rep.ok() {
        println!("audit {} OK: {} records checked", mode, rep.checked);
        ExitCode::from(0)
    } else {
        for f in &rep.failures {
            eprintln!("FAIL {}", f);
        }
        // integrity failures -> 3, semantic/evidence -> 4
        if rep.failures.iter().any(|f| {
            f.contains("integrity") || f.contains("AUDIT FAIL ledger") || f.contains("chain")
        }) {
            ExitCode::from(3)
        } else {
            ExitCode::from(4)
        }
    }
}

fn cmd_export() -> ExitCode {
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    println!("{}", serde_json::to_string(&entries).unwrap());
    ExitCode::from(0)
}

fn cmd_inspect(kv: &BTreeMap<String, String>) -> ExitCode {
    let id = kv.get("id").cloned().unwrap_or_default();
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    let mut found = false;
    for e in &entries {
        let mine = e.get("id").and_then(|v| v.as_str()) == Some(id.as_str())
            || e.get("claim_id").and_then(|v| v.as_str()) == Some(id.as_str());
        if mine {
            found = true;
            println!(
                "{}",
                serde_json::to_string_pretty(&Value::Object(e.clone())).unwrap()
            );
        }
    }
    if found {
        ExitCode::from(0)
    } else {
        eprintln!("unknown claim {}", id);
        ExitCode::from(4)
    }
}

fn cmd_checkpoint() -> ExitCode {
    let entries = match load() {
        Ok(e) => e,
        Err(c) => return c,
    };
    if let Err(e) = ledger::verify_chain(&entries) {
        eprintln!("{}", e);
        return ExitCode::from(3);
    }
    let root = entries
        .last()
        .and_then(|e| e.get("hash"))
        .and_then(|v| v.as_str())
        .unwrap_or("GENESIS");
    // Phase 8 v2 (Sun Eater P4): when a host checkpoint key is
    // configured as hex in the environment ($PL_CHECKPOINT_KEY_HEX),
    // the checkpoint is Ed25519-signed over its identity (root,
    // records, prev checkpoint hash) and is verifiable from public
    // material alone. Takes precedence over the HS256 slot below.
    // A configured but malformed key fails closed — never fall back.
    if pl::checkpoint::ed_key_configured() {
        let sk = match pl::checkpoint::read_ed_key() {
            Ok(k) => k,
            Err(e) => {
                eprintln!("{}", e);
                return ExitCode::from(2);
            }
        };
        let kid = pl::checkpoint::ed_key_id(&sk.verifying_key());
        let m = pl::checkpoint::build_signed_record_v3(&sk, &entries);
        let records = entries.len();
        return match ledger::append(m) {
            Ok(()) => {
                println!(
                    "checkpoint root={} records={} (signed Ed25519 key_id={})",
                    &root[..16.min(root.len())],
                    records,
                    kid
                );
                ExitCode::from(0)
            }
            Err(e) => {
                eprintln!("{}", e);
                ExitCode::from(3)
            }
        };
    }
    // Phase 8 (Sun Eater P4): when a checkpoint key is configured
    // ($PL_CKPT_KEY), the checkpoint is MAC-signed over its identity
    // (root, records, prev checkpoint sig). A configured but
    // unreadable key fails closed — never fall back to unsigned.
    if pl::checkpoint::key_path().is_some() {
        let key = match pl::checkpoint::read_key() {
            Ok(k) => k,
            Err(e) => {
                eprintln!("{}", e);
                return ExitCode::from(2);
            }
        };
        let m = pl::checkpoint::build_signed_record(&key, &entries);
        let records = entries.len();
        return match ledger::append(m) {
            Ok(()) => {
                println!(
                    "checkpoint root={} records={} (signed HS256)",
                    &root[..16.min(root.len())],
                    records
                );
                ExitCode::from(0)
            }
            Err(e) => {
                eprintln!("{}", e);
                ExitCode::from(3)
            }
        };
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
    match ledger::append(m) {
        Ok(()) => {
            println!("checkpoint root={} (unsigned)", &root[..16.min(root.len())]);
            ExitCode::from(0)
        }
        Err(e) => {
            eprintln!("{}", e);
            ExitCode::from(3)
        }
    }
}

fn cmd_envelope(kv: &BTreeMap<String, String>) -> ExitCode {
    let op = kv.get("op").cloned().unwrap_or_default();
    match op.as_str() {
        "wrap" => {
            let actor = kv.get("actor").cloned().unwrap_or_default();
            let claim_id = kv.get("claim_id").cloned().unwrap_or_default();
            let status = kv.get("status").cloned().unwrap_or_default();
            let payload_s = kv.get("payload").cloned().unwrap_or_default();
            let prev = kv
                .get("prev")
                .cloned()
                .unwrap_or_else(|| envelope::GENESIS.to_string());
            if actor.is_empty() || claim_id.is_empty() || status.is_empty() || payload_s.is_empty()
            {
                eprintln!(
                    "envelope op=wrap requires actor= claim_id= status=claimed|established|authorized payload='<json>' [prev=]"
                );
                return ExitCode::from(2);
            }
            let payload: Map<String, Value> = match serde_json::from_str(&payload_s) {
                Ok(Value::Object(m)) => m,
                Ok(_) => {
                    eprintln!("payload must be a JSON object");
                    return ExitCode::from(2);
                }
                Err(e) => {
                    eprintln!("bad payload JSON: {}", e);
                    return ExitCode::from(2);
                }
            };
            match envelope::wrap(&actor, &claim_id, &status, payload, &prev, &time::now_iso()) {
                Ok(env) => {
                    println!("{}", serde_json::to_string(&Value::Object(env)).unwrap());
                    ExitCode::from(0)
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::from(4)
                }
            }
        }
        "verify" => {
            let file = kv.get("file").cloned().unwrap_or_default();
            if file.is_empty() {
                eprintln!("envelope op=verify requires file=");
                return ExitCode::from(2);
            }
            let text = match std::fs::read_to_string(&file) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("read {}: {}", file, e);
                    return ExitCode::from(3);
                }
            };
            let mut envs = Vec::new();
            for (i, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(t) {
                    Ok(Value::Object(m)) => envs.push(m),
                    _ => {
                        eprintln!("line {}: not a JSON object", i + 1);
                        return ExitCode::from(3);
                    }
                }
            }
            match envelope::verify_chain(&envs) {
                Ok(()) => {
                    println!("envelope chain OK ({} envelopes)", envs.len());
                    ExitCode::from(0)
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            eprintln!("envelope op=wrap|verify");
            ExitCode::from(2)
        }
    }
}

fn cmd_repair() -> ExitCode {
    match ledger::repair() {
        Ok(r) => {
            println!(
                "repair OK: truncated line {}, removed {} bytes (sha256 {}), kept {} records, head {}",
                r.truncated_at_line,
                r.removed_bytes,
                &r.removed_sha256[..16.min(r.removed_sha256.len())],
                r.kept_records,
                &r.head_hash[..16.min(r.head_hash.len())]
            );
            println!("reason: {}", r.reason);
            println!(
                "note: a 'repair' record was appended — the amputation is itself in the chain"
            );
            ExitCode::from(0)
        }
        Err(e) => {
            eprintln!("{}", e);
            ExitCode::from(3)
        }
    }
}

/// `pl project` — RFC 6902 operational state projection (Rust port of
/// projection.py). Host-only: on wasm32 the projection module's honest-fail
/// stub runs instead (filesystem + flock(2) don't exist there).
#[cfg(not(target_arch = "wasm32"))]
fn cmd_project(kv: &BTreeMap<String, String>) -> ExitCode {
    let op = kv.get("op").cloned().unwrap_or_default();
    let ledger = kv
        .get("ledger")
        .cloned()
        .unwrap_or_else(|| "ledger.jsonl".to_string());
    let out = kv
        .get("out")
        .cloned()
        .unwrap_or_else(|| "projection.json".to_string());
    match op.as_str() {
        "build" => {
            let dump = kv.get("dump_patches").cloned();
            // SPEC-GAP-PL-010: the build path is checkpointed — an existing
            // projection is extended by tail-replay; a missing one is built
            // from scratch. `projection::build` remains the explicit
            // full-replay primitive for callers that want it.
            //
            // Wave-40 pl-010-cli-flags: the library keeps its work-order
            // defaults (loud fallback, incremental); the CLI exposes the
            // override as k=v flags, matching this subcommand's grammar.
            let opts = match (kv_flag(kv, "no_full_fallback"), kv_flag(kv, "force_full")) {
                (Ok(no_full_fallback), Ok(force_full)) => projection::BuildOptions {
                    no_full_fallback,
                    force_full,
                },
                (Err(c), _) | (_, Err(c)) => return c,
            };
            match projection::build_incremental(
                std::path::Path::new(&ledger),
                std::path::Path::new(&out),
                &time::now_iso(),
                dump.as_deref().map(std::path::Path::new),
                &opts,
            ) {
                Ok(rep) => {
                    let doc = &rep.doc;
                    let n = doc
                        .get("_meta")
                        .and_then(|m| m.get("ledger_records"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    let tip = doc
                        .get("_meta")
                        .and_then(|m| m.get("ledger_hash"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    // Python crashes on an empty ledger here (None[:12]);
                    // we print an empty tip instead — hardened, documented.
                    match rep.mode {
                        projection::BuildMode::NoOp => {
                            eprintln!(
                                "projection: {}: current ({} records), nothing to do",
                                out, n
                            );
                        }
                        projection::BuildMode::Incremental => {
                            println!(
                                "built {}: {} records (+{}), tip {}",
                                out,
                                n,
                                rep.applied,
                                &tip[..tip.len().min(12)]
                            );
                        }
                        _ => {
                            println!(
                                "built {}: {} records, tip {}",
                                out,
                                n,
                                &tip[..tip.len().min(12)]
                            );
                        }
                    }
                    ExitCode::from(0)
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::from(e.exit_code())
                }
            }
        }
        "check" => {
            match projection::check(std::path::Path::new(&ledger), std::path::Path::new(&out)) {
                Ok(outcome) => {
                    println!("{}", serde_json::to_string_pretty(&outcome.report).unwrap());
                    ExitCode::from(outcome.status.exit_code())
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::from(e.exit_code())
                }
            }
        }
        _ => {
            eprintln!(
                "project op=build|check [ledger=PATH] [out=PATH] [dump_patches=PATH] [no_full_fallback=0|1] [force_full=0|1]"
            );
            ExitCode::from(2)
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn cmd_project(_kv: &BTreeMap<String, String>) -> ExitCode {
    eprintln!("{}", projection::unavailable_message());
    ExitCode::from(2)
}

fn cmd_bundle(kv: &BTreeMap<String, String>) -> ExitCode {
    let op = kv.get("op").cloned().unwrap_or_default();
    match op.as_str() {
        "create" => {
            let id = kv.get("id").cloned().unwrap_or_default();
            let out = kv.get("out").cloned().unwrap_or_default();
            if id.is_empty() || out.is_empty() {
                eprintln!("bundle op=create requires id= out=");
                return ExitCode::from(2);
            }
            let entries = match load() {
                Ok(e) => e,
                Err(c) => return c,
            };
            match bundle::create(&entries, &id) {
                Ok(b) => match std::fs::write(&out, serde_json::to_string_pretty(&b).unwrap()) {
                    Ok(()) => {
                        println!(
                            "bundle {} -> {} ({} records, hash {})",
                            id,
                            out,
                            b["record_count"],
                            b["bundle_hash"].as_str().unwrap_or("?")
                        );
                        ExitCode::from(0)
                    }
                    Err(e) => {
                        eprintln!("write {}: {}", out, e);
                        ExitCode::from(3)
                    }
                },
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::from(4)
                }
            }
        }
        "verify" => {
            let file = kv.get("file").cloned().unwrap_or_default();
            if file.is_empty() {
                eprintln!("bundle op=verify requires file=");
                return ExitCode::from(2);
            }
            let text = match std::fs::read_to_string(&file) {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("read {}: {}", file, e);
                    return ExitCode::from(3);
                }
            };
            let v: Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("bundle: invalid JSON: {}", e);
                    return ExitCode::from(3);
                }
            };
            match bundle::verify_bundle(&v) {
                Ok(vd) => {
                    println!(
                        "bundle OK: claim {} ({} records) status {}",
                        vd.claim_id, vd.record_count, vd.overall
                    );
                    ExitCode::from(0)
                }
                Err(e) => {
                    eprintln!("{}", e);
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            eprintln!("bundle op=create|verify");
            ExitCode::from(2)
        }
    }
}

/// `pl wsign` — mandatory Ed25519 work-signing (2026-10-12 standing order).
/// op=keygen | sign file= [desc=] | verify file= [sig=] [pubkey=]
/// Host-only: work-signing reads private key material and files from the
/// local filesystem, neither of which exists in the WASM governor core.
#[cfg(not(target_arch = "wasm32"))]
fn cmd_wsign(kv: &BTreeMap<String, String>) -> ExitCode {
    let op = kv.get("op").cloned().unwrap_or_default();
    match op.as_str() {
        "keygen" => match wsign::keygen() {
            Ok(kid) => {
                println!(
                    "wsign keygen OK: key_id={} key={} pubkey={}",
                    kid,
                    wsign::key_path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    wsign::pubkey_path()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                );
                ExitCode::from(0)
            }
            Err(e) => {
                eprintln!("wsign keygen: {}", e);
                ExitCode::from(3)
            }
        },
        "sign" => {
            let file = kv.get("file").cloned().unwrap_or_default();
            let desc = kv.get("desc").cloned().unwrap_or_default();
            if file.is_empty() {
                eprintln!("wsign op=sign requires file= [desc=]");
                return ExitCode::from(2);
            }
            match wsign::sign_file(&file, &desc) {
                Ok(r) => {
                    println!(
                        "wsign sign OK: {} key_id={} sha256={}... manifest={}",
                        file,
                        r.key_id,
                        &r.sha256[..16.min(r.sha256.len())],
                        wsign::manifest_path()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default()
                    );
                    ExitCode::from(0)
                }
                Err(e) => {
                    eprintln!("wsign sign: {}", e);
                    ExitCode::from(3)
                }
            }
        }
        "verify" => {
            let file = kv.get("file").cloned().unwrap_or_default();
            if file.is_empty() {
                eprintln!("wsign op=verify requires file= [sig=] [pubkey=]");
                return ExitCode::from(2);
            }
            match wsign::verify_file(
                &file,
                kv.get("sig").map(|s| s.as_str()),
                kv.get("pubkey").map(|s| s.as_str()),
            ) {
                Ok(()) => {
                    println!("wsign verify OK: {}", file);
                    ExitCode::from(0)
                }
                Err(e) => {
                    eprintln!("wsign verify: {}", e);
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            eprintln!("wsign op=keygen|sign|verify");
            ExitCode::from(2)
        }
    }
}

/// wasm32 stub for the host-only work-signing command. Keep the command
/// visible in the CLI, but fail as a usage error and state the boundary
/// plainly rather than pretending a signature operation ran in the core.
#[cfg(target_arch = "wasm32")]
fn cmd_wsign(_kv: &BTreeMap<String, String>) -> ExitCode {
    eprintln!(
        "wsign is unavailable in the WASM core: Ed25519 work-signing is host-only (local key and file access required)"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    init_tracing();
    let cli = Cli::parse();
    // clap owns the dispatch now: unknown subcommands and missing args
    // exit 2 with usage on stderr, exactly like the hand-rolled parser.
    // --help/--version are additive.
    match &cli.cmd {
        Command::Claim { kv } => cmd_claim(&kv_map(kv)),
        Command::Assert { kv } => cmd_assert(&kv_map(kv)),
        Command::Verify { kv } => cmd_verify(&kv_map(kv)),
        Command::Status { kv } => cmd_status(&kv_map(kv), cli.json),
        Command::History { kv } => cmd_history(&kv_map(kv)),
        Command::Audit { flags } => cmd_audit(flags),
        Command::Export => cmd_export(),
        Command::Inspect { kv } => cmd_inspect(&kv_map(kv)),
        Command::Checkpoint => cmd_checkpoint(),
        Command::Envelope { kv } => cmd_envelope(&kv_map(kv)),
        Command::Repair => cmd_repair(),
        Command::Bundle { kv } => cmd_bundle(&kv_map(kv)),
        Command::Project { kv } => cmd_project(&kv_map(kv)),
        Command::Wsign { kv } => cmd_wsign(&kv_map(kv)),
    }
}
