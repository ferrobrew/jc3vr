//! Getting an occupant pulled out of a seat past the vehicle they leave.
//!
//! The ragdoll starts in the seat, inside the vehicle's own bodies, and its limbs catch on the
//! pillars, the seat, and the door on the way out: with a door a third open, a hand that pulled for
//! ten seconds never brought the driver out. So from the yank, while a hand holds the character,
//! each of their bodies passes through each of the vehicle's, the doors hanging from it included,
//! by the pair collision filter, as a held body passes through the player
//! ([`carry_collision`](crate::controllers::physical_hands::carry_collision)). They still meet the
//! ground and everything else.
//!
//! Once the character is clear of the whole vehicle, the two collide again for good. Let go of
//! before that, the character collides again after
//! [`LeavingTuning::let_go_s`](crate::controllers::physical_hands::characters::tuning::LeavingTuning::let_go_s),
//! so that they do not sink through the floor, and passes through once more when a hand takes them
//! again.

use std::sync::atomic::{AtomicBool, Ordering};

use glam::{Affine3A, Mat3A, Vec3, Vec3A};
use jc3gi::{
    character::character::Character,
    havok::{hkAabb, hkTransformf},
    physics::{PhysicsGameObject, PhysicsSystem, hknpPairCollisionFilter, hknpWorld},
    vehicle::vehicle::Vehicle,
};
use jc3vr_body::controllers::physics::{
    bodies,
    havok::{affine, vector},
    refs::Weak,
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use parking_lot::Mutex;
use serde::Serialize;

use crate::controllers::physical_hands::{
    carry_collision::{Context, Identity, live_body},
    characters::tuning::CHARACTERS,
    doors::engine as door_engine,
    world::World,
};

/// Whether a pulled occupant passes through the vehicle they leave: a switch in the debug UI, on by
/// default.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// How far a pulled occupant has got.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Colliding with the vehicle, in no hand.
    Waiting,
    /// Passing through the vehicle.
    Passing,
    /// Clear of the vehicle, and colliding with it for good.
    Clear,
    /// Back on their feet or seated before they were clear, and colliding with it for good.
    Up,
    /// The character is gone.
    Gone,
    /// The vehicle has no bodies in the world.
    NoVehicle,
    /// Switched off, or the game is not in gameplay.
    Off,
}

impl Phase {
    /// Whether nothing is left to do for the character.
    const fn ends(self) -> bool {
        matches!(self, Phase::Clear | Phase::Up | Phase::Gone)
    }
}

/// How far `character` has got out of the vehicle a hand took them out of; `None` once they have
/// left it, and for any other character.
pub fn phase(character: GamePtr<Character>) -> Option<Phase> {
    LEAVING
        .lock()
        .iter()
        .find(|l| l.character == character)
        .map(|l| l.phase)
}

/// Note that a hand took `character` out of a seat of `vehicle`.
///
/// # Safety
///
/// The game thread; `character` must be a live character.
pub(crate) unsafe fn begin(character: GamePtr<Character>, vehicle: GamePtr<Vehicle>) {
    // SAFETY: forwarded from the caller.
    let character_life = unsafe { Weak::of(&(*character.game_object().as_ptr()).m_WeakThis) };
    let leaving = Leaving {
        character,
        character_life,
        vehicle,
        began: Stamp::now(),
        held: None,
        ragdolled: false,
        phase: Phase::Waiting,
        context: None,
        pairs: Vec::new(),
    };
    LEAVING.lock().push(leaving);
    tracing::info!(
        target: "controllers",
        character = character.address(),
        vehicle = vehicle.address(),
        "physical hands: characters: a pulled occupant is to leave the vehicle"
    );
}

/// Note that a hand holds a body of `owner` on this tick. It counts for a leaving character only when
/// `owner` is that character.
pub(crate) fn hold(owner: GamePtr<PhysicsGameObject>) {
    let mut leaving = LEAVING.lock();
    for leaving in leaving
        .iter_mut()
        .filter(|l| l.character.physics_object() == owner)
    {
        leaving.held = Some(Stamp::now());
    }
}

