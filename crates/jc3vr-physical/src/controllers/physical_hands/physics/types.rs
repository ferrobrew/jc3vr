//! The hand bodies' public readout types: the phase and the per-step status each hand's body
//! shows, the callback's live counters, and what a hand's grip holds through a joint.

use glam::{Vec2, Vec3};
use jc3gi::physics::PhysicsGameObject;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Pose;

use crate::controllers::physical_hands::physics::blows::BlowReport;

/// What a hand body is doing.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub enum BodyPhase {
    /// No body.
    #[default]
    Absent,
    /// A body out of the simulation, waiting for its hand to act again.
    Parked,
    /// A body in the simulation, driven toward its hand.
    Acting,
}

/// One hand body on the last step, for the readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct HandBodyStatus {
    pub phase: BodyPhase,
    pub body_id: Option<u32>,
    /// The body's collision-filter word as the world holds it.
    pub filter_info: Option<u32>,
    /// How far the body is short of where it was sent, metres.
    pub lag_m: f32,
    pub speed_mps: f32,
    /// The share of the hand's strongest pull used, `0..=1`.
    pub force_share: f32,
    /// The share of the hand's strongest twist used, `0..=1`.
    pub torque_share: f32,
    /// Times the body fell too far behind and was put back on its hand.
    pub resets: u64,
    /// The id of the constraint that joins the body to what its grip holds.
    pub joint: Option<u32>,
}

/// The hand bodies' readout.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HandBodiesStatus {
    /// Whether the pre-simulation callback is registered.
    pub registered: bool,
    /// Pre-simulation steps the callback has run.
    pub steps: u64,
    /// The player's collision system group the bodies share.
    pub system_group: Option<u32>,
    /// Indexed by [`Hand::index`](jc3vr_input::frame::Hand::index).
    pub hands: [HandBodyStatus; 2],
    /// The push the hands give the player, world `(x, z)` metres per second.
    pub push: Vec2,
    pub created: u64,
    pub destroyed: u64,
    /// Contacts the bodies started, as the collision listener reported them.
    pub contacts: u64,
    /// Contacts dropped because more arrived between two frame ticks than the queue holds.
    pub dropped_contacts: u64,
    /// Blows dealt to characters.
    pub(crate) blows: u64,
    pub last_blow: Option<BlowReport>,
    /// Shoves and yanks the hands gave characters they held.
    pub shoves: u64,
    /// Those that reached a knockdown.
    pub knockdowns: u64,
    pub last_error: Option<String>,
}

/// The pre-simulation callback's live state, read from atomics only, so any thread may read it.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct CallbackStatus {
    /// Whether the callback is registered with the physics system.
    pub registered: bool,
    /// Times the callback has fired: the physics steps it began on the step clock
    /// ([`jc3vr_core::published::Step`]).
    pub fires: u64,
    /// The game thread's id, as the registration saw it; zero before it.
    pub game_thread: u32,
    /// The id of the thread the callback last fired on; zero before it first fired.
    pub firing_thread: u32,
    /// Whether each hand's body has contact events on, indexed by
    /// [`Hand::index`](jc3vr_input::frame::Hand::index).
    pub listening: [bool; 2],
}

/// An object's body a hand's grip holds through a joint.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct HoldTarget {
    pub object: GamePtr<PhysicsGameObject>,
    pub body: u32,
    /// The desired palm frame on the object, in game space, captured when the joint is created.
    pub palm: Pose,
    /// The carried assembly's mass allocated to this hand, excluding the hand body, kilograms.
    /// The retained holders divide this mass without counting an assembly twice. For a ragdoll it
    /// is the bone the hand holds, from which the rest of the body hangs.
    pub mass_kg: f32,
    /// How far the hand's goal is moved so that the object's centre stays out of the player's
    /// body, world space.
    pub keep_out: Vec3,
    /// Whether both hands hold the object.
    pub shared: bool,
    /// The hand's strongest pull on the object, newtons: what a carry of it would have
    /// ([`HoldTuning::carrying`](crate::controllers::physical_hands::hold::HoldTuning::carrying)),
    /// so a joined object is lifted as a carried one is.
    pub hand_force_n: f32,
    /// Whether the object hangs on constraints of its own, a ragdoll, an articulated object, or a
    /// door on its hinge: the drive pulls it softly rather than closing its lag in one step, since
    /// the rest of the assembly stores momentum the drive does not see
    /// ([`state::holding_tuning`]).
    ///
    /// [`state::holding_tuning`]: crate::controllers::physical_hands::physics::state::holding_tuning
    pub(crate) constrained: bool,
}
