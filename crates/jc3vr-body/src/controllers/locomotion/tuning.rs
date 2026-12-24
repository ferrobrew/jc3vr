//! The locomotion's tuning, read from the shipped `data/locomotion/movement.toml` ([`LOCOMOTION`]): the
//! stick's integrator and its stillness thresholds, the act filter's watchdog, the stable view
//! anchor, its height smoothing, the held view's head follow, pitch ride, and swing and tilt with
//! the canopy, when a thrown body has come to rest and how the view leaves the boost wingsuit's
//! recovery, the near-field hide, the blackout of an eye inside the body, and the arm strokes.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

use crate::{
    controllers::locomotion::{accel::Rates, strokes::model::StrokeTuning},
    tuning::Millis,
};

jc3vr_core::data_file! {
    /// The locomotion's tuning file.
    pub static LOCOMOTION: LocomotionTuning = "locomotion/movement.toml";
}

/// How Rico moves on foot and swims under the player's control, and how the view stays steady
/// while he does. Shares and stick lengths run from 0 to 1.
///
/// The locomotion tuning file's root. Units follow the key's suffix: metres (`_m`), seconds
/// (`_s`), whole milliseconds (`_ms`), metres per second (`_mps`) and per second squared
/// (`_mps2`), and degrees (`_deg`).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocomotionTuning {
    pub stick: StickTuning,
    pub acts: ActsTuning,
    pub anchor: AnchorTuning,
    pub height: HeightTuning,
    pub follow: FollowTuning,
    pub(crate) ride: RideTuning,
    pub(crate) rest: RestTuning,
    pub(crate) suit_recovery: SuitRecoveryTuning,
    pub(crate) canopy_swing: CanopySwingTuning,
    pub(crate) canopy_tilt: CanopyTiltTuning,
    pub near_field: NearFieldTuning,
    pub(crate) eye_in_body: EyeInBodyTuning,
    pub strokes: StrokeTuning,
    pub(crate) speed_log: SpeedLogTuning,
}

