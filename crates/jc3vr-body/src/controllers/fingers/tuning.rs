//! The finger curls' tuning, read from the shipped `data/hands/fingers.toml` ([`FINGERS_TUNING`]): the
//! curl-to-bend mapping, the splay, and the smoothing ([`FingerTuning`]), the curls measured from
//! tracked joints and estimated from the inputs, the grip poses' shapes, the contact fit, and the
//! bar diameters of the sources that hold one.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    tuning::Tuning,
};
use serde::Deserialize;

use crate::{
    controllers::fingers::grip::catalogue::{FingerRole, PoseShape},
    tuning::Millis,
};

jc3vr_core::tuning_file! {
    /// The finger curls' tuning file.
    pub static FINGERS_TUNING: FingersTuning = "hands/fingers.toml";
}

/// How the fingers curl and close round what the hands hold. Curls run from 0 (straight) to 1 (a
/// fist), and per-finger lists run thumb, index, middle, ring, little.
///
/// The finger curls' tuning file's root. Angles are degrees, lengths metres, and times seconds, or
/// milliseconds where the key ends in `_ms`; a splay is radians toward the thumb side. Every key is
/// required and no other is accepted, except a pose's `thumb_spread_deg`, which a pose that keeps
/// the configured spread leaves out.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FingersTuning {
    pub curls: FingerTuning,
    pub tracked: TrackedCurlsTuning,
    pub estimate: EstimatedCurlsTuning,
    pub poses: GripPosesTuning,
    pub contact: ContactFitTuning,
    pub diameters: SourceDiametersTuning,
}

impl Tuning for FingersTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.curls.validate()?;
        self.tracked.validate()?;
        self.estimate.validate()?;
        self.poses.validate()?;
        self.contact.validate()?;
        self.diameters.validate()
    }
}

/// How a finger's curl turns into joint bends, how far the fingers spread, and how quickly they
/// follow.
///
/// The curl-to-bend mapping, the splay, the smoothing, and the grip poses' blend.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FingerTuning {
    /// How far each finger bends when fully open and fully closed, as a share of its full bend.
    /// Narrow a finger's range to keep it from opening or closing all the way.
    ///
    /// Indexed by [`Finger::index`](crate::controllers::fingers::curl::Finger::index).
    pub(crate) curl_ranges: [CurlRange; 5],
    /// The full bend of a finger's proximal, middle, and distal joints from straight, degrees: the
    /// bend at a range share of one.
    pub(crate) finger_bend_deg: [f32; 3],
    /// The full bend of the thumb's base, middle, and distal joints across the palm, degrees.
    pub(crate) thumb_bend_deg: [f32; 3],
    /// Each joint's bend at a share of zero, degrees, indexed by finger and then from the root
    /// joint outward: a correction to the straight finger built from the animated hand, positive
    /// toward the palm.
    pub(crate) rest_offset_deg: [[f32; 3]; 5],
    /// How a full hook scales each joint's share of the bend, root outward: the knuckle nearly
    /// straight and the outer joints bent about half again as far.
    pub(crate) hook_shift: [f32; 3],
    /// The open thumb's turn from the fingers' direction toward the thumb side, in the palm's
    /// plane, degrees.
    pub(crate) thumb_spread_deg: f32,
    /// How much of the tracked finger spread the hand shows, with hand tracking only. One copies
    /// the real hand's spread; less keeps the fingers closer together.
    pub(crate) splay_scale: f32,
    /// The furthest a finger spreads sideways either way, degrees.
    pub(crate) max_splay_deg: f32,
    /// How quickly the fingers follow the controller or the tracked hand, seconds. Longer is
    /// smoother but lags more.
    ///
    /// This is the time constant the curls follow their source with. The estimate jumps when a
    /// touch sensor changes, and the smoothing turns the jump into a quick motion.
    pub smoothing_s: f32,
    /// How the fingers blend into the pose for what the hand holds as the grip tightens.
    pub grip: GripPoseTuning,
}

