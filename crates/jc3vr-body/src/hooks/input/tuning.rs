//! The input detours' tuning, read from the shipped `data/locomotion/input.toml` ([`INPUT_HOOKS`]):
//! the carried air speed, the on-foot heading pin, the swim heading and dive, and the wingsuit
//! opening's dive; and from
//! `data/parachute/alignment.toml` ([`PARACHUTE_ALIGNMENT`]), the parachute's yaw alignment.

use body_rig::stick_gait::BackwardCap;
use jc3vr_core::{
    config::{Invalid, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The input detours' tuning file.
    pub static INPUT_HOOKS: InputHooksTuning = "locomotion/input.toml";
}

jc3vr_core::data_file! {
    /// The parachute alignment's tuning file.
    pub static PARACHUTE_ALIGNMENT: ParachuteAlignmentFile = "parachute/alignment.toml";
}

/// How the game's own movement controls are adjusted for VR: speed carried into a fall, Rico
/// turning with the view on foot, and steering and diving while swimming.
///
/// The input detours' tuning file's root. Times are seconds, speeds metres per second, and angles
/// degrees unless the key says radians; a threshold on an input's magnitude runs from 0 to 1.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputHooksTuning {
    pub air: AirTuning,
    pub locomotion: LocomotionTuning,
    pub roof: RoofTuning,
    /// How far the stick's speed is held back as it is pushed backward, so that the stick gait's
    /// stepper, not the run clip, holds the feet at every backward speed.
    ///
    /// The backward cap ([`crate::hooks::input::locomotion`]).
    pub backward_cap: BackwardCap,
    pub swim: SwimTuning,
    pub wingsuit_opening: WingsuitOpeningTuning,
}

impl Data for InputHooksTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("air.drag_per_s", self.air.drag_per_s, 0.0, 10.0)?;
        positive("air.suit_ease_s", self.air.suit_ease_s, 30.0)?;
        let a = &self.air.steer;
        positive("air.steer.turn_deg_s", a.turn_deg_s, 720.0)?;
        range("air.steer.accel_mps2", a.accel_mps2, 0.0, 50.0)?;
        range("air.steer.decel_mps2", a.decel_mps2, 0.0, 50.0)?;
        let l = &self.locomotion;
        positive("locomotion.turn_step_deg", l.turn_step_deg, 180.0)?;
        range(
            "locomotion.move_dir_idle_threshold",
            l.move_dir_idle_threshold,
            0.0,
            1.0,
        )?;
        range("locomotion.input_deadzone", l.input_deadzone, 0.0, 1.0)?;
        positive("roof.accel_mps2", self.roof.accel_mps2, 100.0)?;
        positive("roof.decel_mps2", self.roof.decel_mps2, 100.0)?;
        let c = &self.backward_cap;
        positive("backward_cap.speed_mps", c.speed_mps, 20.0)?;
        range("backward_cap.from_deg", c.from_deg, 0.0, 180.0)?;
        range("backward_cap.full_deg", c.full_deg, c.from_deg, 180.0)?;
        range("backward_cap.backpedal_from", c.backpedal_from, 0.0, 1.0)?;
        let s = &self.swim;
        positive("swim.turn_rate_deg_s", s.turn_rate_deg_s, 3_600.0)?;
        range("swim.pitch_deadzone_deg", s.pitch_deadzone_deg, 0.0, 90.0)?;
        range("swim.pitch_limit_deg", s.pitch_limit_deg, 0.0, 89.0)?;
        positive("swim.pitch_rate_deg_s", s.pitch_rate_deg_s, 3_600.0)?;
        range(
            "wingsuit_opening.max_dive_below_fall_deg",
            self.wingsuit_opening.max_dive_below_fall_deg,
            0.0,
            90.0,
        )
    }
}

/// When the open parachute is kept from turning Rico to face the way he is moving.
///
/// The parachute alignment tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParachuteAlignmentFile {
    pub parachute: ParachuteTuning,
}

impl Data for ParachuteAlignmentFile {
    fn validate(&self) -> Result<(), Invalid> {
        let p = &self.parachute;
        range("parachute.align_hold_s", p.align_hold_s, 0.0, 10.0)?;
        range("parachute.align_min_mps", p.align_min_mps, 0.0, 100.0)?;
        range(
            "parachute.align_reversed_rad",
            p.align_reversed_rad,
            0.0,
            std::f32::consts::PI,
        )
    }
}

/// How the speed of a grapple release carries into the fall or wingsuit flight that follows it.
///
/// The carried fall ([`crate::hooks::input::air`]): the fall's speed caps stay above the speed it
/// has, this drag takes the place of the game's, and the carried fall's steering takes the place of
/// the game's fall steering, until the fall ends or its horizontal speed is down to the game's own
/// top speed.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AirTuning {
    /// The share of its speed a carried fall loses to the air each second. Lower flies further and
    /// flatter; zero loses none.
    ///
    /// Linear, against the whole velocity, as the game's own drag is: at 0.25 the speed halves in
    /// 2.8 s, where the fall the game plays out of a reel loses about 1.5 of it a second and then
    /// brakes at about 10 metres per second per second.
    pub(crate) drag_per_s: f32,
    /// How long the wingsuit takes to ease from the speed it opened at to its own top speed and
    /// drag, seconds.
    pub(crate) suit_ease_s: f32,
    /// How many physics steps a release waits for its fall to begin before it carries nothing.
    ///
    /// The reel's state outlasts the release by a few steps. A release onto the ground has no fall,
    /// and must not carry its speed into a later jump's.
    pub(crate) pickup_steps: u64,
    /// How the move stick steers a fall that carries a grapple reel's speed.
    pub(crate) steer: AirSteerTuning,
}

