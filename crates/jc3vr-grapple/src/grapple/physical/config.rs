//! The physical grapple's tuning, read from the grapple's tuning file
//! ([`GRAPPLE`](crate::grapple::tuning::GRAPPLE)). Every part acts only under the controller
//! scheme with a tracked grapple hand, so none has a switch.

use serde::Deserialize;

/// How a held grapple line pulls, swings, hangs, and breaks.
///
/// The lock's tuning ([`crate::grapple::physical::lock`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockTuning {
    /// How stiff the line is: how hard it pulls per metre it is stretched, per second squared.
    ///
    /// The line's pull per metre it is stretched past its held length, for the character and the
    /// target's reduced mass.
    pub(crate) stiffness_per_s2: f32,
    /// How strongly the line slows the player moving away from the hook, per second.
    pub damping_per_s: f32,
    /// How strong the line is: the most it accelerates the player, in multiples of gravity.
    pub(crate) max_accel_g: f32,
    /// How far past its held length the line stretches before it breaks, metres.
    pub(crate) break_stretch_m: f32,
    /// How fast the grapple hand pulling back takes line in, at most, metres per second.
    pub(crate) reel_in_mps: f32,
    /// The shortest the line is held at, metres: the hand takes no line in past it.
    pub(crate) min_length_m: f32,
    /// How much of the line's pull the hooked object feels back, `0..=1`.
    pub reaction: f32,
    /// How long the line is when the player hangs from it, from the hook down to the body, metres.
    ///
    /// From the hook to the character's root: about a metre and a half of line above the raised
    /// grapple hand.
    pub(crate) hang_length_m: f32,
    /// How hard the player may be slowing toward the hook while coasting in before the line brakes
    /// them, in multiples of gravity.
    ///
    /// The deceleration toward the hook beyond which the coast is braked: about what the line
    /// holds, so a coast that would otherwise carry in too far stops at the
    /// shortest length the line bears instead.
    pub(crate) coast_brake_g: f32,
    /// How much of the line's strength is kept for the swing when coasting in, `0..=1`.
    ///
    /// The share of the line's strength a coast leaves the swing to turn on the length it
    /// reaches: the rest is the margin for the pump and the hook's motion.
    pub(crate) coast_strength_share: f32,
    /// How far the hand must pull the line in while a hang lets line out to stop it, metres.
    ///
    /// How much line the hand must take in during a hang's pay-out to end it: a deliberate pull,
    /// past a hand's drift back along the aim. The tally leaks at this many metres per second, so a
    /// drift back and forth does not add up.
    pub(crate) pay_out_take_in_m: f32,
    /// How fast a hang pays line out to its length, or takes it in, metres per second.
    pub(crate) pay_out_mps: f32,
    /// How long the sideways swing of a hang from a moving object takes to die away, seconds.
    ///
    /// The swing across the line under a moving hook; the time constant of its damping.
    pub(crate) hang_swing_damping_s: f32,
    /// How fast the hooked object must move for a hang to count as hanging from something moving,
    /// metres per second.
    pub(crate) moving_hook_mps: f32,
    /// How long after letting go of the line the player's speed is restored if the game slowed
    /// them, seconds.
    ///
    /// How long after a release the proxy body is given its velocity while the proxy's own update
    /// leaves the character slower: past the reel's cancel and the ticks it stops the character
    /// for.
    pub(crate) handback_for_s: f32,
    /// How long the player must keep their speed after letting go for it to count as kept,
    /// seconds.
    ///
    /// How long after a release the proxy's own update must carry its velocity for the fall to
    /// count as having taken it over: past the world update in which the reel's cancel stops the
    /// character.
    pub(crate) handback_settle_s: f32,
    /// How much of the speed at letting go the player must still have to count as keeping it, as a
    /// share.
    ///
    /// The share of the release's velocity, carried on under gravity, at which the character
    /// counts as carrying it.
    pub(crate) handback_carried: f32,
    /// How long the grapple's pull up into a helicopter's door lasts, milliseconds.
    ///
    /// How long after Y under a helicopter its pull up to the door lasts, for the log of its
    /// arrival and the bindings' hold on the wingsuit: the pull and the door-side arrival's clip.
    pub(crate) entering_ms: u64,
    /// How long a request to hang at the end of a reel stays valid, milliseconds.
    ///
    /// How long an arrival's ask for a hang stands: the arrival asks again on every
    /// reel tick it arrives, so an ask older than a few ticks belongs to a reel that has ended.
    pub(crate) hang_wanted_ms: u64,
    /// How long the game handles the end of a reel after a hang could not start, milliseconds.
    ///
    /// How long after a refused hang the reel's arrival is left to the game, so that the reel
    /// ends.
    pub(crate) hang_refused_ms: u64,
    /// How level a reel must be for the player to turn to face along it, `0..=1`; a steeper reel
    /// keeps the player's facing.
    ///
    /// The least level share of the reel's direction that faces the character along it rather
    /// than keeping its own facing.
    pub(crate) level_min: f32,
    /// How far a steep reel pitches Rico to face up or down its line before the line is held, at
    /// most, degrees: a reel up to a ceiling leans him back by this much rather than laying him
    /// on his back, and none keeps him upright.
    ///
    /// The most the reel's turn toward the line ([`NStateTask_ReelIn::UpdateMotion`]) may pitch
    /// the character from its level direction while the lock does not hold; a reel within it
    /// keeps the game's turn.
    ///
    /// [`NStateTask_ReelIn::UpdateMotion`]: jc3gi::equipment::grappling_hook::NStateTask_ReelIn::UpdateMotion
    pub(crate) reel_pitch_max_deg: f32,
    /// How moving the grapple hand pumps the swing on a held line.
    pub pump: LockPumpTuning,
    /// How holding the line turns the rush toward the hook into a swing, and how the swing feels.
    pub swing: LockSwingTuning,
    /// How the swing keeps clear of the ground under the hook.
    pub clearance: LockClearanceTuning,
    /// How the turn stick boosts a swing with the boost wingsuit's thrusters.
    pub boost: LockBoostTuning,
    /// How a tether's first end stiffens into a swing when the player jumps or falls holding it.
    pub tether: LockTetherTuning,
}