impl FingerTuning {
    fn validate(&self) -> Result<(), Invalid> {
        for (i, r) in self.curl_ranges.iter().enumerate() {
            range(&format!("curls.curl_ranges[{i}].open"), r.open, 0.0, 1.0)?;
            range(
                &format!("curls.curl_ranges[{i}].closed"),
                r.closed,
                0.0,
                1.0,
            )?;
        }
        for (k, &deg) in self.finger_bend_deg.iter().enumerate() {
            nonnegative(&format!("curls.finger_bend_deg[{k}]"), deg, 180.0)?;
        }
        for (k, &deg) in self.thumb_bend_deg.iter().enumerate() {
            nonnegative(&format!("curls.thumb_bend_deg[{k}]"), deg, 180.0)?;
        }
        for (i, joints) in self.rest_offset_deg.iter().enumerate() {
            for (k, &deg) in joints.iter().enumerate() {
                range(
                    &format!("curls.rest_offset_deg[{i}][{k}]"),
                    deg,
                    -90.0,
                    90.0,
                )?;
            }
        }
        for (k, &shift) in self.hook_shift.iter().enumerate() {
            range(&format!("curls.hook_shift[{k}]"), shift, -1.0, 2.0)?;
        }
        nonnegative("curls.thumb_spread_deg", self.thumb_spread_deg, 90.0)?;
        nonnegative("curls.splay_scale", self.splay_scale, 4.0)?;
        nonnegative("curls.max_splay_deg", self.max_splay_deg, 90.0)?;
        positive("curls.smoothing_s", self.smoothing_s, 2.0)?;
        let grip = &self.grip;
        range("curls.grip.light_share", grip.light_share, 0.0, 1.0)?;
        range("curls.grip.firm_squeeze", grip.firm_squeeze, 0.01, 1.0)?;
        positive("curls.grip.blend_s", grip.blend_s, 2.0)?;
        nonnegative(
            "curls.grip.max_opposition_deg",
            grip.max_opposition_deg,
            90.0,
        )
    }
}

/// How the fingers blend into the pose for what the hand holds as the grip tightens.
///
/// The grip poses' tuning, held in [`FingerTuning::grip`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GripPoseTuning {
    /// How much of the hold's pose the fingers take at the lightest grip that still holds, from 0
    /// to 1. It rises to the full pose at the firm squeeze.
    ///
    /// The share rises to one at [`firm_squeeze`](Self::firm_squeeze).
    pub(crate) light_share: f32,
    /// The grip squeeze, from 0 to 1, at which the fingers take the hold's full pose.
    pub(crate) firm_squeeze: f32,
    /// How quickly the fingers close on taking hold and open on letting go, seconds.
    ///
    /// The time constant the pose's share follows the grip with, so that taking hold closes the
    /// fingers and letting go opens them over a short motion.
    pub blend_s: f32,
    /// The thumb's largest turn out of the palm's plane toward the palm side, at full opposition,
    /// degrees.
    pub(crate) max_opposition_deg: f32,
}

/// How far one finger bends when fully open and fully closed, as a share of its full bend.
///
/// The bend a finger takes at its open (curl 0) and closed (curl 1) ends, as a share of its full
/// joint bends from straight. The bend replaces the animated one rather than adding to it.
#[derive(Debug, Copy, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CurlRange {
    /// The finger's bend when fully open, as a share of its full bend.
    pub open: f32,
    /// The finger's bend when fully closed, as a share of its full bend.
    pub closed: f32,
}

impl CurlRange {
    /// The bend share at `curl`.
    pub fn at(self, curl: f32) -> f32 {
        self.open + (self.closed - self.open) * curl.clamp(0.0, 1.0)
    }
}

/// How bent a tracked real finger must be to count as a full fist, with hand tracking.
///
/// The curls measured from a tracked hand skeleton
/// ([`from_joints`](crate::controllers::fingers::curl::from_joints)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrackedCurlsTuning {
    /// How far a real finger's knuckle, middle, and last joint bend in a full fist, degrees.
    /// Lower makes a tracked finger reach a full fist sooner.
    ///
    /// A finger's curl is its flexions' sum over theirs.
    pub(crate) finger_full_flex_deg: [f32; 3],
    /// How far a real thumb's two outer joints bend when fully bent, degrees.
    pub(crate) thumb_full_flex_deg: [f32; 2],
}

impl TrackedCurlsTuning {
    /// The sum of a finger's flexions at a full fist, radians.
    pub(crate) fn finger_full_flex_rad(&self) -> f32 {
        let [a, b, c] = self.finger_full_flex_deg;
        (a + b + c) * std::f32::consts::PI / 180.0
    }

    /// The sum of the thumb's flexions at a full bend, radians.
    pub(crate) fn thumb_full_flex_rad(&self) -> f32 {
        let [a, b] = self.thumb_full_flex_deg;
        (a + b) * std::f32::consts::PI / 180.0
    }

