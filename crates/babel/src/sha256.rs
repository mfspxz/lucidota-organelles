//! Shim: canonical SHA-256 lives in `ontology-core` (canon S1).
//! Historical `crate::sha256::sha256_hex` path preserved; hand-rolled
//! copy deleted (wargod Gate 1). FIPS vectors below pin equivalence.

pub use ontology_core::sha256_hex;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_vectors() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_ne!(sha256_hex(b"abc"), sha256_hex(b"abd"));
    }
}
