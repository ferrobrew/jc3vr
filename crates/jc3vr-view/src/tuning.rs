//! The view crate's tuning files (`docs/mod/tuning.md`):
//!
//! - [`VIEW`]: the head pose's turning, follow steps, flatscreen look, synthetic-rotation filter,
//!   and anchors, the camera's flatscreen stereo and context field of view, the VR runtime's cull
//!   padding, recenter, floor watch, and bring-up retry, and how long a drawn panel stays a
//!   pointer target.
//! - [`RECORDER_TUNING`]: the tracking recorder's lookback and start-marker bookmark radius.
//! - [`DISPLAY`]: the fixed foveation's rings and the desktop mirror's zoom.
//! - [`PRESS`]: the controller presses' analog thresholds.
//! - [`HAPTICS`]: the haptic output's primitives, mix, and cues, whose types the input crate
//!   declares ([`jc3vr_input::haptics::tuning`]) and which this crate loads because the input crate
//!   depends on no layer crate.

use std::ops::Deref;

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use jc3vr_input::{
    frame::PressThresholds,
    haptics::{
        cues::{Event, Sustain},
        tuning::{HapticsTuning, file_key},
        vocabulary::Primitive,
    },
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The view crate's tuning file.
    pub static VIEW: ViewTuning = "view/view.toml";
}

jc3vr_core::data_file! {
    /// The haptics' tuning file.
    pub static HAPTICS: HapticsFile = "haptics/cues.toml";
}

jc3vr_core::data_file! {
    /// The tracking recorder's tuning file.
    pub static RECORDER_TUNING: RecorderFile = "tooling/recorder.toml";
}

jc3vr_core::data_file! {
    /// The foveation's and the desktop mirror's tuning file.
    pub static DISPLAY: DisplayFile = "render/display.toml";
}

jc3vr_core::data_file! {
    /// The presses' tuning file.
    pub static PRESS: PressFile = "input/press.toml";
}

/// How the view turns, follows, and recenters, how the headset is brought up, and how the camera is
/// set up for it. Lengths are metres, angles degrees unless the key says radians, times seconds
/// unless the key says milliseconds, and a fraction or a share is between 0 and 1.
///
/// The view crate's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewTuning {
    /// How turning input turns Rico's body in VR.
    pub turn: TurnTuning,
    /// How the view steps around after a vehicle turns Rico's body.
    pub follow: FollowTuning,
    /// How the mouse looks around when playing without a headset.
    pub(crate) flatscreen_look: FlatscreenLookTuning,
    /// How the head turns the game animates are smoothed.
    pub(crate) head_animation: HeadAnimationTuning,
    /// Where the view sits on Rico's head as he moves.
    pub anchors: AnchorsTuning,
    /// The game camera's settings that the mod replaces.
    pub camera: CameraTuning,
    /// How much beyond the headset's view the game draws, so objects do not pop in at the edges.
    pub frame: FrameTuning,
    /// When and how the view recenters on Rico.
    pub recenter: RecenterTuning,
    /// How the view handles a change of the play area's floor.
    pub stage: StageTuning,
    /// How the headset connection is brought up and checked.
    pub runtime: RuntimeTuning,
    /// How long a floating panel stays clickable with the controller pointers.
    pub pointer: PointerTuning,
}

/// How turning input turns Rico's body in VR.
///
/// Read by [`crate::headpose::xr`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnTuning {
    /// How far a mouse movement turns the body in VR, degrees per unit of mouse input.
    ///
    /// The mouse look effector is a
    /// per-tick displacement, not an absolute axis, so it is added directly at this scale rather
    /// than run through the stick's smooth scale and [`FlatscreenLookTuning::mouse_sensitivity`]
    /// rate (which oversteers on a mouse and is gated by the stick deadzone: the stop-start,
    /// overshoot, and runaway spin).
    pub(crate) mouse_turn_scale: f32,
    /// How far ahead of the body's facing a fast turn input may get, degrees. Lower stops the body
    /// from turning on long after a mouse flick.
    ///
    /// The limit on how far the yaw accumulator may lead the body's facing. The body chases
    /// the accumulated target at a rate limit, so a big input jump (a mouse flick) otherwise pushes
    /// the target far ahead and the body keeps turning for many ticks after the input stops, and
    /// once the lead exceeds 180 degrees the shortest-arc catch-up reverses direction. Clamping the
    /// lead caps both.
    pub(crate) max_body_lead_deg: f32,
    /// How fast turning input turns the body while swimming, as a factor of the usual rate.
    ///
    /// While swimming the body tracks the accumulator one-for-one
    /// rather than through the game's own executor rate, so the same look input turns faster.
    pub(crate) swim_turn_scale: f32,
}