    fn validate(&self) -> Result<(), Invalid> {
        for (k, &deg) in self.finger_full_flex_deg.iter().enumerate() {
            positive(&format!("tracked.finger_full_flex_deg[{k}]"), deg, 180.0)?;
        }
        for (k, &deg) in self.thumb_full_flex_deg.iter().enumerate() {
            positive(&format!("tracked.thumb_full_flex_deg[{k}]"), deg, 180.0)?;
        }
        Ok(())
    }
}

/// How curled each finger looks when the controller only tells which buttons it rests on or
/// presses, from 0 (straight) to 1 (a fist).
///
/// The curls estimated from the inputs the fingers rest on
/// ([`estimate`](crate::controllers::fingers::curl::estimate)), on the finger curls' scale.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EstimatedCurlsTuning {
    /// The thumb's curl resting on the thumbstick.
    pub(crate) thumb_on_stick: f32,
    /// The thumb's curl resting on the trackpad.
    pub(crate) thumb_on_trackpad: f32,
    /// The thumb's curl resting on the A button. The face buttons sit nearer the palm than the
    /// thumbstick, so the thumb bends further to reach them.
    pub(crate) thumb_on_a: f32,
    /// The thumb's curl resting on the B button.
    pub(crate) thumb_on_b: f32,
    /// How much further the thumb curls when it presses a button or the stick down.
    pub(crate) thumb_press_extra: f32,
    /// How hard the thumb must push the trackpad, from 0 to 1, to count as pressing it.
    pub(crate) trackpad_pressed_force: f32,
    /// The index finger's curl resting on the trigger.
    pub(crate) trigger_rest: f32,
    /// The curl of fingers resting on a Touch controller's grip without pulling it.
    pub(crate) touch_grip_rest: f32,
}

impl EstimatedCurlsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("estimate.thumb_on_stick", self.thumb_on_stick, 0.0, 1.0)?;
        range(
            "estimate.thumb_on_trackpad",
            self.thumb_on_trackpad,
            0.0,
            1.0,
        )?;
        range("estimate.thumb_on_a", self.thumb_on_a, 0.0, 1.0)?;
        range("estimate.thumb_on_b", self.thumb_on_b, 0.0, 1.0)?;
        range(
            "estimate.thumb_press_extra",
            self.thumb_press_extra,
            0.0,
            1.0,
        )?;
        range(
            "estimate.trackpad_pressed_force",
            self.trackpad_pressed_force,
            0.0,
            1.0,
        )?;
        range("estimate.trigger_rest", self.trigger_rest, 0.0, 1.0)?;
        range("estimate.touch_grip_rest", self.touch_grip_rest, 0.0, 1.0)
    }
}

/// The finger pose for each kind of thing a hand holds. The values are judged by eye against a
/// real hand holding the thing, not measured.
///
/// The named grip poses' shapes
/// ([`GripPose::shape`](crate::controllers::fingers::grip::catalogue::GripPose::shape)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GripPosesTuning {
    /// A pistol grip: the fingers round the grip, the thumb over them, and the trigger finger on
    /// the trigger, following its pull.
    pub(crate) pistol_grip: PoseShape,
    /// A rifle's foregrip or handguard: a wider wrap, the thumb along the side.
    pub foregrip: PoseShape,
    /// A magazine or a round held between the thumb and the first fingers.
    pub(crate) magazine_pinch: PoseShape,
    /// A gun held by the magazine in its well: the palm under it and the fingers cupped round it.
    pub(crate) magazine_cup: PoseShape,
    /// A gun held by its slide or charging handle: pinched between the thumb and the bent index
    /// and middle fingers, the others tucked.
    pub(crate) slide_pinch: PoseShape,
    /// A grenade in the palm: every finger round a ball, spread a little.
    pub(crate) grenade_palm: PoseShape,
    /// A C4 charge lying on the palm, the fingers bent over its far edge and the thumb along its
    /// side.
    pub(crate) charge_palm: PoseShape,
    /// Fingers hooked over an edge to climb: the knuckles straight, the outer joints bent, and the
    /// thumb alongside.
    pub(crate) ledge_hook: PoseShape,
    /// A flat palm pressed on a wall, a box, or a panel: the fingers nearly straight.
    pub(crate) flat_palm: PoseShape,
    /// A loose object of unknown shape: a loose wrap that closes onto the object's surface.
    pub wrap: PoseShape,
    pub cylinder: CylinderPoseTuning,
    /// A door handle: the fingers round the handle and the thumb pressing on it.
    pub door_handle: PoseShape,
    /// A fistful of a character's clothing: the fingers closed, the thumb pinching against the
    /// index finger.
    pub(crate) collar_grab: PoseShape,
}

