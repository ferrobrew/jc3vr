//! The one release of everything a hand holds and lets go of: props, ragdolls, guns, grenades, and
//! charges leave the hand the same way for the same swing.
//!
//! The hand's share is the controller's timestamped history in the cockpit frame, read at its
//! fastest moment, at the released point carried rigidly with the grip from the reading that held
//! it, so the hand's turn adds its lever; the spin is the hand's. The player's own movement is the
//! rig's: the character's measured velocity, with the rig's turn at the point, sampled on each
//! input tick ([`sample`]) and added once. Only the hand's share is capped, per real second, and in
//! slow motion it becomes the same motion per game second ([`ReleaseMotion::in_game_time`]); the
//! carried share passes through, cut only past any real speed.
//!
//! A deliberate throw is helped along where it is estimated, so that whatever takes the release
//! leaves with the help ([`settle`]): the hand's share is sped up a little, since a hand that feels
//! no weight swings slower than a real throw
//! ([`ThrowAssist`](crate::controllers::physics::tuning::ThrowAssist)), and bent onto the arc that
//! reaches what the player was looking at ([`aim`]). How deliberate it was is judged by the grip's
//! own speed, not the released point's, and what hangs on a hinge is not thrown
//! ([`holding_hinged`]). The help gives back what an arm would have given a real object, so it falls
//! with the object's weight ([`Load`]) to nothing for one too heavy to throw fast.
//!
//! A snap turn, a recenter, and the game's own sudden turns are the rig's jumps
//! ([`crate::controllers::physics::rig`]): a re-base or a game's turn cuts the history, and a turn
//! of the mod's leaves the rig at rest for that tick, so a throw on it takes no spin from it.

mod aim;
pub mod config;
mod estimate;
#[cfg(test)]
mod tests;

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

pub use config::ThrowsConfig;
use glam::Vec3;
use jc3gi::character::character::Character;
use jc3vr_input::{
    frame::{self, Hand},
    motion,
};
use jc3vr_view::{headpose, headpose::teleport, vr::VR_CONFIG};
use parking_lot::Mutex;

pub use crate::controllers::physics::release::estimate::{
    ControllerContext, Estimate, ReleaseFrame, ReleaseInput, ReleaseMotion, ReleaseSource,
    ReleaseTransport, RigMotion, estimate,
};
use crate::controllers::{
    aim::{raycast, raycast::CastOptions},
    clock::TimeScale,
    physics::{
        release::{
            aim::{Aimed, GazeTrail, Seen, Throw},
            config::THROWS_CONFIG,
        },
        rig::RigSample,
        tuning::PHYSICS,
    },
};

/// Sample the rig for the releases, once per input tick on the game thread before the world
/// update: the cockpit frame's place in the world, and the character's measured velocity as the
/// rig's linear motion. It also notes where the head points, for the throws' aim.
pub fn sample() {
    let scale = VR_CONFIG.lock().world_scale;
    let frame = headpose::xr::cockpit_pose().map(|head_cockpit| {
        let head_world = jc3vr_view::hooks::camera::eye_point();
        ReleaseFrame {
            origin: head_world,
            rig: RigSample::now(),
            scale,
            teleport_epoch: teleport::epoch(),
        }
        .with_composed_head(head_world, head_cockpit.position)
    });
    let time_s = motion::latest_time();
    // The rig's origin moves only on sim ticks, which a frame may run none or two of, so its
    // difference over a frame read the platform's speed as zero or about double, so a charge
    // thrown forward off a moving jeep lands behind. The character's own
    // measured velocity is the tick's, and the platform carries the rig with it.
    // SAFETY: the local player, read on the game thread before the world update.
    let measured = unsafe { Character::GetLocalPlayerCharacter().as_ref() }
        .map(|character| Vec3::from(character.m_MeasuredWorldVelocity))
        .filter(|velocity| velocity.is_finite());
    let look = headpose::query().orientation * Vec3::NEG_Z;
    let now = Instant::now();
    let mut state = STATE.lock();
    if state.gaze_epoch != teleport::epoch() {
        state.gaze_epoch = teleport::epoch();
        state.gaze.clear();
    }
    let gaze_before_s = PHYSICS.get().release.aim.gaze_before_s;
    state.gaze.note(now, look, gaze_before_s);
    let dt = state.last.map_or(0.0, |last| {
        now.saturating_duration_since(last).as_secs_f32()
    });
    state.last = Some(now);
    state.rig = state.transport.update(frame, dt, time_s).map(|mut rig| {
        if let Some(measured) = measured {
            rig.motion.linear = measured;
        }
        (now, rig)
    });
}