impl Data for LocomotionTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let s = &self.stick;
        positive(
            "stick.rates.accelerate_mps2",
            s.rates.accelerate_mps2,
            100.0,
        )?;
        positive(
            "stick.rates.decelerate_mps2",
            s.rates.decelerate_mps2,
            100.0,
        )?;
        range("stick.direction_min", s.direction_min, 0.0, 1.0)?;
        range("stick.still_stick", s.still_stick, 0.0, 1.0)?;
        nonnegative("stick.still_speed_mps", s.still_speed_mps, 5.0)?;
        range("stick.min_forward", s.min_forward, 0.0, 1.0)?;

        let a = &self.acts;
        positive("acts.watchdog_s", a.watchdog_s, 60.0)?;
        positive("acts.release_s", a.release_s, 60.0)?;
        a.burst_gap_ms.validate("acts.burst_gap_ms", 10_000)?;

        let a = &self.anchor;
        nonnegative("anchor.face_clearance_m", a.face_clearance_m, 0.5)?;
        positive("anchor.capture_s", a.capture_s, 60.0)?;
        nonnegative("anchor.blend_s", a.blend_s, 10.0)?;
        nonnegative("anchor.jump_grace_s", a.jump_grace_s, 10.0)?;
        positive("anchor.ground_reel_m", a.ground_reel_m, 100.0)?;
        nonnegative("anchor.lock_release_hold_s", a.lock_release_hold_s, 2.0)?;
        nonnegative("anchor.opening_release_s", a.opening_release_s, 10.0)?;
        nonnegative("anchor.climb_release_s", a.climb_release_s, 10.0)?;

        let h = &self.height;
        positive("height.release_s", h.release_s, 10.0)?;
        nonnegative("height.smoothing_s", h.smoothing_s, 10.0)?;
        nonnegative("height.max_lag_m", h.max_lag_m, 5.0)?;
        range("height.snap_m", h.snap_m, h.max_lag_m, 10.0)?;

        let f = &self.follow;
        nonnegative("follow.smoothing_s", f.smoothing_s, 10.0)?;
        positive("follow.max_speed_mps", f.max_speed_mps, 100.0)?;
        nonnegative("follow.return_smoothing_s", f.return_smoothing_s, 10.0)?;
        positive("follow.escape_m", f.escape_m, 10.0)?;
        positive("follow.escape_drop_m", f.escape_drop_m, 10.0)?;
        nonnegative("follow.escape_s", f.escape_s, 10.0)?;
        range("follow.escape_return_m", f.escape_return_m, 0.0, f.escape_m)?;
        positive("follow.seed_drop_m", f.seed_drop_m, 10.0)?;
        positive("follow.root_jump_m", f.root_jump_m, 10.0)?;
        nonnegative("follow.tumble_smoothing_s", f.tumble_smoothing_s, 10.0)?;
        positive("follow.tumble_max_speed_mps", f.tumble_max_speed_mps, 100.0)?;

        let r = &self.ride;
        range("ride.tumble_share", r.tumble_share, 0.0, 1.0)?;
        range("ride.lean_back_share", r.lean_back_share, 0.0, 1.0)?;
        range("ride.lean_forward_share", r.lean_forward_share, 0.0, 1.0)?;
        nonnegative("ride.smoothing_s", r.smoothing_s, 10.0)?;
        positive("ride.max_rate_deg_s", r.max_rate_deg_s, 3600.0)?;
        range("ride.lying_share", r.lying_share, 0.0, 1.0)?;
        nonnegative("ride.lying_ease_s", r.lying_ease_s, 10.0)?;
        range("ride.turn_over_deg", r.turn_over_deg, 0.0, 180.0)?;

        let r = &self.rest;
        positive("rest.speed_mps", r.speed_mps, 100.0)?;
        range("rest.release_mps", r.release_mps, r.speed_mps, 100.0)?;
        nonnegative("rest.settle_s", r.settle_s, 10.0)?;
        nonnegative("rest.release_s", r.release_s, 10.0)?;
        positive("rest.fall_mps2", r.fall_mps2, 100.0)?;

        let s = &self.suit_recovery;
        nonnegative("suit_recovery.tumble_s", s.tumble_s, 10.0)?;
        nonnegative("suit_recovery.settle_s", s.settle_s, 10.0)?;

        let c = &self.canopy_swing;
        range("canopy_swing.share", c.share, 0.0, 1.0)?;
        nonnegative("canopy_swing.ease_s", c.ease_s, 10.0)?;

        let t = &self.canopy_tilt;
        range("canopy_tilt.share", t.share, 0.0, 1.0)?;
        nonnegative("canopy_tilt.ease_s", t.ease_s, 10.0)?;

        let n = &self.near_field;
        positive("near_field.hide_m", n.hide_m, 1.0)?;
        range("near_field.release_m", n.release_m, n.hide_m, 5.0)?;
        positive("near_field.diagnostic_m", n.diagnostic_m, n.hide_m)?;
        positive("near_field.repeat_s", n.repeat_s, 60.0)?;

        let e = &self.eye_in_body;
        positive("eye_in_body.enter_depth_m", e.enter_depth_m, 0.5)?;
        range(
            "eye_in_body.release_depth_m",
            e.release_depth_m,
            -0.5,
            e.enter_depth_m,
        )?;
        nonnegative("eye_in_body.dwell_s", e.dwell_s, 10.0)?;
        positive("eye_in_body.collar_radius_m", e.collar_radius_m, 0.5)?;
        positive("eye_in_body.clavicle_radius_m", e.clavicle_radius_m, 0.5)?;
        positive("eye_in_body.pelvis_radius_m", e.pelvis_radius_m, 0.5)?;
        nonnegative("eye_in_body.clear_s", e.clear_s, 60.0)?;
        positive("eye_in_body.stale_s", e.stale_s, 10.0)?;

        let l = &self.speed_log;
        range("speed_log.min_stick", l.min_stick, 0.0, 1.0)?;
        l.settle_ms.validate("speed_log.settle_ms", 60_000)?;
        l.measure_ms.validate("speed_log.measure_ms", 60_000)?;

        self.strokes.validate()
    }
}

