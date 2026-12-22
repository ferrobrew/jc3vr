//! The vehicle doors' tuning, read from the shipped `data/vehicles/doors.toml` ([`DOORS`]): the grip's
//! reach and unlatching pull, the box guess for a handle, the handle scan, the hinges of the doors
//! the hands opened, the palm's pressure on a door, and the tearing of a door off its hinge.
//! Distances are metres of the player's hand, scaled by the VR world scale where the code acts in
//! the world.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The vehicle doors' tuning file.
    pub static DOORS: DoorsTuning = "vehicles/doors.toml";
}

/// How the hands open, push, close, and tear off vehicle doors, hatches, and canopies.
///
/// The vehicle doors' tuning file's root. Lengths are metres of the player's hand, scaled by the VR
/// world scale where the code acts in the world; angles are degrees or radians as the key's suffix
/// says, speeds per second, and times seconds; a share is a fraction of a range, in `0..=1`.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoorsTuning {
    /// How a hand takes hold of a door and pulls it open past its latch.
    pub grip: GripTuning,
    /// Where a door's handle is guessed to be when the game's data has none.
    pub handle: HandleGuessTuning,
    /// How the doors near the hands are found.
    pub scan: ScanTuning,
    /// How an opened door swings, settles, and latches shut again.
    pub(crate) hinge: HingeTuning,
    /// How a palm pressing on a door, without gripping it, opens or pushes it.
    pub pressure: PressureTuning,
    /// How a door is torn off its hinge with a yank, a hard pull, or a push past its limit.
    pub tearing: TearTuning,
}

impl Data for DoorsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.grip.validate()?;
        self.handle.validate()?;
        self.scan.validate()?;
        self.hinge.validate()?;
        self.pressure.validate()?;
        self.tearing.validate()
    }
}

/// How a hand takes hold of a door and pulls it open past its latch.
///
/// How a palm takes a door and undoes its latch (see
/// [`crate::controllers::physical_hands::doors`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GripTuning {
    /// How far outside a door's box a palm still reaches it, metres.
    pub(crate) box_reach_m: f32,
    /// How far from a door's handle a palm can be and still take the door, metres.
    ///
    /// Whatever the reach's rays hit.
    pub handle_reach_m: f32,
    /// Where on a closed door the grabbable handle area starts, as a share of the way from the
    /// hinge to the far edge, `0..=1`. Used where the door has no known handle.
    ///
    /// A grip nearer the hinge than this takes nothing.
    pub(crate) handle_share: f32,
    /// How far outside a door's box a ray hit still counts as on the door's panel, metres.
    pub(crate) panel_slack_m: f32,
    /// How far above a shut side door's handle a grip climbs the vehicle rather than takes the
    /// door, metres: the window frame and the door's top edge, where a hand holds on to climb.
    ///
    /// Measured along the vehicle's up axis from the handle to the point of the door's box the palm
    /// reaches. An open door is taken anywhere, and a canopy, a hood, or a trunk is not affected.
    pub(crate) climb_above_handle_m: f32,
    /// How far a hand gripping a closed door must pull it outward before the latch gives, metres.
    /// A palm pressing a closed door from inside opens it after the same movement.
    pub unlatch_pull_m: f32,
    /// How far a hand gripping a latched door may stray from where it took hold before it slips
    /// off, metres.
    ///
    /// A hand that drifts this far while the latch still holds lets the door go still latched,
    /// rather than opening it and handing it to a hold already out of reach.
    pub(crate) slip_distance_m: f32,
    /// How long a hand holding an unlatched door waits for the game to free the door before it lets
    /// go, seconds.
    ///
    /// The wait is for the game to publish the door's loose body.
    pub(crate) body_wait_s: f32,
}

/// Where a door's handle is guessed to be when the game's data has none.
///
/// Where a door's box puts its handle when the embedded table has none (see
/// [`crate::controllers::physical_hands::doors::geometry::DoorBox::handle`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandleGuessTuning {
    /// How near one end of the door its origin must be for that end to count as the hinge, as a
    /// share of the door's width, `0..0.5`.
    ///
    /// The share of the door's run within which the part's origin counts as at one end.
    pub(crate) pivot_near_end: f32,
    /// How far in from the edge across from the hinge the handle sits, as a share of the door's
    /// width.
    pub inset: f32,
}

