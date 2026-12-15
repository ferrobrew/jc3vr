//! The physical hands' tuning, read from the shipped `data/hands/physical.toml` ([`PHYSICAL_HANDS`]): the
//! palm box, the push off surfaces and the knock of a fast hit, how long a tick's results stay
//! current, the soft contact with loose bodies, the impact sounds, the hold's solver, the strain's
//! acquisition, the pressure haptics, the carried bodies' collision, the snatch's side, the
//! articulated assemblies, and the held marker.

use glam::Vec3;
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range, vec3},
    data::Data,
};
use serde::Deserialize;

use crate::controllers::physical_hands::{shove::ShoveTuning, sounds::SoundsTuning};

jc3vr_core::data_file! {
    /// The physical hands' tuning file.
    pub static PHYSICAL_HANDS: HandsTuning = "hands/physical.toml";
}

/// How the physical hands touch, push, knock, and hold what they meet, and how that feels and
/// sounds.
///
/// The root of the physical hands' tuning file. Lengths are metres, times seconds unless the key
/// names milliseconds, speeds metres per second, forces newtons, and masses kilograms.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandsTuning {
    /// The palm's size, how pressing on a wall pushes the player, and how a fast hit knocks
    /// objects.
    pub palms: PalmTuning,
    /// How long the hands' latest results stay usable, and how their speed is smoothed.
    pub state: StateTuning,
    /// How a hand pressed into a loose object pushes it along.
    pub shove: ShoveTuning,
    /// When a hand meeting a surface makes a sound, and how often.
    pub sounds: SoundsTuning,
    /// How firmly a two-handed or held object follows the hands.
    pub hold: HoldSolverTuning,
    /// How long a newly grabbed, still-moving object is given to stop before it counts as stuck.
    pub grasp: GraspTuning,
    /// How the controller buzzes when a hand touches, presses, or pulls.
    pub haptics: PressureHapticsTuning,
    /// How a let-go object stops passing through the player and starts colliding again.
    pub(crate) carry_collision: CarryCollisionTuning,
    /// How the grapple's snatch pulls a ragdoll and searches for objects near the aim.
    pub remote: RemoteTuning,
    /// A limit for holding hinged or jointed objects.
    pub articulated: ArticulatedTuning,
    /// The marker shown on what a hand holds.
    pub targets: TargetsTuning,
}

impl Data for HandsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.palms.validate()?;
        self.state.validate()?;
        self.shove.validate()?;
        self.sounds.validate()?;
        self.hold.validate()?;
        self.grasp.validate()?;
        self.haptics.validate()?;
        self.carry_collision.validate()?;
        self.remote.validate()?;
        positive(
            "articulated.max_assembly_bodies",
            self.articulated.max_assembly_bodies as f32,
            4096.0,
        )?;
        positive("targets.held_mark_m", self.targets.held_mark_m, 1.0)
    }
}