/// How walking and running with the stick speeds up and slows down, and how small a stick push
/// or a speed counts as standing still.
///
/// The stick locomotion's integrator and what counts as still.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickTuning {
    /// How quickly Rico speeds up and slows down on foot. Slowing down is quicker than speeding
    /// up, so stopping is crisp.
    pub rates: Rates,
    /// How far the stick must be pushed, from 0 to 1, before it has a direction.
    pub(crate) direction_min: f32,
    /// How far the move stick must be pushed, from 0 to 1, to count as pushed at all rather than
    /// standing still.
    ///
    /// It also decides whether the player's own stick counts under a committed step.
    pub(crate) still_stick: f32,
    /// The speed below which Rico counts as standing still.
    ///
    /// Below this the task's and the stick's velocities are no motion.
    pub(crate) still_speed_mps: f32,
    /// How far from straight up or down the player must look, from 0 to 1, for the stick to move
    /// relative to where they look. Looking further up or down moves relative to Rico's facing.
    ///
    /// The shortest horizontal head forward that still has a heading.
    pub(crate) min_forward: f32,
}

/// How the game's own walking and running speeds are measured for the log, a diagnostic.
///
/// The log of the game's on-foot speeds ([`crate::controllers::locomotion::speeds`]): each target
/// speed the input tasks ask for is measured once against the animation's root speed.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpeedLogTuning {
    /// How far the stick must be held, from 0 to 1, for a speed to be measured.
    pub(crate) min_stick: f32,
    /// How long a steady stick hold settles before its speed is measured, so the start of a walk
    /// or run is left out.
    ///
    /// The start clip's ramp is not the speed.
    pub(crate) settle_ms: Millis,
    /// How long the speed is then measured for.
    pub(crate) measure_ms: Millis,
}

/// When the filter that keeps the game's turning animations off Rico gives way, in case it has
/// left the animation waiting.
///
/// The act filter's watchdog ([`crate::controllers::locomotion::acts::Watchdog`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActsTuning {
    /// How long the filter may keep blocking animations without a break before it is taken to be
    /// stalling the animation, seconds.
    ///
    /// After this the watchdog decides the animation state machine is waiting on an act the filter
    /// keeps from it.
    pub(crate) watchdog_s: f32,
    /// How long the filter then lets every animation through, seconds.
    pub release_s: f32,
    /// Blocked animations closer together than this count as one burst.
    pub(crate) burst_gap_ms: Millis,
}

/// When the view hangs from Rico's steady standing head instead of his animated one, so walking,
/// crouching, and landing animations do not move it.
///
/// The stable view anchor ([`crate::controllers::locomotion::anchor`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorTuning {
    /// How far in front of the animated face the eyes are held while an animation poses the body,
    /// metres, so the view never ends up inside Rico's own chest or shoulder.
    ///
    /// A few centimetres past the skull's front, so a chest or a shoulder the pose folds toward the
    /// face stays beyond the near plane.
    pub(crate) face_clearance_m: f32,
    /// How long Rico must have stood still for his neutral head to be measured, seconds.
    pub(crate) capture_s: f32,
    /// How long the view takes to hand over between the animated head and the steady one, seconds.
    ///
    /// The steady head is the one over the root.
    pub blend_s: f32,
    /// How long after leaving the ground the view stays steady, seconds. A jump keeps the view
    /// steady, while a longer fall hands it back to the animation.
    ///
    /// The procedural body's hand-over table reads a jump by the same grace.
    pub(crate) jump_grace_s: f32,
    /// How far over the ground Rico may be for a grapple reel-in to keep the torso procedural and
    /// the view on the root, metres.
    ///
    /// A reel along the ground keeps the player's own level view over the root, the neck craning to
    /// it, rather than riding the clip's low, forward-pitched head.
    pub(crate) ground_reel_m: f32,
    /// How long after the grapple line's lock lets go the view keeps the lock's hold over the root,
    /// seconds.
    ///
    /// The release passes through the reel's traversal for a few ticks before the fall, and the
    /// view would start toward the reel's low, animated head there and come back.
    pub(crate) lock_release_hold_s: f32,
    /// How long the wingsuit's attitude takes to come into the view after its opening, seconds.
    ///
    /// Through the opening the view is held upright on Rico's head; after it the view's frame
    /// turns from upright to the suit's pitch and bank over this time.
    pub(crate) opening_release_s: f32,
    /// How long the view takes to come upright over Rico once a hand has caught a hold off the
    /// grapple, seconds.
    ///
    /// The grapple holds him slumped or pitched forward, well below the steady view. His body is let
    /// down under the hands meanwhile (`climb.catch_settle_s` of the climb's tuning), and a faster
    /// change than it can follow would lift the view off them.
    pub(crate) climb_release_s: f32,
}