/// How the view steps around after a vehicle turns Rico's body.
///
/// The view's steps toward a vehicle's turn of the body ([`crate::headpose::follow`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowTuning {
    /// How long the view holds its heading between steps, seconds.
    pub(crate) step_interval_s: f32,
    /// The largest step toward the body, radians.
    pub(crate) step_rad: f32,
    /// How close the view must face the body for the steps to end, radians.
    ///
    /// Used when the player's facing in the cockpit is not known; otherwise
    /// [`step_facing_settled_rad`](Self::step_facing_settled_rad) applies.
    pub(crate) step_settled_rad: f32,
    /// How close the player must face the vehicle's forward for the steps to end, radians.
    ///
    /// The steps turn the view until the player's head faces the body's heading. A head is never
    /// still, so this band is wider than [`step_settled_rad`](Self::step_settled_rad).
    pub(crate) step_facing_settled_rad: f32,
    /// How far from upright the body may tip, degrees, before the view holds its heading.
    ///
    /// A body tipped far over has no heading to speak of: its forward axis flips as it passes the
    /// horizontal, and a view riding it would turn half a turn. It acts only where a tipped body
    /// is a tumble, not in the wingsuit, under the parachute, in a seat, or on the grapple.
    pub(crate) tipped_hold_deg: f32,
    /// How close to upright the body must come back, degrees, for the view to stop holding.
    ///
    /// Below [`tipped_hold_deg`](Self::tipped_hold_deg), so a body at the edge does not flicker
    /// between holding and riding.
    pub(crate) tipped_release_deg: f32,
    /// How long the view holds its heading after the hands set the player into a vehicle's stunt
    /// area, seconds.
    ///
    /// The game's nearest-area entry turns the body onto the vehicle and the stunting task turns
    /// it back; the hold keeps the view's heading from before the turn through both, until the
    /// body returns to it or the time runs out.
    pub(crate) mount_hold_s: f32,
    /// How close the body must return to the held heading for the stunt entry's hold to end,
    /// radians.
    pub(crate) mount_hold_release_rad: f32,
    /// How large a turn between the view's two tick poses is logged, degrees.
    ///
    /// The turn the pair the engine blends between turns by: the previous tick's pose against the
    /// current one's, which differ by a few degrees in play.
    pub(crate) large_turn_log_deg: f32,
    /// How far the body may turn and still count as holding its heading after a ragdoll's hold
    /// ends off foot, degrees.
    ///
    /// Recovering into the wingsuit, the game turns the body to its flight's heading, by up to half
    /// a turn; the view steps toward the body as at a vehicle's entry until the body holds a heading
    /// this closely for [`recovery_still_s`](Self::recovery_still_s).
    pub(crate) recovery_turn_deg: f32,
    /// How long the body must hold its heading for its turn after a ragdoll's hold to be over,
    /// seconds.
    pub(crate) recovery_still_s: f32,
    /// The longest the view waits out the body's turn after a ragdoll's hold, seconds.
    pub(crate) recovery_max_s: f32,
    /// How far the view may turn without the player's head before the turn is logged, degrees.
    ///
    /// Measured over [`swing_log_window_s`](Self::swing_log_window_s), so a sustained swing that
    /// no single tick's turn reaches [`large_turn_log_deg`](Self::large_turn_log_deg) with is
    /// logged too.
    pub(crate) swing_log_deg: f32,
    /// The window the view's turn without the head is measured over, seconds.
    pub(crate) swing_log_window_s: f32,
    /// How far the view may roll beyond the player's own head before the roll is logged, degrees.
    ///
    /// The view takes the root's roll where it hangs from Rico's animated head, as in the
    /// wingsuit's bank; the log marks such a spell's start and its end with the largest roll
    /// ([`crate::headpose::roll`]).
    pub(crate) roll_log_deg: f32,
    /// How far back within its own head the view must roll for the logged spell to end, degrees.
    pub(crate) roll_log_release_deg: f32,
}