/// How the turn stick boosts a swing with the boost wingsuit's thrusters.
///
/// The swing's boost (`lock::boost`): a push of the turn stick out of rest fires one burst, and
/// holding it out fires another at each repeat. A burst pushes along the stick's direction
/// relative to the view, with the part along the line taken out.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockBoostTuning {
    /// How far the stick may lean and still count as at rest, from 0 to 1.
    pub(crate) rest: f32,
    /// How far the stick must be pushed to fire a burst, from 0 to 1.
    pub(crate) fire: f32,
    /// How hard a burst pushes, in multiples of gravity.
    pub(crate) accel_g: f32,
    /// How long a burst pushes, seconds.
    pub(crate) burst_s: f32,
    /// How often a held push fires another burst, seconds.
    pub(crate) repeat_s: f32,
    /// How long the thrusters' flame and sound play for a burst, seconds.
    ///
    /// After this long the burst's thruster usage is stopped softly: its flame stops emitting and
    /// its sound plays its release.
    pub(crate) effect_s: f32,
}

/// How a tether's first end stiffens into a swing when the player jumps or falls holding it.
///
/// The tether swing (`lock`): the grapple button stops reaching the game, which takes its release
/// as a tap's and reels along the line, and the lock takes that reel at the line's length.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockTetherTuning {
    /// How long the game may take to start reeling along the line after it is asked to,
    /// milliseconds, before the swing gives up.
    ///
    /// From the button's release reaching the game to the hook reading as reeling in.
    pub(crate) convert_ms: u64,
}

