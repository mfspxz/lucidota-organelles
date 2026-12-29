//! Deterministic Interruption Dial, Output Style Toggle, Bounded Ready Queue,
//! and Multiplexed Provenance Stream Frames.
//!
//! SECURITY & UX INVARIANT:
//! Chattiness ("STFU" vs "talk more") is enforced HERE in deterministic Rust code,
//! NOT as a suggestion inside an LLM system prompt. When the user sets
//! `ChattinessDial::Mute`, non-critical outbound frames are parked in `ReadyQueue`
//! and cannot spam the UI.

use crate::clock::{EvidenceId, HlcTimestamp};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Priority tier of an outbound multiplexed frame or queued ready item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    /// Optional banter, idle observations, soft nudges.
    SmallTalk = 0,
    /// Background enrichment notices, routine indexing confirmations.
    Low = 1,
    /// Relevant proactive context, watcher notifications, standard escalations.
    Normal = 2,
    /// Explicit direct answer to a user query or immediate intake ACK.
    DirectReply = 3,
    /// "Save the day" urgent interruption (deadline, security alert, critical match).
    Critical = 4,
}

/// Runtime user-controlled chattiness dial (changeable on the fly).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChattinessDial {
    /// Level 0 ("STFU"): only Critical alerts and DirectReply/Ack pass immediately.
    Mute = 0,
    /// Level 1 ("Focused"): DirectReply + Critical + Normal proactive insights pass.
    Focused = 1,
    /// Level 2 ("Active"): Everything except idle SmallTalk passes immediately.
    Active = 2,
    /// Level 3 ("Chatty / Talk More"): All priority tiers pass immediately.
    Chatty = 3,
}

impl ChattinessDial {
    /// Deterministic delivery gate: returns `true` if a frame of `priority`
    /// should be pushed immediately to the live stream, or `false` if it must
    /// wait quietly in `ReadyQueue`.
    pub fn allows_immediate(self, priority: Priority) -> bool {
        match self {
            Self::Mute => matches!(priority, Priority::Critical | Priority::DirectReply),
            Self::Focused => priority >= Priority::Normal,
            Self::Active => priority >= Priority::Low,
            Self::Chatty => true,
        }
    }
}

/// Output presentation toggle for non-LLM deterministic replies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputStyle {
    /// Crisp structured telemetry cards — zero synthetic connective prose.
    Structured,
    /// Canned template + optional light connective grammar, still provenance-tagged.
    Conversational,
}

/// Explicit source provenance of every outbound frame in the multiplexed chat stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameSource {
    /// Microsecond intake acknowledgement ("a video! an audio file!").
    IntakeAck,
    /// Deterministic SQL / HotIndex / CAS query result (un-hallucinatable).
    DeterministicDb,
    /// Deterministic watcher rule trigger (e.g., routed attachment to waiting draft).
    WatcherEvent,
    /// Canned template / lightweight grammar formatter over deterministic facts.
    TemplateReply,
    /// Generative language model output (explicitly tagged so it is never confused with DB truth).
    LlmGeneration,
}

/// One typed frame in the multiplexed stream sent back to the user's chat UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiplexFrame {
    /// Sealed outbound `EvidenceId` once recorded in the Event Log.
    pub outbound_id: Option<EvidenceId>,
    pub hlc: HlcTimestamp,
    pub source: FrameSource,
    pub priority: Priority,
    /// Exact inbound evidence boxes this frame derived from.
    pub derived_from: Vec<EvidenceId>,
    /// Machine-readable structured payload (always present for DeterministicDb/Watcher/Ack).
    pub structured: serde_json::Value,
    /// Human-readable rendering matching the active `OutputStyle`.
    pub text: String,
}

/// Bounded in-memory staging queue of ready-to-deliver insights, alerts, and small talk.
///
/// Enforces a hard item cap (`max_items`) so even a burst of background events on
/// a low-RAM laptop can NEVER cause unbounded memory growth / OOM.
#[derive(Debug, Clone)]
pub struct ReadyQueue {
    max_items: usize,
    items: VecDeque<MultiplexFrame>,
    dropped_low_priority: u64,
}

impl ReadyQueue {
    pub fn new(max_items: usize) -> Self {
        Self {
            max_items: max_items.max(1),
            items: VecDeque::with_capacity(max_items.min(1024)),
            dropped_low_priority: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn dropped_count(&self) -> u64 {
        self.dropped_low_priority
    }

    /// Push a frame while strictly respecting `max_items`.
    /// When full, evicts the lowest-priority oldest item if the incoming frame
    /// has strictly higher priority; otherwise drops the incoming lower-priority item.
    pub fn push(&mut self, frame: MultiplexFrame) -> bool {
        if self.items.len() < self.max_items {
            self.items.push_back(frame);
            return true;
        }

        // Oldest lowest-priority item: strict `<` scan keeps the FIRST
        // minimum. (Iterator::min_by_key returns the LAST minimum on ties,
        // which evicted the newest low-priority frame, contradicting the
        // documented oldest-first eviction.)
        let mut min: Option<(usize, Priority)> = None;
        for (i, f) in self.items.iter().enumerate() {
            if min.is_none_or(|(_, p)| f.priority < p) {
                min = Some((i, f.priority));
            }
        }
        if let Some((min_idx, min_prio)) = min {
            if frame.priority > min_prio {
                self.items.remove(min_idx);
                self.items.push_back(frame);
                self.dropped_low_priority = self.dropped_low_priority.saturating_add(1);
                return true;
            }
        }

        self.dropped_low_priority = self.dropped_low_priority.saturating_add(1);
        false
    }

    /// Drain all queued items currently allowed by `dial`, highest priority first.
    pub fn drain_allowed(&mut self, dial: ChattinessDial) -> Vec<MultiplexFrame> {
        let mut allowed = Vec::new();
        let mut kept = VecDeque::with_capacity(self.items.len());
        while let Some(item) = self.items.pop_front() {
            if dial.allows_immediate(item.priority) {
                allowed.push(item);
            } else {
                kept.push_back(item);
            }
        }
        self.items = kept;
        allowed.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.hlc.cmp(&b.hlc)));
        allowed
    }

    /// Drain up to `limit` highest-priority items on explicit user request ("what's in my queue?").
    pub fn pull_top(&mut self, limit: usize) -> Vec<MultiplexFrame> {
        let mut all: Vec<MultiplexFrame> = self.items.drain(..).collect();
        all.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.hlc.cmp(&b.hlc)));
        let split = limit.min(all.len());
        let remainder = all.split_off(split);
        self.items.extend(remainder);
        all
    }
}

/// UTF-8 char-boundary-safe text preview helper (closes REP-25 byte-slice panics).
pub fn safe_preview(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in text.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(priority: Priority, text: &str) -> MultiplexFrame {
        MultiplexFrame {
            outbound_id: None,
            hlc: HlcTimestamp::ZERO,
            source: FrameSource::TemplateReply,
            priority,
            derived_from: Vec::new(),
            structured: serde_json::Value::Null,
            text: text.to_string(),
        }
    }

    #[test]
    fn eviction_removes_oldest_lowest_priority() {
        let mut q = ReadyQueue::new(2);
        assert!(q.push(frame(Priority::Low, "old-low")));
        assert!(q.push(frame(Priority::Low, "new-low")));
        assert!(q.push(frame(Priority::Critical, "crit")));
        let texts: Vec<String> = q.pull_top(10).into_iter().map(|f| f.text).collect();
        assert_eq!(texts, vec!["crit".to_string(), "new-low".to_string()]);
        assert_eq!(q.dropped_count(), 1);
    }
}