/// How the mouse looks around when playing without a headset.
///
/// The flatscreen head simulation's look ([`crate::headpose::sim`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FlatscreenLookTuning {
    /// How far a mouse movement turns the simulated head, degrees per unit of mouse input.
    ///
    /// Degrees per unit of look-effector delta.
    pub(crate) mouse_sensitivity: f32,
    /// On foot, how far the head may turn from the body before the body starts turning with it,
    /// degrees.
    ///
    /// The half-angle of the decoupled cone.
    pub(crate) latch_threshold_deg: f32,
    /// On foot, how close the head must come back to the body before the body stops turning with
    /// it, degrees. Keep it below the angle that starts the turn, so the body does not jitter at
    /// the edge.
    ///
    /// The half-angle below which the latch disengages, lower than
    /// [`FlatscreenLookTuning::latch_threshold_deg`] for hysteresis.
    pub(crate) latch_disengage_threshold_deg: f32,
    /// Off foot, the furthest the head may turn left or right of the body, degrees.
    ///
    /// The most body-relative yaw. Ranges beyond a real
    /// head's ~80 degrees are made anatomically plausible by the neck twist.
    pub(crate) free_look_yaw_limit_deg: f32,
    /// The furthest the head may look up or down, degrees.
    ///
    /// Applied in every mode: a real head cannot
    /// pitch past vertical, and letting the euler pitch cross 90 degrees flips the yaw and roll
    /// decomposition.
    pub(crate) free_look_pitch_limit_deg: f32,
}

/// How the head turns the game animates are smoothed.
///
/// The synthetic head rotation's low-pass ([`crate::headpose::animation`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeadAnimationTuning {
    /// How long the smoothing takes to catch up, seconds. Higher is smoother but lags more.
    ///
    /// The filter's time constant.
    pub time_constant_s: f32,
    /// The longest pause between frames that is still smoothed, seconds. After a longer one the
    /// head snaps straight to the animation.
    pub max_step_s: f32,
}

/// Where the view sits on Rico's head as he moves.
///
/// The head anchors ([`crate::headpose::anchors`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorsTuning {
    /// The oldest headset tracking that is still used to place the view, milliseconds.
    ///
    /// The oldest the live tracking packet may be for the current anchors to use it.
    pub(crate) max_tracking_age_ms: u64,
    /// The largest move of Rico between two game updates that the view smooths across, metres. A
    /// larger move is treated as a teleport and jumps.
    ///
    /// The largest move of the character's root between two ticks across which the anchors are
    /// interpolated; a larger one collapses the pair onto the current tick.
    pub max_root_step_m: f32,
}

/// The game camera's settings that the mod replaces.
///
/// The engine camera's patches ([`crate::hooks::camera`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraTuning {
    /// The distance between the eyes when rendering stereo without a headset, metres.
    ///
    /// The interpupillary distance of the flatscreen stereo per-eye camera offset. A VR session
    /// takes each eye's offset from the runtime's eye poses instead.
    pub(crate) flatscreen_ipd_m: f32,
    /// The field of view the game is told the camera has, degrees.
    ///
    /// Written into the camera context the game reads after the update.
    pub(crate) context_fov_deg: f32,
    /// The field of view that models' level of detail is chosen for, degrees. Lower keeps detailed
    /// models further away, at some cost in speed.
    ///
    /// The active camera's level-of-detail factor is raised to this field of view's
    /// ([`crate::hooks::camera`]), from that of `context_fov_deg`. The default is the flat game's
    /// own, so models change level where they do there.
    pub(crate) lod_fov_deg: f32,
}

