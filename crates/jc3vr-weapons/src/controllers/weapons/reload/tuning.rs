//! The true reload's tuning, read from the shipped `data/weapons/reload.toml` ([`RELOAD`]), and the
//! switch it takes from the configuration ([`ReloadConfig`]).

use glam::Vec3;
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range, vec3},
    data::Data,
};
use serde::Deserialize;

use crate::controllers::weapons::reload::{
    config::ReloadConfig,
    plan::{LoadKind, ReloadPlan},
};

jc3vr_core::data_file! {
    /// The true reload's tuning file.
    pub static RELOAD: ReloadTuning = "weapons/reload.toml";
}

/// The true reload as the tuning file holds it: everything short of the switch, which the
/// configuration holds.
pub(crate) type ReloadTuning = Reload<()>;

/// How guns are reloaded by hand: ejecting, taking a magazine from the belt, seating it, and
/// working the action.
///
/// The true reload. Acts only under the controller scheme. `S` is the switch: `bool` as the reload
/// runs ([`Reload::of`]), and `()` in the file, which carries no switch; the switch is a setting.
/// Lengths in the knock and the zones are the gun model's metres.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reload<S = bool> {
    /// Reload by hand: the game's own reloads of the weapons the mod reloads are stopped, and a
    /// magazine is ejected, taken from the belt pouch, and seated in the well by hand, which
    /// chambers its first round.
    /// Off, the game's timed reload plays from the reload button as it does on a gamepad.
    #[serde(skip)]
    pub enabled: S,
    /// The longest press of the reload button that counts as a tap. The game holsters on a longer
    /// hold of the same button, so a hold never ejects.
    pub tap_s: f32,
    /// The longest gap between the two taps of a double tap on the reload button.
    ///
    /// Measured from the end of the first tap to the end of the second
    /// ([`DoubleTapDetector`](crate::controllers::weapons::reload::eject::DoubleTapDetector)).
    pub(crate) double_tap_gap_s: f32,
    /// Where the magazine well is on a gun with no known well, from the right wrist: -Z toward the
    /// fingers and +Y out of the back of the hand, mirrored for the left. Under the gun, just ahead
    /// of the grip.
    ///
    /// The offset is in the holding hand's wrist frame, for a weapon the wells table has no entry
    /// for.
    pub(crate) well_offset_m: Vec3,
    /// How far ahead of the closed hand the top of a held magazine sits, along where the hand points.
    pub(crate) held_top_m: f32,
    /// How far out of the palm a held magazine's centre line sits: about half a rifle magazine's
    /// depth, so it rests on the palm rather than sinking into it.
    ///
    /// The magazine's back lies in the palm. The grip's origin is about where Rico's palm is drawn,
    /// so a magazine centred on it sinks into the hand.
    pub(crate) held_palm_gap_m: f32,
    /// How close the top of a held magazine must come to the well for the well to catch it. Larger
    /// is more forgiving.
    ///
    /// A little more than a magazine's own width, since nothing stops the hand at the well as the
    /// gun would, and the hand and the well each carry a centimetre or two of tracking and
    /// placement error.
    pub(crate) capture_radius_m: f32,
    /// How far a held magazine may be turned from the well's axis and still catch, degrees.
    pub(crate) capture_angle_deg: f32,
    /// How far a caught magazine may stray from the well, sideways or back out, before the well lets
    /// it go, as a multiple of the catch distance.
    pub(crate) retain_radius_scale: f32,
    /// How fast a new magazine must be pushed into the well to knock the old one out, at the player's
    /// scale. A slower push is refused, since loading is gentler than a strike.
    ///
    /// The speed is of the held magazine's tip into the well's mouth while the old magazine is still
    /// in, along the well into the gun and relative to it.
    pub(crate) push_knock_mps: f32,
    /// How close a held round must come to a launcher's well for it to catch. Farther than a gun's,
    /// since a launcher's well is large and far from the grip hand.
    ///
    /// A launcher's well is a rocket tube's front or the UPU-210's cartridge bay.
    pub(crate) launcher_capture_radius_m: f32,
    /// How far a round held for a launcher may be turned from the well's axis and still catch,
    /// degrees.
    pub(crate) launcher_capture_angle_deg: f32,
    /// How far a caught magazine travels into the well to seat.
    pub(crate) seat_depth_m: f32,
    /// How deep a caught magazine must be, from the first to the second share of the seat depth, for
    /// letting go to seat it where it is rather than float it in.
    pub(crate) release_seat_shares: (f32, f32),
    /// How long a magazine taken from the pouch stays in the hand before it is dropped, seconds.
    pub timeout_s: f32,
    /// How long after seating a magazine the gun hand buzzes that the gun is ready to fire.
    pub(crate) ready_cue_delay_s: f32,
    /// How many buzzes the ready cue plays, and the seconds between their starts. Keep the gap longer
    /// than a buzz so they stay apart.
    pub(crate) ready_cue_pulses: (u32, f32),
    /// How long a gun's magazine stays empty before the game refills it, about as long as the game's
    /// own reload takes.
    ///
    /// See [`crate::controllers::weapons::reload::native`].
    pub(crate) refill_delay_ms: u64,
    /// The one-handed belt reload: pushing the gun's well down onto the belt pouch.
    pub belt: BeltTuning,
    /// How the slide, charging handle, bolt, and pump are worked by hand.
    pub action: ActionTuning,
    /// How ejected magazines lying in the world, rounds and all, are picked up.
    pub loose: LooseTuning,
    /// How a magazine is pulled out of the gun by hand.
    pub(crate) extraction: ExtractionTuning,
    /// How a magazine or round let go of near the well floats into it.
    pub float: FloatTuning,
    /// How striking the inserted magazine with a new one knocks it out.
    pub knock: KnockTuning,
    /// Where a hand can grab the magazine that is in the gun.
    pub zones: ZoneTuning,
    /// How a revolver's cylinder is flicked open, dumped, and shut.
    pub revolver: RevolverTuning,
    /// How the casings dumped from a revolver fall.
    pub(crate) casings: CasingsTuning,
    /// The outline at the well that shows where the magazine goes.
    pub guide: GuideTuning,
    /// How the game's own reloads are held off.
    pub gate: GateTuning,
}

