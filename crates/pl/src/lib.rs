//! pl as a library (integration tests + external tooling use this).
pub mod audit;
pub mod bundle;
pub mod canon;
pub mod checkpoint;
pub mod envelope;
pub mod ledger;
pub mod model;
pub mod probe;
pub mod projection;
pub mod time;
#[cfg(not(target_arch = "wasm32"))]
pub mod wsign;
// The organelle surface is host-only: the WASM governor core (seal/verify
// envelopes) never registers on a host, and organelle-host is not
// wasm-safe to link there.
#[cfg(not(target_arch = "wasm32"))]
pub mod organelle;