/// How much beyond the headset's view the game draws, so objects do not pop in at the edges.
///
/// The VR frame's culling ([`crate::vr::cull_projection_standard`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameTuning {
    /// How much wider than the headset's view the game draws on every side, as a fraction. Higher
    /// stops pop-in at the edges when moving fast, at some cost in speed.
    ///
    /// The extra fraction the union-FOV cull frustum is expanded by on every side, on top of the
    /// per-eye FOV union and the lateral eye-shift margin. The engine culls at a single
    /// interpolated pose, so under fast motion (especially flying) geometry can otherwise pop in at
    /// the outer edges before the cull catches up. Each side's tangent is padded outward (`0.4` is
    /// 40% wider per side), the vertical axis included, at the cost of some over-draw of
    /// just-off-screen geometry.
    pub(crate) cull_fov_padding: f32,
}

/// When and how the view recenters on Rico.
///
/// The recenters ([`crate::vr::recenter`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecenterTuning {
    /// How long after the body stops following the view a seat may still turn the view to face
    /// forward, milliseconds.
    ///
    /// How recent the follow bank must be for the seat lock's yaw re-base to use it: a vehicle entry, a hijack, or a stunt position into a seat takes a few
    /// seconds from the moment the body stops following.
    pub(crate) seat_yaw_bank_window_ms: u64,
    /// The smallest turn that is worth turning the view for on taking a seat, radians.
    ///
    /// A yaw re-base smaller than this is skipped.
    pub(crate) seat_yaw_min_rad: f32,
    /// How long the view takes to turn to face forward on taking a seat, seconds.
    ///
    /// The duration of the seat lock's yaw re-base.
    pub(crate) seat_yaw_blend_s: f32,
    /// How long Rico's head must hold still before the view recenters on its own, milliseconds.
    pub(crate) anchor_settle_ms: u64,
    /// How little Rico's head may move in a frame and still count as still, metres. Above idle
    /// sway, below any walking or scripted motion.
    ///
    /// The per-frame head-anchor movement below which the pose counts as settled.
    pub(crate) anchor_settle_m: f32,
    /// The longest gap between two checks of the head that still counts as holding still,
    /// milliseconds.
    ///
    /// The longest gap between two head-anchor samples that still counts as one continuous run.
    pub(crate) anchor_sample_gap_ms: i64,
}

/// How the view handles a change of the play area's floor.
///
/// The floor watch after a reference space change ([`crate::vr::stage`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageTuning {
    /// How long after the play area changes a jump in the head's height may be the floor moving,
    /// milliseconds.
    ///
    /// The window after a reference space change.
    pub(crate) floor_watch_ms: u64,
    /// The largest change in head height between two frames that the player's own head can make,
    /// metres. A larger jump is taken as the floor moving.
    ///
    /// A head dropping as fast as a player can duck covers a few centimetres in a frame.
    pub(crate) max_head_step_m: f32,
}

/// How the headset connection is brought up and checked.
///
/// The OpenXR runtime's bring-up ([`crate::vr::update`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeTuning {
    /// How often the mod tries again to connect to the headset after a failure, whole seconds.
    ///
    /// OpenXR bring-up is retried while VR is on. The mod runs in flatscreen stereo between attempts.
    pub(crate) retry_interval_s: u64,
    /// How old the headset tracking may be and still show as live in the debug readouts,
    /// milliseconds.
    ///
    /// The age limit on the live tracking publication ([`crate::vr::live_tracking`]).
    pub(crate) diagnostic_max_age_ms: u64,
    /// How many frames a change of render resolution may take before it counts as stuck.
    ///
    /// The frames to wait for a requested deferred resize to be serviced before treating it as a
    /// fault ([`crate::vr::resolution`]). The engine services a resize in the very next draw
    /// prologue, so this is a generous ceiling that only trips on a stuck or faulted resize.
    pub(crate) resize_service_timeout_frames: u32,
}

/// How long a floating panel stays clickable with the controller pointers.
///
/// The panels as the controller pointers see them ([`crate::hud::panel`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointerTuning {
    /// How long a panel stays clickable after it was last drawn, milliseconds, so a panel no longer
    /// shown stops taking clicks.
    ///
    /// The camera that placed the panel stays a target for the pointer as long.
    pub(crate) panel_max_age_ms: u64,
}

/// How the tracking recorder looks back and names where a recording starts.
///
/// The recorder tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecorderFile {
    /// The tracking recorder.
    pub recorder: RecorderTuning,
}

