//! The wrist IK targets: each controller-driven hand's wrist queued on HumanIK's `MAIN` pass at
//! the pre-solve seam, the entry of the pose-finalization pass (see
//! `docs/engine/character/humanik.md`).
//!
//! Per hand and tick:
//!
//! - the target is the wrist frame from [`crate::controllers::hands::pose`], composed into the
//!   world through the head and brought into the character's model space through its current world
//!   matrix;
//! - the position target overwrites the effector's translation, and the rotation target is the
//!   delta from the animated wrist frame (built from the animated knuckles) to the target frame,
//!   which the engine pre-multiplies onto the pre-solve orientation;
//! - both are queued at `UPPER_BODY` so the combined pass step does not depend on the order in
//!   which targets were queued, without interpolation or blend-out because they are re-queued every
//!   tick, and with the reaches scaled by the hand's tier weight;
//! - the position target's pull ramps up as the target nears the full length of the character's
//!   measured arm ([`reach::pull_ramp`]), so reach propagates into the shoulder and chest only when
//!   the arm alone cannot get there, and the body IK's pin on that shoulder yields by the same ramp
//!   so it does not hold the girdle back;
//! - the `SECONDARY` pass is switched off for the hand ([`crate::controllers::hands::secondary`])
//!   at that pass's own entry ([`before_secondary`]), after the state tasks that write its keys,
//!   and the wrist's current reach is zeroed there so that a stale `SECONDARY` target cannot pull
//!   it back.
//!
//! While the procedural body poses the torso ([`crate::controllers::body::procedural`]), the
//! targets are queued at the HumanIK solve gate instead ([`queue_or_defer`], [`queue_deferred`]):
//! the rotation target is a delta from the wrist as it stands before the solve, and only after the
//! gate's write is that the wrist the procedural torso carries. There the targets are also kept out
//! of the torso, the pull is zero so the solve cannot move the torso to reach, and each arm gets an
//! elbow hint.
//!
//! The wielded weapon rides the hand's attach bone, a child of the wrist, and the engine refreshes
//! the weapon's cached transform from that bone right after the `MAIN` solve, so the gun follows
//! the IK-driven wrist within the same tick without a joint override.
//!
//! Each tick's world-space targets are recorded ([`tick_records`]) for the render-time late update,
//! which corrects the rendered hands and weapon by the controllers' motion since. Before anything is
//! queued, the character's arms are measured from the pre-solve pose ([`rig::measure`]); after the
//! solve, each driven hand's shortfall (the target less the solved wrist) is published with the
//! solved joints for the late update's detach.

use std::{
    cell::{Cell, RefCell},
    ptr,
    sync::atomic::{AtomicBool, AtomicPtr, Ordering},
};

use glam::{Mat4, Vec3};
use jc3gi::character::character::Character;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};
use jc3vr_view::{headpose, headpose::skeleton::SkeletonKey};
use parking_lot::Mutex;

use crate::{
    controllers::{
        body::{
            live,
            procedural::{ArmContext, arm_context, owns_body},
            unarmed,
        },
        body_frame,
        hands::{
            self, ActiveHands,
            ik::hand::{HandRequest, joint, queue_hand, wrist_target},
            late, rig,
            secondary::{self, SecondaryParts, Switched},
            tuning::HANDS,
        },
    },
    hooks::character::body_ik,
};

mod hand;
mod model;
mod ownership;

#[cfg(test)]
mod tests;

pub use hand::bone_index;
pub(crate) use hand::knuckle_names;
pub(crate) use model::queue_model_wrists;

/// The effective controller weights for a placement in this pose-finalization pass, of the
/// character and the animation controller at these addresses, which are identities only.
pub(crate) fn placement_weights(character: usize, controller: usize) -> [f32; 2] {
    ownership::weights(character, controller)
}

/// The hands the controllers drive this tick, decided before the body IK queues its hand pins so
/// that a pin never competes with a controller target.
#[derive(Clone)]
pub(crate) struct HandPlan {
    active: Option<ActiveHands>,
    weights: [f32; 2],
    arm_identity: Option<(SkeletonKey, usize)>,
}

impl HandPlan {
    /// Whether the controllers drive `hand` this tick, at any weight.
    pub fn drives(&self, hand: Hand) -> bool {
        self.weights[hand.index()] > 0.0
    }

    /// [`drives`](Self::drives) for both hands, indexed by [`Hand::index`].
    pub fn driven(&self) -> [bool; 2] {
        Hand::BOTH.map(|hand| self.drives(hand))
    }

    unsafe fn current_for(&self, character: &Character) -> bool {
        unsafe { rig::prepare(character) };
        self.arm_identity.is_some() && self.arm_identity == rig::identity()
    }
}