/// How the swing keeps clear of the ground under the hook.
///
/// The lock's ground probe at the take (`lock::clearance`): rays straight down in columns along
/// the swing's heading, from the rider to past the bottom of the arc, find the longest line whose
/// arc clears the ground. A fast approach closes in until its turn ends on that line; a slow one
/// takes line in to it once its coast ends.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockClearanceTuning {
    /// How far above the ground the player's feet should stay at the bottom of a swing, metres.
    ///
    /// The clearance of the character's root, which the held length is measured to, over the
    /// ground the probe finds under the arc.
    pub(crate) clearance_m: f32,
    /// How many places along the swing the ground under it is checked.
    ///
    /// The columns probed, evenly spaced from the rider to past the bottom; the bottom under the
    /// hook is always one of them.
    pub(crate) columns: u32,
    /// How far past the bottom of the swing the ground is checked, as a share of the player's
    /// distance from the bottom.
    ///
    /// The climb after the bottom carries the rider toward what the hook is on, which no length of
    /// line clears, so only its start is probed.
    pub(crate) far_share: f32,
    /// How far above the player or the hook, whichever is lower, the ground checks start, metres.
    pub(crate) lift_m: f32,
    /// How fast a slow swing's line is taken in to keep it off the ground, metres per second.
    pub(crate) take_in_mps: f32,
}

/// How holding the line turns the rush toward the hook into a swing under it, how the swing dies
/// down, and how Rico leans on it.
///
/// The lock's redirect and the held swing (`lock::redirect`): the turn of the rush onto the arc in
/// the plane of the heading and gravity, the damping of the speed across the line, and the
/// swing's facing.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockSwingTuning {
    /// How long the lock takes to turn the approach into a swing, in seconds. Zero leaves the
    /// approach unchanged.
    ///
    /// The duration of the turn from the incoming velocity to the arc's tangent. The redirect
    /// can finish earlier on a short line.
    pub(crate) redirect_s: f32,
    /// How fast the player must be closing on the hook for the lock to redirect the approach,
    /// in metres per second. A slower approach coasts in.
    pub(crate) redirect_min_mps: f32,
    /// The minimum planned swing radius after the redirect, in metres. Below this distance,
    /// the lock coasts in instead.
    pub(crate) redirect_min_radius_m: f32,
    /// The hardest the turn into a swing may slow the player, in multiples of gravity. A lock that
    /// would brake harder, too close to the hook for its speed, is refused and the reel carries on.
    ///
    /// The speed the turn loses over its length: a short line bears only a slow swing, and a turn
    /// started close to the hook has little time to lose the rest.
    pub(crate) redirect_max_brake_g: f32,
    /// How quickly the swing loses speed across the line, per second. Zero lets it swing freely.
    ///
    /// The rate of the exponential damping of the speed across the line, against the hook's own
    /// motion, once the take has ended. A hang is left to its own damping.
    pub(crate) damping_per_s: f32,
    /// The share of the line's lean the body takes during the swing, `0..=1`. Zero keeps the body
    /// upright.
    ///
    /// The share of the line's lean in the swing's plane the character's facing pitches by.
    pub(crate) pitch_share: f32,
    /// The maximum body pitch during the swing, in degrees.
    pub(crate) pitch_max_deg: f32,
}

/// How moving the grapple hand pumps the swing on a held line.
///
/// The grapple hand's pump of a held line's swing (`Pump` in the lock's model): the hand's speed
/// across the line, past the hang swing's deadzone ([`SwingTuning`]), pushes the character along
/// the swing.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockPumpTuning {
    /// The pump's acceleration at full strength on a taut line, in multiples of gravity.
    pub(crate) accel_g: f32,
    /// How taut the line must be for the pump to work at full strength, metres of stretch; a slack
    /// line pumps nothing.
    pub(crate) taut_m: f32,
    /// The longest hand movement in one tick that still counts as a pump, metres; a longer one is a
    /// tracking glitch.
    ///
    /// The step is the hand's against the head.
    pub max_step_m: f32,
    /// The fastest hand movement that still counts as a pump, metres per second; faster is a
    /// tracking glitch.
    ///
    /// The speed is the hand's against the head.
    pub max_speed_mps: f32,
    /// How long the pump keeps going without a fresh hand reading, milliseconds.
    pub stale_ms: u64,
    /// How old the latest controller reading may be for the hand to pump, milliseconds.
    pub(crate) frame_stale_ms: u64,
}