impl Data for ReloadTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("tap_s", self.tap_s, 2.0)?;
        positive("double_tap_gap_s", self.double_tap_gap_s, 2.0)?;
        vec3("well_offset_m", self.well_offset_m, 0.5)?;
        nonnegative("held_top_m", self.held_top_m, 0.5)?;
        nonnegative("held_palm_gap_m", self.held_palm_gap_m, 0.2)?;
        positive("capture_radius_m", self.capture_radius_m, 0.5)?;
        range("capture_angle_deg", self.capture_angle_deg, 0.0, 90.0)?;
        range("retain_radius_scale", self.retain_radius_scale, 1.0, 10.0)?;
        positive("push_knock_mps", self.push_knock_mps, 10.0)?;
        positive(
            "launcher_capture_radius_m",
            self.launcher_capture_radius_m,
            1.0,
        )?;
        range(
            "launcher_capture_angle_deg",
            self.launcher_capture_angle_deg,
            0.0,
            90.0,
        )?;
        nonnegative("seat_depth_m", self.seat_depth_m, 0.5)?;
        let (seat_min, seat_max) = self.release_seat_shares;
        nonnegative("release_seat_shares.0", seat_min, 1.0)?;
        range("release_seat_shares.1", seat_max, seat_min.max(1.0), 10.0)?;
        positive("timeout_s", self.timeout_s, 600.0)?;
        nonnegative("ready_cue_delay_s", self.ready_cue_delay_s, 5.0)?;
        if self.ready_cue_pulses.0 > 16 {
            return Err(Invalid(format!(
                "ready_cue_pulses.0 must be at most 16, got {}",
                self.ready_cue_pulses.0
            )));
        }
        nonnegative("ready_cue_pulses.1", self.ready_cue_pulses.1, 2.0)?;
        milliseconds("refill_delay_ms", self.refill_delay_ms, 60_000)?;
        self.belt.validate()?;
        self.action.validate()?;
        self.loose.validate()?;
        self.extraction.validate()?;
        self.float.validate()?;
        self.knock.validate()?;
        self.zones.validate()?;
        self.revolver.validate()?;
        self.casings.validate()?;
        self.guide.validate()?;
        milliseconds("gate.stale_ms", self.gate.stale_ms, 10_000)
    }
}

impl Reload {
    /// The file's tuning with the switch `config` sets.
    pub fn of(config: &ReloadConfig) -> Self {
        RELOAD.get().with_switch(config.enabled)
    }

