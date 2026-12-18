//! The grapple's tuning, read from the shipped `data/grapple/grapple.toml` ([`GRAPPLE`]): the comfort
//! filter on the head pose, the free hand's reach for the line, the least held length of any line,
//! the seat grapple, the lock, the physical grapple's pull, reel, tether retract, and hang swing,
//! the grapple button's gestures, and the yank.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range, vec3},
    data::Data,
};
use serde::Deserialize;

use crate::{
    controllers::yank::YankConfig,
    grapple::{
        line_grab::LineReach,
        physical::config::{LockTuning, PhysicalGrappleTuning},
        rope::RopeFloorTuning,
    },
};

jc3vr_core::data_file! {
    /// The grapple's tuning file.
    pub static GRAPPLE: GrappleTuning = "grapple/grapple.toml";
}

/// How the grapple pulls, swings, and lets go, how the view is kept steady while it pulls, and how
/// the hands work the line.
///
/// The grapple's tuning file's root. Lengths are metres, angles degrees, times seconds (or
/// milliseconds where the key ends in `_ms`), speeds metres per second, and accelerations named
/// `_g` multiples of gravity; a share or a retract is a fraction of a range, in `0..=1`.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrappleTuning {
    /// How the view is kept steady while the grapple turns and pulls the body.
    pub comfort: ComfortTuning,
    /// Where the free hand can take hold of the grapple line.
    pub line: LineReach,
    /// The shortest any grapple line can be pulled in to.
    pub(crate) rope: RopeFloorTuning,
    /// Firing the grapple from a vehicle seat.
    pub seat: SeatTuning,
    /// How a held grapple line pulls, swings, hangs, and breaks.
    pub lock: LockTuning,
    /// How pulling with the grapple hand reels, retracts tethers, and pumps a hang.
    pub physical: PhysicalGrappleTuning,
    /// The grapple button's taps, double taps, and holds.
    pub button: GrappleButtonTuning,
    /// What every yank gesture shares.
    pub yank: YankTuning,
    /// The yank that zips the player along an attached line: a sharp pull of the grapple hand
    /// toward the body.
    ///
    /// The grapple yank's detector. Acts only under the controller scheme.
    pub grapple_yank: YankConfig,
}

/// How the view is kept steady while the grapple turns and pulls the body.
///
/// The comfort filter on the head pose while the grapple owns the character
/// ([`crate::grapple`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComfortTuning {
    /// How long the view takes to ease back to the body's turn when the grapple ends, seconds,
    /// instead of snapping to it.
    ///
    /// The blend-out time constant, easing the body rotation accumulated over the reel back into
    /// the view. Under the yaw handoff this carries only the small pitch and roll residual.
    pub release_s: f32,
    /// How long the steadying takes to come in when the grapple starts, seconds; zero is
    /// instant.
    ///
    /// The blend-in time constant when the filter engages. The filter holds the frame the
    /// previous render composed with, so an instant engage (zero) is seamless; a ramp would only
    /// let the grapple's opening rotation leak through.
    pub(crate) engage_s: f32,
    /// How little of the steadying may be left before it switches off entirely, as a share.
    ///
    /// The blend below which a releasing filter snaps to fully disarmed. The release decay is
    /// exponential and never reaches zero; its rotational effect is long imperceptible here.
    pub(crate) disarm_factor: f32,
    /// How long the view may wait after a reel for the body to turn to face it, seconds, before it
    /// eases back instead.
    ///
    /// How long the post-reel yaw handoff may hold the view while the body turns toward it before
    /// falling back to the blend release (the body can be blocked from turning).
    pub(crate) handoff_timeout_s: f32,
    /// How close the body's facing must come to the view's after a reel for the turn to finish,
    /// degrees.
    ///
    /// The heading convergence below which the post-reel yaw handoff completes.
    pub(crate) handoff_converged_deg: f32,
    /// How long the facing to turn the body to after a reel is kept while waiting for the player to
    /// be on foot, seconds.
    ///
    /// How long a pending yaw-handoff heading stays valid awaiting an on-foot tick.
    pub(crate) retarget_fresh_s: f32,
    /// How far the head may jump against the body in one tick before the jump is taken as a
    /// landing or attach snap and hidden from the view, metres.
    ///
    /// The change in one tick of the head anchor's offset from the root beyond which the change
    /// is treated as a landing or attach snap and absorbed. The snap moves the head half a
    /// metre to a metre and a half against the root in one tick; a clip's own motion moves it a
    /// few centimetres a tick, and a canopy's opening up to about a quarter of a metre. The HMD's
    /// own tracking is unaffected.
    pub(crate) anchor_snap_m: f32,
    /// How long a hidden landing snap takes to ease back out of the view, seconds.
    pub(crate) anchor_snap_ease_s: f32,
    /// How far the head may jump against the body before it counts as a teleport and is shown as
    /// is rather than hidden, metres.
    ///
    /// Steps of the anchor's offset from the root beyond this are no animation: passed through,
    /// with the absorbed offset reset.
    pub(crate) anchor_teleport_m: f32,
    /// The most head movement that is ever hidden from the view, metres.
    ///
    /// The absorbed offset never exceeds this.
    pub(crate) anchor_offset_max_m: f32,
}