impl Data for RecorderFile {
    fn validate(&self) -> Result<(), Invalid> {
        let recorder = &self.recorder;
        positive(
            "recorder.lookback_window_s",
            recorder.lookback_window_s as f32,
            600.0,
        )?;
        nonnegative(
            "recorder.bookmark_radius_m",
            recorder.bookmark_radius_m,
            1000.0,
        )?;
        positive("recorder.stream_quiet_s", recorder.stream_quiet_s, 60.0)
    }
}

/// The tracking recorder.
///
/// Run by [`crate::recorder`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecorderTuning {
    /// How much of the recent past a saved lookback recording holds, seconds.
    pub(crate) lookback_window_s: u64,
    /// How close to a named place the player must stand for a recording's start marker to name
    /// it, metres.
    pub(crate) bookmark_radius_m: f32,
    /// How long a diagnostic stream must be quiet before its next sample is a new run, which the
    /// session log names; the recording holds every sample, seconds.
    ///
    /// Read by [`crate::recorder::diagnostic::Stream`].
    pub(crate) stream_quiet_s: f32,
}

/// How the headset image is thinned out at its edges, and how the desktop window shows it.
///
/// The display tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayFile {
    /// Where the headset image renders fewer pixels toward its edges.
    pub foveation: FoveationTuning,
    /// The view shown in the desktop window.
    pub mirror: MirrorTuning,
}

impl Data for DisplayFile {
    fn validate(&self) -> Result<(), Invalid> {
        let foveation = &self.foveation;
        positive("foveation.inner_fraction", foveation.inner_fraction, 1.0)?;
        range(
            "foveation.outer_fraction",
            foveation.outer_fraction,
            foveation.inner_fraction,
            2.0,
        )?;
        range("foveation.max_drop", foveation.max_drop, 0.0, 1.0)?;
        range("mirror.zoom", self.mirror.zoom, 0.25, 4.0)?;
        let slow = &self.mirror.slow_present;
        positive(
            "mirror.slow_present.threshold_periods",
            slow.threshold_periods,
            100.0,
        )?;
        positive("mirror.slow_present.hold_s", slow.hold_s, 600.0)?;
        range(
            "mirror.slow_present.every_frames",
            slow.every_frames as f32,
            2.0,
            16.0,
        )?;
        positive(
            "mirror.slow_present.log_interval_s",
            slow.log_interval_s,
            3600.0,
        )
    }
}

/// Where the headset image renders fewer pixels toward its edges.
///
/// The fixed foveation's rings ([`crate::vr::foveation`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FoveationTuning {
    /// The size of the sharp centre of each eye's image, as a fraction of the distance from the
    /// centre to a corner. Inside it every pixel is rendered.
    ///
    /// The foveal radius as a fraction of an eye's half-diagonal from its foveal centre.
    pub inner_fraction: f32,
    /// Where the thinning reaches its fullest, in the same units as the sharp centre's size. The
    /// thinning ramps up between the two.
    ///
    /// The radius, in the units of [`FoveationTuning::inner_fraction`], at which the peripheral
    /// drop reaches [`FoveationTuning::max_drop`]; the drop ramps from zero at the inner radius to
    /// the maximum here.
    pub outer_fraction: f32,
    /// The share of pixels skipped at the edges of the image and filled in from their neighbours.
    /// Higher is faster and blurrier at the edges.
    ///
    /// The fraction of peripheral pixels dropped (and reconstructed) at the outer radius and
    /// beyond.
    pub max_drop: f32,
}

/// The view shown in the desktop window.
///
/// The desktop mirror ([`crate::vr::present_mirror`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MirrorTuning {
    /// How far the desktop window zooms into one eye's image. One fills the window; higher crops in
    /// on the middle of the view.
    ///
    /// The extra magnification applied to a single-eye mirror image on top of its fill, about the
    /// centre.
    pub zoom: f32,
    /// How the desktop window's present is eased off when it blocks the frame.
    pub slow_present: SlowPresentTuning,
}

