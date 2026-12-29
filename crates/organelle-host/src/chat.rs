//! Metadata for the two hosted chat operations. Persisted inside the existing
//! ORL1 receipt, so a reply cannot be acknowledged with only half its turns.
//! A role in a submitted history is a claim, never a provider attestation.
use super::{CallContext, Host};
use organelle_manifest::{hash_value_total, sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatTurn {
    pub turn_id: String,
    pub parent_turn_id: Option<String>,
    pub ordinal: u64,
    pub speaker_id: String,
    pub role: String,
    pub source: String,
    /// Host observation time, not a backdated creation time for imported history.
    pub observed_at_ms: u64,
    pub content_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatRecord {
    pub conversation_id: String,
    pub exchange_id: String,
    pub parent_receipt_id: Option<String>,
    pub trace_id: String,
    pub model_requested: Option<String>,
    pub model_sent: Option<String>,
    pub model_served: Option<String>,
    pub lane: Option<String>,
    pub substituted: Option<bool>,
    /// Commitment to the entire ordered role/content history up to this response.
    pub history_hash: String,
    /// Only the suffix first observed in this exchange.
    pub turns: Vec<ChatTurn>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|t| t.as_millis() as u64)
        .unwrap_or(0)
}

fn extend(previous: &str, role: &str, digest: &str) -> String {
    sha256_hex(format!("chat-history/v1:{previous}:{role}:{digest}").as_bytes())
}

// No arbitrary URLs, request bodies or provider headers in attribution labels.
fn label(v: &Value) -> Option<String> {
    let s = v.as_str()?;
    (!s.is_empty() && s.len() <= 256 && !s.contains("://") && !s.chars().any(char::is_control))
        .then(|| s.to_owned())
}

impl Host {
    /// Look up the precise invocation, even when several calls finish at once.
    /// Non-chat responses never scan the log or gain extra fields.
    pub fn chat_for_response(&self, op: &str, receipt_id: &str) -> Option<ChatRecord> {
        if op != "chat" {
            return None;
        }
        self.inner
            .read()
            .unwrap()
            .receipts
            .iter()
            .rev()
            .find(|r| r.id == receipt_id)
            .and_then(|r| r.chat.clone())
    }
}

impl ChatRecord {
    pub(super) fn begin(host: &Host, ctx: &CallContext, input: &Value) -> Result<Self, String> {
        let messages = input["messages"].as_array().ok_or("chat needs messages")?;
        if messages.is_empty() || messages.len() > 4096 || ctx.caller.trim().is_empty() {
            return Err("chat requires a caller and 1..4096 messages".into());
        }
        let observed = now_ms();
        // Allocate once per admitted call. The counter disambiguates concurrent
        // identical calls, and the host boot nonce scopes it across restarts.
        static EXCHANGE: AtomicU64 = AtomicU64::new(0);
        let boot = host.inner.read().unwrap().boot_id.clone();
        let serial = EXCHANGE.fetch_add(1, Ordering::Relaxed);
        let exchange_id = sha256_hex(format!("chat/v1:{boot}:{serial}:{observed}").as_bytes());
        let mut record = Self {
            conversation_id: exchange_id.clone(),
            exchange_id,
            parent_receipt_id: None,
            trace_id: ctx.trace_id.clone(),
            model_requested: label(&input["model"]),
            model_sent: None,
            model_served: None,
            lane: None,
            substituted: None,
            history_hash: "GENESIS".into(),
            turns: Vec::new(),
        };
        let mut parent = None;
        let mut skip = 0;
        let mut expected = String::new();
        if let Some(id) = input.get("chat_parent_receipt_id") {
            let invalid = "invalid chat parent or history";
            let id = id.as_str().ok_or(invalid)?;
            let inner = host.inner.read().unwrap();
            let prior = inner
                .receipts
                .iter()
                .rev()
                .find(|r| r.id == id && r.caller == ctx.caller)
                .and_then(|r| r.chat.as_ref())
                .ok_or(invalid)?;
            let last = prior.turns.last().ok_or(invalid)?;
            skip = last.ordinal;
            if skip >= messages.len() as u64 {
                return Err(invalid.into());
            }
            record.conversation_id.clone_from(&prior.conversation_id);
            record.parent_receipt_id = Some(id.to_owned());
            parent = Some(last.turn_id.clone());
            expected.clone_from(&prior.history_hash);
        }
        for (idx, msg) in messages.iter().enumerate() {
            let role = msg["role"].as_str().unwrap_or_default();
            if !matches!(
                role,
                "user" | "assistant" | "system" | "developer" | "tool" | "function"
            ) {
                return Err("unsupported chat role".into());
            }
            let ordinal = idx as u64 + 1;
            let digest = hash_value_total(&msg["content"]);
            record.history_hash = extend(&record.history_hash, role, &digest);
            if ordinal <= skip {
                if ordinal == skip && record.history_hash != expected {
                    return Err("invalid chat parent or history".into());
                }
                continue;
            }
            let (source, speaker_id) = if role == "user" && idx + 1 == messages.len() {
                ("caller", format!("caller:{}", ctx.caller))
            } else {
                // Caller-supplied history cannot authenticate an old model reply
                // or establish who originally wrote a quoted message.
                (
                    "supplied",
                    format!("unverified:{role}:{}:{ordinal}", record.exchange_id),
                )
            };
            let turn = record.turn(
                ordinal,
                parent,
                (source, speaker_id),
                role,
                observed,
                digest,
            );
            parent = Some(turn.turn_id.clone());
            record.turns.push(turn);
        }
        Ok(record)
    }

    pub(super) fn finish(&mut self, output: &Value) {
        let observed = now_ms();
        let last = self.turns.last().expect("validated nonempty chat suffix");
        let stub = output["stub"] == true;
        let (source, speaker) = if stub {
            ("stub", "stub:mc".to_owned())
        } else {
            self.model_sent = label(&output["model_sent"]).or_else(|| label(&output["model"]));
            self.model_served = label(&output["model_served"]);
            self.lane = label(&output["lane"]);
            self.substituted = output["substituted"].as_bool();
            let speaker = match &self.model_served {
                Some(model) => format!("model:{model}"),
                None => format!("unverified:provider:{}", self.exchange_id),
            };
            ("provider", speaker)
        };
        let digest = hash_value_total(&output["reply"]);
        self.history_hash = extend(&self.history_hash, "assistant", &digest);
        self.turns.push(self.turn(
            last.ordinal + 1,
            Some(last.turn_id.clone()),
            (source, speaker),
            "assistant",
            observed,
            digest,
        ));
    }

    fn turn(
        &self,
        ordinal: u64,
        parent_turn_id: Option<String>,
        (source, speaker_id): (&str, String),
        role: &str,
        observed_at_ms: u64,
        content_hash: String,
    ) -> ChatTurn {
        ChatTurn {
            turn_id: sha256_hex(format!("chat-turn/v1:{}:{ordinal}", self.exchange_id).as_bytes()),
            parent_turn_id,
            ordinal,
            speaker_id,
            role: role.to_owned(),
            source: source.to_owned(),
            observed_at_ms,
            content_hash,
        }
    }
}