/// The palm's size, how pressing on a wall pushes the player, and how a fast hit knocks objects.
///
/// The palms' tuning: the palm box, the push off surfaces, and the knock of a fast hit. The palm
/// box is centred on the hand's palm centre
/// ([`palm_centre_m()`](jc3vr_body::controllers::hands::pose::palm_centre_m)) in the wrist frame.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PalmTuning {
    /// Half the palm box's size, metres of the player's hand: across the palm, through it, and
    /// along it.
    pub(crate) palm_half_extents_m: Vec3,
    /// How deep a hand may press into a wall before it pushes the player away, metres, so that
    /// resting a hand on a wall does not drift the player.
    pub(crate) push_deadband_m: f32,
    /// How fast pressing into a wall pushes the player, per metre pressed past the free depth, per
    /// second.
    pub(crate) push_stiffness_per_s: f32,
    /// The fastest a hand pressing on a wall pushes the player, metres per second.
    pub(crate) max_push_speed_mps: f32,
    /// How upright a surface must be for pressing on it to push the player, `0..=1`, so that
    /// pressing down on a table or the floor does not push.
    ///
    /// The value is the least horizontal share of the surface's normal.
    pub(crate) min_push_horizontal: f32,
    /// The hand speed of a full-strength hit, metres per second; lower makes slower hits buzz and
    /// knock harder.
    ///
    /// A palm meeting a surface this fast pulses its hand at full strength, and knocks an object it meets with its full share of
    /// the player's melee impulse.
    pub(crate) full_hit_speed_mps: f32,
    /// The slowest hand speed that knocks a dynamic object (a prop, a vehicle, a ragdoll) with an
    /// extra impulse on the first tick of contact, on top of the shove, metres per second.
    pub(crate) min_object_speed_mps: f32,
    /// The impulse a full-speed hit gives an object, as a share of the player's melee impulse.
    pub(crate) object_impulse: f32,
    /// The weakest knock a fast enough hit gives an object, `0..=1` of a full knock, so that a hit
    /// just fast enough still moves it.
    ///
    /// "Fast enough" is [`min_object_speed_mps`](Self::min_object_speed_mps).
    pub(crate) min_object_strength: f32,
    /// How far a carried object may trail the hand before it starts pulling the player toward it,
    /// metres.
    ///
    /// It is past what a carry near the hands' strength trails by, and well short of the break
    /// distance ([`resist_deadband_m`](crate::controllers::physical_hands::hold::resist_deadband_m)).
    pub(crate) carry_resist_deadband_m: f32,
    /// How hard a hand must strain on something it cannot move before the player is pulled toward
    /// it, `0..1` of the hand's strength.
    ///
    /// See [`resist_push`](crate::controllers::physical_hands::hold::resist_push).
    pub(crate) resist_onset_load: f32,
}

impl PalmTuning {
    fn validate(&self) -> Result<(), Invalid> {
        vec3("palms.palm_half_extents_m", self.palm_half_extents_m, 0.5)?;
        nonnegative("palms.push_deadband_m", self.push_deadband_m, 0.5)?;
        nonnegative(
            "palms.push_stiffness_per_s",
            self.push_stiffness_per_s,
            1000.0,
        )?;
        nonnegative("palms.max_push_speed_mps", self.max_push_speed_mps, 50.0)?;
        range(
            "palms.min_push_horizontal",
            self.min_push_horizontal,
            0.0,
            1.0,
        )?;
        positive("palms.full_hit_speed_mps", self.full_hit_speed_mps, 100.0)?;
        range(
            "palms.min_object_speed_mps",
            self.min_object_speed_mps,
            0.0,
            self.full_hit_speed_mps,
        )?;
        nonnegative("palms.object_impulse", self.object_impulse, 100.0)?;
        range(
            "palms.min_object_strength",
            self.min_object_strength,
            0.0,
            1.0,
        )?;
        nonnegative(
            "palms.carry_resist_deadband_m",
            self.carry_resist_deadband_m,
            2.0,
        )?;
        // The onset divides the load's span above it, so it must stay below one.
        range("palms.resist_onset_load", self.resist_onset_load, 0.0, 0.99)
    }
}

/// How long the hands' latest results stay usable, and how their speed is smoothed.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateTuning {
    /// How long the hands' latest results stay current, milliseconds; an older result means the
    /// hands have stopped acting.
    ///
    /// The aim update runs every simulation tick while the palms act. The carried bodies'
    /// collision, the remove-queue pause, the climb's native claim, and the pickups' input go stale
    /// with it.
    pub stale_after_ms: u64,
    /// How long the hands' speed is smoothed over, seconds. Short keeps the flick in a throw.
    ///
    /// The aim update's trackers and the hand bodies' trackers both smooth over it.
    pub velocity_smoothing_s: f32,
}

impl StateTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("state.stale_after_ms", self.stale_after_ms as f32, 10_000.0)?;
        nonnegative("state.velocity_smoothing_s", self.velocity_smoothing_s, 2.0)
    }
}