/// Decide which hands the controllers drive this tick: hand IK on, the hands active
/// ([`hands::active_hands`]), the hand tracked, its tier weight above zero, and the player's body
/// live ([`live`]) with the headpose driving it.
///
/// # Safety
///
/// The local character and controller must be live on their serialized owning thread.
pub(crate) unsafe fn plan(character: &Character) -> HandPlan {
    unsafe { rig::prepare(character) };
    let active = hands::active_hands().filter(|_| live() && headpose::is_active());
    let tier_weights = body_frame::tiers().weights;
    let tracked = Hand::BOTH.map(|hand| {
        active
            .as_ref()
            .is_some_and(|a| a.hands[hand.index()].is_some())
    });
    let weights = ownership::effective_weights(tracked, tier_weights);
    HandPlan {
        active,
        weights,
        arm_identity: rig::identity(),
    }
}

/// What the hand IK did for one hand on its last tick, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct HandIkStatus {
    /// Whether position and rotation targets were queued.
    pub queued: bool,
    /// Why nothing was queued, when nothing was.
    pub skip: Option<HandIkSkip>,
    /// The tier weight the reaches were scaled by.
    pub weight: f32,
    /// The distance from the animated wrist to the queued target, metres.
    pub reach_distance: f32,
    /// The angle of the queued rotation target, degrees.
    pub rotation_deg: f32,
    /// The target's distance from the character's pre-solve shoulder joint, as a fraction of his
    /// measured arm length; `None` before the arm is measured.
    pub extension: Option<f32>,
    /// The pull the position target was queued with, after the tier weight.
    pub pull: f32,
    /// How far the body IK's shoulder pin on this side was released for the reach, `0..=1`.
    pub shoulder_yield: f32,
    /// Whether the `SECONDARY` pass's wrist target was switched off this tick.
    pub secondary_wrist_off: bool,
    /// Whether the weapon off-hand grip was switched off this tick.
    pub secondary_grip_off: bool,
    /// Whether the wrist was held by a weak `SECONDARY` target while the weapon off-hand grip
    /// solved for the other wrist.
    pub secondary_wrist_held: bool,
    /// Whether a game system held a live `MAIN` target on the wrist, which the controller target
    /// replaced.
    pub overrode_live_target: bool,
    /// Whether the target was queued at the solve gate, on the procedural torso.
    pub at_gate: bool,
    /// How far the torso's keep-out moved the wrist target, metres.
    pub kept_out_m: f32,
    /// Whether an elbow hint was queued.
    pub elbow_hint: bool,
}

/// Why no wrist target was queued for a hand.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum HandIkSkip {
    /// Hand IK is off, the hands are inert, the hand is untracked, or its tier yields it fully.
    NotDriven,
    /// HumanIK is globally disabled or the character is at reduced LOD.
    IkGatedOff,
    /// No valid head anchor yet.
    NoAnchor,
    /// The wrist bone does not map to the expected effector.
    UnmappedWrist,
    /// The knuckle bones did not resolve, or the hand is degenerate.
    NoHandFrame,
}

impl HandIkSkip {
    pub const fn label(self) -> &'static str {
        match self {
            HandIkSkip::NotDriven => "not driven",
            HandIkSkip::IkGatedOff => "HumanIK gated off",
            HandIkSkip::NoAnchor => "no head anchor",
            HandIkSkip::UnmappedWrist => "wrist has no effector",
            HandIkSkip::NoHandFrame => "knuckle bones unresolved",
        }
    }
}

/// The last tick's per-hand status, indexed by [`Hand::index`].
pub fn status() -> [HandIkStatus; 2] {
    *STATUS.lock()
}

/// One hand's recorded target for a tick: the world-space wrist frame the IK was asked to reach,
/// and the weight it was asked at.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct TickTarget {
    pub wrist: Pose,
    pub weight: f32,
    pub owner: TargetOwner,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum TargetOwner {
    Controller,
    Wingsuit,
}

/// The last two ticks' targets per hand: `previous` is the tick before `current`.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct TickRecords {
    pub previous: [Option<TickTarget>; 2],
    pub current: [Option<TickTarget>; 2],
}

/// The last two ticks' recorded targets.
pub fn tick_records() -> TickRecords {
    *TICKS.lock()
}

/// The local player character, published every tick for the render-phase weapon hook's ownership
/// test (which must not call into the engine from a render job). `None` before the first tick.
#[inline]
pub fn local_character() -> Option<GamePtr<Character>> {
    GamePtr::new(LOCAL_CHARACTER.load(Ordering::Relaxed))
}

