//! The hand climbing's and the push-up's tuning, read from the shipped `data/hands/climb.toml`
//! ([`CLIMB`]).

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
    published::{StepWindow, Window},
};
use serde::Deserialize;

use crate::controllers::physical_hands::climb::solve::MantleTuning;

jc3vr_core::data_file! {
    /// The hand climbing's and the push-up's tuning file.
    pub static CLIMB: ClimbTuning = "hands/climb.toml";
}

/// How the hands climb walls and ledges and push the player up off surfaces.
///
/// The climbing tuning file's root. Lengths are metres, masses kilograms, speeds metres per second,
/// and times seconds unless the key says milliseconds; step counts are simulation steps, and a
/// share is a fraction of a range, in `0..=1`.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClimbTuning {
    /// How an empty hand grips the world and climbs: the pull, the fling on letting go, and the
    /// mantle over a ledge.
    pub climb: HandClimbTuning,
    /// How pressing a hand down on a surface pushes the player up.
    pub vault: VaultTuning,
}

impl Data for ClimbTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.climb.validate()?;
        self.vault.validate()
    }
}

/// How an empty hand grips the world and climbs: the pull, the fling on letting go, and the mantle
/// over a ledge.
///
/// The hand climbing's tuning (see [`crate::controllers::physical_hands::climb`]): an empty hand
/// whose body touches the world grips it with the grip, the player's body moves against the hands'
/// motion, and the body is carried over a ledge the hands grip the top of once they have pulled it
/// near the top.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandClimbTuning {
    /// How far past the palm a surface may be for the grip to take it, metres of the player's hand.
    pub reach_m: f32,
    /// How far past the palm the surface of a vehicle or other heavy moving body may be for the
    /// grip to take it, metres of the player's hand: a vehicle's tyres, steps, and rails can stand
    /// proud of the shapes the grip's rays meet.
    ///
    /// For a climbable body that is not static ([`engine::climbable`]); never less than
    /// [`reach_m`](Self::reach_m).
    ///
    /// [`engine::climbable`]: crate::controllers::physical_hands::climb::engine::climbable
    pub vehicle_reach_m: f32,
    /// How fast a surface may pass a hand for the hand to catch it while the grapple carries the
    /// player, metres per second. The climb stops the player dead, so a catch at a reel's full speed
    /// would jolt the view harder than any arm could.
    pub line_max_speed_mps: f32,
    /// How fast a surface may pass a hand that has been closed for a while for it to catch it on the
    /// grapple's line, metres per second. A faster one is caught only by a hand that closes as it comes
    /// to it: a hand closed all through a swing would otherwise stop the player on the first wall it
    /// brushed, while one pressed to a wall he hangs against is there to hold on.
    pub line_fist_max_speed_mps: f32,
    /// How long after a hand catches a hold off the grapple the body still settles under the hands,
    /// seconds. The grapple holds the player slumped or pitched forward, and his view with him, so as
    /// he comes upright the hands he sees would leave the ones that hold on.
    pub catch_settle_s: f32,
    /// The share of what the hands are off by that a tick of that settling takes back, `0..=1`.
    pub catch_settle_gain: f32,
    /// The share of the gap between where the hands would have the body and where it is that one
    /// physics step closes, `0..=1`.
    pub gain: f32,
    /// The fastest the hands move the body, metres per second.
    pub max_speed_mps: f32,
    /// How far the body may lag behind where the hands would have it before the grips let go,
    /// metres.
    ///
    /// The case is a hand pulled much further than the body can follow, through a wall or out of
    /// reach.
    pub(crate) break_distance_m: f32,
    /// How upright a gripped surface must be to count as a wall the body climbs along rather than
    /// the top of a ledge, `0..=1`.
    ///
    /// The least level share of a gripped surface's normal for it to count as a face the body rises
    /// along, rather than a ledge's top ([`slope_follow`]).
    ///
    /// [`slope_follow`]: crate::controllers::physical_hands::climb::solve::slope_follow
    pub(crate) min_face_level: f32,
    /// The share of the climbing speed the body keeps when the last grip lets go, so that a pull
    /// flings the player.
    pub(crate) fling_scale: f32,
    /// The fastest fling, metres per second.
    pub(crate) max_fling_speed_mps: f32,
    /// How long the climbing speed a fling keeps is smoothed over, seconds.
    pub(crate) fling_smoothing_s: f32,
    /// How long a fling keeps carrying the body after the release, seconds, as a throw under
    /// gravity, until the player stands on something or grips again.
    pub(crate) fling_carry_s: f32,
    /// How fast a jump pushes the body straight out from a wall the hands hold without a ledge's
    /// top, level, metres per second.
    ///
    /// The push lets go of the wall, and the body leaves this fast out along the gripped faces'
    /// normal and [`HandClimbTuning::push_off_up_mps`] up, with a moving body's motion added, into
    /// the game's own fall, carried for [`HandClimbTuning::fling_carry_s`] as a fling is.
    pub(crate) push_off_out_mps: f32,
    /// How fast a jump's push off a wall carries the body up, metres per second.
    pub(crate) push_off_up_mps: f32,
    /// How far below the gripped top the feet may be for the mantle to start, metres.
    pub(crate) mantle_start_m: f32,
    /// How far above the gripped top the mantle lifts the feet before it carries the body over,
    /// metres.
    pub(crate) mantle_clearance_m: f32,
    /// How far short of the mantle's lift the feet may still be and go over the top rather than
    /// straight up, as a share of the lift, `0..=1`.
    ///
    /// The share of [`HandClimbTuning::mantle_clearance_m`] the feet may still be below where the
    /// mantle carries them and go over the top rather than straight up.
    pub(crate) mantle_over_below_clearance_share: f32,
    /// How far past the grip the mantle carries the body, metres.
    pub(crate) mantle_forward_m: f32,
    /// The mantle's speed, metres per second.
    pub(crate) mantle_speed_mps: f32,
    /// The least smoothed upward climbing speed for the mantle to start, metres per second, so that
    /// a twitch upward near a ledge does not start one.
    pub(crate) mantle_min_speed_mps: f32,
    /// How far the feet must have climbed since the climb started for the mantle to start while
    /// the player still stands on something, metres.
    pub(crate) mantle_min_climb_m: f32,
    /// How far past the ledge's top the mantle carries the feet before it lets them down onto it,
    /// metres.
    ///
    /// About the player capsule's radius.
    pub(crate) mantle_land_past_m: f32,
    /// How fast the mantle lets the feet down onto the ledge once they are over it, metres per
    /// second.
    pub(crate) mantle_land_speed_mps: f32,
    /// How close to where the mantle carries them the feet count as there, metres.
    pub(crate) mantle_arrived_m: f32,
    /// How far below the gripped top feet that stand count as on the ledge, metres.
    pub(crate) mantle_landed_below_m: f32,
    /// How far below the gripped top the feet may be for the hands drawing back on it to carry the
    /// body over, metres: about where the chest meets the edge.
    ///
    /// The hands on a ledge's top that draw back toward the body start the mantle from this low; a
    /// climb that only rises starts it from [`HandClimbTuning::mantle_start_m`].
    pub(crate) mantle_pull_start_m: f32,
    /// How far below the gripped top the feet may be for a jump to carry the body over, metres:
    /// about where they hang with the arms at full stretch.
    ///
    /// The press is the player's deliberate ask, so it reaches lower than the hands' pull does.
    pub(crate) mantle_jump_start_m: f32,
    /// How far below the gripped top there must be ground past the edge for the mantle to go over
    /// it, metres, so that a railing over a drop is not climbed over into it.
    ///
    /// Under where the mantle lets the feet down or where it ends
    /// ([`engine::ground_past`]).
    ///
    /// [`engine::ground_past`]: crate::controllers::physical_hands::climb::engine
    pub(crate) mantle_ground_drop_m: f32,
    /// How far above the gripped top the ground past the edge may already have risen, metres: a
    /// slope that climbs on behind the edge.
    pub(crate) mantle_ground_rise_m: f32,
    /// How many simulation steps in a row a mantle may make no headway before it gives up, held
    /// back by something over the ledge. The hands hold on where the body got to.
    pub(crate) mantle_stall_steps: u32,
    /// How far the hands on a ledge's top must draw back toward the body to pull it over, metres.
    ///
    /// Measured in the rig, along the way over the ledge, since the hand took hold; the furthest
    /// of the gripping hands counts.
    pub(crate) mantle_pull_m: f32,
    /// How many steps a mantle may take before it gives up, counted at the game's simulation tick.
    pub(crate) max_mantle_steps: u32,
    /// The least upward share of a gripped surface's normal for it to count as a ledge's top,
    /// `0..=1`.
    pub(crate) min_ledge_normal_y: f32,
    /// The climbing speed of the strongest tension pulse, metres per second.
    pub(crate) tension_full_speed_mps: f32,
    /// The least share of the tension pulse that pulses a gripping hand, `0..=1`.
    pub(crate) min_tension: f32,
    /// The lightest dynamic body a hand climbs, kilograms; a lighter one is a loose object.
    pub(crate) min_moving_mass_kg: f32,
    /// The fastest a gripped body's motion carries the climber, metres per second.
    pub(crate) max_carry_speed_mps: f32,
    /// How long the hands' latest grip reading stays fresh for the climb, milliseconds.
    ///
    /// How long a publish stays current for the input tick, which runs every frame.
    pub stale_after_ms: u64,
    /// How many simulation steps in a row may pass without a fresh grip reading before the grips
    /// let go.
    ///
    /// How many steps in a row may run without a publish, or with a gripping hand's body not
    /// acting, before the grips let go: the aim update runs every simulation tick, and a game
    /// pause stops the steps as well as the publishes.
    pub(crate) max_stale_steps: u32,
}