/// Firing the grapple from a vehicle seat.
///
/// The seat grapple ([`crate::grapple::seat`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatTuning {
    /// How long the hook may fly from the seat before it is called back, game seconds. The hook
    /// flies the grapple's range in well under a second.
    pub(crate) flight_s: f32,
    /// How far past the aimed point the check for what a seated grapple hits reaches, metres.
    ///
    /// How far past the seated aim's point the target's ray reaches.
    pub(crate) ray_past_m: f32,
    /// How near the aimed point a seated grapple's hit must be to count as that point, metres.
    ///
    /// How near the seated aim's point the ray's hit must be to stand for it.
    pub(crate) hit_within_m: f32,
}

/// The grapple button's taps, double taps, and holds.
///
/// The grapple button's gestures ([`crate::controllers::grapple_button`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrappleButtonTuning {
    /// How long a press may be held and still be a tap, seconds.
    pub tap_s: f32,
    /// How soon a second tap must follow a first for a double tap, seconds.
    pub(crate) double_tap_s: f32,
    /// How hard a hold of the button starts to tighten the line, `0..1`.
    ///
    /// The retract a tightening hold starts at.
    pub(crate) tighten_start: f32,
    /// How hard a held button tightens the line on its own, `0..1`; pulling with the hand tightens
    /// it further.
    ///
    /// The retract a tightening hold rises to on its own.
    pub(crate) tighten_held: f32,
    /// How long a held button takes to tighten the line fully, seconds.
    ///
    /// How long a tightening hold takes to rise to [`tighten_held`](Self::tighten_held).
    pub(crate) tighten_ramp_s: f32,
}

/// What every yank gesture shares.
///
/// What every yank detector shares ([`crate::controllers::yank`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct YankTuning {
    /// How far a yank may carry the hand outward from the head and still count, as a share of the
    /// pull.
    ///
    /// The most a yank's pull may carry the hand out from the head across the ground. A pull back
    /// along the line, down, or back and out past the side keeps the hand at about its distance
    /// from the head across the ground or brings it closer; an arm swung out to the side takes it
    /// well away.
    pub(crate) outward_share: f32,
}

