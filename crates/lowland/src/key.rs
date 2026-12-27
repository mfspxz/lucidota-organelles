//! `decode_key` — the REP-15 strict key decoder (wreck commit
//! `d003e52`, REP15-FIX.md). The defect: `initAuthorityKey` passed a
//! Cloudflare secret through `Uint8Array.set(string)`, coercing each
//! character via `ToNumber` — a 64-char hex string for a 32-byte HMAC
//! key installed as 64 bytes over the alphabet {0..9}, 34 of them
//! zero, 10 distinct values. The fix fails closed: bytes pass as-is;
//! strings are accepted ONLY as strict hex; everything else is
//! rejected with nothing installed.
//!
//! Invocation boundary: secret loading at process/worker init,
//! BEFORE the key is installed anywhere. On `Err`, the caller must
//! refuse to start — never fall back to a coerced or default key.
//!
//! Length bounds: the wreck consumer contract (REP15-FIX §4) is a
//! non-empty key of at most 256 bytes; both input forms enforce it.

/// A key as it arrives from the environment. The type is the first
/// fail-closed gate: shapes the JS original had to reject at runtime
/// (number, plain array, object, null) are not representable here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyInput<'a> {
    /// Raw secret bytes — used as-is.
    Bytes(&'a [u8]),
    /// A string secret — accepted only as strict hex.
    Text(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// Empty input (either form): no key is better than a silent one,
    /// and an empty key is never the intended one.
    Empty,
    /// The decoded/given key exceeds the consumer's 256-byte bound.
    TooLong { len: usize },
    /// Odd number of hex characters.
    OddHexLength,
    /// A character outside [0-9a-fA-F], at this byte index in the
    /// input string.
    NonHexCharacter { index: usize },
}

pub const MAX_KEY_BYTES: usize = 256;

/// Decode an authority key, failing closed. On `Ok` the returned
/// bytes are exactly the intended key bytes; on `Err` nothing is
/// returned and the caller must not install anything.
pub fn decode_key(input: KeyInput) -> Result<Vec<u8>, KeyError> {
    match input {
        KeyInput::Bytes(bytes) => {
            if bytes.is_empty() {
                return Err(KeyError::Empty);
            }
            if bytes.len() > MAX_KEY_BYTES {
                return Err(KeyError::TooLong { len: bytes.len() });
            }
            Ok(bytes.to_vec())
        }
        KeyInput::Text(text) => {
            if text.is_empty() {
                return Err(KeyError::Empty);
            }
            let bytes = text.as_bytes();
            if bytes.len() % 2 != 0 {
                return Err(KeyError::OddHexLength);
            }
            let mut out = Vec::with_capacity(bytes.len() / 2);
            for (i, pair) in bytes.chunks_exact(2).enumerate() {
                let hi = hex_val(pair[0]).ok_or(KeyError::NonHexCharacter { index: i * 2 })?;
                let lo =
                    hex_val(pair[1]).ok_or(KeyError::NonHexCharacter { index: i * 2 + 1 })?;
                out.push((hi << 4) | lo);
            }
            if out.len() > MAX_KEY_BYTES {
                return Err(KeyError::TooLong { len: out.len() });
            }
            Ok(out)
        }
    }
}

fn hex_val(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Regression fixture, REP15-FIX §1/§3 — the pre-fix reproduction
    // input, verbatim: the 64-char hex string whose intended bytes
    // the old code collapsed to {0..9}. Post-fix it must install the
    // exact intended 32 bytes (32 bytes, 30 distinct values, 0 zeros).
    const REPRO_HEX: &str =
        "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    const REPRO_BYTES: [u8; 32] = [
        0x9f, 0x86, 0xd0, 0x81, 0x88, 0x4c, 0x7d, 0x65, 0x9a, 0x2f, 0xea, 0xa0, 0xc5, 0x5a, 0xd0,
        0x15, 0xa3, 0xbf, 0x4f, 0x1b, 0x2b, 0x0b, 0x82, 0x2c, 0xd1, 0x5d, 0x6c, 0x15, 0xb0, 0xf0,
        0x0a, 0x08,
    ];

    #[test]
    fn repro_hex_string_decodes_to_intended_bytes() {
        let key = decode_key(KeyInput::Text(REPRO_HEX)).unwrap();
        assert_eq!(key, REPRO_BYTES.to_vec());
        assert_eq!(key.len(), 32);
        assert_eq!(key.iter().filter(|&&b| b == 0).count(), 0);
        let mut distinct: Vec<u8> = key.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 30);
    }

    // Regression fixture, REP15-FIX §3: uppercase hex installs the
    // same exact bytes.
    #[test]
    fn uppercase_hex_decodes_identically() {
        let upper = REPRO_HEX.to_uppercase();
        assert_eq!(
            decode_key(KeyInput::Text(&upper)).unwrap(),
            REPRO_BYTES.to_vec()
        );
    }

    // Regression fixture, REP15-FIX §3: byte secrets install as-is.
    #[test]
    fn bytes_pass_as_is() {
        assert_eq!(
            decode_key(KeyInput::Bytes(&REPRO_BYTES)).unwrap(),
            REPRO_BYTES.to_vec()
        );
    }

    // Regression fixtures, REP15-FIX §3: garbage string, non-hex
    // characters, odd-length hex, empty string → throw (here: Err,
    // and by construction nothing is returned to install).
    #[test]
    fn malformed_strings_fail_closed() {
        assert_eq!(
            decode_key(KeyInput::Text("")),
            Err(KeyError::Empty)
        );
        assert_eq!(
            decode_key(KeyInput::Text("zz")),
            Err(KeyError::NonHexCharacter { index: 0 })
        );
        assert_eq!(
            decode_key(KeyInput::Text("9f86d08")),
            Err(KeyError::OddHexLength)
        );
        assert_eq!(
            decode_key(KeyInput::Text("9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a0g")),
            Err(KeyError::NonHexCharacter { index: 63 })
        );
        // The collapsed-key shape itself: a string of decimal digits
        // is hex-shaped only by accident — "1234" decodes as hex
        // 0x12 0x34, never as the numbers 1,2,3,4 the old coercion
        // produced. Decoding is by the declared encoding only.
        assert_eq!(
            decode_key(KeyInput::Text("1234")).unwrap(),
            vec![0x12, 0x34]
        );
    }

    #[test]
    fn length_bounds_fail_closed() {
        assert_eq!(decode_key(KeyInput::Bytes(&[])), Err(KeyError::Empty));
        let too_long = vec![0u8; 257];
        assert_eq!(
            decode_key(KeyInput::Bytes(&too_long)),
            Err(KeyError::TooLong { len: 257 })
        );
        let hex_too_long = "ab".repeat(257);
        assert_eq!(
            decode_key(KeyInput::Text(&hex_too_long)),
            Err(KeyError::TooLong { len: 257 })
        );
        let at_bound = vec![7u8; 256];
        assert!(decode_key(KeyInput::Bytes(&at_bound)).is_ok());
    }
}