/// Whether `character` is the local player's ([`local_character`]), by its address alone: false for
/// null and before the first tick.
#[inline]
pub fn is_local_character(character: *const Character) -> bool {
    !character.is_null() && LOCAL_CHARACTER.load(Ordering::Relaxed).cast_const() == character
}

/// Queue the wrist targets for the hands `plan` drives at the entry of the pose-finalization pass,
/// or, while the procedural body poses the torso, keep the plan for the solve gate
/// ([`queue_deferred`]).
///
/// # Safety
///
/// As [`queue`].
pub(crate) unsafe fn queue_or_defer(character: *mut Character, plan: HandPlan) {
    ownership::clear();
    MODEL_TARGETS.set([None; 2]);
    SECONDARY_PLAN.set(None);
    if !unsafe { character.as_ref() }.is_some_and(|owner| owner.m_IsLocalCharacter) {
        DEFERRED.replace(None);
        return;
    }
    {
        let mut ticks = TICKS.lock();
        ticks.previous = ticks.current;
        ticks.current = [None; 2];
    }
    *STATUS.lock() = [HandIkStatus::default(); 2];
    if !unsafe { character.as_ref() }.is_some_and(|owner| unsafe { plan.current_for(owner) }) {
        DEFERRED.replace(None);
        return;
    }
    if let Some(owner) = unsafe { character.as_ref() }.filter(|c| c.m_IsLocalCharacter) {
        LOCAL_CHARACTER.store(character, Ordering::Relaxed);
        ownership::publish(
            character as usize,
            owner.m_AnimatedModel.m_AnimationController as usize,
            plan.weights,
        );
    }
    if owns_body() {
        DEFERRED.replace(Some(plan));
    } else {
        unsafe { queue(character, &plan, None) };
    }
}

/// Queue the plan [`queue_or_defer`] kept for the solve gate, against the procedural torso the gate
/// just wrote. Called from the gate, after the procedural body.
///
/// # Safety
///
/// As [`queue`]; called from the solve gate's pre-call detour.
pub(crate) unsafe fn queue_deferred(character: *mut Character) {
    let Some(plan) = DEFERRED.take() else {
        return;
    };
    let arms = arm_context();
    if !GATE_LOGGED.swap(true, Ordering::Relaxed) {
        tracing::info!(
            target: "controllers",
            on_procedural_torso = arms.is_some(),
            "hand IK: queued the wrist targets at the solve gate",
        );
    }
    unsafe { queue(character, &plan, arms.as_ref()) };
}

/// The model-space wrist targets of the plan [`queue_or_defer`] kept for this pass's solve gate,
/// before the torso's keep-out, each with its hand's tier weight: where the hands are reaching,
/// for the procedural body's clavicles. `None` for a hand the plan does not drive, and for both
/// when no plan is kept.
///
/// # Safety
///
/// As [`queue_deferred`]; called from the solve gate before it.
pub(crate) unsafe fn deferred_wrist_targets(character: &Character) -> [Option<(Vec3, f32)>; 2] {
    DEFERRED.with_borrow(|plan| {
        let Some((plan, active)) = plan
            .as_ref()
            .and_then(|plan| plan.active.as_ref().map(|active| (plan, active)))
            .filter(|(plan, _)| {
                headpose::anchor().is_some() && unsafe { plan.current_for(character) }
            })
        else {
            return [None; 2];
        };
        Hand::BOTH.map(|hand| {
            let cockpit = active.hands[hand.index()].filter(|_| plan.drives(hand))?;
            let target = wrist_target(character, active, &cockpit);
            target
                .position
                .is_finite()
                .then_some((target.position, plan.weights[hand.index()]))
        })
    })
}