    /// The shipped tuning with the switch on.
    #[cfg(test)]
    pub(crate) fn shipped() -> Self {
        Self::of(&ReloadConfig::new())
    }
}

impl<S: Copy> Reload<S> {
    /// The tuning with a launcher's capture radius and angle in place of a gun's.
    pub(crate) fn launcher_capture(self) -> Self {
        Self {
            capture_radius_m: self.launcher_capture_radius_m,
            capture_angle_deg: self.launcher_capture_angle_deg,
            ..self
        }
    }

    /// The tuning a round for `plan`'s weapon is inserted with: a launcher's catches at the
    /// launcher capture radius and angle, and a stand-in round (a shell, or a revolver's ring of
    /// rounds) is held with its side in the palm, its axis as far out of the palm as the group's
    /// half width rather than a rifle magazine's.
    pub(crate) fn for_plan(self, plan: &ReloadPlan) -> Self {
        let tuning = if plan.launcher {
            self.launcher_capture()
        } else {
            self
        };
        Self {
            held_palm_gap_m: plan
                .round
                .map_or(tuning.held_palm_gap_m, |round| round.half_width_m()),
            // A speedloader seats as it meets the cylinder.
            seat_depth_m: if plan.load == LoadKind::Cylinder {
                0.0
            } else {
                tuning.seat_depth_m
            },
            ..tuning
        }
    }

    /// The tuning with the switch `enabled`.
    fn with_switch<T>(&self, enabled: T) -> Reload<T> {
        Reload {
            enabled,
            tap_s: self.tap_s,
            double_tap_gap_s: self.double_tap_gap_s,
            well_offset_m: self.well_offset_m,
            held_top_m: self.held_top_m,
            held_palm_gap_m: self.held_palm_gap_m,
            capture_radius_m: self.capture_radius_m,
            capture_angle_deg: self.capture_angle_deg,
            retain_radius_scale: self.retain_radius_scale,
            push_knock_mps: self.push_knock_mps,
            launcher_capture_radius_m: self.launcher_capture_radius_m,
            launcher_capture_angle_deg: self.launcher_capture_angle_deg,
            seat_depth_m: self.seat_depth_m,
            release_seat_shares: self.release_seat_shares,
            timeout_s: self.timeout_s,
            ready_cue_delay_s: self.ready_cue_delay_s,
            ready_cue_pulses: self.ready_cue_pulses,
            refill_delay_ms: self.refill_delay_ms,
            belt: self.belt,
            action: self.action,
            loose: self.loose,
            extraction: self.extraction,
            float: self.float,
            knock: self.knock,
            zones: self.zones,
            revolver: self.revolver,
            casings: self.casings,
            guide: self.guide,
            gate: self.gate,
        }
    }
}

/// How ejected magazines lying in the world, rounds and all, are picked up.
///
/// See [`crate::controllers::weapons::reload::loose`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LooseTuning {
    /// How near a dropped magazine a hand must come to pick it up.
    pub radius_m: f32,
    /// How far from the player a dropped magazine may be and still be picked up.
    pub range_m: f32,
    /// How far below its top a picked-up magazine is held, so the hand carries it by its body.
    pub half_length_m: f32,
    /// The fastest a picked-up magazine is pulled into the hand.
    pub(crate) max_carry_mps: f32,
    /// The fastest a picked-up magazine is turned to match the hand, radians per second.
    pub(crate) max_carry_turn_radps: f32,
    /// How long a dropped magazine is remembered.
    pub(crate) keep_s: f32,
}

impl LooseTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("loose.radius_m", self.radius_m, 1.0)?;
        positive("loose.range_m", self.range_m, 20.0)?;
        positive("loose.half_length_m", self.half_length_m, 0.5)?;
        positive("loose.max_carry_mps", self.max_carry_mps, 200.0)?;
        positive(
            "loose.max_carry_turn_radps",
            self.max_carry_turn_radps,
            200.0,
        )?;
        positive("loose.keep_s", self.keep_s, 3600.0)
    }
}

