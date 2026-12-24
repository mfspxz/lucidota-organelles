//! MCP server over stdio: the production composition, explicitly
//! configured. (org-005 generated stub, rewired M40-E2.)
//!
//! This bin previously hand-registered 13 organelles on a bare
//! `Host::new()` — no write roots, no egress policy, no durable
//! receipt log — so receipts vanished on restart and every
//! fs-write/egress organelle failed closed by accident, not by
//! declared policy (M40-FG-TRACE finding 1). It now composes through
//! `organelle_composition::build_production_host`, which sets write
//! roots + egress policy and attaches the durable receipt log and
//! effect-state log before registering anything.
//!
//! Configuration is explicit and fail-closed: every variable below is
//! required, there are no silent defaults, and any missing/malformed
//! value refuses startup with a named error.
//!
//! - `ORGANELLE_PROFILE` — `full36` or `mcp13`. The production
//!   composition decision, made by the operator at deploy time.
//! - `ORGANELLE_WRITE_ROOTS` — colon-separated approved write roots.
//! - `ORGANELLE_RECEIPT_LOG` — durable receipt log path (must resolve
//!   under a write root).
//! - `ORGANELLE_EFFECT_LOG` — durable effect-state log path (same).
//! - `ORGANELLE_EGRESS_ALLOWLIST` — comma-separated host patterns, or
//!   the literal `none` for explicit deny-all egress.
//! - `ORGANELLE_ALLOW_UNRECONCILED_EFFECTS` — optional; `1` serves
//!   despite UNKNOWN effects recovered from a previous process.
//!   Absent/other = refuse to start until reconciled.
//! - `ORGANELLE_GRANT_KEY` — 64 hex chars; grants minted under a
//!   stable key verify across restarts. Absent = fresh random key per
//!   process (warned on stderr; grants do not survive restarts). A
//!   malformed key is fatal.
//! - `NOTIFY_OUTBOX` / `FILE_CAS_DIR` — outbox/CAS dirs (existing
//!   organelle env seams, temp-dir defaults). For notify/CAS writes
//!   to be approved they must resolve under a write root.

use organelle_composition::{build_production_host, EvidenceStore, ProductionConfig, Profile};
use std::path::PathBuf;
use std::sync::Arc;

fn required_env(name: &str) -> Result<String, String> {
    std::env::var(name).map_err(|_| format!("{name} is required (no silent default)"))
}

/// Grant key for this process: operator-provided via env, else fresh
/// random (warned — grants then don't survive restarts).
fn grant_key() -> Result<Option<[u8; 32]>, String> {
    let hex = match std::env::var("ORGANELLE_GRANT_KEY") {
        Ok(v) => v,
        Err(_) => {
            eprintln!(
                "organelle-mcp-stdio: ORGANELLE_GRANT_KEY unset; using a fresh \
                 random grant key (grants will not survive restart)"
            );
            return Ok(None);
        }
    };
    let bytes = hex::decode(hex.trim())
        .map_err(|_| "ORGANELLE_GRANT_KEY must be 64 hex chars (32 bytes)".to_string())?;
    if bytes.len() != 32 {
        return Err("ORGANELLE_GRANT_KEY must be 64 hex chars (32 bytes)".to_string());
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(Some(key))
}

fn production_config() -> Result<ProductionConfig, String> {
    let profile = match required_env("ORGANELLE_PROFILE")?.as_str() {
        "full36" => Profile::Full36,
        "mcp13" => Profile::Mcp13,
        other => {
            return Err(format!(
                "ORGANELLE_PROFILE must be full36 or mcp13, got {other:?}"
            ))
        }
    };
    let write_roots: Vec<PathBuf> = required_env("ORGANELLE_WRITE_ROOTS")?
        .split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    if write_roots.is_empty() {
        return Err("ORGANELLE_WRITE_ROOTS must name at least one root".to_string());
    }
    let egress_raw = required_env("ORGANELLE_EGRESS_ALLOWLIST")?;
    let egress_allowlist: Vec<String> = if egress_raw.trim() == "none" {
        Vec::new()
    } else {
        egress_raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    if egress_raw.trim() != "none" && egress_allowlist.is_empty() {
        return Err(
            "ORGANELLE_EGRESS_ALLOWLIST must be comma-separated patterns or the literal none"
                .to_string(),
        );
    }
    Ok(ProductionConfig {
        grant_key: grant_key()?,
        profile,
        outbox_dir: ref_notify::default_outbox(),
        cas_dir: ref_file_cas::default_dir(),
        write_roots,
        egress_allowlist,
        receipt_log_path: PathBuf::from(required_env("ORGANELLE_RECEIPT_LOG")?),
        effect_log_path: PathBuf::from(required_env("ORGANELLE_EFFECT_LOG")?),
        allow_unreconciled_effects: std::env::var("ORGANELLE_ALLOW_UNRECONCILED_EFFECTS")
            .map(|v| v == "1")
            .unwrap_or(false),
        // Fail-closed empty store: no provisioning seam invented here.
        evidence_store: EvidenceStore::Empty,
    })
}

fn main() {
    let host: Arc<organelle_host::Host> = match production_config().and_then(build_production_host)
    {
        Ok(host) => host,
        Err(e) => {
            eprintln!("organelle-mcp-stdio: refusing to start: {e}");
            std::process::exit(1);
        }
    };
    if let Err(e) = surface_mcp::serve_stdio(host) {
        eprintln!("mcp stdio: {e}");
        std::process::exit(1);
    }
}