/// How pulling with the grapple hand reels, retracts tethers, and pumps a hang.
///
/// The physical grapple's pull, reel, tether retract, and hang swing.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicalGrappleTuning {
    /// How the grapple hand's pull toward the body is measured, for reeling and retracting tethers.
    pub pull: PullTuning,
    /// How pulling speeds up the reel.
    pub reel: ReelPullTuning,
    /// How pulling retracts tethers.
    pub tether: TetherTuning,
    /// How moving the grapple hand pumps a hang's swing.
    pub swing: SwingTuning,
    /// How long the grapple's debug readout counts as live after its last update, milliseconds.
    ///
    /// The physical grapple's readout, after its last tick.
    pub(crate) status_max_age_ms: u64,
}

/// How the grapple hand's pull toward the body is measured.
///
/// See [`crate::grapple::physical::pull`]. The hand's distance from the body point is the yank's
/// ([`grapple_yank`](crate::controllers::yank::grapple_yank)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PullTuning {
    /// How long a pull's speed is remembered after the hand stops, seconds.
    ///
    /// The time constant of the peak-held speed's decay.
    pub(crate) speed_hold_s: f32,
    /// How fast a hand held still stops counting as pulling, metres per second.
    ///
    /// How fast the pull's reference point follows a hand held still: a hand held back stops
    /// pulling once the reference catches up with it.
    pub(crate) relax_mps: f32,
}

/// How pulling speeds up the reel.
///
/// The reel by pulling ([`crate::grapple::physical::reel`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReelPullTuning {
    /// How fast the reel goes with no pull, as a multiple of the game's own reel speed.
    pub(crate) min_scale: f32,
    /// How fast the reel goes at the fastest pull, as a multiple of the game's own reel speed.
    ///
    /// The reel's scale at a pull of [`full_speed_mps`](Self::full_speed_mps) or faster.
    pub max_scale: f32,
    /// The hand's pull speed that gives the fastest reel, metres per second.
    ///
    /// The pull speed at which the scale reaches [`max_scale`](Self::max_scale).
    pub full_speed_mps: f32,
    /// How long a yank during the reel boosts it, seconds. Applies only with the reel-in boost
    /// upgrade.
    ///
    /// The boost applies only when the game's own retract boost would: the retract reel-in boost
    /// upgrade is purchased.
    pub(crate) boost_s: f32,
    /// How long the hand's latest pull keeps driving the reel, milliseconds.
    ///
    /// How long the hand's last ask of the reel stands: the reel task runs on its
    /// own cadence, and an older ask belongs to a pull that has stopped.
    pub(crate) drive_max_age_ms: u64,
}

/// How pulling retracts tethers.
///
/// The tether retract by pulling ([`crate::grapple::physical::tether`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TetherTuning {
    /// How far the hand must pull before tethers start to retract, metres.
    pub deadzone_m: f32,
    /// How far the hand must pull for tethers to retract at full strength, metres.
    pub full_m: f32,
}

/// How moving the grapple hand pumps a hang's swing.
///
/// The hang swing's pump ([`crate::grapple::physical::swing`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwingTuning {
    /// The hand speed below which the hand does not pump, metres per second.
    pub(crate) deadzone_mps: f32,
    /// The hand speed that pumps at full strength, metres per second.
    pub full_mps: f32,
    /// How strong a full pump is, as a multiple of the swing from the stick held all the way.
    /// Negative pumps the body the way the hand moves.
    ///
    /// Per hang tick, against the game's own continuous stick swing at full deflection.
    pub scale: f32,
    /// The most the swing can be pushed in total, the pump included, as a multiple of the swing
    /// from the stick held all the way.
    ///
    /// The cap on the hold and the pump together, per hang tick, against the game's own continuous
    /// stick swing at full deflection.
    pub max_scale: f32,
    /// How much the hand's movement is smoothed before it pumps, seconds. Longer is steadier but
    /// slower to respond.
    ///
    /// The time constant of the hand's smoothed velocity.
    pub smoothing_s: f32,
}
