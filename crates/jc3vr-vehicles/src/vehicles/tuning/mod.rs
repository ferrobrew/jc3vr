//! The vehicles' tuning, split by subject across four files: `data/vehicles/driving.toml`
//! ([`VEHICLES`]), the physical controls' placement and motion, with the wheel settings they take
//! from the configuration ([`crate::vehicles::config::PhysicalControlsConfig`]), the wheel and
//! handlebars fit, the steering, the cues ([`physical`]), the driving view, the cockpit
//! calibration, and the helicopter's skid; `data/wingsuit/wingsuit.toml` ([`WINGSUIT`]), the
//! wingsuit's arm steering, gestures, evade, and take-off; `data/parachute/handles.toml`
//! ([`PARACHUTE`]), the parachute's handles and rig and the ripcord ([`airborne`]); and
//! `data/vehicles/mounted_guns.toml` ([`MOUNTED`]), the mounted guns and the gunner's seat
//! ([`seats`]).
//!
//! The physical controls are placed in the seated character's body frame (+X right, +Y up, +Z back,
//! metres) with the character's eyes at the origin: the cockpit frame, whose origin the head pose
//! pins to the character's animated head, which rides the seat. Offsets are given for a
//! right-handed layout, and the sticks' and levers' X is mirrored for a left-handed one, so the
//! stick that sits by the dominant knee moves with the dominant hand. The wheel and the handlebars
//! are centred on the vehicle and never mirrored; where the vehicle's own wheel or handlebars are
//! found, they are placed from it instead ([`crate::vehicles::driving::wheel`]), and the specs
//! here are the fallback.

mod airborne;
mod physical;
mod seats;

use std::time::Duration;

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

pub use crate::vehicles::tuning::{
    airborne::{
        ArmSteeringTuning, ParachuteHandlesTuning, ParachuteRigTuning, RipcordTuning,
        TakeOffTuning, WingsuitEvadeTuning, WingsuitGesturesTuning,
    },
    physical::{
        CockpitButtonsTuning, ControlCuesTuning, ControlMotionTuning, FlightControlsTuning,
        HandlebarsSpec, LeverAxis, LeverSpec, PhysicalControls, PhysicalControlsTuning,
        PhysicalTuning, SteeringTuning, SteeringWheelTuning, StickSpec, WheelFitTuning, WheelSpec,
        YokeSpec,
    },
    seats::{
        CalibrationTuning, DrivingViewTuning, GunnerSeatTuning, MountedRecoilTuning, MountedTuning,
    },
};

jc3vr_core::data_file! {
    /// The wingsuit's tuning file.
    pub static WINGSUIT: WingsuitFile = "wingsuit/wingsuit.toml";
}

jc3vr_core::data_file! {
    /// The parachute's handles' and ripcord's tuning file.
    pub static PARACHUTE: ParachuteFile = "parachute/handles.toml";
}

jc3vr_core::data_file! {
    /// The mounted guns' tuning file.
    pub static MOUNTED: MountedFile = "vehicles/mounted_guns.toml";
}

jc3vr_core::data_file! {
    /// The vehicles' tuning file.
    pub static VEHICLES: VehiclesTuning = "vehicles/driving.toml";
}

/// How the vehicles' hand controls sit, move, and steer, and how the driving view, the cockpit
/// calibration, and the helicopter skid behave. Lengths are metres, angles degrees, and times
/// seconds unless the key says otherwise; a share is a fraction from 0 to 1.
///
/// The vehicles' tuning file's root. The physical controls sit in the cockpit frame: the seated
/// character's body frame (+X right, +Y up, +Z back) with the eyes at the origin, given for a
/// right-handed layout and mirrored for a left-handed one (see the module docs).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VehiclesTuning {
    /// Where the hand controls of the driver's seat sit and how they move. Positions are metres
    /// from the seated character's eyes (+X right, +Y up, +Z back), given for a right-handed
    /// layout.
    ///
    /// The physical controls, short of the wheel settings the configuration holds.
    pub physical: PhysicalTuning,
    /// How the steering wheel turns under the hands and returns to centre.
    pub steering: SteeringTuning,
    /// How the sticks, the yoke, and the handlebars settle, let go, and turn.
    pub controls: ControlMotionTuning,
    /// When the haptic cues of the sticks and levers fire.
    pub cues: ControlCuesTuning,
    /// How the vehicle's own steering wheel and handlebars are found, and where the grips go on
    /// them.
    pub(crate) wheel_fit: WheelFitTuning,
    /// How Rico walks along a helicopter's skid.
    pub rail: RailTuning,
    /// The sizes the vehicle control markers and the wingsuit's arm guide are drawn at.
    pub(crate) guides: GuidesTuning,
    /// How the view is shifted to put the driver's hands on the controls. Its offsets are metres
    /// from the eyes, as the controls' positions.
    pub driving_view: DrivingViewTuning,
    /// The cockpit calibration's countdown and how long its result lasts.
    pub calibration: CalibrationTuning,
    /// When a sudden change of the occupied vehicle's speed is logged.
    pub(crate) impacts: ImpactLogTuning,
    /// When walking into an open doorway enters the vehicle.
    pub(crate) doorway: DoorwayTuning,
    /// How the hand turns a turret that the driver sits in, such as a tank's.
    pub(crate) gunner: GunnerTuning,
}