/// How the doors near the hands are found.
///
/// The doors near the hands, offered by their handles (see
/// [`crate::controllers::physical_hands::doors::scan`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScanTuning {
    /// How far from a palm vehicles are looked for whose doors it might reach, metres.
    ///
    /// Past the end of the longest vehicle's door from its middle.
    pub near_m: f32,
    /// The most vehicles looked at each tick, a limit for a crowded street.
    pub(crate) max_vehicles: usize,
    /// How far from a palm a door out of reach is still noted, metres.
    pub(crate) noted_m: f32,
    /// The most door handles a hand records for the grab view per tick.
    pub(crate) max_handles_seen: usize,
    /// The most door notes a hand keeps per tick.
    pub(crate) max_notes: usize,
    /// How far past the handle the search for a latched door's vehicle reaches, metres.
    ///
    /// The casts that find a latched door's vehicle body reach this far; a canopy's casts reach as
    /// far past the surface.
    pub(crate) cast_past_m: f32,
}

/// How an opened door swings, settles, and latches shut again.
///
/// The hinges of the doors the hands opened (see
/// [`crate::controllers::physical_hands::doors::hinge`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HingeTuning {
    /// How fast a swinging door must be closing to latch shut once it is nearly closed, degrees per
    /// second.
    ///
    /// The closing speed past which a free door within the controller's latch angle latches. The
    /// controller's own is a tenth of a typical shove.
    pub(crate) latch_speed_deg_s: f32,
    /// How long a free door must rest within the latch angle before it latches, seconds.
    pub settle_s: f32,
    /// How quickly a swinging side door slows down, per second. Higher stops it sooner.
    ///
    /// The free side door's damping: its velocities fall by `e` each `1 / damping_per_s` seconds.
    pub damping_per_s: f32,
    /// How far open a lid, such as a boot or bonnet, must be to stay where it is left, as a share
    /// of its travel, `0..=1`.
    pub(crate) strut_fraction: f32,
    /// The fastest a lid may open and still be held where it is, radians per second; faster, it was
    /// thrown open and carries on.
    ///
    /// The lid is held by the strut. A supported canopy closing faster than this yields.
    pub(crate) strut_rising_rad_s: f32,
    /// The fastest a nearly closed door may swing and still count as resting, radians per second.
    /// A canopy counts as still below the same speed.
    ///
    /// Applies to a door within the latch angle; the canopy is a yielding one.
    pub(crate) resting_rad_s: f32,
    /// How close to its hinge's largest angle a held door counts as standing at it, degrees.
    ///
    /// A held door that reaches it is noted once in the log, so that a door that stops against its
    /// hinge is told from one that something else stops, and a canopy let go there settles against
    /// its stop before its support may yield.
    pub(crate) limit_margin_deg: f32,
    /// How an aircraft canopy stays open where it is left and gives way to a palm.
    pub canopy: CanopyTuning,
    /// When an open door is held where it stands while Rico climbs in past it.
    pub(crate) entry: EntryHoldTuning,
}

/// When an open door is held where it stands while Rico climbs in past it.
///
/// The hold of a vehicle's open doors through an entry (see
/// [`crate::controllers::physical_hands::doors::hinge::entry`]). A drift from the pose is pulled
/// back as a canopy's is.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EntryHoldTuning {
    /// How far a door must stand open to be held rather than opened further by the game, degrees.
    pub(crate) min_open_deg: f32,
    /// How long after an entry is asked for the doors are held for it to begin, seconds.
    pub(crate) start_s: f32,
    /// How long Rico must be out of the entry before the doors are let go, seconds.
    ///
    /// An entry in several parts leaves the graph's entering state for a tick between them.
    pub(crate) settle_s: f32,
}

