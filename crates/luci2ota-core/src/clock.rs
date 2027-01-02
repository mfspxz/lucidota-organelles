//! Offline-first per-device atomic IDs and Hybrid Logical Clock (HLC).
//!
//! Every device (phone, laptop, VM, server) independently mints monotonic
//! `(device_id, local_seq)` pairs without requiring a central coordinator, and
//! pairs them with a Hybrid Logical Clock so offline merges preserve causal
//! ordering across devices.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Unique identifier for a physical device or runtime node (e.g., `"phone-pixel9"`, `"vm-prod-01"`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub String);

impl DeviceId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Globally unique, offline-safe atomic evidence identifier.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EvidenceId {
    pub device_id: DeviceId,
    /// Strictly increasing per-device sequence number starting at 1.
    pub local_seq: u64,
}

impl EvidenceId {
    pub fn new(device_id: DeviceId, local_seq: u64) -> Self {
        Self {
            device_id,
            local_seq,
        }
    }
}

impl fmt::Display for EvidenceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.device_id, self.local_seq)
    }
}

/// Hybrid Logical Clock timestamp for causal ordering across offline/multi-device nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct HlcTimestamp {
    /// Wall-clock milliseconds since UNIX epoch (monotonic ceiling).
    pub wall_ms: u64,
    /// Logical counter breaking ties within the same millisecond or clock skew.
    pub logical: u32,
}

impl HlcTimestamp {
    pub const ZERO: Self = Self {
        wall_ms: 0,
        logical: 0,
    };

    /// Advance the local clock given current system wall time in milliseconds.
    pub fn tick(prev: Self, now_wall_ms: u64) -> Self {
        if now_wall_ms > prev.wall_ms {
            Self {
                wall_ms: now_wall_ms,
                logical: 0,
            }
        } else {
            Self::advance(prev.wall_ms, prev.logical)
        }
    }

    /// Wave164: saturating the logical counter pinned the clock at
    /// `(wall, u32::MAX)` forever; overflow advances the wall instead.
    fn advance(wall_ms: u64, logical: u32) -> Self {
        match logical.checked_add(1) {
            Some(logical) => Self { wall_ms, logical },
            None => Self {
                wall_ms: wall_ms.saturating_add(1),
                logical: 0,
            },
        }
    }

    /// Merge a remote HLC timestamp into the local clock on sync/receipt.
    pub fn observe(local: Self, remote: Self, now_wall_ms: u64) -> Self {
        let max_wall = local.wall_ms.max(remote.wall_ms).max(now_wall_ms);
        if max_wall == local.wall_ms && max_wall == remote.wall_ms {
            Self::advance(max_wall, local.logical.max(remote.logical))
        } else if max_wall == local.wall_ms {
            Self::advance(max_wall, local.logical)
        } else if max_wall == remote.wall_ms {
            Self::advance(max_wall, remote.logical)
        } else {
            Self {
                wall_ms: max_wall,
                logical: 0,
            }
        }
    }
}