/// The one-handed belt reload: pushing the gun's well down onto the belt pouch.
///
/// See [`crate::controllers::weapons::reload::belt`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeltTuning {
    /// How far the gun may lean from upright for the belt reload: the magazine must point down at the
    /// belt, give or take a gun held at an angle at the hip.
    pub max_tilt_deg: f32,
    /// How near the pouch the gun's well must come. Wider than the pouch's own reach, since the
    /// magazine's base is out of sight beneath the gun.
    ///
    /// The push sphere is centred on the pouch.
    pub radius_m: f32,
    /// How far into that reach the well must be pushed to reload.
    pub depth_m: f32,
    /// How far outside that reach an upright gun shows the ring on the pouch that invites the push.
    pub approach_m: f32,
    /// How long after drawing a gun the belt reload waits, so drawing from the hip beside the pouch
    /// does not reload.
    pub(crate) after_draw_s: f32,
}

impl BeltTuning {
    fn validate(&self) -> Result<(), Invalid> {
        range("belt.max_tilt_deg", self.max_tilt_deg, 0.0, 180.0)?;
        positive("belt.radius_m", self.radius_m, 1.0)?;
        range("belt.depth_m", self.depth_m, 0.0, self.radius_m)?;
        nonnegative("belt.approach_m", self.approach_m, 2.0)?;
        nonnegative("belt.after_draw_s", self.after_draw_s, 10.0)
    }
}

/// How the slide, charging handle, bolt, and pump are worked by hand.
///
/// See [`crate::controllers::weapons::reload::chamber`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionTuning {
    /// How near the handle the other hand must close to grab it. A hand feeling for it lands a few
    /// centimetres off.
    ///
    /// While the gun waits on its action the handle is taken first within this reach
    /// ([`prefer_waiting_action`](crate::controllers::weapons::reload::chamber::prefer_waiting_action)).
    pub grab_radius_m: f32,
    /// How far the action must be pulled back to count, as a share of its travel.
    pub(crate) pull_fraction: f32,
    /// How close to its rest a pulled action must come back to count as returned, as a share of its
    /// travel.
    pub(crate) return_fraction: f32,
    /// How far the hand may stray from the gun's line before it lets go of the action.
    pub(crate) release_distance_m: f32,
    /// How far an action travels on a gun with no known travel.
    ///
    /// Used for an action the wells table gives none for.
    pub(crate) default_travel_m: f32,
    /// How long a released slide or charging handle takes to spring home from the rear.
    pub(crate) spring_s: f32,
    /// How far a bolt's handle turns up to unlock it.
    pub(crate) bolt_lift_deg: f32,
    /// How far a bolt's handle sticks out from the bolt.
    pub(crate) bolt_radius_m: f32,
    /// How much of the bolt's turn counts as turned all the way, from a half to one. The same share
    /// counts for turning it back down.
    pub(crate) lift_fraction: f32,
}

impl ActionTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("action.grab_radius_m", self.grab_radius_m, 1.0)?;
        positive("action.pull_fraction", self.pull_fraction, 1.0)?;
        range(
            "action.return_fraction",
            self.return_fraction,
            0.0,
            self.pull_fraction,
        )?;
        positive("action.release_distance_m", self.release_distance_m, 1.0)?;
        positive("action.default_travel_m", self.default_travel_m, 0.5)?;
        positive("action.spring_s", self.spring_s, 5.0)?;
        positive("action.bolt_lift_deg", self.bolt_lift_deg, 180.0)?;
        positive("action.bolt_radius_m", self.bolt_radius_m, 0.5)?;
        range("action.lift_fraction", self.lift_fraction, 0.5, 1.0)
    }
}

/// How a magazine is pulled out of the gun by hand.
///
/// Grip-and-pull removal of a detachable magazine, with no release-button latch (see
/// [`crate::controllers::weapons::reload::extraction`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExtractionTuning {
    /// How near the inserted magazine a hand must close to grab it, metres at the player's scale.
    pub grab_radius_m: f32,
    /// How far the hand must pull the magazine out to free it, metres at the player's scale.
    pub pull_m: f32,
    /// How far off the well's axis the hand's travel may lie and still free the magazine, degrees.
    ///
    /// The pull is judged by the direction the hand has gone from where it grabbed, once it is
    /// [`pull_m`](Self::pull_m) away: a pull that rocks toward the muzzle as it comes down still
    /// counts, and one that goes mostly across the gun does not.
    pub(crate) cone_deg: f32,
    /// How far the hand may go from where it grabbed without freeing the magazine before the pull
    /// is given up, metres at the player's scale.
    ///
    /// Farther than [`pull_m`](Self::pull_m): a hand that is that far out of the cone has gone
    /// somewhere other than the well's axis.
    pub(crate) abandon_m: f32,
}

