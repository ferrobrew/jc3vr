//! The body crate's shared tuning: the [`Millis`] form its files write a wall-clock duration in, and
//! the freshness windows ([`FRESHNESS`]), which say how long each publication the body's subsystems
//! read from one another stays current. The windows are gathered in one file, rather than beside
//! each subsystem's other tuning, so that every staleness rule the crate applies is listed in one
//! place.

use std::time::Duration;

use jc3vr_core::{
    config::{Invalid, positive, range},
    published::Window,
    tuning::Tuning,
};
use serde::Deserialize;

jc3vr_core::tuning_file! {
    /// The body's freshness windows.
    pub static FRESHNESS: FreshnessTuning = "body/freshness.toml";
}

/// A wall-clock duration in whole milliseconds, as the tuning files write one.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Millis(pub u64);

impl Millis {
    pub const fn duration(self) -> Duration {
        Duration::from_millis(self.0)
    }

    /// The duration as a freshness window on the wall clock.
    pub const fn window(self) -> Window {
        Window::from_millis(self.0)
    }

    /// Check that the duration is above zero and at most `max_ms`.
    pub fn validate(self, name: &str, max_ms: u64) -> Result<(), Invalid> {
        if self.0 == 0 || self.0 > max_ms {
            return Err(Invalid(format!(
                "{name} must be in [1, {max_ms}] milliseconds, got {}",
                self.0
            )));
        }
        Ok(())
    }
}

/// How long each piece of information the body's parts pass to one another stays current before
/// it counts as out of date. Durations are in milliseconds, or seconds where the key ends in `_s`.
///
/// The freshness file's root: how long each publication stays current for its readers, by the
/// subsystem that reads it. Mostly a safety net: a value that has gone stale means its producer
/// stopped running (a pause, a cutscene, a load), and the reader falls back.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FreshnessTuning {
    pub aim: AimFreshness,
    pub body: BodyFreshness,
    pub rig: RigFreshness,
    pub hands: HandsFreshness,
    pub fingers: FingersFreshness,
    pub held: HeldFreshness,
    pub locomotion: LocomotionFreshness,
    pub roomscale: RoomscaleFreshness,
    pub overlay: OverlayFreshness,
    pub facts: FactsFreshness,
    pub hooks: HooksFreshness,
    pub physics: PhysicsFreshness,
}

