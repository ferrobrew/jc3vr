//! The tooling's tuning, read from the shipped `data/tooling/tooling.toml` ([`TOOLING`]): the directing
//! tools' teleport reach and time-scale ladder, the tracking recording's body and body-state
//! samplers, the session recording's encoding settings, and the visual stage's arrival dwell.

use std::fmt::Display;

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The tooling's tuning file.
    pub static TOOLING: ToolingTuning = "tooling/tooling.toml";
}

/// How the directing tools, the recordings, and the visual stage behave. Lengths are metres and
/// times seconds, or milliseconds where the key ends in _ms.
///
/// The tooling's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolingTuning {
    /// The directing tools' teleports and time-scale keys.
    pub director: DirectorTuning,
    /// Which physics objects near Rico a tracking recording notes.
    pub bodies: BodiesTuning,
    /// How a tracking recording notes Rico's animation state.
    pub body_state: BodyStateTuning,
    /// The session recording.
    pub recording: RecordingTuning,
    /// The visual stage's wait after the player arrives.
    pub stage: StageTuning,
}

impl Data for ToolingTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.director.validate()?;
        self.bodies.validate()?;
        positive(
            "body_state.repeat_after_s",
            self.body_state.repeat_after_s,
            600.0,
        )?;
        positive(
            "recording.video_bits_per_pixel",
            self.recording.video_bits_per_pixel,
            1.0,
        )?;
        count(
            "recording.audio_bit_rate",
            self.recording.audio_bit_rate,
            16_000,
            1_536_000,
        )?;
        count(
            "recording.encoder_threads",
            self.recording.encoder_threads,
            1,
            64,
        )?;
        positive(
            "recording.encoder_pixel_rate_mpx",
            self.recording.encoder_pixel_rate_mpx,
            10_000.0,
        )?;
        nonnegative(
            "recording.format_settle_s",
            self.recording.format_settle_s,
            10.0,
        )?;
        range(
            "recording.format_settle_timeout_s",
            self.recording.format_settle_timeout_s,
            self.recording.format_settle_s.max(f32::EPSILON),
            120.0,
        )?;
        positive(
            "recording.sidecar_flush_s",
            self.recording.sidecar_flush_s,
            60.0,
        )?;
        positive("recording.stats_log_s", self.recording.stats_log_s, 3600.0)?;
        count("stage.arrived_frames", self.stage.arrived_frames, 1, 600)
    }
}

/// The directing tools' teleports and time-scale keys.
///
/// Read by [`crate::director`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectorTuning {
    /// The farthest a teleport jumps instantly, metres. A longer one waits for the world to load at
    /// the destination first.
    ///
    /// It stays short of where the engine warns about a teleport without the load state
    /// ([`ENGINE_INSTANT_TELEPORT_WARNING_M`] from the camera), leaving a margin for the character
    /// standing away from the camera.
    pub(crate) instant_teleport_range_m: f32,
    /// How much one press of the time-scale keys speeds up or slows down time, as a factor.
    pub(crate) time_scale_step: f32,
}

impl DirectorTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range(
            "director.instant_teleport_range_m",
            self.instant_teleport_range_m,
            f32::EPSILON,
            ENGINE_INSTANT_TELEPORT_WARNING_M,
        )?;
        range("director.time_scale_step", self.time_scale_step, 1.01, 10.0)
    }
}

/// Which physics objects near Rico a tracking recording notes, and how often.
///
/// The physics bodies around Rico as recording events ([`crate::diagnostics`]'s bodies sampler).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodiesTuning {
    /// How close to Rico a moving object must be to be noted, metres.
    ///
    /// Within this of Rico's root, or [`hand_radius_m`](Self::hand_radius_m) of a hand, a dynamic
    /// body is near.
    pub(crate) rico_radius_m: f32,
    /// How close to either hand a moving object must be to be noted, metres.
    ///
    /// The alternative to [`rico_radius_m`](Self::rico_radius_m): a body within either radius is
    /// near.
    pub(crate) hand_radius_m: f32,
    /// The most objects noted at once, held ones first and then the nearest.
    pub max_bodies: usize,
    /// How many frames the search for nearby objects takes to cover the whole world. Higher spreads
    /// the cost thinner but finds a newly near object later.
    ///
    /// Each step walks this share of the body slots (one over it), and at least
    /// [`min_slice`](Self::min_slice) of them: a body is found within this many steps of coming
    /// near.
    pub(crate) walk_steps: u32,
    /// The fewest object slots the search covers each frame.
    ///
    /// The floor on the slice [`walk_steps`](Self::walk_steps) sets, so a small slot table is
    /// still walked in few steps.
    pub(crate) min_slice: u32,
    /// How often a noted object is described again in full, seconds, so any stretch of a recording
    /// names its objects.
    pub(crate) intro_repeat_s: f32,
    /// Below this squared speed, moving or spinning, an object counts as at rest.
    ///
    /// Compared with the squared length of both the linear and the angular velocity.
    pub(crate) rest_speed_sq: f32,
}

