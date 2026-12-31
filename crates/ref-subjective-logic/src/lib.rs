//! ref-subjective-logic (codon `sj`) — Jøsang subjective logic binomial
//! opinions omega=(b,d,u,a), b+d+u=1: cumulative fusion and trust
//! discounting, projected probability E=b+a*u. Acquired wave5 cap309
//! from unmapped `algo:6c-subjective-logic-j-sang-opinions-with-uncertainty`.
//! Exact closed forms; fail-closed on invalid opinions (range, sum!=1)
//! and on fusing conflicting dogmatic opinions (u=0 both, disagreement:
//! fusion undefined in the theory, reported not faked). Identical
//! dogmatic opinions fuse to themselves.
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

/// Wave100: bounded/masked error echo.
fn echo(s: &str) -> String {
    s.chars().take(64).map(|c| {
        if c.is_control() || matches!(c, '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{feff}') { '?' } else { c }
    }).collect()
}
fn check_fields(v: &Value, allowed: &[&str], what: &str) -> Result<(), OrganelleError> {
    let obj = v
        .as_object()
        .ok_or_else(|| err(format!("{what} object required")))?;
    if let Some(k) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(err(format!("unknown field {} in {what}", echo(k))));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Opinion {
    pub b: f64,
    pub d: f64,
    pub u: f64,
    pub a: f64,
}
impl Opinion {
    pub fn expectation(&self) -> f64 {
        (self.b + self.a * self.u).clamp(0.0, 1.0)
    }
    pub fn to_json(&self) -> Value {
        serde_json::json!(
        {"belief": self.b, "disbelief": self.d, "uncertainty": self.u,
         "base_rate": self.a, "expectation": self.expectation()})
    }
}
pub fn parse_opinion(v: &Value, what: &str) -> Result<Opinion, OrganelleError> {
    check_fields(
        v,
        &["belief", "disbelief", "uncertainty", "base_rate"],
        what,
    )?;
    let get = |k: &str| {
        v[k].as_f64()
            .ok_or_else(|| err(format!("{what}.{k}: numeric required")))
    };
    let o = Opinion {
        b: get("belief")?,
        d: get("disbelief")?,
        u: get("uncertainty")?,
        a: get("base_rate")?,
    };
    for (k, x) in [
        ("belief", o.b),
        ("disbelief", o.d),
        ("uncertainty", o.u),
        ("base_rate", o.a),
    ] {
        if !x.is_finite() || !(0.0..=1.0).contains(&x) {
            return Err(err(format!("{what}.{k}: [0,1] required")));
        }
    }
    let o = Opinion {
        b: if o.b == 0.0 { 0.0 } else { o.b },
        d: if o.d == 0.0 { 0.0 } else { o.d },
        u: if o.u == 0.0 { 0.0 } else { o.u },
        a: if o.a == 0.0 { 0.0 } else { o.a },
    };
    if (o.b + o.d + o.u - 1.0).abs() > 1e-9 {
        return Err(err(format!(
            "{what}: belief+disbelief+uncertainty must = 1"
        )));
    }
    Ok(o)
}
fn validate_opinion(o: Opinion, what: &str) -> Result<Opinion, OrganelleError> {
    for (k, v) in [
        ("belief", o.b),
        ("disbelief", o.d),
        ("uncertainty", o.u),
        ("base_rate", o.a),
    ] {
        if !v.is_finite() || !(0.0..=1.0).contains(&v) {
            return Err(err(format!("{what}.{k}: [0,1] required")));
        }
    }
    if (o.b + o.d + o.u - 1.0).abs() > 1e-9 {
        return Err(err(format!(
            "{what}: belief+disbelief+uncertainty must = 1"
        )));
    }
    // Wave100 bundled: direct-API -0.0 normalised as parse_opinion does.
    Ok(Opinion {
        b: if o.b == 0.0 { 0.0 } else { o.b },
        d: if o.d == 0.0 { 0.0 } else { o.d },
        u: if o.u == 0.0 { 0.0 } else { o.u },
        a: if o.a == 0.0 { 0.0 } else { o.a },
    })
}
/// Cumulative fusion (Jøsang): independent evidence adds, uncertainty shrinks.
pub fn fuse(x: Opinion, y: Opinion) -> Result<Opinion, OrganelleError> {
    // Direct-API callers bypass parse_opinion; validate here too so
    // invalid/NaN opinions cannot clamp or serialise as null.
    let x = validate_opinion(x, "a")?;
    let y = validate_opinion(y, "b")?;
    let denom = x.u + y.u - x.u * y.u;
    if denom == 0.0 {
        // both dogmatic
        if (x.b - y.b).abs() < 1e-12 && (x.d - y.d).abs() < 1e-12 {
            return Ok(x);
        }
        return Err(err(
            "fuse: conflicting dogmatic opinions (u=0 both) — fusion undefined",
        ));
    }
    // Wave100 bundled: positive-term form; the difference form cancels
    // when both uncertainties approach 1.
    let a_denom = x.u * (1.0 - y.u) + y.u * (1.0 - x.u);
    let a = if a_denom == 0.0 {
        (x.a + y.a) / 2.0
    } else {
        (x.a * y.u * (1.0 - x.u) + y.a * x.u * (1.0 - y.u)) / a_denom
    };
    Ok(Opinion {
        b: ((x.b * y.u + y.b * x.u) / denom).clamp(0.0, 1.0),
        d: ((x.d * y.u + y.d * x.u) / denom).clamp(0.0, 1.0),
        u: (x.u * y.u / denom).clamp(0.0, 1.0),
        a: a.clamp(0.0, 1.0),
    })
}
/// Trust discounting: trust opinion about source applied to source's opinion.
pub fn discount(trust: Opinion, o: Opinion) -> Result<Opinion, OrganelleError> {
    // Wave100 bundled: direct-API callers bypass parse_opinion; fuse
    // already validated, discount clamped invalid/NaN opinions instead.
    let trust = validate_opinion(trust, "trust")?;
    let o = validate_opinion(o, "opinion")?;
    Ok(Opinion {
        b: (trust.b * o.b).clamp(0.0, 1.0),
        d: (trust.b * o.d).clamp(0.0, 1.0),
        u: (trust.d + trust.u + trust.b * o.u).clamp(0.0, 1.0),
        a: o.a,
    })
}
pub fn handle_op(op: &str, input: &Value) -> Result<Value, OrganelleError> {
    match op {
        "fuse" => {
            check_fields(input, &["a", "b"], "input")?;
            let x = parse_opinion(&input["a"], "a")?;
            let y = parse_opinion(&input["b"], "b")?;
            let f = fuse(x, y)?;
            Ok(serde_json::json!({"fused": f.to_json(),
                "conflict": (x.b * y.d + x.d * y.b)}))
        }
        "discount" => {
            check_fields(input, &["trust", "opinion"], "input")?;
            let t = parse_opinion(&input["trust"], "trust")?;
            let o = parse_opinion(&input["opinion"], "opinion")?;
            Ok(serde_json::json!({"discounted": discount(t, o)?.to_json()}))
        }
        _ => Err(OrganelleError::not_found(format!(
            "unknown op {}",
            echo(op)
        ))),
    }
}
pub fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "subjective-logic".to_string(),
        codon: "sj".to_string(),
        version: "1.0.0".to_string(),
        description: "Josang subjective logic: cumulative fusion, trust discounting".to_string(),
        contracts: vec![
            Contract {
                op: "fuse".to_string(),
                description: "Cumulative fusion of two binomial opinions".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["a","b"],"properties":{"a":{"type":"object","additionalProperties":false,"required":["belief","disbelief","uncertainty","base_rate"],"properties":{"belief":{"type":"number","minimum":0,"maximum":1},"disbelief":{"type":"number","minimum":0,"maximum":1},"uncertainty":{"type":"number","minimum":0,"maximum":1},"base_rate":{"type":"number","minimum":0,"maximum":1}}},"b":{"type":"object","additionalProperties":false,"required":["belief","disbelief","uncertainty","base_rate"],"properties":{"belief":{"type":"number","minimum":0,"maximum":1},"disbelief":{"type":"number","minimum":0,"maximum":1},"uncertainty":{"type":"number","minimum":0,"maximum":1},"base_rate":{"type":"number","minimum":0,"maximum":1}}}}}),
                mutation_class: None,
                required_capability: None,
            },
            Contract {
                op: "discount".to_string(),
                description: "Trust-discount an opinion".to_string(),
                input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["trust","opinion"],"properties":{"trust":{"type":"object","additionalProperties":false,"required":["belief","disbelief","uncertainty","base_rate"],"properties":{"belief":{"type":"number","minimum":0,"maximum":1},"disbelief":{"type":"number","minimum":0,"maximum":1},"uncertainty":{"type":"number","minimum":0,"maximum":1},"base_rate":{"type":"number","minimum":0,"maximum":1}}},"opinion":{"type":"object","additionalProperties":false,"required":["belief","disbelief","uncertainty","base_rate"],"properties":{"belief":{"type":"number","minimum":0,"maximum":1},"disbelief":{"type":"number","minimum":0,"maximum":1},"uncertainty":{"type":"number","minimum":0,"maximum":1},"base_rate":{"type":"number","minimum":0,"maximum":1}}}}}),
                mutation_class: None,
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
    fn op(b: f64, d: f64, u: f64, a: f64) -> Opinion {
        Opinion { b, d, u, a }
    }
    #[test]
    fn manifest_validates() {
        assert!(organelle_manifest::validate_manifest_json(
            &serde_json::to_value(manifest()).unwrap()
        )
        .is_ok());
    }
    #[test]
    fn fuse_vacuous_is_identity() {
        // u=1 opinion adds no evidence
        let x = op(0.6, 0.2, 0.2, 0.5);
        let f = fuse(x, op(0.0, 0.0, 1.0, 0.5)).unwrap();
        assert!((f.b - 0.6).abs() < 1e-12 && (f.u - 0.2).abs() < 1e-12);
    }
    #[test]
    fn fuse_agreeing_shrinks_uncertainty() {
        let f = fuse(op(0.8, 0.0, 0.2, 0.5), op(0.8, 0.0, 0.2, 0.5)).unwrap();
        // denom=.36, b=.32/.36=.888.., u=.04/.36=.111..
        assert!((f.b - 0.32 / 0.36).abs() < 1e-12);
        assert!((f.u - 0.04 / 0.36).abs() < 1e-12);
        assert!((f.b + f.d + f.u - 1.0).abs() < 1e-12);
    }
    #[test]
    fn fuse_conflicting_balances() {
        let f = fuse(op(0.9, 0.0, 0.1, 0.5), op(0.0, 0.9, 0.1, 0.5)).unwrap();
        assert!((f.b - f.d).abs() < 1e-12);
        assert!((f.expectation() - 0.5).abs() < 1e-9);
    }
    #[test]
    fn discount_full_and_zero_trust() {
        let o = op(0.8, 0.1, 0.1, 0.3);
        let full = discount(op(1.0, 0.0, 0.0, 0.5), o).unwrap();
        assert!((full.b - 0.8).abs() < 1e-12);
        let none = discount(op(0.0, 1.0, 0.0, 0.5), o).unwrap();
        assert_eq!(none.b, 0.0);
        assert!((none.u - 1.0).abs() < 1e-12); // vacuous
        let half = discount(op(0.5, 0.0, 0.5, 0.5), o).unwrap();
        assert!((half.b + half.d + half.u - 1.0).abs() < 1e-12);
        // Wave100 bundled: invalid direct-API opinions refused, not clamped.
        assert!(discount(op(f64::NAN, 0.0, 0.0, 0.5), o).is_err());
        assert!(discount(op(1.0, 0.0, 0.0, 0.5), op(2.0, 0.0, 0.0, 0.5)).is_err());
    }
    #[test]
    fn dogmatic_conflict_rejected_identical_ok() {
        assert!(fuse(op(1.0, 0.0, 0.0, 0.5), op(0.0, 1.0, 0.0, 0.5)).is_err());
        assert!(fuse(op(1.0, 0.0, 0.0, 0.5), op(1.0, 0.0, 0.0, 0.5)).is_ok());
    }
    #[test]
    fn fail_closed() {
        assert!(handle_op("fuse", &serde_json::json!({"a":{"belief":0.5,"disbelief":0.5,"uncertainty":0.5,"base_rate":0.5},
            "b":{"belief":0.5,"disbelief":0.0,"uncertainty":0.5,"base_rate":0.5}})).is_err()); // sum 1.5
        assert!(handle_op("discount", &serde_json::json!({"trust":{"belief":2.0,"disbelief":0.0,"uncertainty":0.0,"base_rate":0.5},
            "opinion":{"belief":0.5,"disbelief":0.0,"uncertainty":0.5,"base_rate":0.5}})).is_err());
        assert!(handle_op("x", &serde_json::json!({})).is_err());
    }
}
