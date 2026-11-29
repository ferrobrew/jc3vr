//! The hands' tuning, read from the shipped `data/hands/placement.toml` ([`HANDS`]): the blends between the
//! controller and the animation, the grapple hand's anchor and hang swing, the palm's centre, the
//! arm reach and the rendered hand's detach, the wrist targets' reaches, and the rigid grip's
//! automatic choice.

use glam::Vec3;
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range, vec3},
    data::Data,
};
use jc3vr_input::frame::InteractionProfile;
use serde::Deserialize;

pub use crate::controllers::hands::reach::ReachTuning;

jc3vr_core::data_file! {
    /// The hands' tuning file.
    pub static HANDS: HandsTuning = "hands/placement.toml";
}

/// How the hands blend between the controllers and the animation, hold the grapple line, reach,
/// and hold guns. Shares and reaches run from 0 to 1.
///
/// The hands' tuning file's root. Lengths are metres, angles degrees, and times seconds.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandsTuning {
    pub tiers: TiersTuning,
    pub anchor: AnchorTuning,
    pub pose: HandPoseTuning,
    pub reach: ReachTuning,
    pub ik: WristTargetTuning,
    pub grip: RigidGripTuning,
    /// Where the character's wrist sits in each kind of controller's grip pose.
    pub wrist: WristTuning,
}

impl Data for HandsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let t = &self.tiers;
        positive("tiers.yield_blend_s", t.yield_blend_s, 5.0)?;
        positive("tiers.return_blend_s", t.return_blend_s, 5.0)?;
        let a = &self.anchor;
        positive("anchor.blend_s", a.blend_s, 5.0)?;
        nonnegative("anchor.swing_deadzone_m", a.swing_deadzone_m, 1.0)?;
        range(
            "anchor.swing_full_m",
            a.swing_full_m,
            a.swing_deadzone_m + f32::EPSILON,
            2.0,
        )?;
        nonnegative("anchor.swing_scale", a.swing_scale, 10.0)?;
        vec3("pose.palm_centre_m", self.pose.palm_centre_m, 0.2)?;
        self.reach.validate()?;
        let ik = &self.ik;
        range("ik.secondary_hold_reach", ik.secondary_hold_reach, 0.0, 1.0)?;
        range("ik.wrist_reach_t", ik.wrist_reach_t, 0.0, 1.0)?;
        range("ik.wrist_reach_r", ik.wrist_reach_r, 0.0, 1.0)?;
        range("ik.wrist_pull", ik.wrist_pull, 0.0, 1.0)?;
        range("ik.wrist_resist", ik.wrist_resist, 0.0, 1.0)?;
        range("grip.auto_turn_deg", self.grip.auto_turn_deg, 0.0, 180.0)?;
        self.wrist.validate()
    }
}

/// Where the character's wrist sits in each kind of controller's grip pose.
///
/// The offset from a controller's grip pose to the wrist depends on how the hand sits on the
/// controller, so it is kept for each controller model the runtime can bind a hand to.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WristTuning {
    /// The wrist on a Valve Index controller.
    pub valve_index: GripOffset,
    /// The wrist on a Touch controller.
    pub oculus_touch: GripOffset,
    /// The wrist on any other controller.
    pub other: GripOffset,
}

impl WristTuning {
    /// The wrist's offset for a hand bound to `profile`. A hand with no profile has no controller,
    /// and takes the offset of an unknown one.
    pub fn for_profile(&self, profile: InteractionProfile) -> GripOffset {
        match profile {
            InteractionProfile::ValveIndex => self.valve_index,
            InteractionProfile::OculusTouch => self.oculus_touch,
            InteractionProfile::Other | InteractionProfile::None => self.other,
        }
    }

    /// The wrist's offset for each hand, by the profile it is bound to.
    pub fn for_profiles(&self, profiles: [InteractionProfile; 2]) -> [GripOffset; 2] {
        profiles.map(|profile| self.for_profile(profile))
    }

    fn validate(&self) -> Result<(), Invalid> {
        for (name, offset) in [
            ("valve_index", &self.valve_index),
            ("oculus_touch", &self.oculus_touch),
            ("other", &self.other),
        ] {
            vec3(&format!("wrist.{name}.position_m"), offset.position_m, 5.0)?;
            vec3(
                &format!("wrist.{name}.rotation_deg"),
                offset.rotation_deg,
                360.0,
            )?;
        }
        Ok(())
    }
}

