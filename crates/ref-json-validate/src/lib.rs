//! org-016 — Reference organelle: json-validate (codon `jv`).
//!
//! Validates an arbitrary JSON value against a caller-supplied schema using
//! the manifest crate's subset validator. ReadOnly, Proven (deterministic).

use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
use organelle_manifest::{
    Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
    MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
};
use serde_json::Value;
use std::sync::Arc;

fn manifest() -> OrganelleManifest {
    OrganelleManifest {
        schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
        name: "json-validate".to_string(),
        codon: "jv".to_string(),
        version: "1.0.0".to_string(),
        description: "reference JSON-schema validation organelle; strict fields (missing/null/mistyped named), extended-invisible echoes masked, contradictory bounds named exactly".to_string(),
        contracts: vec![Contract {
            op: "validate".to_string(),
            description: "validate value against schema (subset validator); explicit null value is present, schema must be an object".to_string(),
            // Wave89: schema was open and `value` undeclared.
            input_schema: serde_json::json!({
                "type": "object", "required": ["value", "schema"],
                "additionalProperties": false,
                "properties": {"value": {}, "schema": {"type": "object"}}
            }),
            mutation_class: Some(MutationClass::ReadOnly),
            required_capability: None,
        }],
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

pub struct JsonValidate {
    manifest: OrganelleManifest,
}

pub fn organelle() -> Arc<dyn Organelle> {
    Arc::new(JsonValidate {
        manifest: manifest(),
    })
}

/// Wave89: bounded/masked echo; error lists capped in count and size.
fn invisible(c: char) -> bool {
    // Wave123: canonical invisible/bidi set, masked in echoes.
    // Wave158: extended invisible set.
    c.is_control()
        || matches!(c,
            '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{115f}' | '\u{1160}'
            | '\u{17b4}' | '\u{17b5}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
            | '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
}
fn bounded(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(64)
        .map(|c| if invisible(c) { '?' } else { c })
        .collect();
    if s.chars().count() > 64 {
        out.push('\u{2026}');
    }
    out
}
fn cap_errors(errs: Vec<String>) -> Vec<String> {
    let total = errs.len();
    let mut out: Vec<String> = errs
        .into_iter()
        .take(100)
        .map(|e| {
            let mut s: String = e
                .chars()
                .take(256)
                .map(|c| if invisible(c) { '?' } else { c })
                .collect();
            if e.chars().count() > 256 {
                s.push('\u{2026}');
            }
            s
        })
        .collect();
    if total > 100 {
        out.push(format!("... and {} more errors", total - 100));
    }
    out
}

impl Organelle for JsonValidate {
    fn manifest(&self) -> OrganelleManifest {
        self.manifest.clone()
    }

    fn handle(
        &self,
        _ctx: &CallContext,
        _host: &dyn HostRef,
        op: &str,
        input: Value,
    ) -> Result<Value, OrganelleError> {
        if op != "validate" {
            return Err(OrganelleError::not_found(format!(
                "unknown op {}",
                bounded(op)
            )));
        }
        // required fields must be present (explicit null value is present);
        // the host gate enforces this too, but direct handle must not
        // report valid:true for a missing value/schema
        let Some(obj) = input.as_object() else {
            // Wave158: name the actual JSON shape.
            let shape = match &input {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            };
            return Ok(
                serde_json::json!({"valid": false, "errors": [format!("input must be an object with value and schema, got {shape}")]}),
            );
        };
        // Wave56: unknown top-level fields were silently ignored.
        if let Some(k) = obj.keys().find(|k| *k != "value" && *k != "schema") {
            return Ok(
                serde_json::json!({"valid": false, "errors": [format!("unknown field \"{}\"", bounded(k))]}),
            );
        }
        // Wave158: missing value vs missing schema are distinct;
        // explicit null value stays present/valid.
        if !obj.contains_key("value") {
            return Ok(serde_json::json!({"valid": false, "errors": ["missing field \"value\""]}));
        }
        if !obj.contains_key("schema") {
            return Ok(serde_json::json!({"valid": false, "errors": ["missing field \"schema\""]}));
        }
        let schema = &input["schema"];
        if !schema.is_object() {
            let shape = match schema {
                Value::Null => "null",
                Value::Bool(_) => "boolean",
                Value::Number(_) => "number",
                Value::String(_) => "string",
                Value::Array(_) => "array",
                Value::Object(_) => "object",
            };
            return Ok(
                serde_json::json!({"valid": false, "errors": [format!("schema must be an object, got {shape}")]}),
            );
        }
        // bound recursion/work: depth and node caps on value+schema,
        // counted iteratively so the check itself cannot stack-overflow
        fn within_caps(v: &Value) -> bool {
            let mut nodes = 0usize;
            // Wave56: node caps counted nodes, not bytes — a multi-MB
            // string (or key) sailed through. Budget string bytes too.
            let mut string_bytes = 0usize;
            let mut stack: Vec<(&Value, usize)> = vec![(v, 0)];
            while let Some((cur, depth)) = stack.pop() {
                nodes += 1;
                if nodes > 100_000 || depth > 128 {
                    return false;
                }
                match cur {
                    Value::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
                    Value::Object(m) => {
                        for (k, x) in m {
                            string_bytes += k.len();
                            stack.push((x, depth + 1));
                        }
                    }
                    Value::String(t) => string_bytes += t.len(),
                    _ => {}
                }
                if string_bytes > 1_000_000 {
                    return false;
                }
            }
            true
        }
        if !within_caps(&input["value"]) || !within_caps(schema) {
            return Ok(
                serde_json::json!({"valid": false, "errors": ["value/schema exceeds depth 128 or 100000 nodes"]}),
            );
        }
        // The caller-supplied schema must itself be structurally sound.
        let mut schema_errs = Vec::new();
        let schema_probe = organelle_manifest::validate_manifest_json(&serde_json::json!({
            "schema_version": "1", "name": "probe", "codon": "pb", "version": "1.0.0",
            "description": "probe",
            "contracts": [{"op": "x", "description": "x", "input_schema": schema}],
            "authority": {"mutation_class": "read_only", "declared_valence": "candidate"},
            "transports": ["native"],
            "receipt_policy": {"content_addressed": true, "algorithm": "sha256", "chain": true}
        }))
        .err();
        if let Some(errs) = schema_probe {
            schema_errs = errs
                .into_iter()
                .filter(|e| e.field.contains("input_schema"))
                .map(|e| e.to_string())
                .collect::<Vec<_>>();
        }
        // Wave56: schema sanity the manifest probe does not cover —
        // mistyped length/item keywords were silently unenforced,
        // duplicate required/enum entries and contradictory item
        // bounds passed, and an unbounded pattern is recompiled per
        // checked string.
        fn schema_sanity(schema: &Value, errs: &mut Vec<String>) {
            let Some(obj) = schema.as_object() else {
                return;
            };
            // Wave123: integer-valued floats (2.0) are valid JSON
            // Schema integers; only non-integral/negative refuse.
            fn keyword_u64(v: &Value) -> Option<u64> {
                if let Some(u) = v.as_u64() {
                    return Some(u);
                }
                let f = v.as_f64()?;
                if v.is_number()
                    && f.is_finite()
                    && f.fract() == 0.0
                    && (0.0..18446744073709551616.0).contains(&f)
                {
                    Some(f as u64)
                } else {
                    None
                }
            }
            for key in ["minLength", "maxLength", "minItems", "maxItems"] {
                if let Some(v) = obj.get(key) {
                    if keyword_u64(v).is_none() {
                        errs.push(format!("{key} must be a non-negative integer"));
                    }
                }
            }
            if let (Some(lo), Some(hi)) = (
                obj.get("minItems").and_then(keyword_u64),
                obj.get("maxItems").and_then(keyword_u64),
            ) {
                if lo > hi {
                    errs.push(format!("minItems {lo} exceeds maxItems {hi}"));
                }
            }
            // Wave158: integral-float length bounds (2.0) escaped the
            // manifest probe's as_u64 contradiction check, and
            // minimum/maximum beyond f64 precision compared equal.
            if let (Some(lo), Some(hi)) = (
                obj.get("minLength").and_then(keyword_u64),
                obj.get("maxLength").and_then(keyword_u64),
            ) {
                if lo > hi {
                    errs.push(format!(
                        "unsatisfiable schema: minLength {lo} exceeds maxLength {hi}"
                    ));
                }
            }
            if let (Some(lo), Some(hi)) = (obj.get("minimum"), obj.get("maximum")) {
                let exact = |v: &Value| -> Option<i128> {
                    let n = v.as_number()?;
                    if let Some(i) = n.as_i64() {
                        return Some(i as i128);
                    }
                    if let Some(u) = n.as_u64() {
                        return Some(u as i128);
                    }
                    let f = n.as_f64()?;
                    (f.is_finite() && f.fract() == 0.0 && f.abs() < 1.7e38).then_some(f as i128)
                };
                let contra = match (exact(lo), exact(hi)) {
                    (Some(a), Some(b)) => a > b,
                    _ => match (lo.as_f64(), hi.as_f64()) {
                        (Some(a), Some(b)) => a > b,
                        _ => false,
                    },
                };
                if contra {
                    errs.push("unsatisfiable schema: minimum exceeds maximum (exact)".to_string());
                }
            }
            if let Some(req) = obj.get("required").and_then(|v| v.as_array()) {
                let mut seen = std::collections::HashSet::new();
                for r in req {
                    if !seen.insert(r.to_string()) {
                        errs.push(format!("duplicate required entry {r}"));
                    }
                }
            }
            if let Some(enm) = obj.get("enum").and_then(|v| v.as_array()) {
                // Wave89: pairwise duplicate scan was O(n^2) — a
                // 90k-entry enum took 78s. Hash the normalized form.
                let mut seen = std::collections::HashSet::new();
                for e in enm {
                    if !seen.insert(normalize_numbers(e).to_string()) {
                        errs.push("duplicate enum entry".to_string());
                        break;
                    }
                }
            }
            // Wave123: unsatisfiable schemas named as such instead
            // of silently rejecting every value.
            if obj.get("additionalProperties") == Some(&Value::Bool(false)) {
                if let Some(req) = obj.get("required").and_then(|v| v.as_array()) {
                    let props = obj.get("properties").and_then(|v| v.as_object());
                    for r in req.iter().filter_map(|v| v.as_str()) {
                        if !props.is_some_and(|p| p.contains_key(r)) {
                            errs.push(format!(
                                "unsatisfiable schema: required property \"{}\" is refused by additionalProperties",
                                bounded(r)
                            ));
                        }
                    }
                }
            }
            if let Some(c) = obj.get("const") {
                let type_ok = match obj.get("type").and_then(|v| v.as_str()) {
                    None => true,
                    Some("object") => c.is_object(),
                    Some("array") => c.is_array(),
                    Some("string") => c.is_string(),
                    Some("number") => c.is_number(),
                    Some("integer") => {
                        c.as_i64().is_some()
                            || c.as_u64().is_some()
                            || c.as_f64()
                                .is_some_and(|f| f.is_finite() && f.fract() == 0.0)
                    }
                    Some("boolean") => c.is_boolean(),
                    Some("null") => c.is_null(),
                    Some(_) => true,
                };
                let bound_ok = match (
                    c.as_f64(),
                    obj.get("minimum").and_then(|v| v.as_f64()),
                    obj.get("maximum").and_then(|v| v.as_f64()),
                ) {
                    (Some(x), lo, hi) => lo.is_none_or(|l| x >= l) && hi.is_none_or(|h| x <= h),
                    _ => true,
                };
                if !type_ok || !bound_ok {
                    errs.push("unsatisfiable schema: const contradicts type/bounds".to_string());
                }
            }
            if let Some(pat) = obj.get("pattern").and_then(|v| v.as_str()) {
                if pat.len() > 4096 {
                    errs.push("pattern exceeds 4096 bytes".to_string());
                }
            }
            if let Some(props) = obj.get("properties").and_then(|v| v.as_object()) {
                for sub in props.values() {
                    schema_sanity(sub, errs);
                }
            }
            if let Some(items) = obj.get("items") {
                schema_sanity(items, errs);
            }
            if let Some(ap) = obj.get("additionalProperties") {
                // Wave89: mistyped additionalProperties was silently
                // unenforced, and the manifest probe does not recurse
                // into its nested schema — validate both here.
                match ap {
                    Value::Bool(_) => {}
                    Value::Object(_) => {
                        for e in
                            organelle_manifest::validate_schema_shape(ap, "additionalProperties")
                        {
                            errs.push(e.to_string());
                        }
                        schema_sanity(ap, errs);
                    }
                    _ => errs.push(
                        "additionalProperties must be a boolean or schema object".to_string(),
                    ),
                }
            }
        }
        // Wave56: JSON numbers compare by value (1 == 1.0, -0.0 == 0);
        // serde Number equality is representation-sensitive, so
        // integral floats are normalized to integers on both sides
        // before validation (enum/const/integer-type semantics).
        fn normalize_numbers(v: &Value) -> Value {
            match v {
                Value::Number(n) => match n.as_f64() {
                    Some(f)
                        if n.is_f64()
                            && f.is_finite()
                            && f.fract() == 0.0
                            && f >= i64::MIN as f64
                            && f < 9_223_372_036_854_775_808.0 =>
                    {
                        Value::from(f as i64)
                    }
                    // Wave123: integral floats in u64 range (1e19)
                    // are integers and equal their u64 spelling.
                    Some(f)
                        if n.is_f64()
                            && f.is_finite()
                            && f.fract() == 0.0
                            && (9_223_372_036_854_775_808.0..18446744073709551616.0)
                                .contains(&f) =>
                    {
                        Value::from(f as u64)
                    }
                    _ => v.clone(),
                },
                Value::Array(a) => Value::Array(a.iter().map(normalize_numbers).collect()),
                Value::Object(m) => Value::Object(
                    m.iter()
                        .map(|(k, x)| (k.clone(), normalize_numbers(x)))
                        .collect(),
                ),
                _ => v.clone(),
            }
        }
        schema_sanity(schema, &mut schema_errs);
        if !schema_errs.is_empty() {
            return Ok(serde_json::json!({"valid": false, "errors": cap_errors(schema_errs)}));
        }
        // Wave89: minimum/maximum in the subset validator compare via
        // f64, so an exact bound beyond 2^53 rounds and a value below
        // the true minimum passes. Re-check bounds exactly (i128),
        // adding an error only where the f64 check would have passed.
        fn exact_i128(v: &Value) -> Option<i128> {
            let n = v.as_number()?;
            if let Some(i) = n.as_i64() {
                return Some(i as i128);
            }
            if let Some(u) = n.as_u64() {
                return Some(u as i128);
            }
            let f = n.as_f64()?;
            if f.is_finite() && f.fract() == 0.0 && f.abs() < 1.7e38 {
                Some(f as i128)
            } else {
                None
            }
        }
        fn exact_bounds(schema: &Value, value: &Value, errs: &mut Vec<String>) {
            let Some(obj) = schema.as_object() else {
                return;
            };
            for (key, is_min) in [("minimum", true), ("maximum", false)] {
                if let Some(bound) = obj.get(key) {
                    if let (Some(b), Some(x)) = (exact_i128(bound), exact_i128(value)) {
                        let violated = if is_min { x < b } else { x > b };
                        let f64_passes = match (value.as_f64(), bound.as_f64()) {
                            (Some(xf), Some(bf)) => {
                                if is_min {
                                    xf >= bf
                                } else {
                                    xf <= bf
                                }
                            }
                            _ => false,
                        };
                        if violated && f64_passes {
                            errs.push(format!(
                                "value violates exact {key} bound (beyond f64 precision)"
                            ));
                        }
                    }
                }
            }
            if let (Some(props), Some(map)) = (
                obj.get("properties").and_then(|v| v.as_object()),
                value.as_object(),
            ) {
                for (k, sub) in props {
                    if let Some(v) = map.get(k) {
                        exact_bounds(sub, v, errs);
                    }
                }
            }
            if let (Some(ap), Some(map)) = (obj.get("additionalProperties"), value.as_object()) {
                if ap.is_object() {
                    let props = obj.get("properties").and_then(|v| v.as_object());
                    for (k, v) in map {
                        if !props.is_some_and(|p| p.contains_key(k)) {
                            exact_bounds(ap, v, errs);
                        }
                    }
                }
            }
            if let (Some(items), Some(arr)) = (obj.get("items"), value.as_array()) {
                for v in arr {
                    exact_bounds(items, v, errs);
                }
            }
        }
        // Wave123: validator scans enum linearly per checked
        // value, so enum x value-subtree is quadratic work inside
        // the node caps (a scalar against a 90k enum stays valid,
        // wave89-pinned; an array against a large items-enum does
        // not get unbounded comparisons).
        fn enum_work_exceeded(schema: &Value, value: &Value) -> bool {
            // Aggregate visits per enum-bearing schema node: an
            // items-enum is scanned once per array element.
            let mut visits: std::collections::HashMap<*const Value, (usize, usize)> =
                std::collections::HashMap::new();
            let mut stack: Vec<(&Value, &Value)> = vec![(schema, value)];
            while let Some((s, v)) = stack.pop() {
                let Some(obj) = s.as_object() else { continue };
                if let Some(enm) = obj.get("enum").and_then(|e| e.as_array()) {
                    let entry = visits.entry(s as *const Value).or_insert((enm.len(), 0));
                    entry.1 += 1;
                }
                if let (Some(props), Some(map)) = (
                    obj.get("properties").and_then(|x| x.as_object()),
                    v.as_object(),
                ) {
                    for (k, sub) in props {
                        if let Some(x) = map.get(k) {
                            stack.push((sub, x));
                        }
                    }
                }
                if let (Some(items), Some(arr)) = (obj.get("items"), v.as_array()) {
                    for x in arr {
                        stack.push((items, x));
                    }
                }
                if let (Some(ap), Some(map)) = (obj.get("additionalProperties"), v.as_object()) {
                    if ap.is_object() {
                        let props = obj.get("properties").and_then(|x| x.as_object());
                        for (k, x) in map {
                            if !props.is_some_and(|p| p.contains_key(k)) {
                                stack.push((ap, x));
                            }
                        }
                    }
                }
            }
            visits
                .values()
                .any(|(len, count)| len.saturating_mul(*count) > 10_000_000)
        }
        if enum_work_exceeded(schema, &input["value"]) {
            return Ok(
                serde_json::json!({"valid": false, "errors": ["enum validation work exceeds budget"]}),
            );
        }
        let norm_schema = normalize_numbers(schema);
        let norm_value = normalize_numbers(&input["value"]);
        let mut errs =
            match organelle_manifest::validate_input_against_schema(&norm_schema, &norm_value) {
                Ok(()) => Vec::new(),
                Err(errs) => errs,
            };
        exact_bounds(schema, &input["value"], &mut errs);
        if errs.is_empty() {
            Ok(serde_json::json!({"valid": true, "errors": []}))
        } else {
            Ok(serde_json::json!({"valid": false, "errors": cap_errors(errs)}))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use organelle_host::Host;

    fn validate(value: Value, schema: Value) -> Value {
        let h = Host::new();
        h.register(organelle()).unwrap();
        let ctx = CallContext::new("test", vec![]);
        h.call(
            &ctx,
            "jv",
            "validate",
            serde_json::json!({"value": value, "schema": schema}),
        )
        .unwrap()
        .output
    }

    #[test]
    fn valid_and_invalid() {
        let schema = serde_json::json!({"type": "object", "required": ["a"]});
        let ok = validate(serde_json::json!({"a": 1}), schema.clone());
        assert_eq!(ok["valid"], serde_json::json!(true));
        let bad = validate(serde_json::json!({"b": 1}), schema);
        assert_eq!(bad["valid"], serde_json::json!(false));
        assert!(!bad["errors"].as_array().unwrap().is_empty());
    }

    #[test]
    fn malformed_schema_reported_not_panicking() {
        let out = validate(
            serde_json::json!({}),
            serde_json::json!({"type": "nonsense"}),
        );
        assert_eq!(out["valid"], serde_json::json!(false));
    }

    #[test]
    fn manifest_validates() {
        let m = serde_json::to_value(manifest()).unwrap();
        assert!(organelle_manifest::validate_manifest_json(&m).is_ok());
    }
}
