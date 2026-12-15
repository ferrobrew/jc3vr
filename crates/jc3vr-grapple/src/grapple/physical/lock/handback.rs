//! The release's handback: the swing's velocity given back to the character after the lock lets
//! go of the line.
//!
//! Letting go retracts the wire, and the reel task answers on its next update by cancelling the
//! reel. For one to three ticks after the cancel the character's velocity reads exactly zero, and
//! the fall that follows starts from rest. The character's pre-physics pass writes the proxy's
//! input afresh each tick from the character's motion state, which the cancel has changed (which
//! state, and so which input, is unverified), and the proxy's update sets the body's velocity from
//! that input ([`PfxCharacterInstance::UpdateContext`]). The fall's air physics then starts from
//! the body's velocity ([`NAirMovement_UpdateAirPhysics`] reads
//! [`PfxCharacterInstance::GetVelocity`]). A wanted velocity written before the world update is
//! overwritten by both.
//!
//! So the release's velocity, carried on under gravity, is given to the proxy body itself, after
//! the character's pre-physics pass and before the physics step ([`apply`], from a post-call on
//! [`Character::UpdatePassPrePhysics_Serial`]), on every tick of `lock.handback_for_s` in which the
//! proxy's own update left it slower than `lock.handback_carried` of that velocity along its
//! direction. Once the proxy's own update carries the velocity past `lock.handback_settle_s`, the
//! fall has taken it over. Touching down, a new reel, and the wingsuit or the parachute end the
//! handback at once ([`tick`], on the input tick), and each ending is logged with its reason.
//!
//! [`PfxCharacterInstance::UpdateContext`]: jc3gi::physics::PfxCharacterInstance::UpdateContext
//! [`PfxCharacterInstance::GetVelocity`]: jc3gi::physics::PfxCharacterInstance::GetVelocity
//! [`NAirMovement_UpdateAirPhysics`]: jc3gi::input::parachute::NAirMovement_UpdateAirPhysics
//! [`Character::UpdatePassPrePhysics_Serial`]: jc3gi::character::character::Character::UpdatePassPrePhysics_Serial

use body_rig::math::constants::GRAVITY_MPS2;
use glam::Vec3;
use jc3gi::{
    character::character::Character, equipment::grappling_hook::GrapplingHook,
    physics::PhysicsSystem,
};
use jc3vr_body::controllers::physics::proxy;
use jc3vr_core::published::Stamp;
use parking_lot::Mutex;

use crate::grapple::{
    physical::{config::LockTuning, lock::engine},
    tuning::GRAPPLE,
};

/// Hand `velocity`, the swing's last, back to the character from now on.
pub(super) fn begin(velocity: Vec3) {
    *HANDBACK.lock() = Some(Handback::new(velocity, Stamp::now()));
}

/// Drop the handback without a reason to log: the character it belonged to is gone, or the
/// bindings stand down.
pub(super) fn cancel() {
    *HANDBACK.lock() = None;
}

/// End the handback on the input tick when its window has run out, the fall carries the velocity,
/// or something else takes the character's motion over: `deployed` is the wingsuit or the
/// parachute out.
///
/// # Safety
///
/// The game thread, before the world update; `character` and `hook` are the local player's.
pub(super) unsafe fn tick(character: &Character, hook: &GrapplingHook, deployed: bool) {
    let mut handback = HANDBACK.lock();
    let Some(current) = *handback else {
        return;
    };
    let lock = &GRAPPLE.get().lock;
    let elapsed_s = current.at.elapsed().as_secs_f32();
    let takeover = Takeover {
        deployed,
        // SAFETY: the caller's contract.
        supported: unsafe { engine::supported(character) },
        reeling: unsafe { engine::reeling_far_end(hook) }.is_some(),
    };
    let Some(why) = current.ending(elapsed_s, takeover, lock) else {
        return;
    };
    *handback = None;
    drop(handback);
    let measured = Vec3::from(character.m_MeasuredWorldVelocity);
    tracing::info!(
        target: "grapple",
        why = why.label(),
        elapsed_s,
        writes = current.writes,
        slowest_mps = ?current.slowest_mps,
        measured_mps = measured.length(),
        expected_mps = expected(current.velocity, elapsed_s).length(),
        "grapple lock: the release handback ends",
    );
}