/// How the steady view smooths height changes, such as stairs, while Rico is on the ground.
///
/// The smoothing of the root's height under the stable anchor
/// ([`crate::controllers::locomotion::view::HeightFilter`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeightTuning {
    /// How long the height the smoothing held back takes to catch up once Rico leaves the ground,
    /// seconds.
    pub release_s: f32,
    /// How much the view's height is smoothed on the ground, seconds. It turns a staircase's steps
    /// into a ramp.
    ///
    /// The time constant of the smoothing of the root's height while grounded.
    pub smoothing_s: f32,
    /// The furthest the smoothed view height may trail Rico's, metres.
    pub max_lag_m: f32,
    /// A height change beyond this in one frame counts as a teleport or a drop and is taken at
    /// once, metres.
    pub snap_m: f32,
}

/// When the view follows Rico's animated head away from where he stands, as in a ragdoll, a
/// get-up, or a rolling landing, and how smoothly.
///
/// The held view's head follow and its escape
/// ([`crate::controllers::locomotion::view_follow`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FollowTuning {
    /// How much the followed head is smoothed, seconds, so a get-up's rise is followed and a
    /// ragdoll's flail is eased.
    pub smoothing_s: f32,
    /// The fastest the followed head moves about where Rico stands, so a ragdoll's first fall
    /// eases in rather than dropping the view.
    pub max_speed_mps: f32,
    /// How smoothly the view returns to the steady head once following ends, seconds.
    ///
    /// The smoothing of the difference left on the way back to the root.
    pub(crate) return_smoothing_s: f32,
    /// How far the animated head must stray sideways from the steady head before the view starts
    /// following it, metres. Keep it past a walk's lean and a crouch's forward reach.
    pub(crate) escape_m: f32,
    /// How far the animated head must drop below the steady head before the view starts following
    /// it, metres. Keep it below a landing's crouch and above a body lying down.
    ///
    /// It counts toward the escape as [`escape_m`](Self::escape_m) does horizontally.
    pub(crate) escape_drop_m: f32,
    /// How long the head must stay that far away for the view to follow it, seconds. Keep it longer
    /// than a landing's dip.
    pub(crate) escape_s: f32,
    /// How close the head must come back for the view to return to the steady head, metres.
    pub(crate) escape_return_m: f32,
    /// How far below the steady head the animated head must be at a handover for the view to start
    /// on it rather than blending straight to the root, metres.
    ///
    /// A body that comes up from a crouch, such as after a grapple reel, then rises with the view
    /// instead of the view cutting through it.
    pub(crate) seed_drop_m: f32,
    /// How far the followed head may move against Rico's root in one tick before the root is taken
    /// as re-placed under the body rather than the body moving, metres.
    ///
    /// The game moves a ragdoll's root under the tumbling body and at the get-up's pose match, a
    /// metre in one tick; past this, the view carries on at the root's last velocity and eases onto
    /// the head instead of jumping with the root.
    pub(crate) root_jump_m: f32,
    /// How much the followed head is smoothed while Rico is thrown about, seconds: a ragdoll, a
    /// death, or the boost wingsuit's recovery from a tumble. Short, so the throw and the tumble
    /// are felt and the eyes stay at his head.
    ///
    /// It takes the place of [`smoothing_s`](Self::smoothing_s) for the pitch ride's tumbling
    /// cases ([`crate::controllers::locomotion::ride::RideGroup::Tumble`]).
    pub(crate) tumble_smoothing_s: f32,
    /// The fastest the followed head moves about where Rico stands while he is thrown about.
    ///
    /// It takes the place of [`max_speed_mps`](Self::max_speed_mps) in the same cases.
    pub(crate) tumble_max_speed_mps: f32,
}

