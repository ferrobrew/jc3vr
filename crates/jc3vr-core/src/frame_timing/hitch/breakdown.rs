//! What one game frame's scopes added up to, published once a frame for the recording's sidecar.

use parking_lot::Mutex;

use crate::frame_timing::{Cumulative, Kind, Slot, ThreadClass};

/// What one game frame's scopes added up to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameBreakdown {
    /// The game frame's interval, which ended as the next frame began.
    pub interval_ns: u64,
    /// The sim ticks the frame ran.
    pub ticks: u32,
    /// The game thread's self time in each kind of work, indexed by [`Kind::index`].
    pub game_ns: [u64; Kind::COUNT],
    /// The frame tail's self time outside its waits.
    pub tail_work_ns: u64,
    /// The slot with the most self time, the pacing wait of `xrWaitFrame` aside, and that time.
    pub top: Option<(Slot, u64)>,
}

impl FrameBreakdown {
    /// The breakdown of the frame that ran from `previous` to `current`.
    pub(super) fn between(
        previous: &Cumulative,
        current: &Cumulative,
        interval_ns: u64,
        ticks: u32,
    ) -> Self {
        let game_ns = Kind::ALL.map(|kind| current.bucket_since(previous, ThreadClass::Game, kind));
        let tail_work_ns = [Kind::Mod, Kind::Runtime, Kind::Engine]
            .into_iter()
            .map(|kind| current.bucket_since(previous, ThreadClass::Tail, kind))
            .sum();
        let top = Slot::ALL
            .iter()
            .filter(|&&slot| slot != Slot::VrWaitFrame)
            .map(|&slot| (slot, current.slot_since(previous, slot)))
            .filter(|&(_, ns)| ns > 0)
            .max_by_key(|&(_, ns)| ns);
        Self {
            interval_ns,
            ticks,
            game_ns,
            tail_work_ns,
            top,
        }
    }
}

/// The breakdown of the last complete game frame, `None` before the second frame.
pub fn last_breakdown() -> Option<FrameBreakdown> {
    *LAST_BREAKDOWN.lock()
}

/// Publish the breakdown of the frame that just ended, for [`last_breakdown`].
pub(super) fn publish(breakdown: Option<FrameBreakdown>) {
    *LAST_BREAKDOWN.lock() = breakdown;
}

static LAST_BREAKDOWN: Mutex<Option<FrameBreakdown>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::frame_timing::hitch::test_support::{MS, cumulative};

    #[test]
    fn the_breakdown_splits_the_game_thread_by_kind_and_names_the_top_slot() {
        let previous = cumulative();
        let mut current = cumulative();
        current.buckets[ThreadClass::Game.index()][Kind::Engine.index()] = 20 * MS;
        current.buckets[ThreadClass::Game.index()][Kind::Wait.index()] = 9 * MS;
        current.buckets[ThreadClass::Tail.index()][Kind::Mod.index()] = 2 * MS;
        current.buckets[ThreadClass::Tail.index()][Kind::Wait.index()] = 30 * MS;
        current.slot_self_ns[Slot::VrWaitFrame.index()] = 25 * MS;
        current.slot_self_ns[Slot::SimHead.index()] = 15 * MS;
        current.slot_self_ns[Slot::EngineUpdate.index()] = 5 * MS;

        let breakdown = FrameBreakdown::between(&previous, &current, 40 * MS, 1);
        assert_eq!(breakdown.interval_ns, 40 * MS);
        assert_eq!(breakdown.ticks, 1);
        assert_eq!(breakdown.game_ns[Kind::Engine.index()], 20 * MS);
        assert_eq!(breakdown.game_ns[Kind::Wait.index()], 9 * MS);
        // The frame tail's own waits are not its work.
        assert_eq!(breakdown.tail_work_ns, 2 * MS);
        // The pacing wait is left out of the top slot.
        assert_eq!(breakdown.top, Some((Slot::SimHead, 15 * MS)));
    }
}