/// Bring the collisions between each leaving character and their vehicle up to date, just before
/// the world step.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub(crate) unsafe fn step() {
    if LEAVING.lock().is_empty() {
        return;
    }
    let Some(mut world) = (unsafe { World::get() }) else {
        return;
    };
    let Some(physics) = (unsafe { PhysicsSystem::get() }) else {
        return;
    };
    let Some(filter) = (unsafe { physics.m_PairCollisionFilter.as_mut() }) else {
        return;
    };
    let context = Context {
        world: world.world() as *const hknpWorld as usize,
        filter: filter as *mut _ as usize,
    };
    let running = enabled() && jc3vr_core::hooks::in_gameplay() && !jc3vr_core::is_shutting_down();
    let now = Stamp::now();
    let mut pair_world = PairWorld {
        world: world.world_mut(),
        filter,
    };
    // Unlocked while they step: letting go of a character's last reference destroys their bodies,
    // which comes back through `destroying`.
    let mut all = std::mem::take(&mut *LEAVING.lock());
    all.retain_mut(|leaving| {
        if leaving.context.is_some_and(|known| known != context) {
            tracing::warn!(
                target: "controllers",
                character = leaving.character.address(),
                "physical hands: characters: the physics world changed under a pulled occupant"
            );
            return false;
        }
        leaving.context = Some(context);
        unsafe { leaving.step(&mut pair_world, now, running) }
    });
    LEAVING.lock().append(&mut all);
}

/// Have every leaving character collide with their vehicle again, and forget them.
///
/// # Safety
///
/// The shutdown cleanup, on the game thread outside the physics step.
pub(crate) unsafe fn clear() {
    let all = std::mem::take(&mut *LEAVING.lock());
    unsafe {
        with_filter(|world, context| {
            for mut leaving in all {
                if leaving.context == Some(context) {
                    leaving.collide(world);
                }
            }
        })
    };
}

/// Let go of the pairs of the bodies the world is about to destroy.
///
/// # Safety
///
/// Called from the world's destruction call with its arguments: `ids` points at `count` ids, or is
/// null or `count` is not positive.
pub(crate) unsafe fn destroying(world: *mut hknpWorld, ids: *const u32, count: i32) {
    if world.is_null() || ids.is_null() || count <= 0 {
        return;
    }
    let mut all = LEAVING.lock();
    if all.iter().all(|leaving| leaving.pairs.is_empty()) {
        return;
    }
    // SAFETY: forwarded from the caller.
    let ids = unsafe { std::slice::from_raw_parts(ids, count as usize) };
    unsafe {
        with_filter(|pair_world, context| {
            if context.world != world as usize {
                return;
            }
            for leaving in all.iter_mut().filter(|l| l.context == Some(context)) {
                leaving.pairs.retain(|(a, b)| {
                    let dying = ids.contains(&a.body) || ids.contains(&b.body);
                    if dying {
                        pair_world.enable(a, b);
                    }
                    !dying
                });
            }
        })
    };
}

/// A character a hand took out of a seat, until they are clear of the vehicle.
struct Leaving {
    character: GamePtr<Character>,
    character_life: Weak,
    /// The vehicle, only ever compared with the owners of live bodies.
    vehicle: GamePtr<Vehicle>,
    began: Stamp,
    /// When a hand last held them.
    held: Option<Stamp>,
    /// Whether they have been a ragdoll since the yank, which only queues it.
    ragdolled: bool,
    phase: Phase,
    context: Option<Context>,
    /// The pairs of a body of theirs and one of the vehicle's that pass through each other.
    pairs: Vec<(Identity, Identity)>,
}

impl Leaving {
    /// Bring the pairs up to date, and return whether the character is still leaving.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step.
    unsafe fn step(&mut self, world: &mut PairWorld<'_>, now: Stamp, running: bool) -> bool {
        let phase = unsafe { self.advance(world, now, running) };
        if phase != Phase::Passing {
            self.collide(world);
        }
        if phase != self.phase {
            tracing::info!(
                target: "controllers",
                character = self.character.address(),
                from = ?self.phase,
                to = ?phase,
                after_s = now.saturating_duration_since(self.began).as_secs_f32(),
                pairs = self.pairs.len(),
                "physical hands: characters: a pulled occupant leaving the vehicle"
            );
            self.phase = phase;
        }
        !phase.ends()
    }

    /// Where the character has got to, with their pairs disabled while they pass.
    unsafe fn advance(&mut self, world: &mut PairWorld<'_>, now: Stamp, running: bool) -> Phase {
        // Held through the step, so the character cannot go under it.
        let Some(_alive) = self.character_life.lock() else {
            return Phase::Gone;
        };
        // SAFETY: the strong reference keeps the character alive.
        let ragdolling = unsafe { (*self.character.as_ptr()).IsRagdolling() };
        if self.ragdolled && !ragdolling {
            return Phase::Up;
        }
        self.ragdolled |= ragdolling;
        let bodies = unsafe { self.bodies(world.world) };
        if bodies.vehicle.is_empty() {
            return Phase::NoVehicle;
        }
        if ragdolling && unsafe { bodies.clear(world.world) } {
            return Phase::Clear;
        }
        if !running {
            return Phase::Off;
        }
        if !passes(self.held, now, CHARACTERS.get().characters.leaving.let_go_s) {
            return Phase::Waiting;
        }
        self.pass(world, &bodies);
        Phase::Passing
    }

