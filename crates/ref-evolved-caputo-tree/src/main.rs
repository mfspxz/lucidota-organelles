use std::io::Read;
use std::process::ExitCode;

/// Wave147 (CLI): duplicate object keys were silently last-wins in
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
                        return Err(serde::de::Error::custom(format!(
                            "duplicate JSON object key {k:?}"
                        )));
                    }
                }
                Ok(StrictValue(serde_json::Value::Object(out)))
            }
        }
        deserializer.deserialize_any(V)
    }
}
/// Real-invocation surface: `--manifest` prints manifest JSON; otherwise
/// reads {"op": "...", "input": {...}} from stdin, prints output JSON.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 1 && args[0] == "--manifest" {
        println!(
            "{}",
            serde_json::to_string(&ref_evolved_caputo_tree::manifest()).unwrap()
        );
        return ExitCode::SUCCESS;
    }
    if !args.is_empty() {
        eprintln!("usage: [--manifest] < envelope-json");
        return ExitCode::from(2);
    }
    // Wave111: stdin was read unbounded and the envelope was lenient
    // (extra fields ignored, mistyped op became "", missing input null,
    // unknown CLI args ignored, --manifest accepted trailing junk).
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
    let envelope_ok = v.as_object().is_some_and(|o| {
        o.keys().all(|k| k == "op" || k == "input")
            && o.get("op").is_some_and(|op| op.is_string())
            && o.contains_key("input")
    });
    if !envelope_ok {
        eprintln!("envelope must be exactly {{\"op\": string, \"input\": value}}");
        return ExitCode::from(2);
    }
    match ref_evolved_caputo_tree::handle_op(v["op"].as_str().unwrap_or(""), &v["input"]) {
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
