# Speaker and turn receipts

For hosted `mc.chat` and `ml.chat`, the host observes the incoming messages
before invoking the handler. It observes one assistant response on success.
Both sides share the original invocation receipt and its single, synced ORL1
append in a production host. A completed provider error records the input
only. Refused requests get a refusal receipt without a chat. A crash before
receipt append can leave an unresolved effect reservation. The chat receipt
does not recover text or prove what a remote provider did in that interval.

Read the response metadata from the surface you used.

| Surface | Field |
|---|---|
| MCP | `result._meta["cc.cutecity/chat"]` |
| REST or Unix JSON | `chat` |
| Native Rust | `host.receipt_by_id(&ok.receipt_id).unwrap().chat` |

For a stopped host or a consistent copy of its log, use the offline reader.

```sh
e2e-consumer turns --receipt-log "$ORGANELLE_RECEIPT_LOG" --receipt-id "$RECEIPT_ID"
```

The reader checks the whole hash chain, then returns the requested chat.
Its verdict is `CHAIN-CONSISTENT`. Independent authentication still requires
a trusted anchor. Upgrade offline readers with the host. The new reader
verifies old receipts without changing their hashes. An old reader cannot
verify the extra field. Rust callers constructing a Receipt or WireResponse
literal for unrelated operations add `chat: None`.

## Continue a conversation

Send the prior receipt ID in the top-level chat input, next to `messages`.
Use the same caller. Replay the entire ordered role and content history,
including the previous reply, followed by at least one new message.
This example continues an earlier stub exchange.

```json
{
  "chat_parent_receipt_id": "<previous receipt ID>",
  "messages": [
    {"role": "user", "content": "ping"},
    {"role": "assistant", "content": "stub-echo: ping"},
    {"role": "user", "content": "next"}
  ]
}
```

The host checks the history digest before contacting a provider. A bad
parent, changed history, or caller mismatch is refused. Only new turns are
returned. Without a parent the call starts a distinct conversation, even for
identical text. Two continuations of one parent branch from that parent.
Their ordinal numbers may coincide. Their turn IDs distinguish them.
Provider retries inside a single call only produce one delivered reply.
A second API call is a new exchange.

## Interpreting the record

- Each turn has a host-issued ID, parent ID, ordinal, role, speaker ID,
  source, observed Unix milliseconds and a digest of its JSON content.
  The ID combines a boot-scoped atomic exchange allocation with the ordinal.
  Timestamps can tie. Follow parent links for ordering.
- Each exchange carries a conversation ID, exchange ID, parent receipt ID,
  trace ID, history digest, requested, sent and served models, lane and
  substitution status where available. The receipt binds caller, transport,
  verdict, host time, code version, input and output hashes.
- The final user message is attributed to the caller bound to the invocation.
  External callers use grant subjects. Native callers supply their context.
  A shared service identity cannot identify individual people behind it.
- A served model is the provider's report. Missing identity is unverified.
  The stub identifies itself as `stub:mc`. Supplied earlier messages carry
  unverified speaker IDs and the host observation time. A message cannot
  assert its own authenticated speaker or original send time.
- The new metadata contains content hashes, not raw chat text. Protect the
  log as sensitive metadata. Hashes can reveal predictable inputs. Provider
  prompts, responses and other logs have separate data handling requirements.
- The host accepts up to 4,096 messages per request. Standalone model SDK
  calls, streaming APIs outside the host and external chat clients do not
  automatically produce these records.