/// How an aircraft canopy stays open where it is left and gives way to a palm.
///
/// The support that holds an aircraft canopy open where it is left, and how it yields to a palm.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CanopyTuning {
    /// The least time a canopy gives way after a palm pushes it, seconds.
    pub yield_s: f32,
    /// How long a canopy that gave way must be still before it is held again, seconds.
    pub(crate) quiet_s: f32,
    /// How strongly a drifting canopy is pulled back to where it was left, per second.
    pub(crate) restore_per_s: f32,
    /// The fastest the pull back moves the canopy, metres per second.
    pub(crate) restore_mps: f32,
    /// The fastest the pull back turns the canopy, radians per second.
    pub(crate) restore_rad_s: f32,
    /// How long a canopy let go at its hinge's largest angle is held still before it may yield to
    /// a hard closing, seconds.
    ///
    /// The stop pushes a canopy let go against it back the way it came, which reads as closing;
    /// in this time that rebound is held rather than taken for a push shut.
    pub(crate) release_settle_s: f32,
}

/// How a palm pressing on a door, without gripping it, opens or pushes it.
///
/// An ungripped palm pressing a door: from inside a closed door to undo its latch, and on an open
/// door to push it (see [`crate::controllers::physical_hands::doors::pressure`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PressureTuning {
    /// How far from the palm a door may be and still be pressed, metres.
    ///
    /// The contact query's hit distance: a wider follow-through than a new grip's.
    pub reach_m: f32,
    /// The longest frame a press is measured over, seconds; a longer one, such as a hitch, starts
    /// the press again.
    pub max_dt_s: f32,
    /// How long a press keeps its progress when the palm briefly loses contact, seconds.
    ///
    /// A missed palm probe.
    pub(crate) contact_grace_s: f32,
    /// How far the palm may slide along the vehicle and still be at the same contact, metres.
    ///
    /// Measured in the vehicle's frame.
    pub(crate) gap_drift_m: f32,
    /// How far either side of the door's panel the check that the palm is still touching it
    /// reaches, metres.
    ///
    /// The ray that proves a retained contact.
    pub(crate) proof_depth_m: f32,
    /// The slowest opening a palm's pull gives the door, metres per second.
    pub(crate) min_open_mps: f32,
    /// The fastest opening a palm's pull gives the door, metres per second.
    pub(crate) max_open_mps: f32,
    /// The largest impulse an opening gives the door, newton seconds.
    pub(crate) max_impulse_ns: f32,
    /// How directly a pressed face must point into the vehicle to count as the door's inside, as a
    /// cosine; a face turned further out is the outside.
    ///
    /// The largest cosine between the hit's normal and the door's outward direction for the hit to
    /// be on the door's inner face.
    pub(crate) inner_face_max_cos: f32,
    /// How far the palm may draw back inward from the door between two ticks and keep its contact,
    /// metres.
    pub(crate) retreat_m: f32,
    /// The fastest a palm's push swings an open door, metres per second.
    pub(crate) max_push_mps: f32,
    /// How far in front of an open door's face the palm may be and still push it, metres.
    pub(crate) push_depth_m: f32,
}