/// How the move stick steers a fall that carries a grapple reel's speed.
///
/// The carried fall's steering ([`crate::hooks::input::air`]): while a fall is carried, it replaces
/// the game's fall steering, which cuts the horizontal speed to its own top speed in one update
/// while the stick is held and brakes it hard while the stick rests. The stick turns the path toward
/// its direction and adds or sheds a little speed along it, and the carried speed is never cut.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AirSteerTuning {
    /// How fast a full sideways push turns the path, degrees per second. A push partway to the side
    /// turns it more slowly, so the path eases onto the stick's direction.
    ///
    /// The turn rate scales with the push's magnitude and the sine of the angle from the velocity
    /// to the stick, so a push straight back does not turn the path.
    pub(crate) turn_deg_s: f32,
    /// How fast a full forward push adds speed, metres per second per second.
    ///
    /// Scaled by the push's magnitude and the cosine of the angle from the velocity to the stick.
    pub(crate) accel_mps2: f32,
    /// How fast a full backward push sheds speed, metres per second per second.
    ///
    /// Scaled as the forward push is; the speed never goes below zero.
    pub(crate) decel_mps2: f32,
}

/// How far the wingsuit's opening may turn the fall toward where the view looks down.
///
/// The opening turns the flight onto the view's direction
/// ([`crate::hooks::input::wingsuit_opening`]); a view looking down further than the fall points
/// is kept to the fall's own pitch, less this allowance.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WingsuitOpeningTuning {
    /// How far below the fall's own direction the opening may turn the flight, degrees. Zero keeps
    /// the opening from steepening the fall at all.
    pub(crate) max_dive_below_fall_deg: f32,
}

/// How Rico turns with the view on foot, and how small a stick push counts as none.
///
/// The on-foot heading pin and the movement input's thresholds.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocomotionTuning {
    /// The furthest Rico turns each frame to keep facing the way the view points, degrees. Must be
    /// above zero.
    ///
    /// The tracking turn rate: the maximum yaw step per orientation update (one per frame), passed
    /// to the orientation executor while the body is pinned to the camera or the headpose's
    /// heading. Positive, since the executor divides by it.
    pub(crate) turn_step_deg: f32,
    /// How far the stick must be pushed, from 0 to 1, to count as moving. Below it Rico stands and
    /// always turns with the view.
    ///
    /// Move-direction magnitudes below this are treated as no input (idle), where the pin always
    /// applies so that turning the camera turns the body.
    pub(crate) move_dir_idle_threshold: f32,
    /// How far the movement stick must be pushed, from 0 to 1, before it counts as any input.
    pub(crate) input_deadzone: f32,
}

/// When the open parachute is kept from turning Rico to face the way he is moving.
///
/// When the canopy's yaw alignment stays off. The game's alignment runs at full strength from the
/// canopy's first update out of a reel, and the reel's speed falls through zero and overshoots
/// backward as the canopy opens, which would read as a heading error of half a turn.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParachuteTuning {
    /// How long after the parachute opens it is kept from turning Rico, seconds.
    pub(crate) align_hold_s: f32,
    /// The horizontal speed below which the parachute is kept from turning Rico.
    pub(crate) align_min_mps: f32,
    /// How far from Rico's facing his movement may point before the parachute is kept from turning
    /// him, radians.
    pub(crate) align_reversed_rad: f32,
}

/// How Rico's walk on a vehicle's roof speeds up and slows down, as his movement on the ground does.
///
/// The stunting task moves Rico over a vehicle's stunt area at the speed it evaluates each tick,
/// with none of the physics proxy's acceleration that eases his starts and stops on the ground, so
/// the detour on the speed eases it at these rates instead.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoofTuning {
    /// How fast Rico's walk on a roof speeds up from a stand, metres per second per second.
    pub(crate) accel_mps2: f32,
    /// How fast Rico's walk on a roof slows down once the stick is released, metres per second per
    /// second.
    pub(crate) decel_mps2: f32,
}

/// How the swimming Rico turns toward the stick and the view, and how looking up or down dives and
/// surfaces underwater.
///
/// The swim heading and the underwater dive.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwimTuning {
    /// How fast the swimming Rico turns toward where he is steered, degrees per second. Keep it
    /// above the look turn's speed, or the turn carries on after the stick is released.
    ///
    /// It stays above the look input's own rate, or the body trails the target; the game's own swim
    /// turn rates are far below it. Capped per frame by the angle `DoRotate` eases out over, so it
    /// cannot overshoot.
    pub(crate) turn_rate_deg_s: f32,
    /// How far the player may look up or down underwater without diving or surfacing, degrees, so
    /// a resting head does not slowly dive or surface.
    pub(crate) pitch_deadzone_deg: f32,
    /// The steepest Rico dives or climbs underwater, degrees.
    ///
    /// Kept short of vertical, where a heading is undefined.
    pub(crate) pitch_limit_deg: f32,
    /// How fast Rico's dive angle underwater follows the head, degrees per second. Keep it slower
    /// than the turn: a dive as fast as a turn feels like the world tipping over.
    pub(crate) pitch_rate_deg_s: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(INPUT_HOOKS.get().validate(), Ok(()));
        assert_eq!(PARACHUTE_ALIGNMENT.get().validate(), Ok(()));
    }
}
