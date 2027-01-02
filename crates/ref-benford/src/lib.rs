//! ref-benford (codon `bf`) — Benford's law first-digit analysis:
//! P(d)=log10(1+1/d), d=1..9; chi-square (df=8), MAD with Nigrini
//! conformity bands, per-digit z. Acquired wave4 cap305 from unmapped
//! `algo:2c-benford-s-law-with-the-actual-theorem`.
//! Exact deterministic; fail-closed on empty/zero/non-finite input.
//! Small samples are reported, not hidden: `sample_size` + `reliable`
//! (n>=100 heuristic flag, verdict itself is the MAD band only).
use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;
fn err(m: impl Into<String>) -> OrganelleError {
    OrganelleError::new("rejected", m)
}

/// Wave129: extended invisible set (variation selectors incl.
/// supplement, tag chars, Hangul fillers, grapheme joiner, braille
/// blank, ...) — the wave94/95 set let these mint lookalike
/// identities and leak through error echoes.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
        | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
        | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}'
        | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}'
        | '\u{202f}' | '\u{205f}' | '\u{3000}'
        | '\u{e0001}' | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn echo(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || is_invisible(c) {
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
fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
/// Wave129: missing vs null vs mistyped were conflated into one
/// message; distinguish them (schema `required` is not `null`).
fn field<'a>(input: &'a Value, key: &str) -> Result<&'a Value, OrganelleError> {
    match input.get(key) {
        None => Err(err(format!("{key}: missing (required)"))),
        Some(Value::Null) => Err(err(format!("{key}: null not allowed"))),
        Some(v) => Ok(v),
    }
}

