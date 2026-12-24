//! REST surface bin: production composition, explicitly configured
//! (patch 0006). Previously REST registered 0 organelles in any
//! shipped composition — library spawn only (M40-DE E1).
//!
//! Config: shared `production_config_from_env` (see
//! organelle-composition) with canonical default profile Full36
//! when ORGANELLE_PROFILE is unset (logged, never silent; mcp13
//! selectable). Plus `ORGANELLE_REST_PORT` — required, no silent
//! default; 0 = ephemeral (actual port printed). Bind is
//! 127.0.0.1 only (surface_rest::spawn hardcodes loopback):
//! explicit per-deployment permission is loopback + Bearer grant;
//! exposing beyond loopback requires a reverse proxy decision,
//! not a config typo. Durable receipt + effect logs are mandatory
//! via build_production_host. Main thread parks; SIGTERM/SIGINT
//! default-terminate — safe because every receipt/effect record
//! is fsync'd before the call returns (no buffered state to flush).

use organelle_composition::{build_production_host, production_config_from_env, Profile};

fn main() {
    let port: u16 = match std::env::var("ORGANELLE_REST_PORT")
        .map_err(|_| "ORGANELLE_REST_PORT is required (no silent default)".to_string())
        .and_then(|v| {
            v.trim()
                .parse::<u16>()
                .map_err(|_| format!("ORGANELLE_REST_PORT must be 0-65535, got {v:?}"))
        }) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("organelle-rest: refusing to start: {e}");
            std::process::exit(1);
        }
    };
    let env = match production_config_from_env(Some(Profile::Full36)) {
        Ok(env) => env,
        Err(e) => {
            eprintln!("organelle-rest: refusing to start: {e}");
            std::process::exit(1);
        }
    };
    if env.profile_was_defaulted {
        eprintln!("organelle-rest: ORGANELLE_PROFILE unset; canonical default full36 applied");
    }
    if env.grant_key_was_random {
        eprintln!(
            "organelle-rest: ORGANELLE_GRANT_KEY unset; fresh random grant key \
             (grants will not survive restart)"
        );
    }
    let host = match build_production_host(env.config) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("organelle-rest: refusing to start: {e}");
            std::process::exit(1);
        }
    };
    match surface_rest::spawn(host, port) {
        Ok(handle) => {
            eprintln!("organelle-rest: listening on {}", handle.base_url());
            // Park forever; handle drop does not stop the server,
            // and process termination is the shutdown path (above).
            loop {
                std::thread::park();
            }
        }
        Err(e) => {
            eprintln!("organelle-rest: bind failed: {e}");
            std::process::exit(1);
        }
    }
}