/// Where the wrist sits in a controller's grip pose, for the right hand; the left hand mirrors it.
///
/// The offset from a controller's OpenXR grip pose to the character's wrist, given for the right
/// hand in the grip frame and mirrored for the left (see
/// [`grip_to_wrist`](crate::controllers::hands::pose::grip_to_wrist)).
///
/// The wrist frame is the hand-tracking wrist convention: the origin at the wrist joint, -Z toward
/// the fingers, and +Y out of the back of the hand. With no adjustment the fingers point along the
/// grip's -Y, square to the handle, with the back of the right hand along the grip's +X; the
/// adjustment rotates the hand about the grip axes. The grip frame is OpenXR's: -Z up the handle
/// toward the thumb, +X into the right palm, and +Y back toward the wrist.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GripOffset {
    /// Where the wrist joint sits in the right hand's grip frame, in metres; the left hand mirrors
    /// it.
    pub position_m: Vec3,
    /// How the hand is turned in the grip frame, in degrees, about the grip's X axis, then Y, then
    /// Z.
    pub rotation_deg: Vec3,
}

/// How quickly a hand hands over to the game's animation, for actions the game animates, and
/// comes back to the controller.
///
/// The per-hand blend between the controller and the animation
/// ([`tiers`](crate::controllers::hands::tiers)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TiersTuning {
    /// How long a hand takes to blend from its controller to the game's animation, seconds.
    ///
    /// The blend runs when a state yields the hand to the animation.
    pub(crate) yield_blend_s: f32,
    /// How long a hand takes to blend from the animation back to its controller, seconds.
    pub(crate) return_blend_s: f32,
}

/// How the grapple hand holds the line, and how moving it swings Rico while he hangs from the
/// grapple.
///
/// The anchored tier of the grapple states ([`anchor`](crate::controllers::hands::anchor)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorTuning {
    /// How long the hand takes to turn onto the grapple line and back off it, seconds. Holding
    /// vehicle controls and handles blends over the same time.
    pub blend_s: f32,
    /// How far the hand must move while hanging from the grapple before it swings Rico, metres.
    pub(crate) swing_deadzone_m: f32,
    /// How far the hand must move while hanging for the swing to reach full strength, metres.
    pub(crate) swing_full_m: f32,
    /// How hard a full hand movement swings a hanging Rico, as a multiple of the game's own swing
    /// with the stick fully over.
    ///
    /// The full-strength swing impulse per hang tick, as a multiple of the game's own continuous
    /// stick swing at full deflection.
    pub(crate) swing_scale: f32,
}

/// The hand's own shape.
///
/// The hand's own geometry ([`pose`](crate::controllers::hands::pose)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandPoseTuning {
    /// Where the centre of the palm sits from the wrist joint, metres: -Z toward the fingers and +Y
    /// out of the back of the hand.
    ///
    /// Metres of the player's hand, in the wrist frame: a little toward the fingers and into the
    /// palm from the wrist joint.
    pub palm_centre_m: Vec3,
}

/// How firmly the body's arm solver pulls Rico's wrists to the controllers, each from 0 to 1.
///
/// The wrist targets queued on HumanIK ([`ik`](crate::controllers::hands::ik)), each `0..=1`
/// before the tier weight scales it.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WristTargetTuning {
    /// How firmly a controller-driven wrist is held in place while the other hand is placed on a
    /// two-handed gun.
    ///
    /// The reach of the weak `SECONDARY` target that holds a driven wrist while the weapon off-hand
    /// grip solves for the other.
    pub(crate) secondary_hold_reach: f32,
    /// How firmly the wrists are pulled to the controllers' positions.
    pub(crate) wrist_reach_t: f32,
    /// How firmly the wrists are turned to the controllers' rotations.
    pub(crate) wrist_reach_r: f32,
    /// How much a hand out of reach drags the torso after it, before the arm nears full
    /// extension.
    ///
    /// The reach section's pull ramp raises it near full extension.
    pub(crate) wrist_pull: f32,
    /// How strongly a wrist resists being dragged by the pull on the rest of the body.
    ///
    /// The resist of the wrist targets against other effectors' pull.
    pub(crate) wrist_resist: f32,
}

/// How a gun sits fixed in the hand that holds it.
///
/// The rigid grip ([`grip`](crate::controllers::hands::grip)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigidGripTuning {
    /// How far the right hand's own hold on a gun may be turned from a mirror of the left hand's
    /// before the right hand takes the mirrored hold instead, degrees.
    ///
    /// How far the right hand's own grip may turn from the mirrored one before the automatic choice
    /// takes the mirrored one.
    pub(crate) auto_turn_deg: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(HANDS.get().validate(), Ok(()));
    }
}