impl Data for VehiclesTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.physical.validate()?;
        self.steering.validate()?;
        self.controls.validate()?;
        self.cues.validate()?;
        self.wheel_fit.validate()?;
        self.rail.validate()?;
        self.guides.validate()?;
        self.driving_view.validate()?;
        self.calibration.validate()?;
        self.impacts.validate()?;
        self.doorway.validate()?;
        self.gunner.validate()
    }
}

/// How the hand turns a turret that the driver sits in, such as a tank's.
///
/// The driver's own turret (`vehicles::driving::gunner`): it carries his view and his hand, so how far
/// off the gun's line he points sets how fast it turns.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GunnerTuning {
    /// How fast the turret turns for each degree the hand points off the gun's line, degrees per
    /// second. Higher brings the gun round sooner and makes a fine aim harder.
    pub(crate) follow_per_s: f32,
    /// How far off the gun's line the hand may point without turning the turret, degrees.
    pub(crate) still_deg: f32,
    /// How far to either side of the gun's line the hand may point and still aim, degrees. Past it the
    /// gun stays where it is.
    pub(crate) cone_yaw_deg: f32,
    /// How far up the hand may point and still aim, degrees.
    pub(crate) cone_up_deg: f32,
    /// How far down the hand may point and still aim, degrees. A resting hand points lower.
    pub(crate) cone_down_deg: f32,
    /// The farthest the turret may be sent ahead of where it is, degrees, for one that turns slower than
    /// the hand asks.
    pub(crate) lead_deg: f32,
    /// How far off the point is that a gun aims at before the hand has aimed it, metres.
    pub(crate) level_reach_m: f32,
    /// How near the driver's heading must be to the turret's for him to be sitting in it, degrees.
    pub(crate) rides_within_deg: f32,
    /// The longest a tick may take for the turret to go on turning, seconds. After a longer one, such as a
    /// menu's, it starts from where it is.
    pub(crate) longest_tick_s: f32,
}

impl GunnerTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("gunner.follow_per_s", self.follow_per_s, 100.0)?;
        nonnegative("gunner.still_deg", self.still_deg, 45.0)?;
        positive("gunner.cone_yaw_deg", self.cone_yaw_deg, 180.0)?;
        positive("gunner.cone_up_deg", self.cone_up_deg, 90.0)?;
        positive("gunner.cone_down_deg", self.cone_down_deg, 90.0)?;
        positive("gunner.lead_deg", self.lead_deg, 90.0)?;
        positive("gunner.level_reach_m", self.level_reach_m, 10_000.0)?;
        positive("gunner.rides_within_deg", self.rides_within_deg, 45.0)?;
        positive("gunner.longest_tick_s", self.longest_tick_s, 1.0)
    }
}

/// When a sudden change of the occupied vehicle's speed is logged.
///
/// The log line of `vehicles::impact`, for a vehicle that stops dead or is thrown.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImpactLogTuning {
    /// The smallest change of the occupied vehicle's velocity between two input ticks that is
    /// logged, metres per second.
    pub(crate) change_mps: f32,
}

impl ImpactLogTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("impacts.change_mps", self.change_mps, 100.0)
    }
}