impl Data for GrappleTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let comfort = &self.comfort;
        nonnegative("comfort.release_s", comfort.release_s, 10.0)?;
        nonnegative("comfort.engage_s", comfort.engage_s, 10.0)?;
        range("comfort.disarm_factor", comfort.disarm_factor, 0.0, 1.0)?;
        nonnegative("comfort.handoff_timeout_s", comfort.handoff_timeout_s, 10.0)?;
        nonnegative(
            "comfort.handoff_converged_deg",
            comfort.handoff_converged_deg,
            180.0,
        )?;
        nonnegative("comfort.retarget_fresh_s", comfort.retarget_fresh_s, 10.0)?;
        positive(
            "comfort.anchor_teleport_m",
            comfort.anchor_teleport_m,
            100.0,
        )?;
        range(
            "comfort.anchor_snap_m",
            comfort.anchor_snap_m,
            0.0,
            comfort.anchor_teleport_m,
        )?;
        positive(
            "comfort.anchor_snap_ease_s",
            comfort.anchor_snap_ease_s,
            10.0,
        )?;
        nonnegative(
            "comfort.anchor_offset_max_m",
            comfort.anchor_offset_max_m,
            10.0,
        )?;

        let line = &self.line;
        positive("line.max_ahead_m", line.max_ahead_m, 10.0)?;
        range("line.min_ahead_m", line.min_ahead_m, 0.0, line.max_ahead_m)?;
        nonnegative("line.far_margin_m", line.far_margin_m, 10.0)?;
        positive("line.take_m", line.take_m, 1.0)?;
        vec3("line.palm_from_wrist_m", line.palm_from_wrist_m, 0.5)?;

        positive("rope.min_held_length_m", self.rope.min_held_length_m, 10.0)?;

        let seat = &self.seat;
        positive("seat.flight_s", seat.flight_s, 60.0)?;
        nonnegative("seat.ray_past_m", seat.ray_past_m, 10.0)?;
        nonnegative("seat.hit_within_m", seat.hit_within_m, 10.0)?;

        let button = &self.button;
        positive("button.tap_s", button.tap_s, 10.0)?;
        positive("button.double_tap_s", button.double_tap_s, 10.0)?;
        range("button.tighten_start", button.tighten_start, 0.0, 1.0)?;
        range(
            "button.tighten_held",
            button.tighten_held,
            button.tighten_start,
            1.0,
        )?;
        positive("button.tighten_ramp_s", button.tighten_ramp_s, 60.0)?;

        range("yank.outward_share", self.yank.outward_share, 0.0, 10.0)?;
        self.grapple_yank.validate("grapple_yank")?;

        self.lock.validate()?;
        self.physical.validate()
    }
}

impl LockTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("lock.stiffness_per_s2", self.stiffness_per_s2, 10_000.0)?;
        nonnegative("lock.damping_per_s", self.damping_per_s, 1_000.0)?;
        positive("lock.max_accel_g", self.max_accel_g, 100.0)?;
        nonnegative("lock.break_stretch_m", self.break_stretch_m, 100.0)?;
        nonnegative("lock.reel_in_mps", self.reel_in_mps, 100.0)?;
        nonnegative("lock.min_length_m", self.min_length_m, 100.0)?;
        range("lock.reaction", self.reaction, 0.0, 1.0)?;
        positive("lock.hang_length_m", self.hang_length_m, 100.0)?;
        nonnegative("lock.coast_brake_g", self.coast_brake_g, 100.0)?;
        range(
            "lock.coast_strength_share",
            self.coast_strength_share,
            0.0,
            1.0,
        )?;
        nonnegative("lock.pay_out_take_in_m", self.pay_out_take_in_m, 10.0)?;
        nonnegative("lock.pay_out_mps", self.pay_out_mps, 100.0)?;
        positive(
            "lock.hang_swing_damping_s",
            self.hang_swing_damping_s,
            100.0,
        )?;
        nonnegative("lock.moving_hook_mps", self.moving_hook_mps, 100.0)?;
        nonnegative("lock.handback_for_s", self.handback_for_s, 10.0)?;
        range(
            "lock.handback_settle_s",
            self.handback_settle_s,
            0.0,
            self.handback_for_s,
        )?;
        range("lock.handback_carried", self.handback_carried, 0.0, 1.0)?;
        milliseconds("lock.entering_ms", self.entering_ms)?;
        milliseconds("lock.hang_wanted_ms", self.hang_wanted_ms)?;
        milliseconds("lock.hang_refused_ms", self.hang_refused_ms)?;
        range("lock.level_min", self.level_min, 0.0, 1.0)?;
        range(
            "lock.reel_pitch_max_deg",
            self.reel_pitch_max_deg,
            0.0,
            90.0,
        )?;

        let pump = &self.pump;
        nonnegative("lock.pump.accel_g", pump.accel_g, 10.0)?;
        positive("lock.pump.taut_m", pump.taut_m, 10.0)?;
        positive("lock.pump.max_step_m", pump.max_step_m, 10.0)?;
        positive("lock.pump.max_speed_mps", pump.max_speed_mps, 100.0)?;
        milliseconds("lock.pump.stale_ms", pump.stale_ms)?;
        milliseconds("lock.pump.frame_stale_ms", pump.frame_stale_ms)?;

        let swing = &self.swing;
        nonnegative("lock.swing.redirect_s", swing.redirect_s, 5.0)?;
        nonnegative("lock.swing.redirect_min_mps", swing.redirect_min_mps, 100.0)?;
        positive(
            "lock.swing.redirect_min_radius_m",
            swing.redirect_min_radius_m,
            100.0,
        )?;
        positive(
            "lock.swing.redirect_max_brake_g",
            swing.redirect_max_brake_g,
            1_000.0,
        )?;
        nonnegative("lock.swing.damping_per_s", swing.damping_per_s, 10.0)?;
        range("lock.swing.pitch_share", swing.pitch_share, 0.0, 1.0)?;
        range("lock.swing.pitch_max_deg", swing.pitch_max_deg, 0.0, 90.0)?;

        let clearance = &self.clearance;
        nonnegative("lock.clearance.clearance_m", clearance.clearance_m, 10.0)?;
        range(
            "lock.clearance.columns",
            clearance.columns as f32,
            2.0,
            64.0,
        )?;
        range("lock.clearance.far_share", clearance.far_share, 0.0, 1.0)?;
        nonnegative("lock.clearance.lift_m", clearance.lift_m, 10.0)?;
        nonnegative("lock.clearance.take_in_mps", clearance.take_in_mps, 100.0)?;

        let boost = &self.boost;
        range("lock.boost.fire", boost.fire, 0.0, 1.0)?;
        range("lock.boost.rest", boost.rest, 0.0, boost.fire)?;
        nonnegative("lock.boost.accel_g", boost.accel_g, 20.0)?;
        positive("lock.boost.burst_s", boost.burst_s, 5.0)?;
        range("lock.boost.repeat_s", boost.repeat_s, boost.burst_s, 10.0)?;
        nonnegative("lock.boost.effect_s", boost.effect_s, 5.0)?;

        milliseconds("lock.tether.convert_ms", self.tether.convert_ms)
    }
}

