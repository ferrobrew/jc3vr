//! Whether the physical hands hold the body on a climb, and the climb's reads of the bodies it
//! climbs, as the physical hands publish them for the body and the rig.
//!
//! The climb's state is read with its freshness at the moment of reading (a grip the last
//! pre-simulation step left, within a moment of it), and a body's place and identity are read from
//! the physics world when asked, so the climb contributes its readers rather than a copy
//! ([`crate::contributions::BodyContributions::climb`]), once at installation, before any reader
//! runs. Until then every reader answers as if there were no climb and no body.

use body_rig::math::geometry::point_velocity;
use glam::{Affine3A, Vec3};

use crate::contributions;

/// The climb's readers, registered by the physical hands.
pub struct ClimbReaders {
    /// Whether a hand grips the world, as the last pre-simulation step left it.
    pub climbing: fn() -> bool,
    /// The place and motion of a body, or `None` for a freed slot or a motion that is not finite.
    /// Called on the game thread, outside the physics step.
    pub body_frame: unsafe fn(u32) -> Option<BodyFrame>,
    /// The current identity of an added body. Called outside the physics step, while body creation
    /// and destruction are not running.
    pub body_identity: unsafe fn(u32) -> Option<BodyIdentity>,
}

/// Whether a hand grips the world, as the last pre-simulation step left it: the procedural body
/// hangs the legs while one does, and the rig leaves the root to the climb.
pub fn climbing() -> bool {
    readers().is_some_and(|readers| (readers.climbing)())
}

/// The place and motion of the body `body`, or `None` for a freed slot or a motion that is not
/// finite.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub unsafe fn body_frame(body: u32) -> Option<BodyFrame> {
    let readers = readers()?;
    unsafe { (readers.body_frame)(body) }
}

/// The current identity of an added body, checked before reading its engine instance.
///
/// # Safety
///
/// Outside the physics step, while body creation and destruction are not running.
pub unsafe fn body_identity(body: u32) -> Option<BodyIdentity> {
    let readers = readers()?;
    unsafe { (readers.body_identity)(body) }
}

/// The live metadata of a reached body. Static world geometry may have no engine owner.
///
/// The world, its body array, and the body's instance, owner, and shape are held as addresses, zero
/// for none: together they tell the body from another given its number, and nothing follows them.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct BodyIdentity {
    pub world: usize,
    pub bodies: usize,
    pub instance: usize,
    pub owner: usize,
    pub shape: usize,
    pub motion: u32,
    pub static_body: bool,
    pub lifetime: u64,
}

/// A body's place and motion, game space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct BodyFrame {
    /// The body's transform.
    pub transform: Affine3A,
    /// Whether the body is static, which never moves.
    pub is_static: bool,
    /// Whether the body is keyframed, moved along a set path.
    pub is_keyframed: bool,
    /// The body's mass, or `None` for an infinite one.
    pub mass_kg: Option<f32>,
    pub centre: Vec3,
    pub linear: Vec3,
    pub angular: Vec3,
}

impl BodyFrame {
    /// The velocity of the body's point at `at`, world space.
    pub fn point_velocity(&self, at: Vec3) -> Vec3 {
        if self.is_static {
            return Vec3::ZERO;
        }
        point_velocity(self.centre, self.linear, self.angular, at)
    }
}

fn readers() -> Option<&'static ClimbReaders> {
    contributions::get().and_then(|contributions| contributions.climb.as_ref())
}