/// How the view turns with Rico's body where the game's animation or physics pitches it under the
/// view: a ragdoll, a death, a grapple reel's fall, and the wingsuit's and the canopy's openings.
/// The view's heading and roll stay as they are; only its pitch rides the body's.
///
/// The held view's pitch ride ([`crate::controllers::locomotion::ride`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RideTuning {
    /// How much of Rico's pitch the view takes while he is thrown about, from 0 to 1: a ragdoll, a
    /// death, or the start of the boost wingsuit's recovery from a tumble. At 1 the view turns with
    /// his body.
    ///
    /// Below 1 a body that turns right over brings the view back round once it is
    /// [`turn_over_deg`](Self::turn_over_deg) past upside down.
    pub(crate) tumble_share: f32,
    /// How much of a lean back the view takes where a clip leans Rico back from under it, from 0 to
    /// 1: a grapple reel's fall, and the wingsuit's and the canopy's openings.
    ///
    /// A lean back brings the legs and the chest up in front of a level view.
    pub(crate) lean_back_share: f32,
    /// How much of a lean forward the view takes there, from 0 to 1.
    ///
    /// A lean forward moves the body behind the eyes. The wingsuit's openings lay Rico prone, and
    /// at 0 the view keeps the player's own pitch through them.
    pub(crate) lean_forward_share: f32,
    /// How long the view's pitch takes to catch up with Rico's, seconds.
    pub(crate) smoothing_s: f32,
    /// The fastest the view's pitch turns with Rico's, degrees per second.
    pub(crate) max_rate_deg_s: f32,
    /// How much of Rico's pitch the view takes once his thrown body has come to rest, from 0 to 1,
    /// in place of the share while he is thrown about. A ragdoll, its get-up, and a death alike.
    ///
    /// At rest ([`RestTuning`]) he often lies face down with his head pushed into his shoulders,
    /// past prone, and a view turned with the whole pitch hangs upside down with the eyes in his
    /// collar.
    pub(crate) lying_share: f32,
    /// How long the share takes to ease from the share while he is thrown about to the share
    /// while he lies, and back, seconds.
    pub(crate) lying_ease_s: f32,
    /// How far past upside down Rico must turn, degrees, before a view that takes only part of his
    /// pitch comes round to his other side.
    ///
    /// A part of an angle has two values where the body is upside down, one from either side. The
    /// view keeps to the side it is on until the body is this far past
    /// ([`crate::controllers::locomotion::ride::BodyTurn`]), so a body that lies on its head and
    /// rocks does not swing it from one to the other.
    pub(crate) turn_over_deg: f32,
}

/// When Rico's thrown body counts as having come to rest, so that the view stops turning with all of
/// his pitch.
///
/// The body's own speed, whatever the ragdoll, get-up, or death state
/// ([`crate::controllers::locomotion::rest`]). The speeds and the times are the player's, not the
/// game's slowed ones.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RestTuning {
    /// The speed below which a thrown body may be at rest.
    ///
    /// A ragdoll seldom stops dead: on a slope it slides on at two to four metres a second, its
    /// attitude steady, until the game stands it up.
    pub(crate) speed_mps: f32,
    /// The speed above which a body at rest has been thrown again.
    pub(crate) release_mps: f32,
    /// How long the body must stay slow to be at rest, seconds.
    pub(crate) settle_s: f32,
    /// How long a body at rest must be fast to have been thrown again, seconds. Longer than one
    /// step of the game, so a single uneven step does not count.
    pub(crate) release_s: f32,
    /// How quickly a slow body may gain falling speed and still be at rest, metres per second each
    /// second. Keep it well below gravity's 9.8, so Rico is not at rest at the top of a throw.
    pub(crate) fall_mps2: f32,
}