/// Queue the wrist targets for the hands `plan` drives, switch the `SECONDARY` pass off for them,
/// and record the tick. Called at the entry of the pose-finalization pass, after the body IK has
/// published this tick's head anchors, or at the solve gate with `arms` while the procedural body
/// poses the torso.
///
/// # Safety
///
/// `character` must be null or a live character; called from the pre-call finalize detour or the
/// solve gate.
unsafe fn queue(character: *mut Character, plan: &HandPlan, arms: Option<&ArmContext>) {
    let Some(character) = (unsafe { character.as_mut() }).filter(|c| c.m_IsLocalCharacter) else {
        return;
    };
    if !unsafe { plan.current_for(character) } {
        return;
    }
    LOCAL_CHARACTER.store(character, Ordering::Relaxed);

    let measured = match unsafe { character.m_AnimatedModel.m_AnimationController.as_mut() } {
        Some(controller) => unsafe { rig::measure(character, controller) },
        None => {
            rig::invalidate();
            [None; 2]
        }
    };
    let shoulders_pinned = body_ik::shoulders_driven();

    let mut status = *STATUS.lock();
    let mut targets = MODEL_TARGETS.get();
    for hand in Hand::BOTH {
        if targets[hand.index()].is_some() {
            continue;
        }
        status[hand.index()] = match (&plan.active, plan.drives(hand)) {
            (Some(active), true) => {
                let request = HandRequest {
                    hand,
                    weight: plan.weights[hand.index()],
                    arm: measured[hand.index()],
                    shoulder_pinned: shoulders_pinned[hand.index()],
                    torso: arms.copied(),
                };
                unsafe { queue_hand(character, active, request) }.map_or_else(
                    |skip| HandIkStatus {
                        skip: Some(skip),
                        ..HandIkStatus::default()
                    },
                    |(status, target)| {
                        targets[hand.index()] = Some(target);
                        status
                    },
                )
            }
            _ => HandIkStatus {
                skip: Some(HandIkSkip::NotDriven),
                ..HandIkStatus::default()
            },
        };
    }

    // The game's secondary hand IK (the weapon's off-hand grip, the grapple fire arm, and the
    // parachute handles) is switched off for every driven hand, whether or not its target could be
    // queued: the controllers own the arm either way, and the game's secondary targets would
    // otherwise move a hand the player is holding elsewhere. It acts at the `SECONDARY` pass's
    // entry, after the state tasks that write the keys inside this pass.
    let driven = Hand::BOTH.map(|hand| {
        MODEL_TARGETS.get()[hand.index()].is_some() || (plan.active.is_some() && plan.drives(hand))
    });
    SECONDARY_PLAN.set(Some(SecondaryPlan {
        character: character as *mut Character as usize,
        driven,
    }));

    let mut ticks = TICKS.lock();
    ticks.current = targets;
    drop(ticks);
    *STATUS.lock() = status;
}

/// Switch the `SECONDARY` pass off for the hands [`queue`] recorded as driven this tick, and switch
/// the off-hand weapon grip off for both hands while the weapon-agnostic body releases it
/// ([`unarmed::release_grip`]). Called at the entry of the `SECONDARY` pass, after every writer of
/// its keys, including the state tasks the pose-finalization pass runs after its entry.
///
/// # Safety
///
/// `character` must be null or a live character; called from the pre-call `SECONDARY` pass detour.
pub(crate) unsafe fn before_secondary(character: *mut Character) {
    let Some(character) = (unsafe { character.as_mut() }).filter(|c| c.m_IsLocalCharacter) else {
        return;
    };
    let address = character as *mut Character as usize;
    let driven = SECONDARY_PLAN
        .take()
        .filter(|plan| plan.character == address)
        .map_or([false; 2], |plan| plan.driven);
    let release_grip = unarmed::release_grip();
    let mut switched = [Switched::default(); 2];
    for hand in Hand::BOTH {
        let parts = SecondaryParts {
            wrist_target: driven[hand.index()],
            weapon_grip: driven[hand.index()] || release_grip,
        };
        if parts.wrist_target || parts.weapon_grip {
            switched[hand.index()] =
                unsafe { secondary::switch_off(&mut character.m_Blackboard, hand, parts) };
        }
        if parts.wrist_target {
            secondary::release_wrist(&mut character.m_HIK, hand);
        }
    }
    // A grip the switch left running solves for its own wrist and pulls the body with it; the
    // released driven wrists are held weakly where the controllers put them meanwhile.
    let mut held = [false; 2];
    if let Some(grip) = unsafe { secondary::weapon_grip_target(&mut character.m_Blackboard) } {
        let targets = TICKS.lock().current;
        for hand in Hand::BOTH.into_iter().filter(|h| *h != grip) {
            if let Some(target) = targets[hand.index()].filter(|_| driven[hand.index()]) {
                held[hand.index()] = unsafe {
                    secondary::hold_wrist(
                        &mut character.m_Blackboard,
                        hand,
                        target.wrist.position,
                        HANDS.get().ik.secondary_hold_reach,
                    )
                };
            }
        }
    }
    let mut status = STATUS.lock();
    for hand in Hand::BOTH {
        let s = &mut status[hand.index()];
        s.secondary_wrist_off = switched[hand.index()].wrist_target;
        s.secondary_grip_off = switched[hand.index()].weapon_grip;
        s.secondary_wrist_held = held[hand.index()];
    }
}

