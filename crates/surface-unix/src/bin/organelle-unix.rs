//! Unix-socket surface bin: production composition, explicitly
//! configured (patch 0006). Previously unix registered 0
//! organelles in any shipped composition — library spawn only.
//!
//! Config: shared `production_config_from_env` with canonical
//! default profile Full36 when ORGANELLE_PROFILE is unset
//! (logged; mcp13 selectable). Plus `ORGANELLE_UNIX_SOCKET` —
//! required socket path. Explicit per-deployment permissions:
//! umask 077 is set before bind so the socket file is created
//! 0600 (no chmod-after-bind race), and chmod 0600 is re-asserted
//! after spawn. A pre-existing path is refused if it is a live
//! socket (another server) or a non-socket file — stale-socket
//! removal in spawn_server must never unlink someone else's file
//! or hijack a running server's path. Durable receipt + effect
//! logs mandatory via build_production_host. Main thread parks;
//! termination leaves a stale socket file, which the next start
//! removes only after the live-check above fails to connect.

use organelle_composition::{
    build_production_host, production_config_from_env, typed_dispatcher, typed_mode_from_env,
    Profile,
};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

fn refuse(msg: String) -> ! {
    eprintln!("organelle-unix: refusing to start: {msg}");
    std::process::exit(1);
}

fn main() {
    let socket = match std::env::var("ORGANELLE_UNIX_SOCKET") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => refuse("ORGANELLE_UNIX_SOCKET is required (no silent default)".into()),
    };
    if let Ok(meta) = std::fs::metadata(&socket) {
        if !meta.file_type().is_socket() {
            refuse(format!(
                "{} exists and is not a socket; refusing to unlink it",
                socket.display()
            ));
        }
        if UnixStream::connect(&socket).is_ok() {
            refuse(format!(
                "{} is a live socket (another server); refusing to hijack it",
                socket.display()
            ));
        }
        // Stale socket from a dead process: spawn_server removes it.
    }
    let env = match production_config_from_env(Some(Profile::Full36)) {
        Ok(env) => env,
        Err(e) => refuse(e),
    };
    if env.profile_was_defaulted {
        eprintln!("organelle-unix: ORGANELLE_PROFILE unset; canonical default full36 applied");
    }
    if env.grant_key_was_random {
        eprintln!(
            "organelle-unix: ORGANELLE_GRANT_KEY unset; fresh random grant key \
             (grants will not survive restart)"
        );
    }
    let host = match build_production_host(env.config) {
        Ok(h) => h,
        Err(e) => refuse(e),
    };
    // Socket file must be born 0600: umask before bind, not chmod
    // after (race window where any local user could connect).
    unsafe {
        libc::umask(0o077);
    }
    // Q5: ORGANELLE_TYPED=1 spawns the typed unix surface
    // (same wire protocol, truth+provenance on responses).
    let typed = match typed_mode_from_env() {
        Ok(t) => t,
        Err(e) => refuse(e),
    };
    let spawned = if typed {
        eprintln!("organelle-unix: ORGANELLE_TYPED=1; typed surface (th/tc)");
        match typed_dispatcher(host) {
            Ok(d) => surface_unix::spawn_server_typed(d, &socket),
            Err(e) => refuse(e),
        }
    } else {
        surface_unix::spawn_server(host, &socket)
    };
    match spawned {
        Ok(_handle) => {
            if let Err(e) =
                std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
            {
                refuse(format!("cannot set socket permissions 0600: {e}"));
            }
            eprintln!("organelle-unix: listening on {}", socket.display());
            loop {
                std::thread::park();
            }
        }
        Err(e) => refuse(format!("bind failed: {e}")),
    }
}