pub fn expected() -> [f64; 9] {
    let mut e = [0.0; 9];
    for d in 1..=9 {
        e[d - 1] = (1.0 + 1.0 / d as f64).log10();
    }
    e
}
pub fn first_digit(x: f64) -> Result<u8, OrganelleError> {
    if !x.is_finite() || x == 0.0 {
        return Err(err("first_digit: finite non-zero required"));
    }
    // Shortest scientific repr starts with the leading digit. Repeated
    // *10//10 scaling accumulates error (1e-293 read as 9 before wave30).
    let s = format!("{:e}", x.abs());
    Ok(s.as_bytes()[0] - b'0')
}
pub fn analyze(numbers: &[f64]) -> Result<Value, OrganelleError> {
    if numbers.is_empty() || numbers.len() > 100_000 {
        return Err(err("analyze: 1..=100000 numbers required"));
    }
    let mut counts = [0usize; 9];
    for (idx, &x) in numbers.iter().enumerate() {
        // Wave165: element errors name the index, as on the
        // organelle surface.
        let d =
            first_digit(x).map_err(|_| err(format!("numbers[{idx}]: finite non-zero required")))?;
        counts[(d - 1) as usize] += 1;
    }
    analyze_counts(counts, numbers.len())
}
fn analyze_counts(counts: [usize; 9], total: usize) -> Result<Value, OrganelleError> {
    let n = total as f64;
    let exp = expected();
    let (mut chi2, mut mad) = (0.0f64, 0.0f64);
    let mut digits = Vec::new();
    for d in 1..=9 {
        let obs = counts[d - 1] as f64 / n;
        let e = exp[d - 1];
        chi2 += (counts[d - 1] as f64 - e * n).powi(2) / (e * n);
        mad += (obs - e).abs();
        let sd = (e * (1.0 - e) / n).sqrt();
        let z = if sd == 0.0 {
            0.0
        } else {
            ((obs - e).abs() - 1.0 / (2.0 * n)).max(0.0) / sd
        };
        digits.push(
            serde_json::json!({"digit":d,"count":counts[d-1],"observed":obs,
            "expected":e,"z":z}),
        );
    }
    mad /= 9.0;
    let verdict = if mad <= 0.006 {
        "close_conformity"
    } else if mad <= 0.012 {
        "acceptable_conformity"
    } else if mad <= 0.015 {
        // Nigrini marginal ceiling (was 0.014)
        "marginal_conformity"
    } else {
        "nonconformity"
    };
    Ok(
        serde_json::json!({"sample_size":total,"reliable":total>=100,
        "chi_square":chi2,"df":8,"mad":mad,"verdict":verdict,"digits":digits}),
    )
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    // Wave61: unknown op was masked by input-shape errors, unknown
    // fields were silently ignored, the count cap fired only after
    // converting every element, and large JSON integers were rounded
    // through f64 (9999999999999999 read as digit 1, not 9).
    let allowed: &[&str] = match op {
        "analyze" => &["numbers"],
        "expected" => &[],
        _ => {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                echo(op)
            )))
        }
    };
    let obj = input
        .as_object()
        .ok_or_else(|| err(format!("input: object required, got {}", type_name(input))))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!(
            "unknown field {} ({})",
            echo(k),
            type_name(&obj[k])
        )));
    }
    match op {
        "analyze" => {
            let numbers = field(input, "numbers")?;
            let arr = numbers.as_array().ok_or_else(|| {
                err(format!(
                    "numbers: array required, got {}",
                    type_name(numbers)
                ))
            })?;
            if arr.is_empty() || arr.len() > 100_000 {
                return Err(err("analyze: 1..=100000 numbers required"));
            }
            let mut counts = [0usize; 9];
            for (idx, x) in arr.iter().enumerate() {
                // Wave129: element errors identify the index and type;
                // a bare "numeric required" over 100k elements is
                // unactionable, and null != string != zero.
                let d = if let Some(i) = x.as_i64() {
                    if i == 0 {
                        return Err(err(format!("numbers[{idx}]: finite non-zero required")));
                    }
                    (i.unsigned_abs().to_string().as_bytes()[0] - b'0') as usize
                } else if let Some(u) = x.as_u64() {
                    if u == 0 {
                        return Err(err(format!("numbers[{idx}]: finite non-zero required")));
                    }
                    (u.to_string().as_bytes()[0] - b'0') as usize
                } else if let Some(f) = x.as_f64() {
                    if f == 0.0 || !f.is_finite() {
                        return Err(err(format!("numbers[{idx}]: finite non-zero required")));
                    }
                    first_digit(f)? as usize
                } else {
                    return Err(err(format!(
                        "numbers[{idx}]: numeric required, got {}",
                        type_name(x)
                    )));
                };
                counts[d - 1] += 1;
            }
            analyze_counts(counts, arr.len())
        }
        _ => Ok(serde_json::json!({"distribution":
            expected().iter().enumerate().map(|(i,p)| serde_json::json!({"digit":i+1,"probability":p})).collect::<Vec<_>>()})),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "benford".to_string(),
        codon: "bf".to_string(),
        version: "1.0.0".to_string(),
        description: "Benford first-digit analysis: chi-square, MAD, z; strict canonical input handling".to_string(),
        contracts: vec![
            Contract {
                op: "analyze".to_string(),
                description: "First-digit conformity of a number set; strict canonical input handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["numbers"],"properties":{"numbers":{"type":"array","minItems":1,"maxItems":100000,"items":{"type":"number","description":"finite non-zero; zero rejected by handler"}}}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
            Contract {
                op: "expected".to_string(),
                description: "Benford expected distribution P(d)=log10(1+1/d); strict canonical input handling".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"properties":{}}),
                mutation_class: Some(MutationClass::ReadOnly),
                required_capability: None,
            },
        ],
        authority: Authority {
            mutation_class: MutationClass::ReadOnly,
            declared_valence: Valence::Proven,
            required_capability: None,
            granted_capabilities: vec![],
        },
        transports: Transport::all().to_vec(),
        receipt_policy: ReceiptPolicy {
            content_addressed: true,
            algorithm: RECEIPT_ALGORITHM.to_string(),
            chain: true,
        },
    }
}
pub struct Wrapped {
    manifest: OrganelleManifest,
}
pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(Wrapped {
        manifest: manifest(),
    })
}
impl Organelle for Wrapped {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }
    fn handle(
        &self,
        _c: &CallContext,
        _h: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        handle_op(op, &input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn expected_sums_to_one() {
        assert!((expected().iter().sum::<f64>() - 1.0).abs() < 1e-12);
        assert!((expected()[0] - std::f64::consts::LOG10_2).abs() < 1e-12);
        assert!((expected()[8] - 0.04576).abs() < 1e-5);
    }
    #[test]
    fn first_digits() {
        for (x, d) in [
            (123.0, 1),
            (0.00456, 4),
            (-987.0, 9),
            (9.99, 9),
            (1e30, 1),
            (5e-30, 5),
            (20.0, 2),
        ] {
            assert_eq!(first_digit(x).unwrap(), d, "{x}");
        }
    }
    #[test]
    fn powers_of_two_conform() {
        // classic Benford-conforming sequence
        let v: Vec<f64> = (0..500).map(|i| 2f64.powi(i)).collect();
        let o = analyze(&v).unwrap();
        assert!(o["mad"].as_f64().unwrap() <= 0.012, "{}", o["mad"]);
        assert_eq!(o["reliable"], true);
    }
    #[test]
    fn uniform_digits_do_not_conform() {
        let v: Vec<f64> = (0..900).map(|i| (i % 9 + 1) as f64 * 10.0).collect();
        let o = analyze(&v).unwrap();
        assert_eq!(o["verdict"], "nonconformity");
        assert!(o["chi_square"].as_f64().unwrap() > 100.0);
    }
    #[test]
    fn fail_closed() {
        assert!(analyze(&[]).is_err());
        assert!(analyze(&[0.0]).is_err());
        assert!(analyze(&[f64::NAN]).is_err());
        assert!(analyze(&[f64::INFINITY]).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