impl BodiesTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("bodies.rico_radius_m", self.rico_radius_m, 100.0)?;
        positive("bodies.hand_radius_m", self.hand_radius_m, 100.0)?;
        count("bodies.max_bodies", self.max_bodies, 1, MAX_EVENT_BODIES)?;
        count("bodies.walk_steps", self.walk_steps, 1, 1024)?;
        count("bodies.min_slice", self.min_slice, 1, 1 << 20)?;
        positive("bodies.intro_repeat_s", self.intro_repeat_s, 600.0)?;
        range("bodies.rest_speed_sq", self.rest_speed_sq, 0.0, 1.0)
    }
}

/// How a tracking recording notes Rico's animation state.
///
/// The body's animation state as recording events ([`crate::diagnostics`]'s body-state sampler).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyStateTuning {
    /// How long an unchanged animation state goes before the recording notes it again, seconds.
    pub(crate) repeat_after_s: f32,
}

/// The session recording.
///
/// Run by [`crate::recorder::session_recording`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordingTuning {
    /// The local encoder's video bitrate, in bits per pixel per second.
    pub(crate) video_bits_per_pixel: f32,
    /// The local encoder's stereo AAC bitrate, bits per second.
    pub(crate) audio_bit_rate: u64,
    /// The most threads the software H.264 encoder uses. Fewer on a machine with fewer processors,
    /// and OpenH264 uses no more than four.
    ///
    /// The encoder cuts each frame into one slice per thread, so the threads share a frame. A
    /// hardware encoder schedules its own work and ignores it.
    pub(crate) encoder_threads: usize,
    /// The most pixels a second the encoder is given, millions. A take whose eye width and frame
    /// rate would give it more narrows its eyes to fit.
    ///
    /// The frame rate follows the headset's display, so a faster display narrows the eyes rather
    /// than leaving the software encoder behind, which would repeat frames. Measured: OpenH264 on
    /// four threads keeps 220 million a second fresh during a take.
    pub(crate) encoder_pixel_rate_mpx: f32,
    /// How long the eye views must keep one size, with the native-resolution driver settled, before
    /// a take fixes its video's frame size, seconds. The video starts then.
    ///
    /// The eye views of a take started with the game change size as the VR session starts, and the
    /// driver reports itself settled at the flatscreen size until the session gives it a target, so
    /// the size must also hold (`crate::recorder::settle`).
    pub(crate) format_settle_s: f32,
    /// The longest a take waits for the eye views' size to settle before it fixes the frame size
    /// anyway, seconds. A later change of size is fitted into the frame with black bars.
    ///
    /// Counted from the take's first captured frame, and at least
    /// [`format_settle_s`](Self::format_settle_s).
    pub(crate) format_settle_timeout_s: f32,
    /// How often a running take writes its frame map to disk, seconds. A crash loses about this
    /// much of the map's end.
    ///
    /// The map is otherwise written in blocks as it fills and when the take stops, and a take that
    /// ends in a crash never stops.
    pub(crate) sidecar_flush_s: f32,
    /// How often a running take logs how many frames the encoder has written, repeated, dropped,
    /// and given up, and how long it took over them, seconds.
    ///
    /// The same counts are logged when the take stops, which a crash loses.
    pub(crate) stats_log_s: f32,
}

/// The visual stage's wait after the player arrives.
///
/// Read by `crate::testing::stage`.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageTuning {
    /// How many frames the player must stand in the game after a teleport before the stage spawns
    /// its objects. Long enough for the landing to settle.
    ///
    /// The frames are consecutive, in gameplay, with no teleport in flight.
    pub(crate) arrived_frames: u32,
}

/// The distance from the camera past which the engine warns about a teleport without the load
/// state, metres.
const ENGINE_INSTANT_TELEPORT_WARNING_M: f32 = 500.0;

/// The most bodies one bodies event encodes without truncation (the tracking format's list bound).
const MAX_EVENT_BODIES: usize = 256;

/// Check that the count `value` is in `[min, max]`.
fn count<T: PartialOrd + Display>(name: &str, value: T, min: T, max: T) -> Result<(), Invalid> {
    if value < min || value > max {
        return Err(Invalid(format!(
            "{name} must be in [{min}, {max}], got {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(TOOLING.get().validate(), Ok(()));
    }
}
