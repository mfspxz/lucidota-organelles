//! `validate_tail` — the torn-tail rule, proven 2026-11-29 in three
//! implementations: ORL1 `EffectStateLog::open` fix (organelle-host
//! commit `c39dd48`), dispatch-fabric `DurableEffectLog::open` fix
//! (commit `a47b5bf`), and the ledger.py writer/reader repair
//! (PATTERN-PROPOSALS-IMPL). Boundary-verified by mutation testing in
//! VERIFY-ORL1-R2.
//!
//! The rule: only a partial FINAL line — a line that fails validation,
//! is the last line, and is unterminated (the input does not end with
//! `\n`) — is a crash artifact (a torn append). A malformed line
//! anywhere else, including a complete newline-terminated bad final
//! line, is corruption and is reported with its byte offset.
//!
//! Invocation boundary: every append-only log open / recovery scan,
//! BEFORE any truncation or repair decision is taken. The function
//! takes `&[u8]` and never mutates it — refusing costs nothing and
//! destroys nothing; what to do with the verdict (truncate the torn
//! tail, refuse the open) is the caller's receipted decision.

/// Verdict of a tail validation scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TailVerdict {
    /// Every line validates. `lines` counts the lines seen; a final
    /// unterminated line that *passes* the line check counts as a
    /// line (this matches the proven implementations: the torn-tail
    /// determination is only ever made for lines that fail).
    Clean { lines: usize },
    /// The final line fails validation and is unterminated: a torn
    /// append. `valid_prefix_len` is the byte length of the valid
    /// prefix (the offset a repair may truncate to);
    /// `dropped_tail_bytes` mirrors ORL1's repair receipt shape
    /// (`Repaired { count, dropped_tail_bytes }`).
    TornTail {
        valid_lines: usize,
        valid_prefix_len: usize,
        dropped_tail_bytes: usize,
    },
    /// A line fails validation and is not a torn tail. `line` is
    /// 1-based; `byte_offset` is the offset of the first byte of the
    /// offending line — the input a lossless-repair receipt needs.
    Corrupt { line: usize, byte_offset: usize },
}

