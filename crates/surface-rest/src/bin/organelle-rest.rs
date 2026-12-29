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
//! `ORGANELLE_TYPED=1` serves typed /v1 (th/tc) plus /api.
//! Exposing beyond loopback requires a reverse proxy decision,
//! not a config typo. Durable receipt + effect logs are mandatory
//! via build_production_host. Main thread parks; SIGTERM/SIGINT
//! default-terminate — safe because every receipt/effect record
//! is fsync'd before the call returns (no buffered state to flush).

use organelle_composition::{
    build_production_host, production_config_from_env, typed_dispatcher, typed_mode_from_env,
    Profile,
};

fn refuse(msg: String) -> ! {
    eprintln!("organelle-rest: refusing to start: {msg}");
    std::process::exit(1);
}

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
    // Q5: ORGANELLE_TYPED=1 spawns the typed surface (/v1 routes
    // from the dispatcher, /api untyped routes retained).
    let typed = match typed_mode_from_env() {
        Ok(t) => t,
        Err(e) => refuse(e),
    };
    let spawned = if typed {
        eprintln!("organelle-rest: ORGANELLE_TYPED=1; typed /v1 surface (th/tc)");
        match typed_dispatcher(host) {
            Ok(d) => surface_rest::spawn_typed(d, port),
            Err(e) => refuse(e),
        }
    } else {
        surface_rest::spawn(host, port)
    };
    match spawned {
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