/// How the desktop window's present is eased off when it blocks the frame.
///
/// The present ([`crate::vr::present_mirror`]) is unsynced, yet under Wine and DXVK it has been
/// seen to block for tens of milliseconds, which holds the headset's frame behind it. After a
/// present that blocks, the mirror presents only some of the frames for a while.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlowPresentTuning {
    /// A present that takes longer than this many display periods is slow.
    ///
    /// The mirror logs a slow present and eases off its present rate for
    /// [`hold_s`](Self::hold_s).
    pub threshold_periods: f32,
    /// How long the mirror eases off after a slow present, seconds. A slow present within the
    /// time renews it.
    pub hold_s: f32,
    /// While eased off, the mirror presents one frame in this many.
    pub every_frames: u32,
    /// The shortest time between the log lines about slow presents, seconds.
    pub log_interval_s: f32,
}

/// How far the controllers' triggers, grips, and trackpads must be pressed to count as a button
/// press, and how far they must ease off to release. Values run from 0 to 1.
///
/// The press tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PressFile {
    pub press: PressTuning,
}

impl Data for PressFile {
    fn validate(&self) -> Result<(), Invalid> {
        let press = &self.press;
        thresholds("press.trigger", press.trigger)?;
        thresholds("press.squeeze", press.squeeze)?;
        thresholds("press.squeeze_force", press.squeeze_force)?;
        thresholds("press.trackpad", press.trackpad)?;
        range(
            "press.trackpad_half_margin",
            press.trackpad_half_margin,
            0.0,
            1.0,
        )
    }
}

/// The press and release points of the controllers' analog inputs.
///
/// The analog thresholds of the derived presses ([`crate::vr::input::config`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PressTuning {
    /// How far the trigger must be pulled to press, and let back to release.
    ///
    /// The trigger values that press and release
    /// [`Button::TriggerPress`](jc3vr_input::frame::Button::TriggerPress).
    pub trigger: PressThresholds,
    /// How far the grip must be squeezed to press, and let go to release, on a controller without
    /// a force-sensing grip (such as Touch). The press sits high enough that a hand resting on the
    /// grip does not press it.
    ///
    /// The squeeze values that press and release
    /// [`Button::SqueezePress`](jc3vr_input::frame::Button::SqueezePress) on a controller without a
    /// force-sensing grip (Touch, or a profile the runtime emulates). The grip is used only as an
    /// edge.
    pub squeeze: PressThresholds,
    /// How hard the grip must be squeezed to press, and eased off to release, on a controller that
    /// senses grip force (the Index). The release sits low, so a held grab does not need a hard
    /// squeeze to keep.
    ///
    /// The squeeze forces that press and release
    /// [`Button::SqueezePress`](jc3vr_input::frame::Button::SqueezePress) on a controller whose
    /// profile provides the grip force. The Index grip's value is capacitive and reads a full
    /// squeeze with the hand merely closed round the handle, so the press waits for a deliberate
    /// squeeze.
    pub squeeze_force: PressThresholds,
    /// How hard the trackpad must be pressed to press either half, and eased off to release. A
    /// resting thumb reads no force, so a light press is enough.
    pub trackpad: PressThresholds,
    /// How far left or right of the trackpad's centre line a press must land to count for that
    /// half, from 0 (the centre) to 1 (the edge). A press on the centre line waits for the thumb to
    /// move off it.
    ///
    /// [`PressRules::trackpad_half_margin`](jc3vr_input::frame::PressRules::trackpad_half_margin).
    pub trackpad_half_margin: f32,
}

