//! Reference organelle: template-engine (codon `tj`).
//!
//! A Jinja2-subset template engine, harvested BY COPY from the
//! Regulator Router treatment app
//! (`~/workspace/full-send/projects/regulator-router/app/src/`:
//! `engine.rs` + `render.rs` + `value.rs`, byte-identical copies).
//! It renders the recovered Regulator Router templates byte-for-byte
//! unmodified: `{{ expr }}` output, `{# comments #}`, whitespace
//! control, `{% if/elif/else %}`, `{% for %}` (tuple unpacking,
//! `loop.*`), `{% set %}` (incl. `namespace()`), `{% macro %}`,
//! `{% from "…" import … %}`, and the filter surface the templates
//! use. Undefined names behave like Jinja's default `Undefined`:
//! empty output, falsy, attribute access stays undefined.
//!
//! The pure API is [`render::Renderer`] over [`value::Value`]:
//!
//! ```rust,ignore
//! let mut r = ref_template_engine::render::Renderer::new(dir.as_ref());
//! let out = r.render("letter.md.j2", context_value)?;
//! ```
//!
//! Everything below the module declarations is organelle glue
//! (manifest + trait surface + JSON↔Value conversion), written for
//! this crate; it is not harvested code.

pub mod engine;
pub mod render;
pub mod value;

pub use render::Renderer;
pub use value::Value;

// ---------------------------------------------------------------------------
// Organelle trait surface (glue)
// ---------------------------------------------------------------------------

#[cfg(feature = "organelle")]
mod organelle_impl {
    use super::{Renderer, Value};
    use organelle_host::{CallContext, HostRef, Organelle, OrganelleError};
    use organelle_manifest::{
        Authority, Contract, MutationClass, OrganelleManifest, ReceiptPolicy, Transport, Valence,
        MANIFEST_SCHEMA_VERSION, RECEIPT_ALGORITHM,
    };
    use serde_json::Value as Json;
    use std::path::Path;
    use std::sync::Arc;