impl Tuning for FreshnessTuning {
    fn validate(&self) -> Result<(), Invalid> {
        const MAX_MS: u64 = 10_000;
        let windows = [
            ("aim.gun_ms", self.aim.gun_ms),
            ("aim.grapple_weapons_ms", self.aim.grapple_weapons_ms),
            ("aim.sight_request_ms", self.aim.sight_request_ms),
            ("body.mirror_ms", self.body.mirror_ms),
            ("body.ik_support_kept_ms", self.body.ik_support_kept_ms),
            ("body.ik_probe_answer_ms", self.body.ik_probe_answer_ms),
            ("body.ik_brace_answer_ms", self.body.ik_brace_answer_ms),
            (
                "body.procedural_climb_task_ms",
                self.body.procedural_climb_task_ms,
            ),
            ("body.wings_gap_ms", self.body.wings_gap_ms),
            ("rig.snap_wait_ms", self.rig.snap_wait_ms),
            ("hands.grab_markers_ms", self.hands.grab_markers_ms),
            ("overlay.sim_ms", self.overlay.sim_ms),
            ("overlay.frame_ms", self.overlay.frame_ms),
            ("body.unarmed_ms", self.body.unarmed_ms),
            ("body.estimator_eyes_ms", self.body.estimator_eyes_ms),
            ("body.estimate_ms", self.body.estimate_ms),
            ("body.ik_support_ms", self.body.ik_support_ms),
            ("body.ik_fk_ms", self.body.ik_fk_ms),
            ("body.gate_ms", self.body.gate_ms),
            ("body.procedural_local_ms", self.body.procedural_local_ms),
            (
                "body.firm_ragdoll_source_ms",
                self.body.firm_ragdoll_source_ms,
            ),
            ("rig.grounded_ms", self.rig.grounded_ms),
            ("rig.skeleton_ms", self.rig.skeleton_ms),
            ("rig.probe_ms", self.rig.probe_ms),
            ("rig.root_trace_ms", self.rig.root_trace_ms),
            ("rig.root_frame_gap_ms", self.rig.root_frame_gap_ms),
            ("hands.anchor_ms", self.hands.anchor_ms),
            ("hands.hang_gap_ms", self.hands.hang_gap_ms),
            ("hands.measured_arms_ms", self.hands.measured_arms_ms),
            ("hands.presentation_ms", self.hands.presentation_ms),
            ("hands.grab_status_ms", self.hands.grab_status_ms),
            ("held.guns_ms", self.held.guns_ms),
            (
                "locomotion.movement_task_ms",
                self.locomotion.movement_task_ms,
            ),
            ("locomotion.strokes_ms", self.locomotion.strokes_ms),
            ("roomscale.frame_gap_ms", self.roomscale.frame_gap_ms),
            ("facts.driving_ms", self.facts.driving_ms),
            ("hooks.layer_mask_ms", self.hooks.layer_mask_ms),
            (
                "hooks.body_ik_animation_gap_ms",
                self.hooks.body_ik_animation_gap_ms,
            ),
            (
                "hooks.parachute_align_gap_ms",
                self.hooks.parachute_align_gap_ms,
            ),
        ];
        for (name, window) in windows {
            window.validate(name, MAX_MS)?;
        }
        let f = &self.fingers;
        positive("fingers.grip_min_s", f.grip_min_s, 1.0)?;
        range("fingers.grip_max_s", f.grip_max_s, f.grip_min_s, 1.0)?;
        positive("fingers.grip_ticks", f.grip_ticks, 100.0)?;
        positive(
            "hands.elbow_smoothing_gap_s",
            self.hands.elbow_smoothing_gap_s,
            10.0,
        )?;
        positive(
            "locomotion.movement_task_grace_s",
            self.locomotion.movement_task_grace_s,
            10.0,
        )?;
        positive(
            "locomotion.strokes_max_tick_s",
            self.locomotion.strokes_max_tick_s,
            10.0,
        )?;
        if !(1..=1_000).contains(&self.physics.stale_steps) {
            return Err(Invalid(format!(
                "physics.stale_steps must be in [1, 1000], got {}",
                self.physics.stale_steps
            )));
        }
        Ok(())
    }
}

/// How long the aim's information stays current.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AimFreshness {
    /// How long a gun's aim stays current.
    ///
    /// How long the gun aim's snapshot stands for the player. The aim update runs every simulation
    /// tick while the player exists, so an older one belongs to a paused or departed player.
    pub(crate) gun_ms: Millis,
    /// How long the grapple's aim at a weapon lying in the world stays current.
    pub(crate) grapple_weapons_ms: Millis,
    /// How long a request from the sight tuning tool waits for the aim before it is dropped.
    pub(crate) sight_request_ms: Millis,
}