impl ExtractionTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("extraction.grab_radius_m", self.grab_radius_m, 1.0)?;
        positive("extraction.pull_m", self.pull_m, 1.0)?;
        range("extraction.cone_deg", self.cone_deg, 1.0, 89.0)?;
        range("extraction.abandon_m", self.abandon_m, self.pull_m, 2.0)
    }
}

/// How a magazine or round let go of near the well floats into it.
///
/// See [`crate::controllers::weapons::reload::insert`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FloatTuning {
    /// How near the well a magazine let go of must be to float in: about a hand's breadth, so one
    /// released on its way to the well goes in and one let go anywhere else drops.
    ///
    /// A well whose capture radius is large floats from
    /// [`capture_radius_scale`](Self::capture_radius_scale) times that instead.
    pub radius_m: f32,
    /// For wells with a large catch distance, how many times that distance a magazine floats in
    /// from instead.
    ///
    /// Applies when that is farther than [`radius_m`](Self::radius_m).
    pub(crate) capture_radius_scale: f32,
    /// How far a magazine let go of may be turned from the well and still float in. Wider than the
    /// catch angle, as it turns straight on the way.
    pub angle_deg: f32,
    /// How fast a floating magazine travels in on average.
    pub speed_mps: f32,
    /// The shortest a float into the well takes.
    pub(crate) min_s: f32,
    /// The longest a float into the well takes.
    pub(crate) max_s: f32,
    /// How much of a float is spent lining the magazine up with the well before it slides in.
    pub(crate) approach_share: f32,
}

impl FloatTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("float.radius_m", self.radius_m, 1.0)?;
        nonnegative(
            "float.capture_radius_scale",
            self.capture_radius_scale,
            10.0,
        )?;
        range("float.angle_deg", self.angle_deg, 0.0, 90.0)?;
        positive("float.speed_mps", self.speed_mps, 20.0)?;
        positive("float.min_s", self.min_s, 5.0)?;
        range("float.max_s", self.max_s, self.min_s, 5.0)?;
        range("float.approach_share", self.approach_share, 0.01, 0.99)
    }
}

/// How striking the inserted magazine with a new one knocks it out. Lengths are measured on the
/// gun's model.
///
/// See [`crate::controllers::weapons::reload::knock`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnockTuning {
    /// How fast the new magazine must strike the old one to knock it out, at the player's scale. A
    /// gentle touch does nothing.
    ///
    /// The speed is the closing speed of the held magazine's tip against the inserted magazine,
    /// relative to the gun. A hand brought to the gun to load moves at a few tenths of a metre per
    /// second, and a deliberate strike at one and a half to three. The speed is one tick's
    /// travel into the magazine, which reads 55 to 70 percent of the hand's peak as it slows into
    /// the contact, so the threshold is set against that reading and not the hand's peak.
    pub min_speed_mps: f32,
    /// How near the inserted magazine the new one's tip must come to strike it: a magazine's width,
    /// plus a little for tracking error.
    ///
    /// Measured from the magazine's axis: a magazine's half-width plus the held tip's own, and a
    /// little of the hand's tracking error.
    pub radius_m: f32,
    /// How far up into the well a strike still counts, so one at the joint of the magazine and the
    /// gun knocks it out.
    pub(crate) lip_m: f32,
    /// How fast the knocked-out magazine flies off, as a share of the strike's speed. Higher flings
    /// it out of sight; lower lets it be seen falling.
    ///
    /// The struck point is sent on at this share of the tip's speed. A collision with a hand-driven
    /// body would send it on faster than the tip, but a magazine knocked at that speed leaves the
    /// view before the eye finds it; at about half, a strike of two to four metres per second
    /// drops it clear of the gun where it can be seen falling.
    pub share: f32,
    /// The most a knock adds to the magazine's speed.
    pub(crate) max_knock_mps: f32,
    /// The most a knock adds to the magazine's spin, radians per second.
    pub(crate) max_spin_radps: f32,
    /// How many ticks a knocked-out magazine waits to appear in the world before its push is given
    /// up.
    ///
    /// The impulse waits on the magazine's body becoming readable.
    pub(crate) impulse_ticks: u32,
    /// How many ticks the magazine stays drawn in the gun after a knock, so it does not vanish before
    /// the knocked-out one appears.
    pub(crate) linger_ticks: u32,
    /// How long the in-world marks show a knock.
    pub(crate) flash_ms: u64,
    /// How long the in-world knock marks stay drawn without an update.
    pub(crate) view_max_age_ms: u64,
}