/// The motion of the point at `point_world` that `hand` lets go of, for an item the hand has held
/// since `since_s` (display time; earlier samples belong to whatever the hand did before), per game
/// second, with a deliberate throw helped along as far as its `load` lets it be ([`settle`]).
/// Request it with [`ReleaseMotion::thrown`]. Called on the game thread, outside the physics step: a
/// throw's aim casts rays.
pub fn at(hand: Hand, load: Load, point_world: Vec3, since_s: f64) -> ReleaseMotion {
    let controller = frame::with_latest(|frame| ControllerContext::from_frame(frame, hand));
    at_with(hand, load, point_world, since_s, controller.as_ref())
}

/// What a hand lets go of, for how much of a throw's help it takes
/// ([`ThrowWeight`](crate::controllers::physics::tuning::ThrowWeight)).
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum Load {
    /// Made to be thrown from the fist: a grenade, a charge, or a beacon.
    Fist,
    /// A gun.
    Gun,
    /// An object of this mass, kilograms.
    Weighs(f32),
    /// A body, whose held bone weighs far less than all of it.
    Ragdoll,
}

impl Load {
    /// The share of a throw's help it takes, `0..=1`.
    fn share(self) -> f32 {
        let weight = &PHYSICS.get().release.weight;
        match self {
            Load::Fist => 1.0,
            Load::Gun => weight.share(weight.gun_kg),
            Load::Weighs(mass_kg) => weight.share(mass_kg),
            Load::Ragdoll => 0.0,
        }
    }
}

/// [`at`], checked against `controller`, the context a caller already copied for its record.
pub fn at_with(
    hand: Hand,
    load: Load,
    point_world: Vec3,
    since_s: f64,
    controller: Option<&ControllerContext>,
) -> ReleaseMotion {
    let now = Instant::now();
    let release = &PHYSICS.get().release;
    let (rig, history_after_s, gaze) = {
        let state = STATE.lock();
        let rig = state
            .rig
            .filter(|(at, _)| at.elapsed().as_secs_f32() <= release.max_age_s);
        (
            rig.map(|(_, rig)| rig),
            state.transport.history_after_s(),
            state.gaze.before(now, release.aim.gaze_before_s),
        )
    };
    let samples = motion::history(hand);
    let estimate = estimate(ReleaseInput {
        rig,
        controller,
        samples: &samples,
        since_s,
        history_after_s,
        point_world,
    });
    let hinged = HINGED[hand.index()].load(Ordering::Relaxed);
    let takes = if hinged { 0.0 } else { load.share() };
    let gaze = gaze.filter(|_| THROWS_CONFIG.query(|throws| throws.aim_at_gaze));
    let mut rays = 0_u32;
    // SAFETY: a release happens while the game runs.
    let time_scale = unsafe { TimeScale::current() };
    let (motion, helped) = settle(estimate, time_scale, point_world, takes, |throw| {
        let gaze = gaze?;
        // SAFETY: a release is taken on the game thread, outside the physics step, with the local
        // player live.
        let player = unsafe { Character::GetLocalPlayerCharacter().as_ref() }?;
        let options = unsafe { CastOptions::ignoring_rider(player) }.seeing_through();
        let eye = jc3vr_view::hooks::camera::eye_point();
        aim::choose(throw, eye, gaze, &release.aim, |ray, length| {
            rays += 1;
            // SAFETY: as above; the ignored objects are the player and the vehicle he rides.
            let hit = unsafe { raycast::cast(ray, length, &options) }.ok()??;
            Some(Seen {
                point: hit.position,
                normal: hit.normal,
            })
        })
    });
    if let Some(help) = helped {
        let real = time_scale.get();
        tracing::info!(
            target: "controllers",
            hand = hand.label(),
            ?load,
            load_share = takes,
            hand_mps = estimate.grip_mps.length(),
            before = ?(help.before * real),
            before_mps = help.before.length() * real,
            after = ?(motion.share() * real),
            after_mps = motion.share().length() * real,
            aim_point = ?help.aimed.map(|aimed| aimed.point),
            distance_m = help.aimed.map(|aimed| aimed.point.distance(point_world)),
            upright = help.aimed.map(|aimed| aimed.upright),
            strength = help.aimed.map(|aimed| aimed.strength),
            miss_m = help.aimed.map(|aimed| aimed.miss_m),
            rays,
            took_us = now.elapsed().as_micros() as u64,
            "release: a throw was helped along"
        );
    }
    motion
}

