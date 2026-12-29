//! Row 54 (wave 2): the unverified-type. The claimed `fabric-verify`
//! crate does not exist in this tree (custody UNKNOWN — no source, no
//! Cargo reference at 740b413), and no fabric type records a signature.
//! The laundering risk that row named — a recorded-but-unchecked
//! signature read downstream as verified — is closed at the type level
//! until a real verifier exists: anything parsed but not verified
//! (signatures, attestations, DSSE envelopes, provider claims) travels
//! as [`Unverified<T>`], which cannot be used where `T` is expected and
//! whose only exits are an explicit, greppable acknowledgement or a
//! verification function that returns `T` on success.
//!
//! There is deliberately NO `Verified<T>` constructor here: minting
//! verified values is the (absent) verifier's job, and a type anyone
//! can construct would be the laundering hole with a nicer name.

/// A value that has been parsed/recorded but NOT verified. Presence of
/// a signature inside `T` proves nothing; this wrapper makes that
/// unrepresentable to forget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unverified<T> {
    inner: T,
    /// What was not checked, in the recorder's words (e.g.
    /// "DSSE signature recorded, not verified: no fabric-verify").
    pub not_checked: String,
}

impl<T> Unverified<T> {
    pub fn new(inner: T, not_checked: impl Into<String>) -> Self {
        Self {
            inner,
            not_checked: not_checked.into(),
        }
    }

    /// Borrow for display/logging only. The name is the warning:
    /// anything decision-shaped must go through [`Self::verify_with`]
    /// or [`Self::acknowledge_unverified`].
    pub fn peek_unverified(&self) -> &T {
        &self.inner
    }

    /// The honest exit: run a real check; `T` exists only if it passes.
    pub fn verify_with<E>(self, check: impl FnOnce(&T) -> Result<(), E>) -> Result<T, (Self, E)> {
        match check(&self.inner) {
            Ok(()) => Ok(self.inner),
            Err(e) => Err((self, e)),
        }
    }

    /// The loud exit: caller asserts, in code review's face, that using
    /// this unverified is acceptable here. Greppable by design.
    pub fn acknowledge_unverified(self) -> T {
        self.inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unverified_cannot_masquerade_and_failed_check_keeps_wrapper() {
        let sig = Unverified::new(
            "sig-bytes-present".to_string(),
            "signature recorded, not verified",
        );
        // Negative control: a failing check yields no T, wrapper intact.
        let (still, err) = sig
            .verify_with(|_| Err::<(), _>("bad signature"))
            .unwrap_err();
        assert_eq!(err, "bad signature");
        assert_eq!(still.peek_unverified(), "sig-bytes-present");
        assert!(still.not_checked.contains("not verified"));
        // Passing check is the only quiet way to T.
        let v = still.verify_with(|_| Ok::<(), String>(())).unwrap();
        assert_eq!(v, "sig-bytes-present");
    }
}
