//! Shim (canon S1): the one workspace SHA-256 lives in
//! `ontology-core` (std-only). This module keeps the historical
//! `crate::sha256::sha256` path; the hand-rolled copy that lived
//! here is deleted. Golden/differential proof:
//! organelle-equivalence/tests/canon_golden.rs.

pub use ontology_core::sha256;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::hex32;

    #[test]
    fn fips_vectors() {
        assert_eq!(
            hex32(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex32(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // 56-byte message: exercises the two-block padding path.
        assert_eq!(
            hex32(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // 1,000,000 × 'a': many-block path.
        let big = vec![b'a'; 1_000_000];
        assert_eq!(
            hex32(&sha256(&big)),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        // Negative control: one mutated byte flips the digest.
        assert_ne!(sha256(b"abc"), sha256(b"abd"));
    }
}
