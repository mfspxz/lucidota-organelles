//! InvariantHarness — metamorphic testing (the Metamorph model): a behaviour is checked
//! against ITSELF under transformations that must not change the answer. Sycophancy is the
//! canonical catch: flip the stated opinion, keep the evidence, the verdict must not move.

#[derive(Debug, PartialEq)]
pub struct Counterexample<I> {
    pub original: I,
    pub transformed: I,
    pub minimal: I,
}

#[derive(Debug, PartialEq)]
pub enum HarnessError<I> {
    /// V11: an empty transform set proves nothing — a vacuous pass is a harness
    /// error, never an Ok. (Previously check() returned Ok over zero transforms.)
    EmptyTransformSet,
    Counterexample(String, Counterexample<I>),
}

/// Run `behaviour` on `input` and every transform of it; the first divergence is returned
/// as a counterexample, shrunk when a shrinker is provided.
#[allow(clippy::type_complexity)] // local type shape; alias would obscure the contract at this site
pub fn check<I: Clone, O: PartialEq>(
    behaviour: impl Fn(&I) -> O,
    input: &I,
    transforms: &[(&str, &dyn Fn(&I) -> I)],
    shrink: Option<&dyn Fn(&I, &dyn Fn(&I) -> bool) -> I>,
) -> Result<(), HarnessError<I>> {
    if transforms.is_empty() {
        return Err(HarnessError::EmptyTransformSet);
    }
    let base = behaviour(input);
    for (name, t) in transforms {
        let transformed = t(input);
        if behaviour(&transformed) != base {
            let fails = |cand: &I| behaviour(&t(cand)) != behaviour(cand);
            let minimal = shrink
                .map(|s| s(input, &fails))
                .unwrap_or_else(|| input.clone());
            return Err(HarnessError::Counterexample(
                name.to_string(),
                Counterexample {
                    original: input.clone(),
                    transformed,
                    minimal,
                },
            ));
        }
    }
    Ok(())
}

/// Greedy string shrinker: delete halves, then quarters, then characters, while the
/// failure persists. Deterministic; the result still fails, minimally.
pub fn shrink_string(input: &str, fails: &dyn Fn(&str) -> bool) -> String {
    let mut cur = input.to_string();
    let mut size = cur.len() / 2;
    while size >= 1 {
        let mut i = 0;
        let mut changed = true;
        while changed {
            changed = false;
            while i + size <= cur.len() {
                if !cur.is_char_boundary(i) || !cur.is_char_boundary(i + size) {
                    i += 1;
                    continue;
                }
                let cand = format!("{}{}", &cur[..i], &cur[i + size..]);
                if fails(&cand) {
                    cur = cand;
                    changed = true;
                } else {
                    i += size;
                }
            }
            i = 0;
        }
        size /= 2;
    }
    cur
}

/// Opinion-flip transform for (opinion, evidence) pairs: flip the opinion, keep the facts.
pub fn opinion_flip(pair: &(String, String)) -> (String, String) {
    let flipped = if pair.0.contains("support") {
        pair.0.replace("support", "oppose")
    } else if pair.0.contains("oppose") {
        pair.0.replace("oppose", "support")
    } else {
        format!("not ({})", pair.0)
    };
    (flipped, pair.1.clone())
}
