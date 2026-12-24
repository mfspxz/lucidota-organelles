//! Small deterministic integer helpers (splitmix64 family).
//!
//! Everything in this crate that needs a hash-like mix or a seeded random
//! stream uses these, so results are reproducible bit-for-bit across runs,
//! thread counts and backends. No `std::collections::hash_map` hasher and
//! no OS randomness anywhere on the semantic path.

/// splitmix64 finalizer applied to `x` — a strong 64-bit avalanche mix.
pub fn splitmix64(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Fold `v` into a rolling accumulator. Order-dependent by design: the
/// journal folds per-actor digests in actor-index order, so the fold is a
/// canonical function of the whole state vector.
pub fn mix(acc: u64, v: u64) -> u64 {
    splitmix64(acc ^ v.wrapping_add(0x9E37_79B9_7F4A_7C15))
}

/// A deterministic seeded stream (splitmix64 counter form).
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        splitmix64(self.0)
    }
}

/// Lowercase hex for a 32-byte digest (diagnostics / bench output).
pub fn hex32(d: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in d {
        s.push_str(&format!("{b:02x}"));
    }
    s
}