/// When walking into an open doorway enters the vehicle.
///
/// The doorway entry (`vehicles::doorway`): a front door's box as it sat latched is the doorway once
/// the door hangs open, and a player on foot who stands at it, faces in, and pushes the stick in
/// clicks the game's entry.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DoorwayTuning {
    /// How far outside the closed door's face Rico may stand and still be in the doorway, metres.
    ///
    /// Measured to his middle, whose capsule stops against a car's side at about 0.4.
    pub(crate) reach_m: f32,
    /// How far past either end of the doorway Rico may stand and still be in it, metres.
    pub(crate) margin_m: f32,
    /// How far above or below the doorway's middle Rico's feet may be and still stand in it,
    /// metres.
    pub(crate) height_m: f32,
    /// How far from straight into the vehicle the view and the stick may point, degrees.
    pub(crate) facing_deg: f32,
    /// How far the stick must be pushed, from 0 to 1, to walk in.
    pub(crate) push: f32,
    /// How long Rico must keep walking into the doorway before he enters, seconds.
    pub(crate) dwell_s: f32,
    /// How long after asking to enter the doorway asks again while Rico keeps walking in, seconds.
    ///
    /// The game drops a press its entry conditions refuse, such as one with Rico a step too far
    /// along.
    pub(crate) retry_s: f32,
    /// How far the door must stand open, degrees.
    pub(crate) min_open_deg: f32,
    /// A door that opens less far than that counts as open within this of the end of its travel,
    /// degrees.
    pub(crate) stop_margin_deg: f32,
    /// How far from Rico a vehicle's box may be for its doors to be looked at, metres.
    pub(crate) discovery_m: f32,
    /// How many of the world's body slots the search for vehicles walks each tick.
    pub(crate) walk_budget: u32,
    /// The most vehicles near Rico whose doors are looked at.
    pub(crate) max_vehicles: usize,
}

impl DoorwayTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("doorway.reach_m", self.reach_m, 3.0)?;
        nonnegative("doorway.margin_m", self.margin_m, 2.0)?;
        positive("doorway.height_m", self.height_m, 4.0)?;
        range("doorway.facing_deg", self.facing_deg, 1.0, 90.0)?;
        range("doorway.push", self.push, 0.05, 1.0)?;
        nonnegative("doorway.dwell_s", self.dwell_s, 2.0)?;
        positive("doorway.retry_s", self.retry_s, 5.0)?;
        range("doorway.min_open_deg", self.min_open_deg, 1.0, 90.0)?;
        nonnegative("doorway.stop_margin_deg", self.stop_margin_deg, 30.0)?;
        positive("doorway.discovery_m", self.discovery_m, 30.0)?;
        range(
            "doorway.walk_budget",
            self.walk_budget as f32,
            1.0,
            100_000.0,
        )?;
        range("doorway.max_vehicles", self.max_vehicles as f32, 1.0, 64.0)
    }
}

/// How the wingsuit is flown with the arms: steering, the poses that open and close it, the
/// evade, and the take-off.
///
/// The wingsuit tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WingsuitFile {
    /// How the spread arms steer the wingsuit.
    pub arm_steering: ArmSteeringTuning,
    /// The arm poses that open the wingsuit, close it, and brake. Distances are shares of the
    /// calibrated arm span.
    pub wingsuit_gestures: WingsuitGesturesTuning,
    /// The wingsuit's evade, thrown with a quick bank of the arms.
    pub wingsuit_evade: WingsuitEvadeTuning,
    /// How the wingsuit's take-off from the ground is held.
    pub take_off: TakeOffTuning,
}

impl Data for WingsuitFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.arm_steering.validate()?;
        self.wingsuit_gestures.validate()?;
        self.wingsuit_evade.validate()?;
        self.take_off.validate()
    }
}

/// How the parachute's steering handles and the ripcord are reached and pulled.
///
/// The parachute tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParachuteFile {
    /// The parachute's steering handles above the shoulders.
    pub parachute_handles: ParachuteHandlesTuning,
    /// How long the parachute's held handles and the game's canopy readings are trusted, and how a free
    /// handle's cord is drawn.
    pub parachute_rig: ParachuteRigTuning,
    /// The ripcord at the hip that opens the parachute.
    pub ripcord: RipcordTuning,
}

impl Data for ParachuteFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.parachute_handles.validate()?;
        self.parachute_rig.validate()?;
        self.ripcord.validate()
    }
}

/// How the mounted guns are grabbed, aimed, kicked, and torn off, and how the gunner's seat is
/// taken.
///
/// The mounted guns tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MountedFile {
    /// How the mounted guns are grabbed, aimed by hand, and torn off their mounts.
    pub mounted: MountedTuning,
    /// How stepping onto a vehicle's gunner spot takes the gunner's seat.
    pub(crate) gunner_seat: GunnerSeatTuning,
}