/// Validate the tail structure of an append-only byte log.
///
/// `is_valid_line` is the caller's per-line content check (UTF-8
/// validity, JSON parse, framed-record decode — whatever the log's
/// reader demands). It receives each line without its trailing `\n`.
pub fn validate_tail(bytes: &[u8], is_valid_line: &dyn Fn(&[u8]) -> bool) -> TailVerdict {
    if bytes.is_empty() {
        return TailVerdict::Clean { lines: 0 };
    }
    let terminated = bytes[bytes.len() - 1] == b'\n';
    let mut lines = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            let line = &bytes[start..i];
            lines += 1;
            if !is_valid_line(line) {
                return TailVerdict::Corrupt {
                    line: lines,
                    byte_offset: start,
                };
            }
            start = i + 1;
        }
        i += 1;
    }
    if !terminated {
        // Final unterminated line.
        let line = &bytes[start..];
        if is_valid_line(line) {
            return TailVerdict::Clean { lines: lines + 1 };
        }
        return TailVerdict::TornTail {
            valid_lines: lines,
            valid_prefix_len: start,
            dropped_tail_bytes: bytes.len() - start,
        };
    }
    TailVerdict::Clean { lines }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf8_line(line: &[u8]) -> bool {
        std::str::from_utf8(line).is_ok()
    }

    fn json_line(line: &[u8]) -> bool {
        crate::json::parse(std::str::from_utf8(line).unwrap_or("")).is_ok()
    }

    // Regression fixture, ORL1 c39dd48:
    // `mid_file_invalid_utf8_refuses_recovery_without_modifying_file` —
    // valid line + \xff\xfe line + valid line must be corruption at
    // the bad line's offset, never a torn tail.
    #[test]
    fn mid_file_invalid_utf8_is_corruption_with_offset() {
        let mut data = Vec::new();
        data.extend_from_slice(b"reserve a\n");
        let bad_offset = data.len();
        data.extend_from_slice(b"\xff\xfe\n");
        data.extend_from_slice(b"reserve b\n");
        let before = data.clone();
        let v = validate_tail(&data, &utf8_line);
        assert_eq!(
            v,
            TailVerdict::Corrupt {
                line: 2,
                byte_offset: bad_offset
            }
        );
        assert_eq!(data, before, "validation must never mutate the input");
    }

    // Regression fixture, ORL1 c39dd48:
    // `torn_tail_invalid_utf8_still_recovers_valid_prefix` — valid
    // line + partial non-UTF-8 final line with no trailing newline is
    // a torn tail over the valid prefix.
    #[test]
    fn torn_tail_invalid_utf8_recovers_valid_prefix() {
        let mut data = Vec::new();
        data.extend_from_slice(b"reserve a\n");
        data.extend_from_slice(b"\xff\xfe partial");
        let v = validate_tail(&data, &utf8_line);
        assert_eq!(
            v,
            TailVerdict::TornTail {
                valid_lines: 1,
                valid_prefix_len: 10,
                dropped_tail_bytes: 10
            }
        );
    }

    // Regression fixture, VERIFY-ORL1-R2 boundary probe: a corrupt
    // newline-terminated line at EOF is corruption, NOT a torn tail —
    // a terminated line was fully written and is still wrong.
    #[test]
    fn terminated_bad_final_line_is_corruption_not_torn_tail() {
        let data = b"{\"ok\":1}\n{\"schema\":2}\n";
        let v = validate_tail(data, &json_line);
        // json_line only checks parseability; {"schema":2} parses.
        assert_eq!(v, TailVerdict::Clean { lines: 2 });
        let data2 = b"{\"ok\":1}\nnot json\n";
        let v2 = validate_tail(data2, &json_line);
        assert_eq!(
            v2,
            TailVerdict::Corrupt {
                line: 2,
                byte_offset: 9
            }
        );
    }

    // Regression fixture, VERIFY-ORL1-R2 boundary probe: a truncated
    // JSON final line (unterminated, unparseable) is a torn tail.
    #[test]
    fn truncated_json_final_line_is_torn_tail() {
        let data = b"{\"ok\":1}\n{\"schema\":1,\"id\":\"x";
        let v = validate_tail(data, &json_line);
        assert_eq!(
            v,
            TailVerdict::TornTail {
                valid_lines: 1,
                valid_prefix_len: 9,
                dropped_tail_bytes: 19
            }
        );
    }

    // Regression fixture shape, VERIFY-ORL1-R2: torn ORL1 body yielded
    // Repaired { count: 1, dropped_tail_bytes: 112 } — the verdict
    // carries exactly those two numbers.
    #[test]
    fn torn_tail_reports_dropped_byte_count() {
        let mut data = Vec::new();
        data.extend_from_slice(b"good line\n");
        data.extend_from_slice(&[0xffu8; 112]);
        let v = validate_tail(&data, &utf8_line);
        assert_eq!(
            v,
            TailVerdict::TornTail {
                valid_lines: 1,
                valid_prefix_len: 10,
                dropped_tail_bytes: 112
            }
        );
    }

    #[test]
    fn empty_input_is_clean() {
        assert_eq!(
            validate_tail(b"", &utf8_line),
            TailVerdict::Clean { lines: 0 }
        );
    }

    #[test]
    fn unterminated_valid_final_line_is_clean() {
        assert_eq!(
            validate_tail(b"a\nb", &utf8_line),
            TailVerdict::Clean { lines: 2 }
        );
    }

    #[test]
    fn whole_file_one_torn_line() {
        let v = validate_tail(b"\xff", &utf8_line);
        assert_eq!(
            v,
            TailVerdict::TornTail {
                valid_lines: 0,
                valid_prefix_len: 0,
                dropped_tail_bytes: 1
            }
        );
    }
}