impl GripPosesTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let shapes = [
            ("pistol_grip", &self.pistol_grip),
            ("foregrip", &self.foregrip),
            ("magazine_pinch", &self.magazine_pinch),
            ("magazine_cup", &self.magazine_cup),
            ("slide_pinch", &self.slide_pinch),
            ("grenade_palm", &self.grenade_palm),
            ("charge_palm", &self.charge_palm),
            ("ledge_hook", &self.ledge_hook),
            ("flat_palm", &self.flat_palm),
            ("wrap", &self.wrap),
            ("door_handle", &self.door_handle),
            ("collar_grab", &self.collar_grab),
        ];
        for (name, shape) in shapes {
            validate_shape(&format!("poses.{name}"), shape)?;
        }
        self.cylinder.validate()
    }
}

fn validate_shape(name: &str, shape: &PoseShape) -> Result<(), Invalid> {
    for i in 0..5 {
        range(&format!("{name}.curl[{i}]"), shape.curl[i], 0.0, 1.0)?;
        range(&format!("{name}.splay[{i}]"), shape.splay[i], -0.5, 0.5)?;
        range(&format!("{name}.hook[{i}]"), shape.hook[i], -1.0, 1.0)?;
    }
    range(&format!("{name}.opposition"), shape.opposition, 0.0, 1.0)?;
    if let Some(spread) = shape.thumb_spread_deg {
        nonnegative(&format!("{name}.thumb_spread_deg"), spread, 90.0)?;
    }
    validate_roles(name, &shape.roles)
}

fn validate_roles(name: &str, roles: &[FingerRole; 5]) -> Result<(), Invalid> {
    for (i, role) in roles.iter().enumerate() {
        if let FingerRole::Trigger { rest, pulled } = *role {
            range(&format!("{name}.roles[{i}].rest"), rest, 0.0, 1.0)?;
            range(&format!("{name}.roles[{i}].pulled"), pulled, 0.0, 1.0)?;
        }
    }
    Ok(())
}

/// The pose round a bar, rope, wheel rim, or handle, whose curl follows the bar's thickness: a
/// thinner bar closes the fingers further.
///
/// The round bar's pose, whose curls follow the bar's diameter
/// ([`cylinder_curl`](crate::controllers::fingers::grip::catalogue::cylinder_curl)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CylinderPoseTuning {
    /// The fingers' curl at chosen bar thicknesses, as pairs of diameter in metres and curl,
    /// thinnest first. Each thicker bar must curl no further than the one before.
    ///
    /// The curl is interpolated between the points.
    pub curls: [[f32; 2]; 6],
    /// How much less the thumb curls than the fingers.
    pub(crate) thumb_less: f32,
    /// The least the thumb curls.
    pub(crate) thumb_min: f32,
    /// How much more the ring finger curls than the index and middle fingers.
    pub(crate) ring_more: f32,
    /// How much more the little finger curls than the index and middle fingers.
    pub(crate) little_more: f32,
    /// How far each finger spreads sideways, radians toward the thumb side. The thumb's entry is
    /// unused.
    pub splay: [f32; 5],
    /// How far the thumb turns across toward the palm, from 0 (alongside the fingers) to 1 (fully
    /// opposed).
    pub(crate) opposition: f32,
    /// How far the open thumb turns out from the fingers, degrees.
    pub(crate) thumb_spread_deg: f32,
    /// The part each finger plays: "Posed" takes the pose, "Trigger" rests on the trigger and
    /// closes with its pull, and "LiveWhenTracked" follows the real finger under hand tracking.
    ///
    /// The roles are the [`FingerRole`] variants.
    pub roles: [FingerRole; 5],
}