    /// The character's bodies and the vehicle's, with those of the doors hanging from it. The owners
    /// of the world's other bodies are only compared, never read.
    unsafe fn bodies(&self, world: &hknpWorld) -> Bodies {
        let owned: Vec<(u32, GamePtr<PhysicsGameObject>)> = (0..=world.m_peakBodyIndex)
            .filter(|&body| unsafe { live_body(world, body) }.is_some())
            .filter_map(|body| Some((body, unsafe { bodies::body_owner(world, body) }?)))
            .collect();
        let of = |owners: &[GamePtr<PhysicsGameObject>]| -> Vec<Identity> {
            owned
                .iter()
                .filter(|(_, owner)| owners.contains(owner))
                .filter_map(|&(body, _)| unsafe { Identity::observe(world, body) })
                .collect()
        };
        let mut hull = vec![self.vehicle.physics_object()];
        if owned
            .iter()
            .any(|&(_, owner)| owner == self.vehicle.physics_object())
        {
            // SAFETY: the vehicle owns a body in the world, which proves it live.
            let doors = unsafe { door_engine::doors(self.vehicle) };
            hull.extend(doors.iter().filter_map(|d| d.body.map(|(owner, _)| owner)));
        }
        Bodies {
            character: of(&[self.character.physics_object()]),
            vehicle: of(&hull),
        }
    }

    /// Have every pair of `bodies` pass through each other.
    fn pass(&mut self, world: &mut PairWorld<'_>, bodies: &Bodies) {
        self.pairs.retain(|(a, b)| {
            let current = bodies.character.contains(a) && bodies.vehicle.contains(b);
            if !current {
                world.enable(a, b);
            }
            current
        });
        for &a in &bodies.character {
            for &b in &bodies.vehicle {
                if !self.pairs.contains(&(a, b)) {
                    world.disable(&a, &b);
                    self.pairs.push((a, b));
                }
            }
        }
    }

    /// Have every pair collide again.
    fn collide(&mut self, world: &mut PairWorld<'_>) {
        for (a, b) in self.pairs.drain(..) {
            world.enable(&a, &b);
        }
    }
}

/// Whether a character a hand last held at `held` still passes through the vehicle at `now`.
fn passes(held: Option<Stamp>, now: Stamp, let_go_s: f32) -> bool {
    held.is_some_and(|held| now.saturating_duration_since(held).as_secs_f32() <= let_go_s)
}

/// The bodies of a leaving character and of the vehicle.
struct Bodies {
    character: Vec<Identity>,
    vehicle: Vec<Identity>,
}

impl Bodies {
    /// Whether every body of the character is clear of every one of the vehicle's.
    unsafe fn clear(&self, world: &hknpWorld) -> bool {
        let clear_m = CHARACTERS.get().characters.leaving.clear_m;
        let placed = |identities: &[Identity]| -> Option<Vec<Placed>> {
            identities
                .iter()
                .map(|identity| unsafe { Placed::of(world, identity.body) })
                .collect()
        };
        let (Some(character), Some(vehicle)) = (placed(&self.character), placed(&self.vehicle))
        else {
            return false;
        };
        !character.is_empty()
            && character
                .iter()
                .all(|a| vehicle.iter().all(|b| a.apart(b, clear_m)))
    }
}

/// A body's box in its own space, and where the body stands.
#[derive(Debug, Copy, Clone)]
struct Placed {
    frame: Affine3A,
    centre: Vec3A,
    half: Vec3A,
}

impl Placed {
    unsafe fn of(world: &hknpWorld, body: u32) -> Option<Self> {
        let slot = unsafe { live_body(world, body) }?;
        let shape = unsafe { slot.m_shape.as_ref() }?;
        let still = hkTransformf {
            m_rotation: [Vec3::X, Vec3::Y, Vec3::Z].map(vector),
            m_translation: vector(Vec3::ZERO),
        };
        let mut bounds = hkAabb::default();
        unsafe { shape.calcAabb(&still, &mut bounds) };
        let min = Vec3A::from_array(bounds.m_min.data);
        let max = Vec3A::from_array(bounds.m_max.data);
        (min.is_finite() && max.is_finite() && min.cmple(max).all()).then(|| Self {
            frame: affine(&slot.m_transform),
            centre: 0.5 * (min + max),
            half: 0.5 * (max - min),
        })
    }