/// How long the body's information stays current: the unarmed pose, the body estimate, the legs,
/// the posed body, and the physics body during swings.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyFreshness {
    /// How long the decision that Rico is unarmed holds.
    ///
    /// It holds for the modifier pass, which runs earlier in the next tick.
    pub(crate) unarmed_ms: Millis,
    /// How long after the last frame the eye position stands for the body estimate.
    pub(crate) estimator_eyes_ms: Millis,
    /// How long a body estimate stays current.
    pub(crate) estimate_ms: Millis,
    /// How long what the feet know about the ground they stand on stays current.
    ///
    /// A support snapshot older than this no longer stands for its support: the body has gone, or
    /// the probes' update has stopped running.
    pub(crate) ik_support_ms: Millis,
    /// How long the legs' pose from the body estimate stays current: a few rendered frames.
    ///
    /// The IK body's published FK pose.
    pub(crate) ik_fk_ms: Millis,
    /// How long the decision whether the arms, torso, and legs follow the player stays current: a
    /// few game updates.
    ///
    /// How long after the procedural body's solve gate last ran its status, and the IK body's
    /// status written in the same gate, still stand.
    pub(crate) gate_ms: Millis,
    /// How long the posed body's local model stays current: a few game updates.
    ///
    /// How long the published local model counts as the player's after it was last refreshed.
    pub(crate) procedural_local_ms: Millis,
    /// How long the decision to hand the legs to the physics during a swing stays current: a few
    /// game updates.
    ///
    /// The published firm ragdoll source.
    pub(crate) firm_ragdoll_source_ms: Millis,
    /// How long the body mirror keeps drawing without a fresh pose: a few game updates, so a pause
    /// clears the mirror.
    pub(crate) mirror_ms: Millis,
    /// How long the ground under a foot stays tracked after the legs last asked about it.
    pub(crate) ik_support_kept_ms: Millis,
    /// How long a check of the ground height under a foot stays current.
    pub(crate) ik_probe_answer_ms: Millis,
    /// How long a climbing foot's search for a surface to brace on stays current: a few game
    /// updates, so a brace taken from it is near where the leg is.
    pub(crate) ik_brace_answer_ms: Millis,
    /// How long after the game's climb last ran it still counts as running: a game update or two.
    pub(crate) procedural_climb_task_ms: Millis,
    /// A gap in the wingsuit arms' readings longer than this starts their smoothing over: a few game
    /// updates.
    pub(crate) wings_gap_ms: Millis,
}

/// How long the body rig's information stays current.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigFreshness {
    /// How long the standing body's latest frame stays current.
    ///
    /// The grounded rig's published frame.
    pub(crate) grounded_ms: Millis,
    /// How old the character's pose may be and still place the holsters.
    pub(crate) skeleton_ms: Millis,
    /// How long a check of the head against walls and the ground stays current.
    ///
    /// The probe runs every simulation tick in
    /// gameplay under the headset, so a stale result means the probe has stopped, and its fade must
    /// clear.
    pub(crate) probe_ms: Millis,
    /// How old the body's latest position may be for the tracking recorder to record it.
    ///
    /// The latest tick's root trace.
    pub(crate) root_trace_ms: Millis,
    /// A gap between rendered frames longer than this means the headset stopped rendering.
    ///
    /// The root's frame half measurement then stops holding for the simulation half.
    pub(crate) root_frame_gap_ms: Millis,
    /// How long a recenter's snap waits for Rico to be grounded before it expires.
    pub(crate) snap_wait_ms: Millis,
}

/// How long the hands' information stays current: the attach point, the measured arms, the posed
/// hands, and the grab readout.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandsFreshness {
    /// How long the hands' attach point stays current.
    ///
    /// The input tick's attach point.
    pub(crate) anchor_ms: Millis,
    /// A gap in hanging longer than this starts a new hang.
    ///
    /// A gap in the hang task's ticks.
    pub(crate) hang_gap_ms: Millis,
    /// How long the measured arm lengths stay current after the last measurement.
    pub(crate) measured_arms_ms: Millis,
    /// How old the hands' latest pose may be and still be drawn: a few game updates. Past it the
    /// body is left as the game draws it.
    ///
    /// How old the latest tick may be for the presentation layer to pose from it. Past it the pose
    /// pass has stopped running for the player (a cutscene, a load).
    pub(crate) presentation_ms: Millis,
    /// How long the grab readout counts as live after the hands last updated.
    ///
    /// Counted from the last input tick.
    pub(crate) grab_status_ms: Millis,
    /// How long a grab marker stays drawn without being refreshed.
    ///
    /// They are submitted at the input tick's rate, so they live a little past one tick.
    pub(crate) grab_markers_ms: Millis,
    /// The longest pause the elbows' smoothing carries across, seconds; past it the smoothing
    /// starts over.
    ///
    /// The longest step the elbow pole's smoothing carries its direction across; past it (the
    /// layer was idle, a hitch) the smoothing starts again from the rule's pole.
    pub(crate) elbow_smoothing_gap_s: f32,
}

