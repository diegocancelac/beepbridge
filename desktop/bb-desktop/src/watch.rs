//! Watches the wall clock for jumps: the PC slept, or its clock was set (SPEC §6.6 rule 8).
//! Whatever was waiting to be typed by then may have been meant for a window of long ago.
//!
//! The wall clock because it is the one that counts the time asleep on every platform, and
//! the one the countdowns end by.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use crate::conn::IDLE_TIMEOUT;
use crate::typist::Clock;

/// Whether the clock jumped between two looks at it: back at all, or on by more than a
/// connection may stay silent.
pub fn jumped(since: i64, now: i64) -> bool {
    let limit = i64::try_from(IDLE_TIMEOUT.as_millis()).unwrap_or(i64::MAX);
    now < since || now - since > limit
}

/// Where the hub leaves what it saw of the clock, for the other threads.
pub struct Watch {
    pub clock: Clock,
    /// When the hub last looked.
    seen: AtomicI64,
    /// How many jumps it has seen.
    jumps: AtomicU64,
}

impl Watch {
    pub fn new(clock: Clock) -> Self {
        let seen = AtomicI64::new(clock());
        Self {
            clock,
            seen,
            jumps: AtomicU64::new(0),
        }
    }

    /// The hub looks, before it acts on anything: whether the clock jumped since it last did.
    pub fn look(&self) -> bool {
        let now = (self.clock)();
        let jump = jumped(self.seen.load(Ordering::SeqCst), now);
        // Counted before the new time is stored, so that whoever reads that time also reads
        // the count.
        if jump {
            self.jumps.fetch_add(1, Ordering::SeqCst);
        }
        self.seen.store(now, Ordering::SeqCst);
        jump
    }

    /// To keep with something that waits, and ask [`Watch::jumped_since`] about later.
    pub fn jumps(&self) -> u64 {
        self.jumps.load(Ordering::SeqCst)
    }

    /// Whether the clock has jumped since [`Watch::jumps`] said `jumps`, whether or not the
    /// hub has looked since the jump.
    pub fn jumped_since(&self, jumps: u64) -> bool {
        jumped(self.seen.load(Ordering::SeqCst), (self.clock)()) || self.jumps() != jumps
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_jump_is_noticed_before_and_after_the_hub_sees_it() {
        let now = Arc::new(AtomicI64::new(1_000_000));
        let c = now.clone();
        let watch = Watch::new(Arc::new(move || c.load(Ordering::SeqCst)));
        let mark = watch.jumps();

        for step in [0, 250, 15_000] {
            now.fetch_add(step, Ordering::SeqCst);
            assert!(!watch.jumped_since(mark), "{step}");
            assert!(!watch.look(), "{step}");
        }
        for step in [15_001, -1] {
            let mark = watch.jumps();
            now.fetch_add(step, Ordering::SeqCst);
            assert!(watch.jumped_since(mark), "not seen yet: {step}");
            assert!(watch.look(), "{step}");
            assert!(watch.jumped_since(mark), "seen: {step}");
            assert!(!watch.look(), "seen once: {step}");
        }
    }
}