    /// Whether this box is at least `gap_m` away from `other` along one of `other`'s own axes. A
    /// vehicle's box in its own space fits it whichever way it faces, where one along the world's
    /// axes reaches a metre past its side.
    fn apart(&self, other: &Self, gap_m: f32) -> bool {
        let to_other = other.frame.inverse() * self.frame;
        let offset = to_other.transform_point3a(self.centre) - other.centre;
        let turned = Mat3A::from_cols(
            to_other.matrix3.x_axis.abs(),
            to_other.matrix3.y_axis.abs(),
            to_other.matrix3.z_axis.abs(),
        );
        let reach = turned * self.half + other.half + Vec3A::splat(gap_m);
        offset.abs().cmpgt(reach).any()
    }
}

/// The world and its pair collision filter.
struct PairWorld<'a> {
    world: &'a mut hknpWorld,
    filter: &'a mut hknpPairCollisionFilter,
}

impl PairWorld<'_> {
    fn disable(&mut self, a: &Identity, b: &Identity) {
        // SAFETY: the world and its own filter, on the thread that steps it, outside the step.
        unsafe {
            self.filter
                .disableCollisionsBetween(self.world, a.body, b.body)
        };
    }

    fn enable(&mut self, a: &Identity, b: &Identity) {
        // SAFETY: as above.
        unsafe {
            self.filter
                .enableCollisionsBetween(self.world, a.body, b.body)
        };
    }
}

/// Run `act` on the current world and its filter, when there are both.
///
/// # Safety
///
/// The game thread, outside the physics step.
unsafe fn with_filter(act: impl FnOnce(&mut PairWorld<'_>, Context)) {
    let Some(physics) = (unsafe { PhysicsSystem::get() }) else {
        return;
    };
    let (Some(world), Some(filter)) = (unsafe { physics.m_World.as_mut() }, unsafe {
        physics.m_PairCollisionFilter.as_mut()
    }) else {
        return;
    };
    let context = Context {
        world: world as *const hknpWorld as usize,
        filter: filter as *const hknpPairCollisionFilter as usize,
    };
    act(&mut PairWorld { world, filter }, context);
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static LEAVING: Mutex<Vec<Leaving>> = Mutex::new(Vec::new());

#[cfg(test)]
mod tests {
    use std::{f32::consts::FRAC_PI_4, time::Duration};

    use glam::Quat;

    use super::*;

    /// A car's box, its long side along its own Z.
    fn car(yaw: f32) -> Placed {
        Placed {
            frame: Affine3A::from_rotation_translation(
                Quat::from_rotation_y(yaw),
                Vec3::new(100.0, 5.0, -40.0),
            ),
            centre: Vec3A::new(0.0, 0.7, 0.0),
            half: Vec3A::new(0.9, 0.7, 2.2),
        }
    }

    /// A forearm `out_m` to the side of the middle of `car`, along the car or across it.
    fn limb(car: &Placed, out_m: f32, across: bool) -> Placed {
        Placed {
            frame: car.frame
                * Affine3A::from_rotation_translation(
                    Quat::from_rotation_y(if across { 0.0 } else { FRAC_PI_4 * 2.0 }),
                    Vec3::new(-out_m, 0.6, 0.3),
                ),
            centre: Vec3A::ZERO,
            half: Vec3A::new(0.2, 0.05, 0.05),
        }
    }

    #[test]
    fn a_limb_is_clear_once_past_the_cars_side_however_the_car_faces() {
        for yaw in [0.0, 0.4, FRAC_PI_4, 2.5] {
            let car = car(yaw);
            assert!(!limb(&car, 0.3, true).apart(&car, 0.02), "{yaw}");
            assert!(!limb(&car, 1.05, true).apart(&car, 0.02), "{yaw}");
            assert!(limb(&car, 1.05, false).apart(&car, 0.02), "{yaw}");
            assert!(limb(&car, 1.2, true).apart(&car, 0.02), "{yaw}");
        }
    }

    #[test]
    fn a_character_passes_only_while_a_hand_holds_them_or_has_just_let_go() {
        let let_go_s = CHARACTERS.get().characters.leaving.let_go_s;
        let now = Stamp::now();
        let past = now + Duration::from_secs_f32(let_go_s * 2.0);
        assert!(!passes(None, now, let_go_s));
        assert!(passes(Some(now), now, let_go_s));
        assert!(!passes(Some(now), past, let_go_s));
    }
}