/// Queue the plan [`queue_or_defer`] kept for a solve gate that did not run, with no procedural
/// torso, so the hands' status and records say what became of this tick's targets. Called at the
/// end of the pass.
///
/// # Safety
///
/// As [`queue`].
pub(crate) unsafe fn flush_deferred(character: *mut Character) {
    if let Some(plan) = DEFERRED.take() {
        unsafe { queue(character, &plan, None) };
    }
}

/// Forget this thread's `SECONDARY` plan, and a plan kept for a solve gate that did not run, at the
/// end of a pose-finalization pass, so that a pass whose solve did not run (HumanIK switched off)
/// leaves nothing for a later one.
pub(crate) fn end_finalize() {
    ownership::clear();
    MODEL_TARGETS.set([None; 2]);
    SECONDARY_PLAN.set(None);
    DEFERRED.take();
}

/// Publish the post-solve pose the late update swings the forearm about, and the bone indices it
/// edits. Called at the end of the pose-finalization pass, after the solve.
///
/// # Safety
///
/// `character` must be null or a live character; called from the post-call `UpdatePropEffects`
/// detour.
pub(crate) unsafe fn after_solve(character: *mut Character) {
    let Some(character) = (unsafe { character.as_mut() }).filter(|c| c.m_IsLocalCharacter) else {
        return;
    };
    let Some(controller) = (unsafe { character.m_AnimatedModel.m_AnimationController.as_mut() })
    else {
        return;
    };
    let bones = Hand::BOTH.map(|hand| unsafe { late::HandBones::resolve(controller, hand) });
    let to_world = Mat4::from(character.m_WorldMatrixT1);
    let targets = TICKS.lock().current;
    let joints = Hand::BOTH.map(|hand| {
        let b = &bones[hand.index()];
        if b.elbow() == 0 || b.wrist() == 0 {
            return None;
        }
        let wrist = unsafe { joint(controller, b.wrist() as u32) }?.0;
        let elbow = unsafe { joint(controller, b.elbow() as u32) }?.0;
        Some(late::ArmJoints {
            elbow,
            wrist,
            miss: targets[hand.index()]
                .map(|t| t.wrist.position - to_world.transform_point3(wrist))
                .filter(|m| m.is_finite()),
        })
    });
    late::publish_solved(bones, joints);
}

fn log_once(flag: &AtomicBool, message: &str) {
    if !flag.swap(true, Ordering::Relaxed) {
        tracing::warn!(target: "controllers", "hand IK: {message}");
    }
}

static STATUS: Mutex<[HandIkStatus; 2]> = Mutex::new(
    [HandIkStatus {
        queued: false,
        skip: None,
        weight: 0.0,
        reach_distance: 0.0,
        rotation_deg: 0.0,
        extension: None,
        pull: 0.0,
        shoulder_yield: 0.0,
        secondary_wrist_off: false,
        secondary_grip_off: false,
        secondary_wrist_held: false,
        overrode_live_target: false,
        at_gate: false,
        kept_out_m: 0.0,
        elbow_hint: false,
    }; 2],
);
static TICKS: Mutex<TickRecords> = Mutex::new(TickRecords {
    previous: [None; 2],
    current: [None; 2],
});
static LOCAL_CHARACTER: AtomicPtr<Character> = AtomicPtr::new(ptr::null_mut());

/// The hands whose `SECONDARY` targets [`before_secondary`] switches off, recorded by [`queue`] for
/// the same pose-finalization pass, which runs on one thread.
#[derive(Copy, Clone)]
struct SecondaryPlan {
    /// The address of the character the plan was made for, an identity only.
    character: usize,
    driven: [bool; 2],
}

// The pose-finalization pass runs whole on one thread, so its seams hand these to each other
// through thread-locals, which `queue_or_defer` resets at the entry and `end_finalize` clears after
// the trampoline.
thread_local! {
    /// The wrists [`queue_model_wrists`] queued this pass, which the controllers' queue then leaves
    /// alone and the `SECONDARY` plan counts as driven.
    static MODEL_TARGETS: Cell<[Option<TickTarget>; 2]> = const { Cell::new([None; 2]) };
    static SECONDARY_PLAN: Cell<Option<SecondaryPlan>> = const { Cell::new(None) };
    /// The plan [`queue_or_defer`] keeps for the solve gate of the same pass, which runs on the
    /// same thread.
    static DEFERRED: RefCell<Option<HandPlan>> = const { RefCell::new(None) };
}
static GATE_LOGGED: AtomicBool = AtomicBool::new(false);
static UNMAPPED_LOGGED: AtomicBool = AtomicBool::new(false);
static KNUCKLES_LOGGED: AtomicBool = AtomicBool::new(false);
static LIVE_TARGET_LOGGED: AtomicBool = AtomicBool::new(false);