    fn manifest() -> OrganelleManifest {
        OrganelleManifest {
            schema_version: MANIFEST_SCHEMA_VERSION.to_string(),
            name: "template-engine".to_string(),
            codon: "tj".to_string(),
            version: "1.0.0".to_string(),
            description: "Jinja2-subset template engine (Regulator Router harvest); strict canonical input handling".to_string(),
            contracts: vec![Contract {
                op: "render".to_string(),
                description: "render a template file from templates_dir against a JSON context; strict canonical input handling"
                    .to_string(),
                input_schema: serde_json::json!({
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["templates_dir", "template", "context"],
                    "properties": {
                        "templates_dir": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "template": {"type": "string", "minLength": 1, "maxLength": 4096},
                        "context": {"type": "object"}
                    }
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

    fn type_name(v: &Json) -> &'static str {
        match v {
            Json::Null => "null",
            Json::Bool(_) => "boolean",
            Json::Number(_) => "number",
            Json::String(_) => "string",
            Json::Array(_) => "array",
            Json::Object(_) => "object",
        }
    }

    pub struct TemplateEngine {
        manifest: OrganelleManifest,
    }

    pub fn organelle() -> Arc<dyn Organelle> {
        Arc::new(TemplateEngine {
            manifest: manifest(),
        })
    }

    /// JSON → engine Value (the engine's dynamic model has no serde;
    /// this conversion is the glue's one job).
    fn to_value(j: &Json) -> Result<Value, OrganelleError> {
        // Wave60: u64 values beyond i64 silently rounded through
        // f64 (9007199254740993 rendered as ...992).
        Ok(match j {
            Json::Null => Value::Null,
            Json::Bool(b) => Value::Bool(*b),
            Json::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Value::Int(i)
                } else if n.is_u64() {
                    return Err(OrganelleError::failed("context integer outside i64 range"));
                } else {
                    Value::Float(n.as_f64().unwrap_or(0.0))
                }
            }
            Json::String(s) => Value::Str(s.clone()),
            Json::Array(items) => {
                Value::List(items.iter().map(to_value).collect::<Result<_, _>>()?)
            }
            Json::Object(map) => Value::Map(
                map.iter()
                    .map(|(k, v)| Ok((k.clone(), to_value(v)?)))
                    .collect::<Result<_, OrganelleError>>()?,
            ),
        })
    }

    impl Organelle for TemplateEngine {
        fn manifest(&self) -> OrganelleManifest {
            self.manifest.clone()
        }

        fn handle(
            &self,
            _ctx: &CallContext,
            _host: &dyn HostRef,
            op: &str,
            input: Json,
        ) -> Result<Json, OrganelleError> {
            match op {
                "render" => {
                    // Wave60: unknown/typo'd fields silently ignored.
                    let obj = input.as_object().ok_or_else(|| {
                        OrganelleError::failed(format!(
                            "input must be object, got {}",
                            type_name(&input)
                        ))
                    })?;
                    if let Some(k) = obj
                        .keys()
                        .find(|k| !matches!(k.as_str(), "templates_dir" | "template" | "context"))
                    {
                        return Err(OrganelleError::failed(format!(
                            "unknown field {} ({})",
                            crate::engine::bounded_echo(k),
                            type_name(&obj[k])
                        )));
                    }
                    // Wave29: missing/mistyped fields silently defaulted
                    // to ""/null and rendered against the cwd.
                    // Wave128: missing vs mistyped vs empty vs
                    // oversize distinct.
                    let req_str = |k: &str| -> Result<&str, OrganelleError> {
                        match input.get(k) {
                            None => Err(OrganelleError::failed(format!("missing field {k}"))),
                            Some(Json::Null) => Err(OrganelleError::failed(format!(
                                "null field {k}: null not allowed"
                            ))),
                            Some(v) => match v.as_str() {
                                Some("") => Err(OrganelleError::failed(format!("empty field {k}"))),
                                Some(s) if s.chars().count() > 4096 => {
                                    Err(OrganelleError::failed(format!("oversize field {k}")))
                                }
                                Some(s) => Ok(s),
                                None => Err(OrganelleError::failed(format!(
                                    "mistyped field {k}: want string, got {}",
                                    type_name(v)
                                ))),
                            },
                        }
                    };
                    let dir = req_str("templates_dir")?;
                    let template = req_str("template")?;
                    match input.get("context") {
                        None => {
                            return Err(OrganelleError::failed("missing field context"));
                        }
                        Some(Json::Null) => {
                            return Err(OrganelleError::failed(
                                "null field context: null not allowed",
                            ));
                        }
                        Some(v) if !v.is_object() => {
                            return Err(OrganelleError::failed(format!(
                                "mistyped field context: want object, got {}",
                                type_name(v)
                            )));
                        }
                        _ => {}
                    }
                    fn bounds(v: &Json) -> Result<(), OrganelleError> {
                        let mut stack: Vec<(&Json, usize)> = vec![(v, 0)];
                        let (mut nodes, mut bytes) = (0usize, 0usize);
                        while let Some((cur, depth)) = stack.pop() {
                            nodes += 1;
                            if depth > 64 || nodes > 100_000 || bytes > 4_000_000 {
                                return Err(OrganelleError::failed(
                                    "context exceeds depth/node/byte bounds",
                                ));
                            }
                            // Wave60: count escaped bytes; raw
                            // length let escape expansion bypass.
                            fn escaped_len(s: &str) -> usize {
                                s.chars()
                                    .map(|c| match c {
                                        '"' | '\\' | '\n' | '\r' | '\t' => 2,
                                        c if (c as u32) < 0x20 => 6,
                                        c => c.len_utf8(),
                                    })
                                    .sum()
                            }
                            match cur {
                                Json::String(s) => bytes += escaped_len(s) + 2,
                                Json::Array(a) => stack.extend(a.iter().map(|x| (x, depth + 1))),
                                Json::Object(o) => {
                                    for (k, x) in o {
                                        bytes += escaped_len(k) + 4;
                                        stack.push((x, depth + 1));
                                    }
                                }
                                _ => bytes += 8,
                            }
                            // Wave94: bytes were only checked at node
                            // start, so a single huge final string
                            // bypassed the bound entirely.
                            if bytes > 4_000_000 {
                                return Err(OrganelleError::failed(
                                    "context exceeds depth/node/byte bounds",
                                ));
                            }
                        }
                        Ok(())
                    }
                    bounds(&input["context"])?;
                    let context = to_value(&input["context"])?;
                    let mut renderer = Renderer::new(Path::new(dir));
                    let rendered = renderer
                        .render(template, context)
                        .map_err(OrganelleError::failed)?;
                    Ok(serde_json::json!({"rendered": rendered}))
                }
                _ => Err(OrganelleError::not_found(format!(
                    "unknown op {}",
                    crate::engine::bounded_echo(op)
                ))),
            }
        }
    }
}

#[cfg(feature = "organelle")]
pub use organelle_impl::organelle;