impl Data for MountedFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.mounted.validate()?;
        self.gunner_seat.validate()
    }
}

/// The sizes the vehicle guides are drawn at: the markers on a control's grab point, the yoke and
/// stick shapes, and the wingsuit's arm guide.
///
/// See [`crate::vehicles::begin`], [`crate::vehicles::driving::physical`], and
/// [`crate::vehicles::wingsuit`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GuidesTuning {
    /// The marker on a vehicle control's grab point, metres.
    pub(crate) control_mark_m: f32,
    /// How much of the yoke's column is drawn ahead of its hub, metres.
    pub(crate) yoke_column_m: f32,
    /// How far below a stick's top its shaft is drawn, metres.
    pub(crate) stick_shaft_m: f32,
    /// The wingsuit guide's rings' diameter, metres.
    pub(crate) wing_ring_m: f32,
    /// How wide the wingsuit guide's line between the hands is drawn, metres.
    pub(crate) wing_line_m: f32,
}

impl GuidesTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("guides.control_mark_m", self.control_mark_m, 1.0)?;
        positive("guides.yoke_column_m", self.yoke_column_m, 2.0)?;
        positive("guides.stick_shaft_m", self.stick_shaft_m, 2.0)?;
        positive("guides.wing_ring_m", self.wing_ring_m, 1.0)?;
        positive("guides.wing_line_m", self.wing_line_m, 1.0)
    }
}

/// How Rico walks along a helicopter's skid: how far it reaches, how it holds his feet, and when
/// he steps off.
///
/// See [`crate::vehicles::rail`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailTuning {
    /// How far the skid's line reaches either way from where Rico lands on it, metres.
    pub half_length_m: f32,
    /// How far off the line, level, the feet go before Rico has stepped off, metres.
    pub(crate) step_off_m: f32,
    /// The sticky pull's time constant: the offset off the line closes at this rate, seconds.
    /// Longer is less sticky.
    pub(crate) pull_s: f32,
    /// The time constant that holds the feet at the skid's height, seconds.
    pub(crate) height_s: f32,
    /// The fastest walk the rail passes on, metres per second.
    pub(crate) max_walk_mps: f32,
    /// How far below the skid's line the feet go before the rail lets them go, metres.
    pub max_drop_m: f32,
    /// How long after the grapple attaches to a helicopter its skid is still the one Rico is
    /// stood on when he arrives at the door.
    ///
    /// How long after its arrival a noted airframe stands for the door side's.
    pub(crate) airframe_fresh_ms: u64,
    /// How long after the skid takes Rico it ignores that he is not on foot, so the fall he
    /// starts in does not drop him off.
    ///
    /// How long after the rail takes Rico the input tick's mode is trusted: the mode reads the
    /// fall the graph's exit starts until the first carried step lands him.
    pub(crate) mode_grace_ms: u64,
}

impl RailTuning {
    /// [`Self::airframe_fresh_ms`].
    pub(crate) fn airframe_fresh(&self) -> Duration {
        Duration::from_millis(self.airframe_fresh_ms)
    }

    /// [`Self::mode_grace_ms`].
    pub(crate) fn mode_grace(&self) -> Duration {
        Duration::from_millis(self.mode_grace_ms)
    }

    fn validate(&self) -> Result<(), Invalid> {
        positive("rail.half_length_m", self.half_length_m, 10.0)?;
        positive("rail.step_off_m", self.step_off_m, 5.0)?;
        nonnegative("rail.pull_s", self.pull_s, 10.0)?;
        nonnegative("rail.height_s", self.height_s, 10.0)?;
        positive("rail.max_walk_mps", self.max_walk_mps, 50.0)?;
        positive("rail.max_drop_m", self.max_drop_m, 10.0)?;
        millis("rail.airframe_fresh_ms", self.airframe_fresh_ms, 600_000)?;
        millis("rail.mode_grace_ms", self.mode_grace_ms, 60_000)
    }
}

/// Check that a duration in milliseconds is at most `max`.
fn millis(name: &str, value: u64, max: u64) -> Result<(), Invalid> {
    range(name, value as f32, 0.0, max as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        let tuning = VEHICLES.get();
        assert_eq!(tuning.validate(), Ok(()));
        assert_eq!(WINGSUIT.get().validate(), Ok(()));
        assert_eq!(PARACHUTE.get().validate(), Ok(()));
        assert_eq!(MOUNTED.get().validate(), Ok(()));
    }
}