impl HandClimbTuning {
    /// [`HandClimbTuning::stale_after_ms`] as a freshness window.
    pub fn stale_after(&self) -> Window {
        Window::from_millis(self.stale_after_ms)
    }

    /// How many physics steps the palms' tick's last run stays current for a step: the step after
    /// it takes it, and [`HandClimbTuning::max_stale_steps`] more may run without another.
    pub(crate) fn publish_window(&self) -> StepWindow {
        StepWindow::new(u64::from(self.max_stale_steps) + 1)
    }

    /// The mantle's part of the tuning, for physics steps of `step_s` seconds.
    pub(crate) fn mantle(&self, step_s: f32) -> MantleTuning {
        MantleTuning {
            start_m: self.mantle_start_m,
            clearance_m: self.mantle_clearance_m,
            forward_m: self.mantle_forward_m,
            speed_mps: self.mantle_speed_mps,
            min_speed_mps: self.mantle_min_speed_mps,
            min_climb_m: self.mantle_min_climb_m,
            land_past_m: self.mantle_land_past_m,
            land_speed_mps: self.mantle_land_speed_mps,
            arrived_m: self.mantle_arrived_m,
            over_below_clearance_share: self.mantle_over_below_clearance_share,
            landed_below_m: self.mantle_landed_below_m,
            pull_start_m: self.mantle_pull_start_m,
            jump_start_m: self.mantle_jump_start_m,
            stall_steps: self.mantle_stall_steps,
            pull_m: self.mantle_pull_m,
            step_s,
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("climb.reach_m", self.reach_m, 1.0)?;
        range(
            "climb.vehicle_reach_m",
            self.vehicle_reach_m,
            self.reach_m,
            1.0,
        )?;
        nonnegative("climb.line_max_speed_mps", self.line_max_speed_mps, 200.0)?;
        nonnegative(
            "climb.line_fist_max_speed_mps",
            self.line_fist_max_speed_mps,
            200.0,
        )?;
        nonnegative("climb.catch_settle_s", self.catch_settle_s, 10.0)?;
        range("climb.catch_settle_gain", self.catch_settle_gain, 0.0, 1.0)?;
        range("climb.gain", self.gain, 0.0, 1.0)?;
        positive("climb.max_speed_mps", self.max_speed_mps, 100.0)?;
        positive("climb.break_distance_m", self.break_distance_m, 100.0)?;
        range("climb.min_face_level", self.min_face_level, 0.0, 1.0)?;
        nonnegative("climb.fling_scale", self.fling_scale, 10.0)?;
        nonnegative("climb.max_fling_speed_mps", self.max_fling_speed_mps, 100.0)?;
        nonnegative("climb.fling_smoothing_s", self.fling_smoothing_s, 10.0)?;
        nonnegative("climb.fling_carry_s", self.fling_carry_s, 10.0)?;
        nonnegative("climb.push_off_out_mps", self.push_off_out_mps, 20.0)?;
        nonnegative("climb.push_off_up_mps", self.push_off_up_mps, 20.0)?;
        nonnegative("climb.mantle_start_m", self.mantle_start_m, 10.0)?;
        nonnegative("climb.mantle_clearance_m", self.mantle_clearance_m, 2.0)?;
        range(
            "climb.mantle_over_below_clearance_share",
            self.mantle_over_below_clearance_share,
            0.0,
            1.0,
        )?;
        nonnegative("climb.mantle_forward_m", self.mantle_forward_m, 5.0)?;
        positive("climb.mantle_speed_mps", self.mantle_speed_mps, 20.0)?;
        nonnegative(
            "climb.mantle_min_speed_mps",
            self.mantle_min_speed_mps,
            20.0,
        )?;
        nonnegative("climb.mantle_min_climb_m", self.mantle_min_climb_m, 10.0)?;
        nonnegative("climb.mantle_land_past_m", self.mantle_land_past_m, 5.0)?;
        nonnegative(
            "climb.mantle_land_speed_mps",
            self.mantle_land_speed_mps,
            20.0,
        )?;
        positive("climb.mantle_arrived_m", self.mantle_arrived_m, 1.0)?;
        nonnegative(
            "climb.mantle_landed_below_m",
            self.mantle_landed_below_m,
            2.0,
        )?;
        range(
            "climb.mantle_pull_start_m",
            self.mantle_pull_start_m,
            self.mantle_start_m,
            10.0,
        )?;
        range(
            "climb.mantle_jump_start_m",
            self.mantle_jump_start_m,
            self.mantle_pull_start_m,
            10.0,
        )?;
        positive(
            "climb.mantle_ground_drop_m",
            self.mantle_ground_drop_m,
            10.0,
        )?;
        positive(
            "climb.mantle_ground_rise_m",
            self.mantle_ground_rise_m,
            10.0,
        )?;
        count(
            "climb.mantle_stall_steps",
            self.mantle_stall_steps.into(),
            1,
            10_000,
        )?;
        positive("climb.mantle_pull_m", self.mantle_pull_m, 2.0)?;
        count(
            "climb.max_mantle_steps",
            self.max_mantle_steps.into(),
            1,
            10_000,
        )?;
        range(
            "climb.min_ledge_normal_y",
            self.min_ledge_normal_y,
            0.0,
            1.0,
        )?;
        positive(
            "climb.tension_full_speed_mps",
            self.tension_full_speed_mps,
            100.0,
        )?;
        range("climb.min_tension", self.min_tension, 0.0, 1.0)?;
        nonnegative("climb.min_moving_mass_kg", self.min_moving_mass_kg, 1.0e6)?;
        nonnegative(
            "climb.max_carry_speed_mps",
            self.max_carry_speed_mps,
            1000.0,
        )?;
        count("climb.stale_after_ms", self.stale_after_ms, 1, 60_000)?;
        count(
            "climb.max_stale_steps",
            self.max_stale_steps.into(),
            0,
            1000,
        )
    }
}

/// How pressing a hand down on a surface pushes the player up, a small jump assist.
///
/// The push-up's tuning (see [`crate::controllers::physical_hands::vault`]): a hand body pressed
/// down on a surface lifts the player, a jump assist bounded by how far the hand presses and how
/// high the player has risen.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultTuning {
    /// The downward press left alone before it lifts, metres of the player's hand, so that a hand
    /// resting on a table lifts nothing.
    pub deadband_m: f32,
    /// The lifting speed per metre of press past the deadband, per second.
    pub stiffness_per_s: f32,
    /// The fastest lift, metres per second.
    pub(crate) max_lift_mps: f32,
    /// The least downward share of a press for it to lift, `0..=1`.
    pub(crate) min_vertical: f32,
    /// The highest the feet rise above where the push started, metres.
    pub(crate) max_rise_m: f32,
    /// How far above the feet a surface must be for a press on it to lift the player, metres.
    ///
    /// Metres of the game world: the ground the player stands on, and anything barely above it (a
    /// kerb, a step, the floor where the player's real floor sits a little lower than the game's),
    /// is never pushed on; a hand reaching down for something on the ground rests on it instead.
    pub(crate) min_height_m: f32,
    /// How long a press must last before it starts to lift, seconds. Longer makes a brushing hand
    /// less likely to lift the player.
    ///
    /// The press must stay past the deadband: a hand that brushes a surface on its way past, or
    /// lands on it with a moment's overshoot, lifts nothing, and a deliberate push lifts.
    pub hold_s: f32,
    /// The fastest the player may be falling for a push to lift them, metres per second.
    ///
    /// A player falling faster is never lifted, so that a fall is not stopped. Above zero, so that
    /// a player settling onto the ground or stepping down a slope still pushes up.
    pub(crate) fall_tolerance_mps: f32,
}

impl VaultTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("vault.deadband_m", self.deadband_m, 1.0)?;
        nonnegative("vault.stiffness_per_s", self.stiffness_per_s, 1000.0)?;
        nonnegative("vault.max_lift_mps", self.max_lift_mps, 20.0)?;
        range("vault.min_vertical", self.min_vertical, 0.0, 1.0)?;
        nonnegative("vault.max_rise_m", self.max_rise_m, 10.0)?;
        nonnegative("vault.min_height_m", self.min_height_m, 5.0)?;
        nonnegative("vault.hold_s", self.hold_s, 5.0)?;
        nonnegative("vault.fall_tolerance_mps", self.fall_tolerance_mps, 20.0)
    }
}

/// Check that the count `value` is in `[min, max]`.
fn count(name: &str, value: u64, min: u64, max: u64) -> Result<(), Invalid> {
    if !(min..=max).contains(&value) {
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
        assert_eq!(CLIMB.get().validate(), Ok(()));
    }
}
