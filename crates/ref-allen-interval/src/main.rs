use std::io::Read;
use std::process::ExitCode;
/// Wave129: duplicate object keys were silently last-wins in
/// serde_json::Value parsing; reject them at any depth.
struct StrictValue(serde_json::Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("any JSON value without duplicate object keys")
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::json!(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<StrictValue, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(serde_json::Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v.to_string())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::String(v)))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<StrictValue, E> {
                Ok(StrictValue(serde_json::Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = Vec::new();
                while let Some(StrictValue(v)) = seq.next_element()? {
                    out.push(v);
                }
                Ok(StrictValue(serde_json::Value::Array(out)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<StrictValue, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, StrictValue(v))) = map.next_entry::<String, StrictValue>()? {
                    if out.insert(k.clone(), v).is_some() {
                        let masked: String = k
                            .chars()
                            .take(64)
                            .map(|c| {
                                if c.is_control()
                                    || matches!(c,
                                        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}'
                                        | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180e}'
                                        | '\u{200b}'..='\u{200f}' | '\u{2028}' | '\u{2029}'
                                        | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                                        | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
                                        | '\u{feff}' | '\u{ffa0}' | '\u{00a0}' | '\u{1680}'
                                        | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}'
                                        | '\u{3000}' | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
                                        | '\u{e0100}'..='\u{e01ef}')
                                {
                                    '?'
                                } else {
                                    c
                                }
                            })
                            .collect();
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON object key {masked}"
                        )));
                    }
                }
                Ok(StrictValue(serde_json::Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--manifest" {
        println!(
            "{}",
            serde_json::to_string(&ref_allen_interval::manifest()).unwrap()
        );
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("usage: [--manifest] < envelope-json");
        return ExitCode::from(2);
    }
    // Wave95: stdin was read unbounded and the envelope was lenient
    // (extra fields ignored, mistyped op became "", missing input null).
    let mut s = String::new();
    if std::io::stdin()
        .take(16 * 1024 * 1024 + 1)
        .read_to_string(&mut s)
        .is_err()
    {
        return ExitCode::from(2);
    }
    if s.len() > 16 * 1024 * 1024 {
        eprintln!("stdin exceeds 16MiB cap");
        return ExitCode::from(2);
    }
    let v: serde_json::Value = match serde_json::from_str::<StrictValue>(&s).map(|StrictValue(v)| v)
    {
        Ok(v) => v,
        Err(e) => {
            eprintln!("bad json: {e}");
            return ExitCode::from(2);
        }
    };
    // Wave165: envelope defects name the actual shape; missing,
    // null and mistyped op are distinct, echoes masked.
    fn type_name(v: &serde_json::Value) -> &'static str {
        match v {
            serde_json::Value::Null => "null",
            serde_json::Value::Bool(_) => "boolean",
            serde_json::Value::Number(_) => "number",
            serde_json::Value::String(_) => "string",
            serde_json::Value::Array(_) => "array",
            serde_json::Value::Object(_) => "object",
        }
    }
    fn echo(s: &str) -> String {
        let mut out: String = s
            .chars()
            .take(64)
            .map(|c| {
                if c.is_control()
                    || matches!(c,
                        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
                        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
                        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
                        | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
                        | '\u{202f}' | '\u{205f}' | '\u{3000}'
                        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}'
                        | '\u{e0100}'..='\u{e01ef}')
                {
                    '?'
                } else {
                    c
                }
            })
            .collect();
        if s.chars().count() > 64 {
            out.push('\u{2026}');
        }
        out
    }
    let Some(obj) = v.as_object() else {
        eprintln!("envelope must be object, got {}", type_name(&v));
        return ExitCode::from(2);
    };
    if let Some(k) = obj.keys().find(|k| *k != "op" && *k != "input") {
        eprintln!(
            "unknown envelope field {} ({})",
            echo(k),
            type_name(&obj[k])
        );
        return ExitCode::from(2);
    }
    match obj.get("op") {
        None => {
            eprintln!("envelope op: missing (required)");
            return ExitCode::from(2);
        }
        Some(serde_json::Value::Null) => {
            eprintln!("envelope op: null not allowed");
            return ExitCode::from(2);
        }
        Some(serde_json::Value::String(s)) if s.is_empty() => {
            eprintln!("envelope op: empty string not allowed");
            return ExitCode::from(2);
        }
        Some(serde_json::Value::String(_)) => {}
        Some(other) => {
            eprintln!("envelope op must be string, got {}", type_name(other));
            return ExitCode::from(2);
        }
    }
    if !obj.contains_key("input") {
        eprintln!("envelope input: missing (required)");
        return ExitCode::from(2);
    }
    match ref_allen_interval::handle_op(v["op"].as_str().unwrap_or(""), &v["input"]) {
        Ok(out) => {
            println!("{}", out);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
