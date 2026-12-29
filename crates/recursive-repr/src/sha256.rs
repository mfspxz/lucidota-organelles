//! Shim: canonical SHA-256 lives in `ontology-core` (canon S1).
//! Historical `crate::sha256::{sha256,hex}` paths preserved;
//! hand-rolled copy deleted (wargod Gate 1).

pub use ontology_core::sha256;

/// Lowercase hex rendering, for diagnostics and tests.
pub fn hex(bytes: &[u8]) -> String {
    ontology_core::hex_encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fips_vectors() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        let data = vec![b'a'; 1_000_000];
        assert_eq!(
            hex(&sha256(&data)),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        assert_ne!(sha256(b"abc"), sha256(b"abd"));
    }
}