impl KnockTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("knock.min_speed_mps", self.min_speed_mps, 10.0)?;
        positive("knock.radius_m", self.radius_m, 0.5)?;
        nonnegative("knock.lip_m", self.lip_m, 0.5)?;
        range("knock.share", self.share, 0.0, 2.0)?;
        nonnegative("knock.max_knock_mps", self.max_knock_mps, 50.0)?;
        nonnegative("knock.max_spin_radps", self.max_spin_radps, 500.0)?;
        count("knock.impulse_ticks", self.impulse_ticks, 1000)?;
        count("knock.linger_ticks", self.linger_ticks, 1000)?;
        milliseconds("knock.flash_ms", self.flash_ms, 10_000)?;
        milliseconds("knock.view_max_age_ms", self.view_max_age_ms, 10_000)
    }
}

/// Where a hand can grab the magazine that is in the gun. Lengths are measured on the gun's model.
///
/// See [`crate::controllers::weapons::reload::zones`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneTuning {
    /// How far up into the well the grab zone reaches, so a hand pinching a pistol magazine's base
    /// at the bottom of the grip counts.
    ///
    /// The base plate of a pistol's magazine sits at the bottom of the grip, and a hand pinching it
    /// is level with the mouth.
    pub(crate) lip_m: f32,
    /// How far below the well the grab zone reaches: past the longest magazine, plus a hand's grip on
    /// its end.
    pub length_m: f32,
    /// How wide the grab zone is around the magazine. Kept short of a long gun's pistol grip behind
    /// the well.
    ///
    /// Measured from the axis: a magazine's half-width plus the hand's tracking and placement error.
    pub radius_m: f32,
    /// How long the in-world grab zone marks stay drawn without an update.
    pub(crate) view_max_age_ms: u64,
}

impl ZoneTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("zones.lip_m", self.lip_m, 0.5)?;
        positive("zones.length_m", self.length_m, 2.0)?;
        positive("zones.radius_m", self.radius_m, 0.5)?;
        milliseconds("zones.view_max_age_ms", self.view_max_age_ms, 10_000)
    }
}

/// How a revolver's cylinder is flicked open, dumped, and shut.
///
/// See [`crate::controllers::weapons::reload::revolver`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevolverTuning {
    /// How fast the gun hand must roll to flick the cylinder open or shut, degrees per second.
    pub(crate) flick_dps: f32,
    /// The shortest time between one flick and the next.
    pub(crate) flick_cooldown_s: f32,
    /// How long the cylinder takes to swing out, about as long as the animation's swing.
    pub open_s: f32,
    /// How long the cylinder takes to swing shut.
    pub(crate) close_s: f32,
    /// How far the muzzle must point up to dump the empty casings from the open cylinder.
    pub(crate) dump_elevation_deg: f32,
    /// How many turns the cylinder spins as it closes.
    pub(crate) spin_turns: f32,
    /// How long the cylinder's spin as it closes lasts.
    pub(crate) spin_s: f32,
}

impl RevolverTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("revolver.flick_dps", self.flick_dps, 5000.0)?;
        nonnegative("revolver.flick_cooldown_s", self.flick_cooldown_s, 5.0)?;
        positive("revolver.open_s", self.open_s, 5.0)?;
        positive("revolver.close_s", self.close_s, 5.0)?;
        range(
            "revolver.dump_elevation_deg",
            self.dump_elevation_deg,
            0.0,
            90.0,
        )?;
        nonnegative("revolver.spin_turns", self.spin_turns, 20.0)?;
        positive("revolver.spin_s", self.spin_s, 5.0)
    }
}

/// How the casings dumped from a revolver fall.
///
/// See [`crate::controllers::weapons::reload::casings`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CasingsTuning {
    /// How long a dumped casing is drawn falling.
    pub(crate) fall_s: f32,
    /// How fast a casing leaves the back of the cylinder.
    pub(crate) eject_mps: f32,
    /// How fast a casing tumbles, radians per second.
    pub(crate) tumble_radps: f32,
}