impl Data for ViewTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let turn = &self.turn;
        positive("turn.mouse_turn_scale", turn.mouse_turn_scale, 100.0)?;
        range("turn.max_body_lead_deg", turn.max_body_lead_deg, 1.0, 179.0)?;
        positive("turn.swim_turn_scale", turn.swim_turn_scale, 10.0)?;

        let follow = &self.follow;
        positive("follow.step_interval_s", follow.step_interval_s, 10.0)?;
        positive("follow.step_rad", follow.step_rad, std::f32::consts::PI)?;
        positive(
            "follow.step_settled_rad",
            follow.step_settled_rad,
            follow.step_rad,
        )?;
        positive(
            "follow.step_facing_settled_rad",
            follow.step_facing_settled_rad,
            follow.step_rad,
        )?;
        range("follow.tipped_hold_deg", follow.tipped_hold_deg, 1.0, 179.0)?;
        range(
            "follow.tipped_release_deg",
            follow.tipped_release_deg,
            0.0,
            follow.tipped_hold_deg,
        )?;
        positive("follow.mount_hold_s", follow.mount_hold_s, 10.0)?;
        positive(
            "follow.mount_hold_release_rad",
            follow.mount_hold_release_rad,
            std::f32::consts::PI,
        )?;
        positive(
            "follow.large_turn_log_deg",
            follow.large_turn_log_deg,
            180.0,
        )?;
        positive("follow.recovery_turn_deg", follow.recovery_turn_deg, 90.0)?;
        positive("follow.recovery_still_s", follow.recovery_still_s, 5.0)?;
        range(
            "follow.recovery_max_s",
            follow.recovery_max_s,
            follow.recovery_still_s,
            10.0,
        )?;
        positive("follow.swing_log_deg", follow.swing_log_deg, 360.0)?;
        positive("follow.swing_log_window_s", follow.swing_log_window_s, 5.0)?;
        positive("follow.roll_log_deg", follow.roll_log_deg, 180.0)?;
        range(
            "follow.roll_log_release_deg",
            follow.roll_log_release_deg,
            0.0,
            follow.roll_log_deg,
        )?;

        let look = &self.flatscreen_look;
        positive(
            "flatscreen_look.mouse_sensitivity",
            look.mouse_sensitivity,
            100.0,
        )?;
        range(
            "flatscreen_look.latch_threshold_deg",
            look.latch_threshold_deg,
            0.0,
            180.0,
        )?;
        range(
            "flatscreen_look.latch_disengage_threshold_deg",
            look.latch_disengage_threshold_deg,
            0.0,
            look.latch_threshold_deg,
        )?;
        range(
            "flatscreen_look.free_look_yaw_limit_deg",
            look.free_look_yaw_limit_deg,
            0.0,
            180.0,
        )?;
        range(
            "flatscreen_look.free_look_pitch_limit_deg",
            look.free_look_pitch_limit_deg,
            0.0,
            89.0,
        )?;

        let animation = &self.head_animation;
        positive(
            "head_animation.time_constant_s",
            animation.time_constant_s,
            10.0,
        )?;
        positive("head_animation.max_step_s", animation.max_step_s, 10.0)?;
        millis(
            "anchors.max_tracking_age_ms",
            self.anchors.max_tracking_age_ms,
        )?;
        positive(
            "anchors.max_root_step_m",
            self.anchors.max_root_step_m,
            1000.0,
        )?;

        let camera = &self.camera;
        positive("camera.flatscreen_ipd_m", camera.flatscreen_ipd_m, 0.2)?;
        range("camera.context_fov_deg", camera.context_fov_deg, 1.0, 179.0)?;
        range("camera.lod_fov_deg", camera.lod_fov_deg, 1.0, 179.0)?;

        nonnegative("frame.cull_fov_padding", self.frame.cull_fov_padding, 4.0)?;

        let recenter = &self.recenter;
        millis(
            "recenter.seat_yaw_bank_window_ms",
            recenter.seat_yaw_bank_window_ms,
        )?;
        nonnegative(
            "recenter.seat_yaw_min_rad",
            recenter.seat_yaw_min_rad,
            std::f32::consts::PI,
        )?;
        positive("recenter.seat_yaw_blend_s", recenter.seat_yaw_blend_s, 10.0)?;
        millis("recenter.anchor_settle_ms", recenter.anchor_settle_ms)?;
        positive("recenter.anchor_settle_m", recenter.anchor_settle_m, 1.0)?;
        positive(
            "recenter.anchor_sample_gap_ms",
            recenter.anchor_sample_gap_ms as f32,
            600_000.0,
        )?;

        millis("stage.floor_watch_ms", self.stage.floor_watch_ms)?;
        positive("stage.max_head_step_m", self.stage.max_head_step_m, 1.0)?;
        positive(
            "runtime.retry_interval_s",
            self.runtime.retry_interval_s as f32,
            600.0,
        )?;

        millis(
            "runtime.diagnostic_max_age_ms",
            self.runtime.diagnostic_max_age_ms,
        )?;
        range(
            "runtime.resize_service_timeout_frames",
            self.runtime.resize_service_timeout_frames as f32,
            1.0,
            36_000.0,
        )?;

        millis("pointer.panel_max_age_ms", self.pointer.panel_max_age_ms)
    }
}