/// How the view goes from Rico's tumble to the flight as the boost wingsuit recovers him from a
/// fall.
///
/// The recovery's hold on the view ([`crate::controllers::locomotion::suit_recovery`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SuitRecoveryTuning {
    /// How long the view turns over with Rico at the recovery's start, seconds.
    pub(crate) tumble_s: f32,
    /// How long the view then takes to come round to the flight's pitch and bank, seconds. Together
    /// with the tumble, keep it shorter than the recovery, about 1.4 seconds.
    ///
    /// The hold on Rico's followed head releases from the same moment, over
    /// [`AnchorTuning::opening_release_s`].
    pub(crate) settle_s: f32,
}

/// How the view swings with Rico under the canopy, as the game tilts his body about his feet.
///
/// The held head along the root's own up under the parachute
/// ([`crate::controllers::locomotion::swing`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CanopySwingTuning {
    /// How much of the canopy's swing the view takes, from 0 to 1. At 1 the eyes stay at Rico's
    /// swinging head; at 0 they stay straight above his feet while his body swings beneath them.
    ///
    /// The share of the turn from the world's up to the root's own up that the held head stands
    /// along. The view's frame takes the tilt by its own share ([`CanopyTiltTuning`]).
    pub(crate) share: f32,
    /// How long the swing takes to come in as the canopy opens and to go as it closes, seconds.
    ///
    /// It eases only while the view hangs from the head over the root: where the view follows
    /// Rico's head (an opening, a ragdoll) the swing changes at once, unseen.
    pub(crate) ease_s: f32,
}

/// How the view tilts with Rico under the canopy, banking and pitching as the game tilts his body.
///
/// The view's frame turned by the root's tilt under the parachute, with no change of heading
/// ([`crate::controllers::locomotion::swing::tilt_rotation`]). The player's own head turns on top.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CanopyTiltTuning {
    /// How much of the canopy's bank and pitch the view takes, from 0 to 1. At 1 the view leans
    /// with Rico's body; at 0 it stays level while his body swings beneath it.
    ///
    /// The share of the turn from the world's up to the root's own up that the view's frame takes.
    pub(crate) share: f32,
    /// How long the tilt takes to come into the view as the canopy opens and to leave it as the
    /// canopy closes, seconds.
    ///
    /// A held frame shows every change, so it eases wherever the view is held, and changes at once
    /// only where the view's frame is the root's own.
    pub(crate) ease_s: f32,
}

/// When the camera's eye comes inside Rico's body: the near-field hide of the torso in the colour
/// passes, and the diagnostic that records it.
///
/// The hide and the diagnostic ([`crate::controllers::locomotion::near_field`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NearFieldTuning {
    /// How close the camera's eye must come to a torso joint for the colour passes to collapse the
    /// near-field bones, metres.
    ///
    /// Collapsed bones are hidden from the colour passes; the shadow passes keep the full body.
    pub(crate) hide_m: f32,
    /// How far the eye must move back before the near-field bones are drawn again, metres.
    ///
    /// A little past [`hide_m`](Self::hide_m), so a head resting at the threshold does not flicker.
    pub(crate) release_m: f32,
    /// How close the camera's eye must come to a torso joint for the near-field diagnostic, metres.
    ///
    /// The diagnostic goes to the session log and the tracking recording; it sits below
    /// [`hide_m`](Self::hide_m), so the note precedes the hide.
    pub(crate) diagnostic_m: f32,
    /// How often the near-field diagnostic repeats while the eye stays inside the body, seconds.
    ///
    /// It also fires at once when the nearest joint, the hand-over case, or the rule state changes.
    pub(crate) repeat_s: f32,
}