impl CasingsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("casings.fall_s", self.fall_s, 10.0)?;
        nonnegative("casings.eject_mps", self.eject_mps, 20.0)?;
        nonnegative("casings.tumble_radps", self.tumble_radps, 200.0)
    }
}

/// The outline at the well that shows where the magazine goes, and a preview of it sliding in while
/// a magazine is held toward the well. Colours are red, green, and blue from zero to one.
///
/// The preview slides in from the capture radius (see
/// [`crate::controllers::weapons::reload::guide`]). Colours are linear.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuideTuning {
    /// How long the outline stays drawn without an update.
    pub ttl_ms: u64,
    /// The outline's line width, metres at the player's scale.
    pub width_m: f32,
    /// The outline's colour while a magazine is held toward the well.
    pub(crate) holding_rgb: [f32; 3],
    /// The outline's colour once the well has caught the magazine.
    pub(crate) caught_rgb: [f32; 3],
    /// The opacity of the outline's parts hidden behind the gun, as a share of its own.
    pub occluded_alpha: f32,
    /// The seated outline's opacity while a magazine is held toward the well.
    pub(crate) seat_holding_alpha: f32,
    /// The seated outline's opacity once the well has caught the magazine.
    pub(crate) seat_caught_alpha: f32,
    /// The sliding preview's opacity at its fullest.
    pub(crate) preview_alpha: f32,
    /// How long one slide of the preview takes.
    pub(crate) preview_period_s: f32,
    /// How much of a slide the preview spends fading in, before it moves.
    pub(crate) preview_fade_in_share: f32,
    /// How much of a slide the preview spends moving into the well, once faded in.
    pub(crate) preview_travel_share: f32,
    /// How far through a slide the preview has faded out, as a share of the slide.
    pub(crate) preview_fade_out_end_share: f32,
    /// How much of a slide the preview spends fading out, ending at the faded-out point.
    pub(crate) preview_fade_out_share: f32,
}

impl GuideTuning {
    fn validate(&self) -> Result<(), Invalid> {
        milliseconds("guide.ttl_ms", self.ttl_ms, 10_000)?;
        positive("guide.width_m", self.width_m, 0.1)?;
        for (name, rgb) in [
            ("guide.holding_rgb", self.holding_rgb),
            ("guide.caught_rgb", self.caught_rgb),
        ] {
            for (i, channel) in rgb.into_iter().enumerate() {
                range(&format!("{name}.{i}"), channel, 0.0, 1.0)?;
            }
        }
        for (name, alpha) in [
            ("guide.occluded_alpha", self.occluded_alpha),
            ("guide.seat_holding_alpha", self.seat_holding_alpha),
            ("guide.seat_caught_alpha", self.seat_caught_alpha),
            ("guide.preview_alpha", self.preview_alpha),
        ] {
            range(name, alpha, 0.0, 1.0)?;
        }
        positive("guide.preview_period_s", self.preview_period_s, 30.0)?;
        positive(
            "guide.preview_fade_in_share",
            self.preview_fade_in_share,
            1.0,
        )?;
        positive("guide.preview_travel_share", self.preview_travel_share, 1.0)?;
        range(
            "guide.preview_fade_out_end_share",
            self.preview_fade_out_end_share,
            self.preview_fade_in_share,
            1.0,
        )?;
        positive(
            "guide.preview_fade_out_share",
            self.preview_fade_out_share,
            1.0,
        )
    }
}

/// How the game's own reloads are held off.
///
/// See [`crate::controllers::weapons::reload::gate`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateTuning {
    /// How long the game's reloads stay held off without an update. Past it the game reloads on its
    /// own again.
    ///
    /// The input tick's state stands this long without a refresh. Past it the detours stop acting,
    /// so a stalled input tick hands the weapon back to the game.
    pub stale_ms: u64,
}

/// Check that a duration is above zero and at most `max_ms`.
fn milliseconds(name: &str, value: u64, max_ms: u64) -> Result<(), Invalid> {
    if value == 0 || value > max_ms {
        return Err(Invalid(format!(
            "{name} must be in [1, {max_ms}] milliseconds, got {value}"
        )));
    }
    Ok(())
}

/// Check that a count is above zero and at most `max`.
fn count(name: &str, value: u32, max: u32) -> Result<(), Invalid> {
    if value == 0 || value > max {
        return Err(Invalid(format!(
            "{name} must be in [1, {max}], got {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(RELOAD.get().validate(), Ok(()));
    }
}
