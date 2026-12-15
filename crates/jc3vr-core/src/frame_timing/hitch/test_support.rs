//! What the hitch modules' tests share: a tuning that is small enough to exercise the rate limit
//! and the listing caps, and empty scope totals to fill in.

use crate::frame_timing::{Cumulative, Kind, Slot, ThreadClass, tuning::HitchTuning};

pub(super) const MS: u64 = 1_000_000;

pub(super) fn tuning() -> HitchTuning {
    HitchTuning {
        min_frame_ms: 30.0,
        always_frame_ms: 150.0,
        typical_ratio: 2.0,
        report_delay_frames: 2,
        burst: 2,
        refill_s: 2.0,
        min_scope_ms: 2.0,
        min_slot_ms: 1.0,
        listed: 3,
    }
}

pub(super) fn cumulative() -> Cumulative {
    Cumulative {
        slot_self_ns: [0; Slot::COUNT],
        slot_calls: [0; Slot::COUNT],
        buckets: [[0; Kind::COUNT]; ThreadClass::COUNT],
    }
}