impl CylinderPoseTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let mut previous: Option<[f32; 2]> = None;
        for (i, &[diameter, curl]) in self.curls.iter().enumerate() {
            positive(&format!("poses.cylinder.curls[{i}][0]"), diameter, 1.0)?;
            range(&format!("poses.cylinder.curls[{i}][1]"), curl, 0.0, 1.0)?;
            if let Some([d0, c0]) = previous
                && (diameter <= d0 || curl > c0)
            {
                return Err(Invalid(format!(
                    "poses.cylinder.curls[{i}] must be thicker than the point before it and curl \
                     no further, got [{diameter}, {curl}] after [{d0}, {c0}]"
                )));
            }
            previous = Some([diameter, curl]);
        }
        range("poses.cylinder.thumb_less", self.thumb_less, 0.0, 1.0)?;
        range("poses.cylinder.thumb_min", self.thumb_min, 0.0, 1.0)?;
        range("poses.cylinder.ring_more", self.ring_more, 0.0, 1.0)?;
        range("poses.cylinder.little_more", self.little_more, 0.0, 1.0)?;
        for (i, &splay) in self.splay.iter().enumerate() {
            range(&format!("poses.cylinder.splay[{i}]"), splay, -0.5, 0.5)?;
        }
        range("poses.cylinder.opposition", self.opposition, 0.0, 1.0)?;
        nonnegative(
            "poses.cylinder.thumb_spread_deg",
            self.thumb_spread_deg,
            90.0,
        )?;
        validate_roles("poses.cylinder", &self.roles)
    }
}

/// How the fingers close until they touch the surface of what the hand holds, and how much work
/// that does per frame.
///
/// The contact fit ([`contact`](crate::controllers::fingers::grip::contact)): each finger is swept
/// from straight toward a fist, casting along its bones, until it meets the held body.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContactFitTuning {
    /// The fingertip bone's length as a share of the middle bone's, used to reach the surface
    /// with the fingertip.
    ///
    /// The distal bone has no joint beyond it to measure.
    pub(crate) distal_share: f32,
    /// How many steps a finger's sweep takes from straight to a fist. More fits the surface more
    /// closely but costs more.
    pub(crate) sweep_steps: u32,
    /// How many fingers of a hand are fitted per frame. More fits a fresh hold sooner but costs
    /// more per frame.
    pub(crate) fingers_per_tick: usize,
    /// How long a fitted hold keeps its fit before the fingers are fitted again.
    pub(crate) refit_ms: Millis,
}

impl ContactFitTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("contact.distal_share", self.distal_share, 2.0)?;
        if !(1..=32).contains(&self.sweep_steps) {
            return Err(Invalid(format!(
                "contact.sweep_steps must be in [1, 32], got {}",
                self.sweep_steps
            )));
        }
        if !(1..=5).contains(&self.fingers_per_tick) {
            return Err(Invalid(format!(
                "contact.fingers_per_tick must be in [1, 5], got {}",
                self.fingers_per_tick
            )));
        }
        self.refit_ms.validate("contact.refit_ms", 10_000)
    }
}

/// How thick each bar-like thing the hands hold is, which sets how far the fingers close round it.
///
/// The bar diameter of each grip source whose hold is a round bar
/// ([`diameters`](crate::controllers::fingers::grip::diameters)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceDiametersTuning {
    /// An object hinged to the world or to another body.
    pub articulated_m: f32,
    /// A stunt handhold, such as a helicopter's skid gripped to hang from it.
    pub stunt_m: f32,
    /// A steering wheel's rim or a yoke.
    pub(crate) wheel_m: f32,
    /// A bike's handlebars.
    pub(crate) handlebars_m: f32,
    /// A helicopter's cyclic or a plane's flight stick.
    pub(crate) stick_m: f32,
    /// A helicopter's collective or a plane's throttle.
    pub(crate) lever_m: f32,
    /// The parachute's handles.
    pub parachute_handle_m: f32,
    /// A mounted gun's handles.
    pub mounted_gun_m: f32,
    /// The grapple line, while the grapple carries the player.
    pub(crate) grapple_line_m: f32,
}

impl SourceDiametersTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let diameters = [
            ("diameters.articulated_m", self.articulated_m),
            ("diameters.stunt_m", self.stunt_m),
            ("diameters.wheel_m", self.wheel_m),
            ("diameters.handlebars_m", self.handlebars_m),
            ("diameters.stick_m", self.stick_m),
            ("diameters.lever_m", self.lever_m),
            ("diameters.parachute_handle_m", self.parachute_handle_m),
            ("diameters.mounted_gun_m", self.mounted_gun_m),
            ("diameters.grapple_line_m", self.grapple_line_m),
        ];
        for (name, diameter) in diameters {
            positive(name, diameter, 1.0)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(FINGERS_TUNING.get().validate(), Ok(()));
    }
}
