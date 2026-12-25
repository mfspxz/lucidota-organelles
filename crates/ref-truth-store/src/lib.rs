//! ref-truth-store — candidate organelle (INX-012).
//!
//! Harvested from the recovery chat's description of the pt-db
//! truth-store fix (full-estate-recovery master work order,
//! 2026-11-23): pt-db is PALANTOUR's truth layer — a `TruthStore`
//! trait with content-hash IDs so federation dedup falls out by
//! construction. The shipped pt-db never ran its upsert/read
//! round-trip test; this candidate crate runs exactly that test.
//!
//! Semantics of the fix: `upsert` is idempotent on content — the
//! record ID is sha256 of the canonical (entity, payload) pair,
//! so re-upserting identical content returns the same ID and
//! stores exactly one record; changed payload for the same
//! entity supersedes by content, never by wall-clock.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruthRecord {
    pub id: String,
    pub entity: String,
    pub payload: serde_json::Value,
}

/// Content-hash ID: sha256 of canonical JSON of (entity, payload).
pub fn content_id(entity: &str, payload: &serde_json::Value) -> String {
    let canonical = serde_json::json!({"entity": entity, "payload": payload}).to_string();
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

pub trait TruthStore {
    fn upsert(&mut self, entity: &str, payload: serde_json::Value) -> String;
    fn read(&self, id: &str) -> Option<&TruthRecord>;
    fn read_by_entity(&self, entity: &str) -> Vec<&TruthRecord>;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Debug, Default)]
pub struct MemoryTruthStore {
    by_id: BTreeMap<String, TruthRecord>,
    by_entity: BTreeMap<String, Vec<String>>,
}

impl TruthStore for MemoryTruthStore {
    fn upsert(&mut self, entity: &str, payload: serde_json::Value) -> String {
        let id = content_id(entity, &payload);
        if !self.by_id.contains_key(&id) {
            self.by_id.insert(
                id.clone(),
                TruthRecord {
                    id: id.clone(),
                    entity: entity.to_string(),
                    payload,
                },
            );
            self.by_entity
                .entry(entity.to_string())
                .or_default()
                .push(id.clone());
        }
        id
    }
    fn read(&self, id: &str) -> Option<&TruthRecord> {
        self.by_id.get(id)
    }
    fn read_by_entity(&self, entity: &str) -> Vec<&TruthRecord> {
        self.by_entity
            .get(entity)
            .map(|ids| ids.iter().filter_map(|i| self.by_id.get(i)).collect())
            .unwrap_or_default()
    }
    fn len(&self) -> usize {
        self.by_id.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn truth_store_upsert_read_round_trip() {
        let mut store = MemoryTruthStore::default();
        let payload = json!({"claim": "pt-db is the truth layer", "valence": "proven"});
        let id = store.upsert("pt-db", payload.clone());
        // read back by id: exact round-trip
        let rec = store.read(&id).expect("record must read back");
        assert_eq!(rec.entity, "pt-db");
        assert_eq!(rec.payload, payload);
        assert_eq!(rec.id, id);
        // idempotent upsert: same content, same id, one record (dedup by construction)
        let id2 = store.upsert("pt-db", payload);
        assert_eq!(id2, id);
        assert_eq!(store.len(), 1);
        // changed payload = new content id, both held (no-delete)
        let id3 = store.upsert("pt-db", json!({"claim": "revised", "valence": "claimed"}));
        assert_ne!(id3, id);
        assert_eq!(store.len(), 2);
        assert_eq!(store.read_by_entity("pt-db").len(), 2);
        // unknown id reads as None, never a fabricated record
        assert!(store.read("0".repeat(64).as_str()).is_none());
    }
}

/// Durable JSONL-backed store: append + fsync per upsert, replay on open.
/// Corrupt/torn lines fail closed on open (never silently dropped truth);
/// content-hash dedup makes replay idempotent.
pub struct FileTruthStore {
    path: std::path::PathBuf,
    inner: MemoryTruthStore,
}

impl FileTruthStore {
    pub fn open(path: impl Into<std::path::PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        let mut inner = MemoryTruthStore::default();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                for (n, line) in text.lines().enumerate() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let rec: TruthRecord = serde_json::from_str(line).map_err(|e| {
                        std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!("truth-store {} line {}: {e}", path.display(), n + 1),
                        )
                    })?;
                    if rec.id != content_id(&rec.entity, &rec.payload) {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            format!(
                                "truth-store {} line {}: id does not match content hash",
                                path.display(),
                                n + 1
                            ),
                        ));
                    }
                    inner.upsert(&rec.entity, rec.payload);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        Ok(Self { path, inner })
    }

    /// Upsert durably: new content is appended and fsynced before the id
    /// is returned; identical content is a no-op (dedup by construction).
    pub fn upsert_durable(
        &mut self,
        entity: &str,
        payload: serde_json::Value,
    ) -> std::io::Result<String> {
        let id = content_id(entity, &payload);
        if self.inner.read(&id).is_some() {
            return Ok(id);
        }
        let rec = TruthRecord {
            id: id.clone(),
            entity: entity.to_string(),
            payload: payload.clone(),
        };
        let line = serde_json::to_string(&rec).map_err(std::io::Error::other)?;
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(f, "{line}")?;
        f.sync_all()?;
        self.inner.upsert(entity, payload);
        Ok(id)
    }

    pub fn read(&self, id: &str) -> Option<&TruthRecord> {
        self.inner.read(id)
    }
    pub fn read_by_entity(&self, entity: &str) -> Vec<&TruthRecord> {
        self.inner.read_by_entity(entity)
    }
    pub fn len(&self) -> usize {
        self.inner.len()
    }
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}