/// When the view blacks out because the camera's eye is inside Rico's body.
///
/// The eye's depth inside the torso's capsules, the body scan's torso, and the comfort fade's
/// source for it ([`crate::controllers::locomotion::eye_in_body::Blackout`]). The chest's and the
/// abdomen's radii are the procedural body's torso keep-out (`data/body/procedural.toml`).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EyeInBodyTuning {
    /// How deep inside Rico's torso the eye must be for the view to black out, metres.
    ///
    /// A graze of the surface stays clear; the near-field hide takes the eye that only nears it.
    pub(crate) enter_depth_m: f32,
    /// How far the eye must come back out before the view clears, metres inside the torso.
    ///
    /// Below [`enter_depth_m`](Self::enter_depth_m), so an eye resting at the threshold does not
    /// flicker.
    pub(crate) release_depth_m: f32,
    /// How long the eye must stay that deep before the view blacks out, seconds.
    ///
    /// Short, so a graze does not flicker the view and a stay inside the body is dark at once. It
    /// takes two measures at least, so in slow motion it lasts as long as the game takes to make
    /// them.
    pub(crate) dwell_s: f32,
    /// How long the view stays clear after a blackout before it may go dark again, seconds.
    ///
    /// In a tumble the eye dips in and out of the torso several times a second, and a blackout for
    /// each dip would pulse.
    pub(crate) clear_s: f32,
    /// The collar's radius, from the sternum to the base of the neck, metres.
    pub(crate) collar_radius_m: f32,
    /// The clavicles' and the shoulders' radius, metres.
    pub(crate) clavicle_radius_m: f32,
    /// The pelvis's radius out to each hip joint, metres.
    pub(crate) pelvis_radius_m: f32,
    /// How long a measurement of the eye inside the body stays current for the fade, seconds at the
    /// game's full speed. Slow motion stretches it with the game.
    ///
    /// Past it the fade's source clears, so a measure that stops (a cutscene, a loading screen)
    /// never leaves the view dark. The measure is made once per simulation tick, and in a death's
    /// slow motion those come a third of a second apart.
    pub(crate) stale_s: f32,
}

impl StrokeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("strokes.speed_per_metre", self.speed_per_metre, 100.0)?;
        positive("strokes.decay_s", self.decay_s, 60.0)?;
        nonnegative("strokes.max_speed_mps", self.max_speed_mps, 50.0)?;
        nonnegative("strokes.min_speed_mps", self.min_speed_mps, 10.0)?;
        range("strokes.palm_cone_deg", self.palm_cone_deg, 0.0, 89.0)?;
        positive("strokes.catch_mps", self.catch_mps, 10.0)?;
        range("strokes.turn_gain", self.turn_gain, -100.0, 100.0)?;
        positive("strokes.turn_smoothing_s", self.turn_smoothing_s, 10.0)?;
        nonnegative("strokes.max_turn_deg_s", self.max_turn_deg_s, 720.0)?;
        nonnegative("strokes.water_below_eyes_m", self.water_below_eyes_m, 2.0)?;
        positive(
            "strokes.velocity_smoothing_s",
            self.velocity_smoothing_s,
            1.0,
        )?;
        nonnegative("strokes.catch_reach_m", self.catch_reach_m, 2.0)?;
        nonnegative(
            "strokes.finish_behind_head_m",
            self.finish_behind_head_m,
            2.0,
        )?;
        positive("strokes.catch_travel_m", self.catch_travel_m, 2.0)?;
        range(
            "strokes.breaststroke_sweep_share",
            self.breaststroke_sweep_share,
            0.0,
            1.0,
        )?;
        positive("strokes.steer_travel_m", self.steer_travel_m, 10.0)?;
        range("strokes.palm_against_cos", self.palm_against_cos, -1.0, 1.0)?;
        range("strokes.min_alignment", self.min_alignment, 0.0, 1.0)?;
        range(
            "strokes.catch_min_strength",
            self.catch_min_strength,
            0.0,
            1.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(LOCOMOTION.get().validate(), Ok(()));
    }
}
