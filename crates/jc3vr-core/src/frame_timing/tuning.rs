//! The frame timing's tuning, read from the shipped `data/core/frame_timing.toml`
//! ([`FRAME_TIMING`]): what counts as a hitch, how often one is reported, and how much of a hitch's
//! frame the report lists.

use serde::Deserialize;

use crate::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};

crate::data_file! {
    /// The frame timing's tuning file.
    pub static FRAME_TIMING: FrameTimingTuning = "core/frame_timing.toml";
}

/// What the frame timing reports on its own: a frame much longer than the frames around it, and
/// which of the frame's stretches were long. Times are milliseconds unless the key says otherwise.
///
/// The frame timing's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameTimingTuning {
    /// Which frames are reported as hitches, and how.
    pub hitch: HitchTuning,
}

impl Data for FrameTimingTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let hitch = &self.hitch;
        positive("hitch.min_frame_ms", hitch.min_frame_ms, 10_000.0)?;
        range(
            "hitch.always_frame_ms",
            hitch.always_frame_ms,
            hitch.min_frame_ms,
            60_000.0,
        )?;
        range("hitch.typical_ratio", hitch.typical_ratio, 1.0, 100.0)?;
        range(
            "hitch.report_delay_frames",
            hitch.report_delay_frames as f32,
            0.0,
            MAX_REPORT_DELAY_FRAMES as f32,
        )?;
        range("hitch.burst", hitch.burst as f32, 1.0, 1000.0)?;
        positive("hitch.refill_s", hitch.refill_s, 3600.0)?;
        nonnegative("hitch.min_scope_ms", hitch.min_scope_ms, 1000.0)?;
        nonnegative("hitch.min_slot_ms", hitch.min_slot_ms, 1000.0)?;
        range("hitch.listed", hitch.listed as f32, 1.0, 64.0)
    }
}

/// Which frames are reported as hitches, and how.
///
/// Read by the frame timing's hitch reports ([`crate::frame_timing::Hitch`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HitchTuning {
    /// The shortest frame that can be a hitch.
    ///
    /// A frame also has to be long against the recent frames
    /// ([`typical_ratio`](Self::typical_ratio)), so a loading screen that runs at a steady low
    /// frame rate is not a string of hitches.
    pub min_frame_ms: f32,
    /// A frame at least this long is always a hitch, whatever the frames around it were.
    pub always_frame_ms: f32,
    /// How many times the typical recent frame a frame must last to be a hitch.
    ///
    /// The typical frame is the median of the last frames, so a hitch does not raise it.
    pub typical_ratio: f32,
    /// How many frames to wait after a hitch before reporting it, so the graphics card's timing for
    /// the frame has come back.
    pub report_delay_frames: u32,
    /// How many hitches can be reported in a row before the reports slow down.
    pub burst: u32,
    /// Seconds to wait before another hitch is reported, once the burst is used up. The hitches
    /// skipped meanwhile are counted in the next report.
    pub refill_s: f32,
    /// The shortest stretch of the frame that is kept for a hitch report.
    ///
    /// Shorter stretches never appear in a report, and the longer ones are what name a hitch's
    /// cause. Lower keeps more, at a small cost in every frame.
    pub min_scope_ms: f32,
    /// The least time a part of the frame must have taken in a hitch's frame to be listed with the
    /// frame's breakdown.
    pub min_slot_ms: f32,
    /// How many of the longest stretches, and how many parts of the frame, a hitch report lists.
    pub listed: usize,
}

impl HitchTuning {
    /// The shortest scope the hitch history keeps, nanoseconds.
    pub(crate) fn min_scope_ns(&self) -> u64 {
        millis_to_ns(self.min_scope_ms)
    }

    /// The least self time a slot needs to be listed with a hitch's frame, nanoseconds.
    pub(crate) fn min_slot_ns(&self) -> u64 {
        millis_to_ns(self.min_slot_ms)
    }
}

fn millis_to_ns(ms: f32) -> u64 {
    (f64::from(ms) * 1e6) as u64
}

/// The most frames a report can wait: the history that keeps the stretches of the frame holds a
/// few dozen frames' worth.
pub(crate) const MAX_REPORT_DELAY_FRAMES: u32 = 8;

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(FRAME_TIMING.get().validate(), Ok(()));
    }
}