impl ShoveTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("shove.stiffness_per_s", self.stiffness_per_s, 1000.0)?;
        nonnegative("shove.deadband_m", self.deadband_m, 0.5)?;
        nonnegative("shove.max_speed_mps", self.max_speed_mps, 50.0)?;
        nonnegative("shove.max_force_n", self.max_force_n, 100_000.0)?;
        nonnegative("shove.friction", self.friction, 10.0)?;
        nonnegative("shove.give_smoothing_s", self.give_smoothing_s, 5.0)?;
        nonnegative("shove.min_asked_mps", self.min_asked_mps, 10.0)
    }
}

impl SoundsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative(
            "sounds.min_touch_speed_mps",
            self.min_touch_speed_mps,
            100.0,
        )?;
        range("sounds.min_strike_share", self.min_strike_share, 0.0, 1.0)?;
        nonnegative("sounds.hand_cooldown_s", self.hand_cooldown_s, 10.0)?;
        nonnegative("sounds.min_interval_s", self.min_interval_s, 10.0)
    }
}

/// How firmly a two-handed or held object follows the hands.
///
/// The hold's solver
/// ([`solve_in_frame`](crate::controllers::physical_hands::hold::solve_in_frame)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HoldSolverTuning {
    /// How much of a held object's drift from the hands is corrected in one tick, `0..=1`. Below
    /// one lets a stiff hold settle rather than overshoot at a slow tick.
    pub(crate) max_correction: f32,
    /// How many times per tick the hold is worked out over both hands; more is firmer and costs
    /// more.
    pub(crate) iterations: usize,
}

impl HoldSolverTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("hold.max_correction", self.max_correction, 1.0)?;
        positive("hold.iterations", self.iterations as f32, 256.0)
    }
}

/// How long a newly grabbed, still-moving object is given to stop before it counts as stuck.
///
/// The hold's strain as a grip is taken
/// ([`Strain::acquired`](crate::controllers::physical_hands::grasp::Strain::acquired)): a body
/// still moving when the hand takes it is not judged caught while the hand's strength stops it.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraspTuning {
    /// How long a new grip waits before judging the object stuck, as a multiple of the time the
    /// hand's strength takes to stop it.
    pub(crate) acquisition_stopping_scale: f32,
    /// The longest a new grip waits before judging the object stuck, seconds.
    pub(crate) max_acquisition_s: f32,
}

impl GraspTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative(
            "grasp.acquisition_stopping_scale",
            self.acquisition_stopping_scale,
            100.0,
        )?;
        nonnegative("grasp.max_acquisition_s", self.max_acquisition_s, 10.0)
    }
}

/// How the controller buzzes when a hand touches, presses, or pulls.
///
/// See the palms' `touch` module.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PressureHapticsTuning {
    /// The least a hand must press or pull before the controller buzzes, `0..=1` of its strength.
    pub(crate) min_pressure_load: f32,
    /// How much a pushed object's resistance adds to the buzz of the hand pushing it, `0..=1`.
    pub(crate) pressure_resistance_share: f32,
    /// The strength of the buzz for the gentlest palm touch, `0..=1`; a full-speed hit buzzes at
    /// full strength.
    ///
    /// Full speed is [`PalmTuning::full_hit_speed_mps`].
    pub(crate) min_touch_scale: f32,
}

impl PressureHapticsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range(
            "haptics.min_pressure_load",
            self.min_pressure_load,
            0.0,
            1.0,
        )?;
        range(
            "haptics.pressure_resistance_share",
            self.pressure_resistance_share,
            0.0,
            1.0,
        )?;
        range("haptics.min_touch_scale", self.min_touch_scale, 0.0, 1.0)
    }
}

/// How a let-go object stops passing through the player and starts colliding again.
///
/// How a carried body's collision with the player is given back once the hand lets go.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CarryCollisionTuning {
    /// The gap a let-go object must have from the player to count as clear of them, metres.
    ///
    /// The gap is between the two bodies' boxes, on one axis.
    pub(crate) release_margin_m: f32,
    /// The longest a let-go object still overlapping the player keeps passing through them,
    /// seconds.
    pub(crate) release_grace_s: f32,
    /// When the player comes down on what a hand holds.
    pub(crate) landing: LandingTuning,
}

