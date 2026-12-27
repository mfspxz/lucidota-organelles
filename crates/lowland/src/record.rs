//! `validate_record` — writer/reader symmetry (pattern P1 of
//! PROPAGATE-PATTERNS-1), from the proof-ledger append pre-scan
//! defect: the writer's pre-scan enforced only "parses as JSON" while
//! the strict reader (`read_strict` / `parse_line`) required every
//! line to be a JSON **object** with **schema:1**. A file whose tail
//! held `[1,2]` or `{"schema":2,…}` passed the scan — a `hash` field,
//! if present, even advanced `prev_hash` — so `append` happily
//! extended a chain its own reader refused to read. The fix (landed
//! in PATTERN-PROPOSALS-IMPL) made the pre-scan reuse `parse_line`;
//! this module is that shared strict reader, in canonical form.
//!
//! Rule: anything a writer accepts must parse under the strict
//! reader. `validate_record(write_form, read_form)` checks the full
//! round trip — both forms pass the strict reader AND denote the
//! same record (structural equality, key order ignored) — so a
//! writer may not accept, emit, or transform a record in any way the
//! reader would refuse or read differently.
//!
//! Invocation boundary: every record-append path, BEFORE the write —
//! over the record about to be written and over any existing tail the
//! append builds upon (the pre-scan case: run `strict_parse_record`
//! over the existing tail lines; a refusal means do not extend).

use crate::json::{self, Json};

/// The schema version the strict reader requires. This is the
/// proof-ledger record contract as recovered (`parse_line`, :207–215:
/// object + schema:1); a future schema bump is a new contract, not a
/// silent relaxation here.
pub const REQUIRED_SCHEMA: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    /// The line is not valid UTF-8.
    NotUtf8,
    /// The line does not parse as JSON (detail from the parser).
    Parse(String),
    /// The line parses but is not a JSON object — the `[1,2]` shape.
    NotAnObject,
    /// The object has no `schema` field.
    MissingSchema,
    /// The object's `schema` is not the required version — the
    /// `{"schema":2,…}` shape. Carries the found value's rendering.
    UnsupportedSchema { found: String },
    /// Write form and read form both parse but are not the same
    /// record: the writer's output is not what the reader reads.
    FormMismatch,
}

/// The strict reader, shared by writers and readers by construction:
/// a line is a record iff it is a JSON object with `schema:1`.
pub fn strict_parse_record(line: &[u8]) -> Result<Json, RecordError> {
    let text = std::str::from_utf8(line).map_err(|_| RecordError::NotUtf8)?;
    let value = json::parse(text).map_err(RecordError::Parse)?;
    match &value {
        Json::Object(_) => {}
        _ => return Err(RecordError::NotAnObject),
    }
    match value.get("schema") {
        None => Err(RecordError::MissingSchema),
        Some(Json::Number(n)) if *n == REQUIRED_SCHEMA => Ok(value),
        Some(other) => Err(RecordError::UnsupportedSchema {
            found: render(other),
        }),
    }
}

/// Writer/reader symmetry check over one record's two forms:
/// `write_form` is the byte line the writer accepts/produces;
/// `read_form` is the byte line the reader obtains for the same
/// record. Both must pass the strict reader and be the same record.
pub fn validate_record(write_form: &[u8], read_form: &[u8]) -> Result<(), RecordError> {
    let written = strict_parse_record(write_form)?;
    let read = strict_parse_record(read_form)?;
    if written.equiv(&read) {
        Ok(())
    } else {
        Err(RecordError::FormMismatch)
    }
}

fn render(v: &Json) -> String {
    match v {
        Json::Null => "null".to_string(),
        Json::Bool(b) => b.to_string(),
        Json::Number(n) => {
            if n.fract() == 0.0 && n.is_finite() {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
        Json::String(s) => format!("\"{}\"", s),
        Json::Array(_) => "[…]".to_string(),
        Json::Object(_) => "{…}".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression fixture, PROPAGATE-PATTERNS-1 DEFECT 3 reproduction:
    // a tail line holding `[1,2]` passed the writer's pre-scan while
    // the strict reader refuses it. The strict reader must refuse it
    // here, by name.
    #[test]
    fn array_line_is_not_a_record() {
        assert_eq!(
            strict_parse_record(b"[1,2]"),
            Err(RecordError::NotAnObject)
        );
    }

    // Regression fixture, PROPAGATE-PATTERNS-1 DEFECT 3 reproduction:
    // editing line 1's "schema":1 to "schema":2 left append able to
    // extend a file read_strict refused with
    // `Corrupt { line: 1, unsupported schema }`.
    #[test]
    fn schema_2_is_unsupported() {
        assert_eq!(
            strict_parse_record(br#"{"schema":2,"hash":"abc"}"#),
            Err(RecordError::UnsupportedSchema {
                found: "2".to_string()
            })
        );
    }

    // Regression fixture, PATTERN-PROPOSALS-IMPL durability test:
    // schema:2 tail + `[1,2]` tail both assert refusal (there as
    // Corrupt{line:2} + byte-identical file; here as the shared
    // strict reader both shapes hit).
    #[test]
    fn defect_tail_shapes_both_refused() {
        for line in [&b"[1,2]"[..], &br#"{"schema":2}"#[..]] {
            assert!(strict_parse_record(line).is_err(), "line: {:?}", line);
        }
    }

    #[test]
    fn valid_record_round_trips() {
        let line = br#"{"schema":1,"id":"r1","hash":"abc","n":3}"#;
        assert!(strict_parse_record(line).is_ok());
        assert_eq!(validate_record(line, line), Ok(()));
    }

    #[test]
    fn key_order_is_not_a_mismatch() {
        let a = br#"{"schema":1,"id":"r1","hash":"abc"}"#;
        let b = br#"{"hash":"abc","schema":1,"id":"r1"}"#;
        assert_eq!(validate_record(a, b), Ok(()));
    }

    #[test]
    fn writer_transforming_the_record_is_a_mismatch() {
        let written = br#"{"schema":1,"id":"r1","v":1}"#;
        let read = br#"{"schema":1,"id":"r1","v":2}"#;
        assert_eq!(
            validate_record(written, read),
            Err(RecordError::FormMismatch)
        );
    }

    #[test]
    fn write_form_must_itself_pass_the_strict_reader() {
        // The pre-scan defect exactly: write side accepts, reader
        // refuses. validate_record must refuse at the write form.
        let written = br#"{"schema":2,"hash":"abc"}"#;
        let read = br#"{"schema":1,"hash":"abc"}"#;
        assert!(matches!(
            validate_record(written, read),
            Err(RecordError::UnsupportedSchema { .. })
        ));
        assert_eq!(
            validate_record(b"[1,2]", read),
            Err(RecordError::NotAnObject)
        );
    }

    #[test]
    fn missing_schema_and_garbage_refused() {
        assert_eq!(
            strict_parse_record(br#"{"id":"r1"}"#),
            Err(RecordError::MissingSchema)
        );
        assert!(matches!(
            strict_parse_record(b"not json"),
            Err(RecordError::Parse(_))
        ));
        assert_eq!(
            strict_parse_record(&[0xff, 0xfe]),
            Err(RecordError::NotUtf8)
        );
        assert_eq!(
            strict_parse_record(br#"{"schema":"1"}"#),
            Err(RecordError::UnsupportedSchema {
                found: "\"1\"".to_string()
            })
        );
    }
}