/// How a door is torn off its hinge with a yank, a hard pull, or a push past its limit.
/// Distances and speeds are in the player's own metres.
///
/// Deliberate tearing of a detachable door off its hinge after an open grip settles (see
/// [`crate::controllers::physical_hands::doors::tearing`]).
///
/// The lags are measured above the grip's settled lag, the lag it held while it settled: a heavy
/// door held through a joint hangs a few centimetres off the hand, and a door taken by a reach
/// sits wherever the hand stopped, so a settled grip need not be a close one.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TearTuning {
    /// How long a grip on a door must hold steady before a tearing gesture can start, seconds.
    ///
    /// The grip's lag must hold steady.
    pub settle_s: f32,
    /// The fastest the hand's distance from its grip point may change for the grip to count as
    /// steady, metres per second.
    pub settle_speed_mps: f32,
    /// How far the pull may turn away from its settled direction and still count as the same
    /// gesture, as a cosine; a sharper turn starts it again.
    ///
    /// The smallest cosine between the lag's direction and the direction it settled in.
    pub(crate) direction_cos: f32,
    /// How far a yank must pull the hand away from the door's grip point, metres.
    pub(crate) yank_lag_m: f32,
    /// How fast the hand must pull away from the door for a yank, metres per second.
    ///
    /// How fast the lag must grow: a pull a player makes on a door that does not give.
    pub(crate) yank_speed_mps: f32,
    /// How far a hard pull must hold the hand away from the door's grip point, however fast it got
    /// there, metres.
    ///
    /// The lag above the settled lag. Short of the distance at which a hand's body lets go of what
    /// it is joined to.
    pub(crate) wrench_lag_m: f32,
    /// How long a hard pull must hold its lag, seconds.
    pub(crate) wrench_s: f32,
    /// How much of a pull may go along the door's free swing and still count toward tearing,
    /// `0..=1`.
    ///
    /// The share of the lag along the door's free swing above which a yank or a hard pull does not
    /// count away from the hinge's limits: there the door would swing with the hand, and a lag is
    /// a heavy door catching up rather than the hinge holding it.
    pub(crate) free_swing_share: f32,
    /// How far past the opening limit a push must carry the hand, metres.
    pub(crate) push_lag_m: f32,
    /// How long a push must last, seconds.
    pub(crate) push_hold_s: f32,
    /// How hard a push must strain the grip to count, `0..=1`.
    ///
    /// The grip load of a push.
    pub(crate) push_load: f32,
    /// How near its opening limit the door must be for a push to count, radians.
    pub(crate) limit_margin_rad: f32,
    /// The longest frame a gesture is measured over, seconds; a longer one, such as a hitch, starts
    /// it again.
    pub max_dt_s: f32,
}

/// The largest distance any of the doors' reaches may span, metres.
const MAX_REACH_M: f32 = 10.0;

/// The largest time any of the doors' waits and windows may span, seconds.
const MAX_TIME_S: f32 = 30.0;

/// The largest count any of the doors' per-tick bounds may take.
const MAX_COUNT: usize = 1024;

impl GripTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("grip.box_reach_m", self.box_reach_m, MAX_REACH_M)?;
        positive("grip.handle_reach_m", self.handle_reach_m, MAX_REACH_M)?;
        range("grip.handle_share", self.handle_share, 0.0, 1.0)?;
        nonnegative("grip.panel_slack_m", self.panel_slack_m, MAX_REACH_M)?;
        nonnegative(
            "grip.climb_above_handle_m",
            self.climb_above_handle_m,
            MAX_REACH_M,
        )?;
        positive("grip.unlatch_pull_m", self.unlatch_pull_m, MAX_REACH_M)?;
        positive("grip.slip_distance_m", self.slip_distance_m, MAX_REACH_M)?;
        nonnegative("grip.body_wait_s", self.body_wait_s, MAX_TIME_S)
    }
}

impl HandleGuessTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("handle.pivot_near_end", self.pivot_near_end, 0.0, 0.5)?;
        range("handle.inset", self.inset, 0.0, 1.0)
    }
}

impl ScanTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("scan.near_m", self.near_m, 100.0)?;
        count("scan.max_vehicles", self.max_vehicles)?;
        nonnegative("scan.noted_m", self.noted_m, MAX_REACH_M)?;
        count("scan.max_handles_seen", self.max_handles_seen)?;
        count("scan.max_notes", self.max_notes)?;
        positive("scan.cast_past_m", self.cast_past_m, MAX_REACH_M)
    }
}