/// How long a hand's fingers stay curled around something after it was last held, so a hand let
/// go opens at once.
///
/// The finger curls' grip declarations: a declaration lasts a few of the curls' ticks, so that a
/// source ticking at another rate (the input tick, once a frame) is not lost between two of them,
/// and short enough that a hand let go opens at once.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FingersFreshness {
    /// The shortest a grip lasts, seconds.
    pub(crate) grip_min_s: f32,
    /// The longest a grip lasts, seconds.
    ///
    /// Also how long a declaration counts for the readouts, which do not know the curls' tick
    /// interval.
    pub(crate) grip_max_s: f32,
    /// How many of the fingers' updates a grip lasts, within the shortest and longest.
    pub(crate) grip_ticks: f32,
}

/// How long the information about held items stays current.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldFreshness {
    /// How long the physics' results for a held gun stay current between physics steps.
    ///
    /// For a reader between the steps. A publication's staleness counts steps instead
    /// ([`PhysicsFreshness::stale_steps`]), so a hitch of the whole simulation tick never drops a
    /// held gun.
    pub(crate) guns_ms: Millis,
}

/// How long the information about moving around stays current.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocomotionFreshness {
    /// Runs of the game's walking further apart than this count as separate walks.
    ///
    /// Ticks of the movement task further apart than this are separate runs of it.
    pub(crate) movement_task_ms: Millis,
    /// How long the arm-swing strokes may go without an update before they forget the hands'
    /// motion.
    pub(crate) strokes_ms: Millis,
    /// How long after the game's walking last ran it still counts as moving Rico, seconds.
    ///
    /// The movement task runs every simulation tick on foot, so this covers a few ticks' jitter without letting an
    /// unclassified animation carry the body far from the view first.
    pub(crate) movement_task_grace_s: f32,
    /// The longest update that can contain an arm-swing stroke, seconds. Longer gaps forget the
    /// hands' motion.
    pub(crate) strokes_max_tick_s: f32,
}

/// How long the information about walking around the room stays current.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomscaleFreshness {
    /// A gap between rendered frames longer than this means the headset stopped rendering, and the
    /// fade resets.
    ///
    /// The frame half's values also stop holding for the simulation half.
    pub(crate) frame_gap_ms: Millis,
}

/// How long the in-world overlay's drawings last without being refreshed.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayFreshness {
    /// How long drawings refreshed at the game's update rate last: a few game updates.
    ///
    /// The time to live of the simulation-rate producers' slots.
    pub(crate) sim_ms: Millis,
    /// How long drawings refreshed once a rendered frame last.
    ///
    /// The time to live of the frame-rate producers' slots.
    pub frame_ms: Millis,
}

/// How long the shared facts about Rico stay current.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FactsFreshness {
    /// How long the view's target while driving stays current; past it the view eases back.
    ///
    /// An older one is ignored: the input tick stopped publishing.
    pub(crate) driving_ms: Millis,
}

/// How long the information read inside the game's own updates stays current.
///
/// The detours' windows.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HooksFreshness {
    /// How long the choice of which animation layers apply holds.
    ///
    /// The layer mask publication; the pose-finalization pass republishes it every tick.
    pub(crate) layer_mask_ms: Millis,
    /// A gap in the upper body's updates longer than this restarts its smoothing.
    ///
    /// A gap between the body IK animation's ticks restarts its filter.
    pub(crate) body_ik_animation_gap_ms: Millis,
    /// A gap in the parachute's turn alignment longer than this starts a new one.
    ///
    /// A gap between the parachute's yaw alignment calls.
    pub(crate) parachute_align_gap_ms: Millis,
}

/// How long the information about physics steps stays current.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsFreshness {
    /// How many physics steps the hands' physics information stays current.
    ///
    /// How many physics steps a publication stays current for the step and for what decides whether
    /// a hand acts. Counted in steps rather than wall-clock time, so a hitch that holds up the whole
    /// simulation tick (a frame of a few hundred milliseconds) ages nothing, and a live hold is not
    /// torn down; only steps that run without a new publication do.
    pub(crate) stale_steps: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(FRESHNESS.get().validate(), Ok(()));
    }
}
