//! Which models the eyes' own cull found in a frame, as a set the draw thread can ask cheaply.
//!
//! A view with models of its own still needs what the eyes' lists hold besides: the creatures, the
//! plants, and whatever else the engine adds without its cull. The rest of those lists, some ten thousand
//! entries in a town, is the models of the eyes' cull, which the view has found for itself. The workers
//! that build the lists note each model here as they add it, and the walk drops its entries with one
//! lookup instead of placing its box.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// A set of render infos, by address. Any number of threads add to it, and then any number ask.
pub(super) struct Seen {
    slots: [AtomicUsize; SLOTS],
    count: AtomicU32,
}

/// A power of two, a few times what the eyes see of the densest town.
const SLOTS: usize = 1 << 15;
/// How many infos the set takes. Past it the set is not used, since a full table never ends a search.
const LIMIT: u32 = (SLOTS / 4 * 3) as u32;

impl Seen {
    pub(super) const fn new() -> Self {
        Self {
            slots: [const { AtomicUsize::new(0) }; SLOTS],
            count: AtomicU32::new(0),
        }
    }

    /// Empty the set. Nothing may add to it or ask it meanwhile.
    pub(super) fn clear(&self) {
        if self.count.swap(0, Ordering::Relaxed) > 0 {
            for slot in &self.slots {
                slot.store(0, Ordering::Relaxed);
            }
        }
    }

    pub(super) fn insert(&self, info: usize) {
        if self.count.load(Ordering::Relaxed) >= LIMIT {
            return;
        }
        for slot in self.probe(info) {
            match slot.compare_exchange(0, info, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => {
                    self.count.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                Err(held) if held == info => return,
                Err(_) => {}
            }
        }
    }

    /// Whether every info added is in the set.
    pub(super) fn complete(&self) -> bool {
        self.count.load(Ordering::Relaxed) < LIMIT
    }

    pub(super) fn contains(&self, info: usize) -> bool {
        self.probe(info)
            .map(|slot| slot.load(Ordering::Relaxed))
            .take_while(|&held| held != 0)
            .any(|held| held == info)
    }

    /// The slots `info` can be in, in the order they are tried.
    fn probe(&self, info: usize) -> impl Iterator<Item = &AtomicUsize> {
        // Fibonacci hashing: the multiplier spreads addresses a fixed stride apart over the top bits.
        const SPREAD: u64 = 0x9E37_79B9_7F4A_7C15;
        let first = ((info as u64).wrapping_mul(SPREAD) >> (64 - SLOTS.trailing_zeros())) as usize;
        (0..SLOTS).map(move |step| &self.slots[(first + step) % SLOTS])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static SEEN: Seen = Seen::new();

    /// Infos lie a model instance apart, from more than one thread at once.
    #[test]
    fn every_info_added_is_found_and_no_other() {
        let info = |index: usize| 0x2_0000_0050 + index * 0x120;
        std::thread::scope(|scope| {
            for part in 0..4 {
                scope.spawn(move || {
                    for index in (0..8_000).skip(part).step_by(3) {
                        SEEN.insert(info(index));
                    }
                });
            }
        });
        assert!(SEEN.complete());
        assert!((0..8_000).all(|index| SEEN.contains(info(index))));
        assert!((8_000..16_000).all(|index| !SEEN.contains(info(index))));
        assert_eq!(SEEN.count.load(Ordering::Relaxed), 8_000);
        SEEN.clear();
        assert!(!SEEN.contains(info(3)));

        for index in 0..=LIMIT as usize {
            SEEN.insert(info(index));
        }
        assert!(!SEEN.complete());
        assert!(!SEEN.contains(info(usize::from(u16::MAX) * 4)));
    }
}
