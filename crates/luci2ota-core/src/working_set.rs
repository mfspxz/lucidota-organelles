//! Predictive Working-Set Cache ("The Good Assistant's Desk").
//!
//! Keeps only fast metadata + active case/matter documents hydrated in local
//! RAM/disk under a strict byte budget (`max_bytes`) so the exact same binary
//! runs safely on a constrained laptop or a large cloud host without OOMing.

use crate::hash::ContentDigest;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Input signals used to score whether a Cold CAS document should be hydrated
/// into the active local working set before the user asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HydrationSignals {
    /// Semantic similarity [0.0, 1.0] to current conversation / incoming file dump.
    pub semantic_relevance: f32,
    /// Recency score [0.0, 1.0] (1.0 = mentioned moments ago, decays over hours/days).
    pub recency: f32,
    /// Deadline proximity [0.0, 1.0] (1.0 = imminent deadline on linked case/matter).
    pub deadline_urgency: f32,
    /// Explicit matter/case pin bonus [0.0, 1.0].
    pub active_matter_match: f32,
}

impl HydrationSignals {
    /// Deterministic weighted working-set priority score in `[0.0, 1.0]`.
    pub fn score(self) -> f32 {
        let clamp = |v: f32| {
            if v.is_nan() {
                0.0
            } else {
                v.clamp(0.0, 1.0)
            }
        };
        0.35 * clamp(self.semantic_relevance)
            + 0.25 * clamp(self.recency)
            + 0.25 * clamp(self.deadline_urgency)
            + 0.15 * clamp(self.active_matter_match)
    }
}

#[derive(Debug, Clone)]
struct HydratedEntry {
    matter_id: Option<String>,
    score: f32,
    last_touch_tick: u64,
    bytes: Vec<u8>,
}

/// Strictly byte-bounded working-set cache keyed by Cold CAS `ContentDigest`.
#[derive(Debug, Clone)]
pub struct WorkingSetCache {
    max_bytes: usize,
    used_bytes: usize,
    tick: u64,
    entries: BTreeMap<ContentDigest, HydratedEntry>,
}

impl WorkingSetCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            used_bytes: 0,
            tick: 0,
            entries: BTreeMap::new(),
        }
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Fetch a hydrated document from the hot working set without hitting Cold CAS.
    pub fn get(&mut self, digest: &ContentDigest) -> Option<&[u8]> {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        if let Some(entry) = self.entries.get_mut(digest) {
            entry.last_touch_tick = tick;
            Some(&entry.bytes)
        } else {
            None
        }
    }

    /// Hydrate a document into the hot working set, evicting lowest-score/oldest
    /// entries first to guarantee `used_bytes <= max_bytes` at all times.
    ///
    /// Returns `false` if the single object exceeds `max_bytes` (refuses to OOM;
    /// callers stream directly from Cold CAS instead).
    pub fn hydrate(
        &mut self,
        digest: ContentDigest,
        matter_id: Option<String>,
        signals: HydrationSignals,
        bytes: Vec<u8>,
    ) -> bool {
        let incoming_len = bytes.len();
        if incoming_len > self.max_bytes {
            return false;
        }

        if let Some(existing) = self.entries.remove(&digest) {
            self.used_bytes = self.used_bytes.saturating_sub(existing.bytes.len());
        }

        while self.used_bytes.saturating_add(incoming_len) > self.max_bytes {
            let victim = self
                .entries
                .iter()
                .min_by(|(_, a), (_, b)| {
                    a.score
                        .total_cmp(&b.score)
                        .then_with(|| a.last_touch_tick.cmp(&b.last_touch_tick))
                })
                .map(|(k, _)| *k);

            match victim {
                Some(k) => {
                    if let Some(removed) = self.entries.remove(&k) {
                        self.used_bytes = self.used_bytes.saturating_sub(removed.bytes.len());
                    }
                }
                None => break,
            }
        }

        self.tick = self.tick.saturating_add(1);
        self.used_bytes = self.used_bytes.saturating_add(incoming_len);
        self.entries.insert(
            digest,
            HydratedEntry {
                matter_id,
                score: signals.score(),
                last_touch_tick: self.tick,
                bytes,
            },
        );
        true
    }

    /// List currently hydrated `(digest, matter_id, score, byte_len)` for diagnostics.
    pub fn inventory(&self) -> Vec<(ContentDigest, Option<&str>, f32, usize)> {
        self.entries
            .iter()
            .map(|(d, e)| (*d, e.matter_id.as_deref(), e.score, e.bytes.len()))
            .collect()
    }
}