impl PhysicalGrappleTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let pull = &self.pull;
        nonnegative("physical.pull.speed_hold_s", pull.speed_hold_s, 10.0)?;
        nonnegative("physical.pull.relax_mps", pull.relax_mps, 10.0)?;

        let reel = &self.reel;
        positive("physical.reel.min_scale", reel.min_scale, 10.0)?;
        range(
            "physical.reel.max_scale",
            reel.max_scale,
            reel.min_scale,
            10.0,
        )?;
        positive("physical.reel.full_speed_mps", reel.full_speed_mps, 100.0)?;
        nonnegative("physical.reel.boost_s", reel.boost_s, 10.0)?;
        milliseconds("physical.reel.drive_max_age_ms", reel.drive_max_age_ms)?;

        let tether = &self.tether;
        positive("physical.tether.full_m", tether.full_m, 10.0)?;
        range(
            "physical.tether.deadzone_m",
            tether.deadzone_m,
            0.0,
            tether.full_m,
        )?;

        let swing = &self.swing;
        positive("physical.swing.full_mps", swing.full_mps, 100.0)?;
        range(
            "physical.swing.deadzone_mps",
            swing.deadzone_mps,
            0.0,
            swing.full_mps,
        )?;
        range("physical.swing.scale", swing.scale, -10.0, 10.0)?;
        nonnegative("physical.swing.max_scale", swing.max_scale, 10.0)?;
        nonnegative("physical.swing.smoothing_s", swing.smoothing_s, 10.0)?;

        milliseconds("physical.status_max_age_ms", self.status_max_age_ms)
    }
}

/// Check that a window of `value` milliseconds is at most a minute.
fn milliseconds(name: &str, value: u64) -> Result<(), Invalid> {
    nonnegative(name, value as f32, 60_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(GRAPPLE.get().validate(), Ok(()));
    }
}
