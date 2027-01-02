//! Production consumer CLI for ref-truth-store.
//! Usage: truth-store <path> upsert <entity> <payload-json>
//!        truth-store <path> read <id> | by-entity <entity> | len
use ref_truth_store::{validate_record, FileTruthStore};

/// Wave164: argument echoes bounded, invisibles masked.
fn bounded_echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control()
                || matches!(c,
                    '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                    | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                    | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                    | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                    | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                    | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
                    | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            {
                '?'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 64 {
        out.push('…');
    }
    out
}

/// Wave164: duplicate object keys in payload JSON were last-wins
/// at parse, silently dropping earlier content. Scan the raw text
/// tracking per-object key sets (serde_json has already validated
/// the syntax by the time this runs).
fn has_duplicate_keys(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    // Stack of key sets for open objects; None marks an array frame.
    let mut stack: Vec<Option<std::collections::HashSet<String>>> = Vec::new();
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                stack.push(Some(std::collections::HashSet::new()));
                i += 1;
            }
            b'[' => {
                stack.push(None);
                i += 1;
            }
            b'}' | b']' => {
                stack.pop();
                i += 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < bytes.len() {
                    match bytes[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
                // A string followed by ':' inside an object is a key.
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b':' {
                    if let Some(Some(keys)) = stack.last_mut() {
                        if let Ok(key) = serde_json::from_str::<String>(&text[start..i]) {
                            if !keys.insert(key) {
                                return true;
                            }
                        }
                    }
                }
            }
            _ => i += 1,
        }
    }
    false
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = || -> Result<String, String> {
        let (path, cmd, rest) = match args.as_slice() {
            [p, c, r @ ..] => (p.clone(), c.clone(), r.to_vec()),
            _ => return Err("usage: truth-store <path> upsert|read|by-entity|len ...".into()),
        };
        let mut store = FileTruthStore::open(&path).map_err(|e| e.to_string())?;
        match (cmd.as_str(), rest.as_slice()) {
            ("upsert", [entity, payload]) => {
                let v: serde_json::Value =
                    serde_json::from_str(payload).map_err(|e| e.to_string())?;
                if has_duplicate_keys(payload) {
                    return Err("payload JSON has duplicate object keys".into());
                }
                store.upsert_durable(entity, v).map_err(|e| e.to_string())
            }
            ("read", [id]) => {
                // Wave164: malformed ids are named, not "not found".
                if id.len() != 64
                    || !id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    return Err(format!(
                        "read id must be 64 lowercase hex chars: {}",
                        bounded_echo(id)
                    ));
                }
                store
                    .read(id)
                    .map(|r| serde_json::to_string(r).unwrap())
                    .ok_or_else(|| format!("not found: {}", bounded_echo(id)))
            }
            ("by-entity", [entity]) => {
                validate_record(entity, &serde_json::Value::Null)
                    .map_err(|_| format!("entity not canonical: {}", bounded_echo(entity)))?;
                Ok(serde_json::to_string(&store.read_by_entity(entity)).unwrap())
            }
            ("len", []) => Ok(store.len().to_string()),
            _ => Err("usage: truth-store <path> upsert <entity> <json> | read <id> | by-entity <entity> | len".into()),
        }
    };
    match run() {
        Ok(out) => println!("{out}"),
        Err(e) => {
            eprintln!("truth-store: {e}");
            std::process::exit(1);
        }
    }
}