/// When the player comes down on what a hand holds, and the hold ends.
///
/// A held body passes through the player, so the player who jumps or falls onto it would sink
/// through. The player's feet over the body's top end the hold instead, and the player stands on
/// it as on any loose object.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LandingTuning {
    /// How far from the player's axis the held body's box may be and still lie under the feet,
    /// metres.
    ///
    /// The feet's footprint: the player's axis, widened by this on every side.
    pub(crate) footprint_m: f32,
    /// How far below the held body's top the player's feet may be and still stand on it, metres.
    ///
    /// The feet's sink into a thin body such as a door; a body taller than this is walked past,
    /// not stood on.
    pub(crate) sink_m: f32,
    /// How far above the held body's top the player's feet may be and still come down on it,
    /// metres.
    ///
    /// Wide enough for a fall's step, so that the hold ends before the feet reach the body.
    pub(crate) above_m: f32,
    /// How long the feet must stay over the held body before the hold ends, seconds.
    pub(crate) dwell_s: f32,
    /// The least time between two notes of one held body overlapping the player, seconds.
    ///
    /// A note is made when a held body's box comes to overlap the player's, for the log and the
    /// recording.
    pub(crate) overlap_note_s: f32,
}

impl CarryCollisionTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative(
            "carry_collision.release_margin_m",
            self.release_margin_m,
            1.0,
        )?;
        nonnegative(
            "carry_collision.release_grace_s",
            self.release_grace_s,
            60.0,
        )?;
        let landing = &self.landing;
        nonnegative(
            "carry_collision.landing.footprint_m",
            landing.footprint_m,
            2.0,
        )?;
        nonnegative("carry_collision.landing.sink_m", landing.sink_m, 2.0)?;
        nonnegative("carry_collision.landing.above_m", landing.above_m, 5.0)?;
        nonnegative("carry_collision.landing.dwell_s", landing.dwell_s, 10.0)?;
        nonnegative(
            "carry_collision.landing.overlap_note_s",
            landing.overlap_note_s,
            600.0,
        )
    }
}

/// How the grapple's snatch pulls a ragdoll and searches for objects near the aim.
///
/// The physical hands' side of the grapple snatch
/// ([`crate::controllers::physical_hands::remote`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteTuning {
    /// How much of the grapple's pull on a limp character goes to the hooked body part, `0..=1`; the
    /// rest is spread over the body.
    pub(crate) ragdoll_lead_share: f32,
    /// The most objects near the aim the snatch considers at once.
    ///
    /// The bound is on the boxes
    /// [`dynamic_near`](crate::controllers::physical_hands::remote::dynamic_near) considers: its
    /// filter keeps only boxes near the aim, so this bounds a pathological pile of debris, not an
    /// ordinary scene.
    pub(crate) max_near_bodies: usize,
}

impl RemoteTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range(
            "remote.ragdoll_lead_share",
            self.ragdoll_lead_share,
            0.0,
            1.0,
        )?;
        positive(
            "remote.max_near_bodies",
            self.max_near_bodies as f32,
            4096.0,
        )
    }
}

/// A limit for holding hinged or jointed objects.
///
/// The damping of a held articulated object's assembly
/// ([`crate::controllers::physical_hands::articulated`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArticulatedTuning {
    /// The most parts of one hinged or jointed object that are steadied while it is held.
    ///
    /// A rack or a hinged contraption has a handful, so this bounds a walk into something far
    /// larger, not a real assembly.
    pub(crate) max_assembly_bodies: usize,
}

/// The marker shown on what a hand holds.
///
/// The physical hands' grip targets (the palms' `targets` module).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetsTuning {
    /// The size of the ring marking where a hand holds an object, metres.
    pub(crate) held_mark_m: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(PHYSICAL_HANDS.get().validate(), Ok(()));
    }
}