/// What each haptic cue feels like: the basic pulses, how they mix, and which pulse each event in
/// the game plays.
///
/// The haptics' tuning, as the file holds it: [`HapticsTuning`], to which it derefs.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct HapticsFile(pub HapticsTuning);

impl Deref for HapticsFile {
    type Target = HapticsTuning;

    fn deref(&self) -> &HapticsTuning {
        &self.0
    }
}

impl Data for HapticsFile {
    fn validate(&self) -> Result<(), Invalid> {
        let tuning = &self.0;
        for primitive in Primitive::ALL {
            let shape = tuning.shape(primitive);
            let name = |field: &str| format!("vocabulary.{}.{field}", primitive.label());
            nonnegative(&name("soft"), shape.soft, 1.0)?;
            range(&name("full"), shape.full, shape.soft, 1.0)?;
            positive(&name("duration_s"), shape.duration_s, 10.0)?;
            nonnegative(&name("frequency_hz"), shape.frequency_hz, 1000.0)?;
            if primitive.is_sustained() && shape.soft != 0.0 {
                return Err(Invalid(format!(
                    "{} must be zero for a sustained primitive, so that a level of zero is still",
                    name("soft")
                )));
            }
        }

        let mix = &tuning.mix;
        nonnegative("mix.sustain_ceiling", mix.sustain_ceiling, 1.0)?;
        range(
            "mix.sustain_knee",
            mix.sustain_knee,
            0.0,
            mix.sustain_ceiling,
        )?;
        nonnegative("mix.knee", mix.knee, 1.0)?;
        nonnegative("mix.stack_share", mix.stack_share, 1.0)?;
        nonnegative("mix.duck_share", mix.duck_share, 1.0)?;
        positive("mix.refresh_s", mix.refresh_s, 1.0)?;
        positive("long_factor", tuning.long_factor, 10.0)?;

        for event in Event::ALL {
            let cue = tuning.events.get(event);
            let name = format!("events.{}", file_key(&event));
            nonnegative(&format!("{name}.strength"), cue.strength, 1.0)?;
            if cue.primitive.is_sustained() {
                return Err(Invalid(format!(
                    "{name}.primitive must be a one-off primitive, got {}",
                    cue.primitive.label()
                )));
            }
        }
        for source in Sustain::ALL {
            let cue = tuning.sustains.get(source);
            let name = format!("sustains.{}", file_key(&source));
            nonnegative(&format!("{name}.strength"), cue.strength, 1.0)?;
            if !cue.primitive.is_sustained() {
                return Err(Invalid(format!(
                    "{name}.primitive must be a sustained primitive, got {}",
                    cue.primitive.label()
                )));
            }
        }
        Ok(())
    }
}

/// Checks a duration in milliseconds against the longest any of the file's waits can usefully be:
/// ten minutes.
fn millis(name: &str, value: u64) -> Result<(), Invalid> {
    positive(name, value as f32, 600_000.0)
}

/// Checks a press's thresholds: both in `0..=1`, the release at or below the press, so a value
/// resting near one does not chatter.
fn thresholds(name: &str, thresholds: PressThresholds) -> Result<(), Invalid> {
    range(&format!("{name}.press"), thresholds.press, 0.0, 1.0)?;
    range(
        &format!("{name}.release"),
        thresholds.release,
        0.0,
        thresholds.press,
    )
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(VIEW.get().validate(), Ok(()));
    }

    #[test]
    fn the_shipped_split_files_load_and_validate() {
        assert_eq!(RECORDER_TUNING.get().validate(), Ok(()));
        assert_eq!(DISPLAY.get().validate(), Ok(()));
        assert_eq!(PRESS.get().validate(), Ok(()));
    }

    #[test]
    fn the_shipped_haptics_file_loads_and_validates() {
        assert_eq!(HAPTICS.get().validate(), Ok(()));
    }
}