/// Run `f`, in which each hand of `hands` lets go of something hinged to the world or to a vehicle
/// rather than something it throws: a door or a hatch swings with the hand's motion as it is.
pub fn holding_hinged<R>(hands: [bool; 2], f: impl FnOnce() -> R) -> R {
    let set = |hands: [bool; 2]| {
        for (flag, hinged) in HINGED.iter().zip(hands) {
            flag.store(hinged, Ordering::Relaxed);
        }
    };
    set(hands);
    let result = f();
    set([false; 2]);
    result
}

/// How a throw was helped along.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Help {
    /// The hand's share before it, per game second.
    before: Vec3,
    /// What it was aimed at, if anything.
    aimed: Option<Aimed>,
}

/// The release `estimate` leaves with, for a point at `from` in a world running at `time_scale`: a
/// deliberate throw, judged by the grip's own speed, has the hand's share sped up
/// ([`ThrowAssist`](crate::controllers::physics::tuning::ThrowAssist)) and bent toward what `aim`
/// finds for it, within the tuning's `release.aim.gain` times the grip's speed and its
/// `release.max_hand_mps`. `takes` is the share of all of that the object takes ([`Load::share`]). A
/// toss, a drop, and what takes none of it leave as the hand moved them.
fn settle(
    estimate: Estimate,
    time_scale: TimeScale,
    from: Vec3,
    takes: f32,
    aim: impl FnOnce(&Throw) -> Option<Aimed>,
) -> (ReleaseMotion, Option<Help>) {
    let release = &PHYSICS.get().release;
    let motion = estimate.motion.in_game_time(time_scale);
    if motion.source != ReleaseSource::TimestampedHandHistory {
        return (motion, None);
    }
    let settled = ReleaseMotion {
        source: ReleaseSource::SettledHandHistory,
        ..motion
    };
    let grip_mps = estimate.grip_mps.length();
    let effort = release.assist.effort(grip_mps) * takes;
    if effort <= 0.0 {
        return (settled, None);
    }
    let before = motion.share();
    let share = before * (1.0 + (release.assist.factor(grip_mps) - 1.0) * takes);
    // The bound never takes away what the hand's own motion gives, a long object's lever included.
    let limit = time_scale
        .to_game_rate(
            Vec3::X
                * (grip_mps * (1.0 + (release.aim.gain - 1.0) * takes)).min(release.max_hand_mps),
        )
        .x
        .max(share.length());
    let throw = Throw {
        from,
        grip_mps: estimate.grip_mps,
        share,
        inherited: motion.inherited.linear,
        limit,
        effort,
    };
    let aimed = aim(&throw);
    let share = aimed.map_or(share, |aimed| aimed.share_of(&throw));
    (settled.with_share(share), Some(Help { before, aimed }))
}

/// Which hands let go of something hinged now ([`holding_hinged`]).
static HINGED: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];

/// The rig's sampling across input ticks.
struct State {
    transport: ReleaseTransport,
    /// The latest rig motion, and when it was sampled.
    rig: Option<(Instant, RigMotion)>,
    /// When the last input tick sampled.
    last: Option<Instant>,
    /// Where the head has pointed, for a throw's aim.
    gaze: GazeTrail,
    /// The teleport count the trail belongs to.
    gaze_epoch: u64,
}

static STATE: Mutex<State> = Mutex::new(State {
    transport: ReleaseTransport::new(),
    rig: None,
    last: None,
    gaze: GazeTrail::new(),
    gaze_epoch: 0,
});
