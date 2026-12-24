//! Hybrid Logical Clock (HLC), per RE spec §8.
//!
//! The full timestamp is `(physical, logical, node)`, ordered
//! lexicographically. The rules are the standard Lamport/HLC ones:
//!
//! * `tick(now)` — local event / send: physical never goes backwards;
//!   if physical advances, logical resets to 0, else logical increments.
//! * `update(received, now)` — receive: take the max physical among
//!   local, received and wall; the logical component follows the winner
//!   (max + 1 on a tie), so the result is strictly greater than both
//!   the previous local stamp and the received stamp.
//!
//! Under this substrate's global tick barrier, the engine drives
//! `physical` from the tick index — identical for every actor — which is
//! the spec's synchrony collapse: causal order reduces to
//! `(tick, logical, actor)`. The full struct is kept (rather than the
//! paper's u32 truncation) because the host side has room for it and a
//! future backend that drops the barrier will need it.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hlc {
    pub physical: u64,
    pub logical: u64,
    pub node: u32,
}

impl Hlc {
    pub fn new(node: u32) -> Self {
        Hlc {
            physical: 0,
            logical: 0,
            node,
        }
    }

    /// Advance for a local event or a send, given the current physical
    /// reading (in this substrate: the tick index).
    pub fn tick(&mut self, now: u64) {
        if now > self.physical {
            self.physical = now;
            self.logical = 0;
        } else {
            self.logical += 1;
        }
    }

    /// Merge a received timestamp, given the current physical reading.
    /// Postcondition: `self > old_self` and `self > received` in the
    /// (physical, logical) order.
    pub fn update(&mut self, received: Hlc, now: u64) {
        let p = now.max(self.physical).max(received.physical);
        if p == self.physical && p == received.physical {
            self.logical = self.logical.max(received.logical) + 1;
        } else if p == self.physical {
            self.logical += 1;
        } else if p == received.physical {
            self.logical = received.logical + 1;
        } else {
            self.logical = 0;
        }
        self.physical = p;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_is_monotone() {
        let mut h = Hlc::new(7);
        h.tick(10);
        assert_eq!((h.physical, h.logical), (10, 0));
        h.tick(10);
        assert_eq!((h.physical, h.logical), (10, 1));
        h.tick(9); // stale wall reading must not go backwards
        assert_eq!((h.physical, h.logical), (10, 2));
        h.tick(11);
        assert_eq!((h.physical, h.logical), (11, 0));
    }

    #[test]
    fn update_dominates_both_parents() {
        let mut a = Hlc::new(1);
        a.tick(5);
        a.tick(5); // a = (5, 1)
        let b = Hlc {
            physical: 5,
            logical: 7,
            node: 2,
        };
        a.update(b, 5);
        assert!(
            a > Hlc {
                physical: 5,
                logical: 1,
                node: 1
            }
        );
        assert!(a.logical > b.logical);
        // A stamp from the future pulls physical forward.
        let c = Hlc {
            physical: 9,
            logical: 3,
            node: 3,
        };
        a.update(c, 6);
        assert_eq!((a.physical, a.logical), (9, 4));
    }
}