impl HingeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("hinge.latch_speed_deg_s", self.latch_speed_deg_s, 10_000.0)?;
        nonnegative("hinge.settle_s", self.settle_s, MAX_TIME_S)?;
        nonnegative("hinge.damping_per_s", self.damping_per_s, 1000.0)?;
        range("hinge.strut_fraction", self.strut_fraction, 0.0, 1.0)?;
        nonnegative("hinge.strut_rising_rad_s", self.strut_rising_rad_s, 100.0)?;
        positive("hinge.resting_rad_s", self.resting_rad_s, 100.0)?;
        nonnegative("hinge.limit_margin_deg", self.limit_margin_deg, 90.0)?;
        let canopy = &self.canopy;
        nonnegative("hinge.canopy.yield_s", canopy.yield_s, MAX_TIME_S)?;
        nonnegative("hinge.canopy.quiet_s", canopy.quiet_s, MAX_TIME_S)?;
        nonnegative("hinge.canopy.restore_per_s", canopy.restore_per_s, 1000.0)?;
        nonnegative("hinge.canopy.restore_mps", canopy.restore_mps, 100.0)?;
        nonnegative("hinge.canopy.restore_rad_s", canopy.restore_rad_s, 100.0)?;
        let entry = &self.entry;
        range("hinge.entry.min_open_deg", entry.min_open_deg, 1.0, 90.0)?;
        positive("hinge.entry.start_s", entry.start_s, MAX_TIME_S)?;
        nonnegative("hinge.entry.settle_s", entry.settle_s, MAX_TIME_S)
    }
}

impl PressureTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("pressure.reach_m", self.reach_m, MAX_REACH_M)?;
        positive("pressure.max_dt_s", self.max_dt_s, MAX_TIME_S)?;
        nonnegative("pressure.contact_grace_s", self.contact_grace_s, MAX_TIME_S)?;
        nonnegative("pressure.gap_drift_m", self.gap_drift_m, MAX_REACH_M)?;
        positive("pressure.proof_depth_m", self.proof_depth_m, MAX_REACH_M)?;
        positive("pressure.max_open_mps", self.max_open_mps, 100.0)?;
        range(
            "pressure.min_open_mps",
            self.min_open_mps,
            0.0,
            self.max_open_mps,
        )?;
        nonnegative("pressure.max_impulse_ns", self.max_impulse_ns, 100_000.0)?;
        range(
            "pressure.inner_face_max_cos",
            self.inner_face_max_cos,
            -1.0,
            1.0,
        )?;
        nonnegative("pressure.retreat_m", self.retreat_m, MAX_REACH_M)?;
        nonnegative("pressure.max_push_mps", self.max_push_mps, 100.0)?;
        nonnegative("pressure.push_depth_m", self.push_depth_m, MAX_REACH_M)
    }
}

impl TearTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("tearing.settle_s", self.settle_s, MAX_TIME_S)?;
        nonnegative("tearing.settle_speed_mps", self.settle_speed_mps, 100.0)?;
        range("tearing.direction_cos", self.direction_cos, 0.0, 1.0)?;
        nonnegative("tearing.yank_lag_m", self.yank_lag_m, MAX_REACH_M)?;
        nonnegative("tearing.yank_speed_mps", self.yank_speed_mps, 100.0)?;
        nonnegative("tearing.wrench_lag_m", self.wrench_lag_m, MAX_REACH_M)?;
        nonnegative("tearing.wrench_s", self.wrench_s, MAX_TIME_S)?;
        range("tearing.free_swing_share", self.free_swing_share, 0.0, 1.0)?;
        nonnegative("tearing.push_lag_m", self.push_lag_m, MAX_REACH_M)?;
        nonnegative("tearing.push_hold_s", self.push_hold_s, MAX_TIME_S)?;
        range("tearing.push_load", self.push_load, 0.0, 1.0)?;
        nonnegative(
            "tearing.limit_margin_rad",
            self.limit_margin_rad,
            std::f32::consts::PI,
        )?;
        positive("tearing.max_dt_s", self.max_dt_s, MAX_TIME_S)
    }
}

/// Check that a per-tick bound admits at least one and at most [`MAX_COUNT`].
fn count(name: &str, value: usize) -> Result<(), Invalid> {
    if !(1..=MAX_COUNT).contains(&value) {
        return Err(Invalid(format!(
            "{name} must be in [1, {MAX_COUNT}], got {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(DOORS.get().validate(), Ok(()));
    }
}
