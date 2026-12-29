//! `luci2ota-forge` — Deterministic 4-layer fleet configurator & System-Zero spine generator.

pub mod command;
pub mod model;
pub mod organelle;
pub mod recommend;

#[cfg(test)]
mod tests;

pub use model::{
    CapabilityPack, CasBackend, DeploymentBundle, EventLogBackend, FleetSpec, ForgeError,
    HotIndexBackend, NerBackend, NodeDeploymentSpec, NodeHardware, NodeKind, PackagingMode,
    VectorBackend, WasmRuntime,
};
pub use recommend::{generate_fleet_bundle, preset_just_works, recommend_node_profile};

pub use organelle::{forge_manifest, forge_organelle};
