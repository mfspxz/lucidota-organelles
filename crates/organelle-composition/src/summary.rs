//! Read-only text summary on an existing host. No new transport or registration.
use organelle_host::{CallContext, CallError, CallOk, Host};
use serde_json::json;

#[derive(Debug)]
pub struct TextSummary {
    pub lines: u64,
    pub words: u64,
    pub trigrams: u64,
    /// Digest of the three counts only. Different texts can share this digest.
    pub fingerprint: String,
    /// Invocation IDs in lines, words, trigrams, seal order.
    pub receipts: [String; 4],
}

#[derive(Debug)]
pub enum SummaryError {
    InputSize,
    Call(CallError),
    InvalidOutput {
        receipt_id: String,
        field: &'static str,
    },
}

fn count(call: &CallOk, field: &'static str) -> Result<u64, SummaryError> {
    call.output[field]
        .as_u64()
        .ok_or_else(|| SummaryError::InvalidOutput {
            receipt_id: call.receipt_id.clone(),
            field,
        })
}

/// Summarize 1..=8192 bytes of UTF-8. Requires tt, tg and hs on the supplied host.
/// Each call uses the caller's context and emits its own native receipt.
/// Earlier calls remain recorded if a subsequent operation fails.
pub fn summarize_text(
    host: &Host,
    ctx: &CallContext,
    text: &str,
) -> Result<TextSummary, SummaryError> {
    if !(1..=8192).contains(&text.len()) {
        return Err(SummaryError::InputSize);
    }
    let invoke = |codon, op, input| host.call(ctx, codon, op, input).map_err(SummaryError::Call);
    let transform = |mode: &str| invoke("tt", "transform", json!({"text":text,"mode":mode}));
    let l = transform("lines")?;
    let lines = count(&l, "result")?;
    let w = transform("words")?;
    let words = count(&w, "result")?;
    let t = invoke("tg", "trigrams", json!({"text":text}))?;
    let trigrams = count(&t, "count")?;
    let data = json!({"lines":lines,"words":words,"trigrams":trigrams});
    let seal = invoke("hs", "seal", json!({"data":data}))?;
    let fingerprint = seal.output["sha256"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| SummaryError::InvalidOutput {
            receipt_id: seal.receipt_id.clone(),
            field: "sha256",
        })?;
    Ok(TextSummary {
        lines,
        words,
        trigrams,
        fingerprint: fingerprint.to_owned(),
        receipts: [l.receipt_id, w.receipt_id, t.receipt_id, seal.receipt_id],
    })
}