/// Give the local player's proxy body the release's velocity for the coming step when its own
/// update left it slower, and note when the proxy's own update carries it.
///
/// # Safety
///
/// `character` is the local player, at the end of its pre-physics pass: after its proxy's update
/// and before the physics step, on the thread that steps the world.
pub(super) unsafe fn apply(character: &Character) {
    let mut handback = HANDBACK.lock();
    let Some(current) = handback.as_mut() else {
        return;
    };
    // SAFETY: the caller's contract: outside the step, after the proxy's update.
    let Ok(own) = (unsafe { proxy::proxy_velocity() }) else {
        return;
    };
    let lock = &GRAPPLE.get().lock;
    let elapsed_s = current.at.elapsed().as_secs_f32();
    let Some(velocity) = current.step(own, elapsed_s, lock) else {
        return;
    };
    // SAFETY: as above.
    match unsafe { proxy::set_proxy_velocity(velocity, PhysicsSystem::STEP_SECONDS) } {
        Ok(()) if current.writes == 1 => tracing::info!(
            target: "grapple",
            elapsed_ms = elapsed_s * 1000.0,
            proxy_mps = own.length(),
            given_mps = velocity.length(),
            measured_mps = Vec3::from(character.m_MeasuredWorldVelocity).length(),
            "grapple lock: the release handback gives the proxy the swing's velocity",
        ),
        Ok(()) => {}
        Err(error) => {
            tracing::debug!(target: "grapple", %error, "grapple lock: the release handback found no proxy");
        }
    }
}

/// A release's velocity being handed back.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Handback {
    /// The swing's last velocity, world metres per second.
    velocity: Vec3,
    /// When the line was let go of.
    at: Stamp,
    /// How many steps the proxy was given the velocity.
    writes: u32,
    /// The slowest the proxy's own update left the character, metres per second.
    slowest_mps: Option<f32>,
    /// Whether the proxy's own update has carried the velocity past the settle time.
    carried: bool,
}

/// What else may have taken the character's motion over since the release.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
struct Takeover {
    /// The wingsuit or the parachute is out.
    deployed: bool,
    /// The proxy stands on a surface.
    supported: bool,
    /// The hook reels in along a new line.
    reeling: bool,
}

/// Why a handback ended.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum HandbackEnd {
    TimedOut,
    Carried,
    Deployed,
    Supported,
    Reeling,
}

impl HandbackEnd {
    const fn label(self) -> &'static str {
        match self {
            HandbackEnd::TimedOut => "timed out",
            HandbackEnd::Carried => "the fall carries it",
            HandbackEnd::Deployed => "the wingsuit or the parachute",
            HandbackEnd::Supported => "touched down",
            HandbackEnd::Reeling => "a new reel",
        }
    }
}

impl Handback {
    const fn new(velocity: Vec3, at: Stamp) -> Self {
        Self {
            velocity,
            at,
            writes: 0,
            slowest_mps: None,
            carried: false,
        }
    }

    /// The velocity to give the proxy, `elapsed_s` after the release, when its own update left it
    /// at `own`; `None` when it carries the release's velocity, which past the settle time counts
    /// as the fall having taken it over.
    fn step(&mut self, own: Vec3, elapsed_s: f32, lock: &LockTuning) -> Option<Vec3> {
        let expected = expected(self.velocity, elapsed_s);
        if !expected.is_finite() || self.carried {
            return None;
        }
        if carries(own, expected, lock.handback_carried) {
            self.carried = elapsed_s >= lock.handback_settle_s;
            return None;
        }
        let own_mps = own.length();
        self.slowest_mps = Some(self.slowest_mps.map_or(own_mps, |s| s.min(own_mps)));
        self.writes += 1;
        Some(expected)
    }

    /// Why the handback ends `elapsed_s` after the release, if it does.
    fn ending(&self, elapsed_s: f32, takeover: Takeover, lock: &LockTuning) -> Option<HandbackEnd> {
        if takeover.deployed {
            Some(HandbackEnd::Deployed)
        } else if takeover.reeling {
            Some(HandbackEnd::Reeling)
        } else if takeover.supported {
            Some(HandbackEnd::Supported)
        } else if self.carried {
            Some(HandbackEnd::Carried)
        } else if elapsed_s > lock.handback_for_s {
            Some(HandbackEnd::TimedOut)
        } else {
            None
        }
    }
}

