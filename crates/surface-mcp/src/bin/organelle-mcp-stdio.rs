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
//! - `ORGANELLE_REPLAY_LOG` — durable single-use replay store (same, F2).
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

use organelle_composition::{build_production_host, production_config_from_env};
use std::sync::Arc;

fn main() {
    // Profile required (no default): MCP stdio historical behavior,
    // unchanged by patch 0006 — the parser is now shared with the
    // REST/unix bins so surfaces cannot drift on config semantics.
    let env = match production_config_from_env(None) {
        Ok(env) => env,
        Err(e) => {
            eprintln!("organelle-mcp-stdio: refusing to start: {e}");
            std::process::exit(1);
        }
    };
    if env.grant_key_was_random {
        eprintln!(
            "organelle-mcp-stdio: ORGANELLE_GRANT_KEY unset; using a fresh \
             random grant key (grants will not survive restart)"
        );
    }
    let host: Arc<organelle_host::Host> = match build_production_host(env.config) {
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