/// The release's velocity `velocity` carried on under gravity for `elapsed_s`.
fn expected(velocity: Vec3, elapsed_s: f32) -> Vec3 {
    velocity - Vec3::Y * GRAVITY_MPS2 * elapsed_s
}

/// Whether `measured` carries `share` of `expected`, measured along its direction: a character
/// turned aside by a wall carries less of it however fast it goes.
fn carries(measured: Vec3, expected: Vec3, share: f32) -> bool {
    measured.is_finite()
        && expected
            .try_normalize()
            .is_none_or(|direction| measured.dot(direction) >= expected.length() * share)
}

/// A leaf lock: nothing else is taken while it is held.
static HANDBACK: Mutex<Option<Handback>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    fn lock() -> LockTuning {
        GRAPPLE.get().lock
    }

    #[test]
    fn a_stopped_proxy_is_given_the_release_velocity_carried_under_gravity() {
        let lock = lock();
        let release = Vec3::new(14.2, 2.8, 9.8);
        let mut handback = Handback::new(release, Stamp::now());
        let given = handback.step(Vec3::ZERO, 0.05, &lock).unwrap();
        assert!(given.abs_diff_eq(release - Vec3::Y * GRAVITY_MPS2 * 0.05, 1e-4));
        assert_eq!(handback.writes, 1);
        assert_eq!(handback.slowest_mps, Some(0.0));
        assert!(!handback.carried);
        // A proxy slowed to a tenth is still short of it.
        assert!(handback.step(release * 0.1, 0.08, &lock).is_some());
        assert_eq!(handback.writes, 2);
    }

    #[test]
    fn a_proxy_carrying_the_velocity_is_left_alone_and_counts_once_settled() {
        let lock = lock();
        let release = Vec3::new(-4.9, 10.9, -7.2);
        let mut handback = Handback::new(release, Stamp::now());
        let early = lock.handback_settle_s * 0.5;
        assert_eq!(handback.step(expected(release, early), early, &lock), None);
        assert!(!handback.carried, "the cancel may still come");
        let late = lock.handback_settle_s + 0.01;
        assert_eq!(handback.step(expected(release, late), late, &lock), None);
        assert!(handback.carried);
        assert_eq!(handback.writes, 0);
        // Once carried, nothing more is given, however the proxy moves.
        assert_eq!(handback.step(Vec3::ZERO, late + 0.05, &lock), None);
        assert_eq!(
            handback.ending(late, Takeover::default(), &lock),
            Some(HandbackEnd::Carried)
        );
    }

    #[test]
    fn a_character_turned_aside_carries_less_of_the_release() {
        let expected = Vec3::new(10.0, 0.0, 0.0);
        assert!(carries(Vec3::new(9.0, 0.0, 0.0), expected, 0.8));
        assert!(!carries(Vec3::new(0.0, 0.0, 12.0), expected, 0.8));
        assert!(!carries(Vec3::splat(f32::NAN), expected, 0.8));
        assert!(carries(Vec3::ZERO, Vec3::ZERO, 0.8), "nothing to carry");
    }

    #[test]
    fn a_takeover_ends_the_handback_at_once_and_the_window_runs_out() {
        let lock = lock();
        let handback = Handback::new(Vec3::X * 20.0, Stamp::now());
        let at = |takeover| handback.ending(0.01, takeover, &lock);
        assert_eq!(at(Takeover::default()), None);
        assert_eq!(
            at(Takeover {
                deployed: true,
                ..Takeover::default()
            }),
            Some(HandbackEnd::Deployed)
        );
        assert_eq!(
            at(Takeover {
                supported: true,
                ..Takeover::default()
            }),
            Some(HandbackEnd::Supported)
        );
        assert_eq!(
            at(Takeover {
                reeling: true,
                ..Takeover::default()
            }),
            Some(HandbackEnd::Reeling)
        );
        assert_eq!(
            handback.ending(lock.handback_for_s + 0.01, Takeover::default(), &lock),
            Some(HandbackEnd::TimedOut)
        );
    }
}
