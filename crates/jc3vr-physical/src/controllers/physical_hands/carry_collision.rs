//! Keeping what the hands carry off the player: while a hand holds a body, a vehicle's assembly
//! of bodies, or a character, the pair collision filter disables collisions between each held body
//! and each of the player's bodies, as a lease per pair. A lease ends, and the pair collides again,
//! once the hand lets go and the bodies have separated or the release grace has run out; at once on
//! shutdown or when either body is destroyed.
//!
//! A held body that passes through the player can also lie under the player's feet: one the player
//! jumps or falls onto. The pass watches each held loose body against the player's capsule
//! ([`Watches`]): a body whose top the feet come down on ends its hold ([`take_landings`], which
//! the pickup tick acts on) and its leases at once ([`release_now`]), so the player stands on it
//! as on any loose object; a body whose box comes to overlap the capsule is noted for the log and
//! the recording.

use std::collections::HashSet;

use jc3gi::{
    character::character::Character,
    havok::hkAabb,
    physics::{
        CustomGroupCollisionFilter as Filter, PhysicsGameObject, PhysicsSystem, hknpBody,
        hknpConstraint, hknpWorld,
    },
    vehicle::vehicle::Vehicle,
};
use jc3vr_body::controllers::{
    physics::{bodies, characters::proxy_body, vehicles},
    scheme,
    telemetry::report,
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use parking_lot::Mutex;

use crate::controllers::physical_hands::{
    config::PHYSICAL_HANDS_CONFIG,
    physics::drawn_body,
    stale_after,
    tuning::{CarryCollisionTuning, LandingTuning, PHYSICAL_HANDS},
    world::World,
};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Subject {
    pub body: u32,
    pub owner: GamePtr<PhysicsGameObject>,
    pub(crate) assembly: Assembly,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Assembly {
    Body,
    Component,
    Character,
}

impl Subject {
    fn covers(self, body: u32, owner: Option<GamePtr<PhysicsGameObject>>) -> bool {
        owner == Some(self.owner) && (self.assembly == Assembly::Character || self.body == body)
    }

    fn includes(
        self,
        body: u32,
        owner: Option<GamePtr<PhysicsGameObject>>,
        seed_group: u32,
        group: u32,
    ) -> bool {
        self.covers(body, owner)
            || self.assembly == Assembly::Character && seed_group != 0 && seed_group == group
    }
}

pub(super) fn publish(held: [Option<Subject>; 2]) {
    let mut state = STATE.lock();
    state.wanted = held;
    state.published = Some(Stamp::now());
}

/// A held body the player came down on, for the pickup tick to let go of.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Landing {
    pub(super) subject: Subject,
}

/// Take the held bodies the player came down on since the last call.
pub(super) fn take_landings() -> Vec<Landing> {
    std::mem::take(&mut STATE.lock().landings)
}

/// End the leases of every body `subject` covers at once, so that the next step lets them collide
/// with the player, whether or not they overlap.
pub(super) fn release_now(subject: Subject) {
    STATE.lock().ended.push(subject);
}

pub(super) unsafe fn step() {
    let enabled = scheme::enabled()
        && scheme::is_controllers()
        && jc3vr_core::hooks::in_gameplay()
        && !jc3vr_core::is_shutting_down();
    let now = Stamp::now();
    let tuning = &PHYSICAL_HANDS.get().carry_collision;
    let mut state = STATE.lock();
    let ended = std::mem::take(&mut state.ended);
    let fresh = stale_after().holds(state.published, now);
    let wanted = if enabled && fresh {
        state.wanted
    } else {
        [None; 2]
    };
    if state.leases.is_empty() && wanted.iter().all(Option::is_none) {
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
    let subjects: Vec<_> = wanted
        .into_iter()
        .flatten()
        .filter_map(|subject| {
            if unsafe { bodies::body_owner(world.world(), subject.body) } != Some(subject.owner) {
                return None;
            }
            let slot = unsafe { live_body(world.world(), subject.body) }?;
            Some((
                subject,
                slot.m_collisionFilterInfo >> Filter::SYSTEM_GROUP_SHIFT,
                if subject.assembly == Assembly::Component {
                    unsafe { component(world.world(), subject) }
                } else {
                    HashSet::new()
                },
            ))
        })
        .collect();
    let player = unsafe { Character::GetLocalPlayerCharacter().as_ref() };
    let player_owner = player.map(|player| GamePtr::from_ref(player).physics_object());
    let proxy = player.and_then(|player| unsafe { proxy_body(player) });
    let player_group = proxy
        .and_then(|body| unsafe { live_body(world.world(), body) })
        .map(|slot| slot.m_collisionFilterInfo >> Filter::SYSTEM_GROUP_SHIFT)
        .filter(|group| *group != 0);
    let mut carried = Vec::new();
    let mut watched = Vec::new();
    let mut players = Vec::new();
    for body in 0..=world.world().m_peakBodyIndex {
        let Some(slot) = (unsafe { live_body(world.world(), body) }) else {
            continue;
        };
        let owner = unsafe { bodies::body_owner(world.world(), body) };
        // The player proxy shares a vehicle's system group while standing in its stunt area, so
        // the group alone also takes in the vehicle's chassis and parts: those are never the
        // player's: counted as the player's, a vehicle's deck lets a yanked gunner's ragdoll fall
        // straight through it.
        let player_body = player_owner.is_some() && owner == player_owner
            || player_group.is_some_and(|group| {
                slot.m_collisionFilterInfo >> Filter::SYSTEM_GROUP_SHIFT == group
            }) && !owner.is_some_and(|owner| unsafe { vehicle_owned(owner) })
                // The drawn torso's capsules are what a held object is to meet.
                && !drawn_body::is_proxy(body);
        let matched = subjects.iter().find(|(subject, group, component)| {
            component.contains(&body)
                || subject.includes(
                    body,
                    owner,
                    *group,
                    slot.m_collisionFilterInfo >> Filter::SYSTEM_GROUP_SHIFT,
                )
        });
        let held = matched.is_some();
        if !player_body && !held {
            continue;
        }
        let identity = unsafe { Identity::observe(world.world(), body) };
        if player_body {
            players.extend(identity);
        } else if held {
            carried.extend(identity);
            // A character is dragged along the floor, and a vehicle's body is held while its door
            // is gripped, with the player free to stand on it: neither is stood on and let go.
            if let Some((subject, ..)) = matched
                && subject.assembly != Assembly::Character
                && !unsafe { subject.owner.is_type(Vehicle::TYPE_ID()) }
                && let Some(identity) = identity
            {
                watched.push((
                    Subject {
                        body: identity.body,
                        owner: subject.owner,
                        assembly: subject.assembly,
                    },
                    identity,
                ));
            }
        }
    }
    let capsule = proxy.and_then(|body| unsafe { bounds(world.world(), body) });
    let observed: Vec<Observed> = capsule
        .into_iter()
        .flat_map(|capsule| {
            let world = world.world();
            watched.iter().filter_map(move |&(subject, held)| {
                let box_ = unsafe { bounds(world, held.body) }?;
                Some(Observed {
                    subject,
                    standing: standing(&capsule, &box_, &tuning.landing),
                })
            })
        })
        .collect();
    let landing_on = PHYSICAL_HANDS_CONFIG.lock().landing_release;
    for note in state
        .watches
        .step(now, &observed, landing_on, &tuning.landing)
    {
        match note {
            Note::Overlap {
                observed,
                suppressed,
            } => report(
                "carry collision",
                None,
                "a held body overlaps the player's capsule",
                || {
                    Some(format!(
                        "body {} of object {:#x}: its top is {:.0} mm above the capsule's base, the \
                     boxes overlap by ({:.0}, {:.0}, {:.0}) mm, the feet are {} the body's top; \
                     {suppressed} more since the last note",
                        observed.subject.body,
                        observed.subject.owner.address(),
                        observed.standing.top_above_base_m * 1000.0,
                        observed.standing.overlap_m[0] * 1000.0,
                        observed.standing.overlap_m[1] * 1000.0,
                        observed.standing.overlap_m[2] * 1000.0,
                        if observed.standing.under_feet {
                            "over"
                        } else {
                            "not over"
                        },
                    ))
                },
            ),
            Note::Landed(observed) => {
                report(
                    "carry collision",
                    None,
                    "the player came down on a held body",
                    || {
                        Some(format!(
                            "body {} of object {:#x}: its top is {:.0} mm above the capsule's base; \
                         the hold ends",
                            observed.subject.body,
                            observed.subject.owner.address(),
                            observed.standing.top_above_base_m * 1000.0,
                        ))
                    },
                );
                state.landings.push(Landing {
                    subject: observed.subject,
                });
            }
        }
    }
    state.leases.retain_mut(|lease| {
        if lease.context != context {
            return false;
        }
        let current = unsafe { lease.a.current(world.world()) && lease.b.current(world.world()) };
        let held = current && carried.contains(&lease.a) && players.contains(&lease.b);
        let landed = !held
            && ended
                .iter()
                .any(|subject| subject.covers(lease.a.body, lease.a.owner));
        let overlapping = current
            && !held
            && !unsafe { separated(world.world(), lease.a.body, lease.b.body, tuning) };
        if !landed
            && lease.retain(
                held,
                now,
                overlapping,
                jc3vr_core::is_shutting_down(),
                tuning,
            )
        {
            return true;
        }
        unsafe { filter.enableCollisionsBetween(world.world_mut(), lease.a.body, lease.b.body) };
        false
    });
    for a in carried {
        for &b in &players {
            if state
                .leases
                .iter()
                .any(|lease| lease.a == a && lease.b == b)
            {
                continue;
            }
            unsafe { filter.disableCollisionsBetween(world.world_mut(), a.body, b.body) };
            state.leases.push(Lease {
                context,
                a,
                b,
                released: None,
            });
        }
    }
    let paired = lease_bodies(&state.leases);
    if paired != state.logged {
        tracing::info!(
            target: "controllers",
            carried = ?paired.0,
            player = ?paired.1,
            leases = state.leases.len(),
            "physical hands: carry collision: the held bodies kept off the player changed"
        );
        state.logged = paired;
    }
}

/// The distinct carried and player bodies `leases` pair, each sorted.
fn lease_bodies(leases: &[Lease]) -> (Vec<u32>, Vec<u32>) {
    let mut carried: Vec<u32> = leases.iter().map(|lease| lease.a.body).collect();
    let mut player: Vec<u32> = leases.iter().map(|lease| lease.b.body).collect();
    for bodies in [&mut carried, &mut player] {
        bodies.sort_unstable();
        bodies.dedup();
    }
    (carried, player)
}

pub(super) unsafe fn clear() {
    let mut state = STATE.lock();
    state.wanted = [None; 2];
    state.published = None;
    state.logged = (Vec::new(), Vec::new());
    state.watches = Watches::new();
    state.landings.clear();
    state.ended.clear();
    let Some(physics) = (unsafe { PhysicsSystem::get() }) else {
        return;
    };
    let world = physics.m_World;
    if world.is_null() {
        return;
    }
    let Some(filter) = (unsafe { physics.m_PairCollisionFilter.as_mut() }) else {
        return;
    };
    let context = Context {
        world: world as usize,
        filter: filter as *mut _ as usize,
    };
    for lease in state
        .leases
        .drain(..)
        .filter(|lease| lease.context == context)
    {
        unsafe { filter.enableCollisionsBetween(world, lease.a.body, lease.b.body) };
    }
}

pub(super) unsafe fn destroying(world: *mut hknpWorld, ids: *const u32, count: i32) {
    if world.is_null() || ids.is_null() || count <= 0 {
        return;
    }
    let mut state = STATE.lock();
    let ids = unsafe { std::slice::from_raw_parts(ids, count as usize) };
    for subject in &mut state.wanted {
        if subject.is_some_and(|subject| ids.contains(&subject.body)) {
            *subject = None;
        }
    }
    if state.leases.is_empty() {
        return;
    }
    let Some(physics) = (unsafe { PhysicsSystem::get() }) else {
        return;
    };
    if physics.m_World != world {
        return;
    }
    let Some(filter) = (unsafe { physics.m_PairCollisionFilter.as_mut() }) else {
        return;
    };
    let context = Context {
        world: world as usize,
        filter: filter as *mut _ as usize,
    };
    state.leases.retain(|lease| {
        if lease.context != context {
            return false;
        }
        if ids.contains(&lease.a.body) || ids.contains(&lease.b.body) {
            unsafe { filter.enableCollisionsBetween(world, lease.a.body, lease.b.body) };
            false
        } else {
            true
        }
    });
}

/// The world and the pair filter a pair was disabled in, by their addresses, which are only
/// compared.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) struct Context {
    pub(super) world: usize,
    pub(super) filter: usize,
}

/// A body as a pair knew it, so that another body given its number is not taken for it.
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) struct Identity {
    pub(super) body: u32,
    owner: Option<GamePtr<PhysicsGameObject>>,
    /// The body's engine instance and its shape, as identity keys: compared, never followed.
    instance: Option<usize>,
    shape: usize,
}

impl Identity {
    pub(super) unsafe fn observe(world: &hknpWorld, body: u32) -> Option<Self> {
        let slot = unsafe { live_body(world, body) }?;
        Some(Self {
            body,
            owner: unsafe { bodies::body_owner(world, body) },
            instance: unsafe { bodies::instance_of(world, body) }.map(GamePtr::address),
            shape: slot.m_shape as usize,
        })
    }

    unsafe fn current(self, world: &hknpWorld) -> bool {
        (unsafe { Self::observe(world, self.body) }) == Some(self)
    }
}

struct Lease {
    context: Context,
    a: Identity,
    b: Identity,
    released: Option<Stamp>,
}

impl Lease {
    fn retain(
        &mut self,
        held: bool,
        now: Stamp,
        overlapping: bool,
        force: bool,
        tuning: &CarryCollisionTuning,
    ) -> bool {
        if force {
            return false;
        }
        if held {
            self.released = None;
            return true;
        }
        let released = *self.released.get_or_insert(now);
        overlapping
            && now.saturating_duration_since(released).as_secs_f32() < tuning.release_grace_s
    }
}

struct State {
    wanted: [Option<Subject>; 2],
    published: Option<Stamp>,
    leases: Vec<Lease>,
    /// The bodies the leases last paired, carried and the player's, for logging each change.
    logged: (Vec<u32>, Vec<u32>),
    /// Each held loose body's standing against the player's capsule.
    watches: Watches,
    /// The held bodies the player came down on, for the pickup tick to let go of.
    landings: Vec<Landing>,
    /// The subjects whose leases end at once.
    ended: Vec<Subject>,
}

unsafe fn component(world: &hknpWorld, subject: Subject) -> HashSet<u32> {
    let candidates: Vec<_> = (0..=world.m_peakBodyIndex)
        .filter_map(|body| {
            let slot = unsafe { live_body(world, body) }?;
            if unsafe { bodies::body_owner(world, body) } != Some(subject.owner) {
                return None;
            }
            Some((
                body,
                unsafe { bodies::instance_of(world, body) },
                slot.m_motionId,
                slot.m_flags & hknpBody::IS_DYNAMIC != 0,
            ))
        })
        .collect();
    let manager = &world.m_constraintManager;
    let constraints =
        if manager.m_constraintBuffer.is_null() || manager.m_capacity > MAX_CONSTRAINTS {
            &[][..]
        } else {
            unsafe {
                std::slice::from_raw_parts(manager.m_constraintBuffer, manager.m_capacity as usize)
            }
        };
    let mut members = HashSet::from([subject.body]);
    let mut pending = vec![subject.body];
    while let Some(body) = pending.pop() {
        let Some(&(_, instance, motion, dynamic)) =
            candidates.iter().find(|candidate| candidate.0 == body)
        else {
            continue;
        };
        for &(other, other_instance, other_motion, other_dynamic) in &candidates {
            if (instance.is_some() && instance == other_instance
                || dynamic && other_dynamic && motion == other_motion)
                && members.insert(other)
            {
                pending.push(other);
            }
        }
        for constraint in constraints {
            if constraint.m_bodyIdA == hknpConstraint::INVALID_BODY_ID
                || constraint.m_flags & hknpConstraint::IS_DISABLED != 0
            {
                continue;
            }
            let other = if constraint.m_bodyIdA == body {
                constraint.m_bodyIdB
            } else if constraint.m_bodyIdB == body {
                constraint.m_bodyIdA
            } else {
                continue;
            };
            if candidates.iter().any(|candidate| candidate.0 == other) && members.insert(other) {
                pending.push(other);
            }
        }
    }
    members
}

/// How a held body's box stands to the player capsule's box, in Havok space (up is +Y).
#[derive(Debug, Copy, Clone, PartialEq)]
struct Standing {
    /// How far the boxes overlap on each axis, metres; not positive on an axis they are apart on.
    overlap_m: [f32; 3],
    /// Whether the boxes overlap on every axis.
    overlaps: bool,
    /// Whether the feet are over the body: its box lies under the player's axis, within the
    /// footprint, and its top is no more than the landing's `sink_m` above the capsule's base and
    /// no more than `above_m` below it.
    under_feet: bool,
    /// The body's top above the capsule's base, metres.
    top_above_base_m: f32,
}

fn standing(capsule: &hkAabb, held: &hkAabb, landing: &LandingTuning) -> Standing {
    let overlap_m = [0, 1, 2].map(|axis| {
        capsule.m_max.data[axis].min(held.m_max.data[axis])
            - capsule.m_min.data[axis].max(held.m_min.data[axis])
    });
    let over_footprint = [0, 2].into_iter().all(|axis| {
        let axis_m = 0.5 * (capsule.m_min.data[axis] + capsule.m_max.data[axis]);
        axis_m + landing.footprint_m >= held.m_min.data[axis]
            && axis_m - landing.footprint_m <= held.m_max.data[axis]
    });
    let top_above_base_m = held.m_max.data[1] - capsule.m_min.data[1];
    Standing {
        overlap_m,
        overlaps: overlap_m.iter().all(|depth| *depth > 0.0),
        under_feet: over_footprint
            && top_above_base_m <= landing.sink_m
            && top_above_base_m >= -landing.above_m,
        top_above_base_m,
    }
}

/// A held body and how it stands to the player's capsule.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Observed {
    subject: Subject,
    standing: Standing,
}

/// What the watch noted of a held body.
#[derive(Debug, Copy, Clone, PartialEq)]
enum Note {
    /// The body's box came to overlap the capsule's, with this many such overlaps unnoted since
    /// the last note.
    Overlap { observed: Observed, suppressed: u32 },
    /// The feet stayed over the body: the hold ends.
    Landed(Observed),
}

/// Each held loose body's standing against the player's capsule across steps.
#[derive(Debug, Clone, PartialEq)]
struct Watches {
    watches: Vec<Watch>,
}

#[derive(Debug, Copy, Clone, PartialEq)]
struct Watch {
    owner: GamePtr<PhysicsGameObject>,
    under_since: Option<Stamp>,
    landed: bool,
    overlapping: bool,
    noted: Option<Stamp>,
    suppressed: u32,
    /// Whether the last standing put the body's top more than `above_m` below the capsule's base:
    /// the feet were above it, so coming under them is a descent onto it.
    above: bool,
}

impl Watches {
    const fn new() -> Self {
        Self {
            watches: Vec::new(),
        }
    }

    /// Advance the watch by a step at `now` over `observed`, the held bodies this step, and what
    /// it noted. With `landing_on` off nothing lands; overlaps are noted all the same.
    fn step(
        &mut self,
        now: Stamp,
        observed: &[Observed],
        landing_on: bool,
        tuning: &LandingTuning,
    ) -> Vec<Note> {
        // One standing for an object whose several bodies are held: the one that is under the
        // feet, else the one that overlaps.
        let mut owners: Vec<Observed> = Vec::new();
        for &next in observed {
            match owners
                .iter_mut()
                .find(|owner| owner.subject.owner == next.subject.owner)
            {
                Some(kept) => {
                    let rank = |o: &Observed| (o.standing.under_feet, o.standing.overlaps);
                    if rank(&next) > rank(kept) {
                        *kept = next;
                    }
                }
                None => owners.push(next),
            }
        }
        self.watches
            .retain(|watch| owners.iter().any(|o| o.subject.owner == watch.owner));
        let mut notes = Vec::new();
        for observed in owners {
            let index = self
                .watches
                .iter()
                .position(|watch| watch.owner == observed.subject.owner)
                .unwrap_or_else(|| {
                    self.watches.push(Watch {
                        owner: observed.subject.owner,
                        under_since: None,
                        landed: false,
                        overlapping: false,
                        noted: None,
                        suppressed: 0,
                        above: false,
                    });
                    self.watches.len() - 1
                });
            let watch = &mut self.watches[index];
            let standing = observed.standing;
            if standing.overlaps && !watch.overlapping {
                let quiet = watch.noted.is_none_or(|at| {
                    now.saturating_duration_since(at).as_secs_f32() >= tuning.overlap_note_s
                });
                if quiet {
                    notes.push(Note::Overlap {
                        observed,
                        suppressed: watch.suppressed,
                    });
                    watch.noted = Some(now);
                    watch.suppressed = 0;
                } else {
                    watch.suppressed += 1;
                }
            }
            watch.overlapping = standing.overlaps;
            let descended = std::mem::replace(
                &mut watch.above,
                standing.top_above_base_m < -tuning.above_m,
            );
            if standing.under_feet {
                if watch.under_since.is_none() && descended {
                    watch.under_since = Some(now);
                }
                if let Some(since) = watch.under_since
                    && landing_on
                    && !watch.landed
                    && now.saturating_duration_since(since).as_secs_f32() >= tuning.dwell_s
                {
                    watch.landed = true;
                    notes.push(Note::Landed(observed));
                }
            } else {
                watch.under_since = None;
            }
        }
        notes
    }
}

/// The body `body` while it is in the world with a shape.
pub(super) unsafe fn live_body(world: &hknpWorld, body: u32) -> Option<&hknpBody> {
    let slot = unsafe { bodies::slot(world, body) }?;
    (slot.m_flags & (hknpBody::IS_STATIC | hknpBody::IS_DYNAMIC) != 0 && !slot.m_shape.is_null())
        .then_some(slot)
}

unsafe fn separated(world: &hknpWorld, a: u32, b: u32, tuning: &CarryCollisionTuning) -> bool {
    let (Some(a), Some(b)) = (unsafe { bounds(world, a) }, unsafe { bounds(world, b) }) else {
        return false;
    };
    disjoint(&a, &b, tuning.release_margin_m)
}

fn disjoint(a: &hkAabb, b: &hkAabb, margin_m: f32) -> bool {
    (0..3).any(|axis| {
        a.m_min.data[axis] > b.m_max.data[axis] + margin_m
            || b.m_min.data[axis] > a.m_max.data[axis] + margin_m
    })
}

unsafe fn bounds(world: &hknpWorld, body: u32) -> Option<hkAabb> {
    let slot = unsafe { live_body(world, body) }?;
    let shape = unsafe { slot.m_shape.as_ref() }?;
    let mut bounds = hkAabb::default();
    unsafe { shape.calcAabb(&slot.m_transform, &mut bounds) };
    (0..3)
        .all(|axis| {
            bounds.m_min.data[axis].is_finite()
                && bounds.m_max.data[axis].is_finite()
                && bounds.m_min.data[axis] <= bounds.m_max.data[axis]
        })
        .then_some(bounds)
}

const MAX_CONSTRAINTS: u32 = 1 << 16;
static STATE: Mutex<State> = Mutex::new(State {
    wanted: [None; 2],
    published: None,
    leases: Vec::new(),
    logged: (Vec::new(), Vec::new()),
    watches: Watches::new(),
    landings: Vec::new(),
    ended: Vec::new(),
});

/// Whether the physics game object `owner` is a vehicle or one of its parts.
///
/// # Safety
///
/// `owner` must be a live physics game object, on the thread stepping the carry collision.
unsafe fn vehicle_owned(owner: GamePtr<PhysicsGameObject>) -> bool {
    unsafe { owner.is_type(Vehicle::TYPE_ID()) || vehicles::is_vehicle_part(owner) }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_pair_releases_once_clear_bounded_when_overlapping_and_immediately_on_shutdown() {
        let identity = Identity {
            body: 7,
            owner: None,
            instance: None,
            shape: 100,
        };
        let mut lease = Lease {
            context: Context {
                world: 1,
                filter: 2,
            },
            a: identity,
            b: Identity {
                body: 8,
                ..identity
            },
            released: None,
        };
        let tuning = &PHYSICAL_HANDS.get().carry_collision;
        let now = Stamp::now();
        let past_grace = now + Duration::from_secs_f32(tuning.release_grace_s * 2.0);
        assert!(lease.retain(true, now, true, false, tuning));
        assert!(lease.retain(false, now, true, false, tuning));
        assert!(!lease.retain(false, past_grace, true, false, tuning));
        assert!(lease.retain(true, past_grace, true, false, tuning));
        assert!(!lease.retain(false, past_grace, false, false, tuning));
        assert!(!lease.retain(true, now, true, true, tuning));
    }

    #[test]
    fn an_assembly_includes_every_owned_body_and_native_group_member() {
        let owner = GamePtr::new(100 as *const _).unwrap();
        let other = GamePtr::new(200 as *const _).unwrap();
        let subject = Subject {
            body: 7,
            owner,
            assembly: Assembly::Character,
        };
        assert!(subject.includes(8, Some(owner), 3, 0));
        assert!(subject.includes(9, Some(other), 3, 3));
        assert!(!subject.includes(10, Some(other), 3, 4));
        assert!(!subject.includes(11, None, 0, 0));
    }

    #[test]
    fn a_panel_does_not_suppress_its_vehicle_assembly() {
        let owner = GamePtr::new(100 as *const _).unwrap();
        let subject = Subject {
            body: 7,
            owner,
            assembly: Assembly::Body,
        };
        assert!(subject.includes(7, Some(owner), 3, 3));
        assert!(!subject.includes(8, Some(owner), 3, 3));
        assert!(!subject.includes(7, GamePtr::new(200 as *const _), 3, 3));
    }

    #[test]
    fn release_bounds_require_clearance_on_one_axis() {
        let margin = PHYSICAL_HANDS.get().carry_collision.release_margin_m;
        let mut a = hkAabb::default();
        let mut b = hkAabb::default();
        a.m_min.data = [0.0; 3];
        a.m_max.data = [1.0; 3];
        b.m_min.data = [0.5; 3];
        b.m_max.data = [1.5; 3];
        assert!(!disjoint(&a, &b, margin));
        b.m_min.data[0] = 1.0 + margin * 0.5;
        assert!(!disjoint(&a, &b, margin));
        b.m_min.data[0] = 1.0 + margin * 2.0;
        assert!(disjoint(&a, &b, margin));
        assert!(disjoint(&b, &a, margin));
    }

    fn aabb(min: [f32; 3], max: [f32; 3]) -> hkAabb {
        let mut b = hkAabb::default();
        b.m_min.data = min;
        b.m_max.data = max;
        b
    }

    fn landing() -> &'static LandingTuning {
        &PHYSICAL_HANDS.get().carry_collision.landing
    }

    /// The player's capsule, a 0.6 m wide box from the floor up 1.8 m, at the origin.
    fn capsule() -> hkAabb {
        aabb([-0.3, 0.0, -0.3], [0.3, 1.8, 0.3])
    }

    #[test]
    fn feet_over_the_top_of_a_held_door_stand_on_it_and_a_door_held_at_the_hip_is_walked_past() {
        // A door lying flat 0.1 m under the feet, wide enough to lie under the player's axis.
        let flat = aabb([-0.6, -0.15, -0.5], [0.6, -0.05, 0.5]);
        let under = standing(&capsule(), &flat, landing());
        assert!(under.under_feet && !under.overlaps, "{under:?}");
        assert!((under.top_above_base_m - -0.05).abs() < 1e-6);
        // The feet sunk into it by less than the sink are on it still; sunk past it, they are
        // walking through something taller than a step.
        let sunk = aabb([-0.6, -0.1, -0.5], [0.6, landing().sink_m - 0.01, 0.5]);
        assert!(standing(&capsule(), &sunk, landing()).under_feet);
        let tall = aabb([-0.6, 0.0, -0.5], [0.6, landing().sink_m + 0.05, 0.5]);
        assert!(!standing(&capsule(), &tall, landing()).under_feet);
        // Far enough below that the fall has not reached it yet.
        let far = aabb([-0.6, -2.0, -0.5], [0.6, -landing().above_m - 0.1, 0.5]);
        assert!(!standing(&capsule(), &far, landing()).under_feet);
        // A door held upright at hip height in front, as the 15 December take had it: the capsule's
        // box overlaps it, and the feet are nowhere near its top.
        let hip = aabb([-0.1, 0.4, -0.9], [0.1, 1.4, 0.1]);
        let held = standing(&capsule(), &hip, landing());
        assert!(held.overlaps && !held.under_feet, "{held:?}");
        assert!(held.overlap_m.iter().all(|depth| *depth > 0.0));
        // A body beside the feet, outside the footprint, is not under them even at their height.
        let beside = aabb([0.5, -0.1, -0.5], [1.5, 0.0, 0.5]);
        assert!(!standing(&capsule(), &beside, landing()).under_feet);
    }

    fn observed(owner: usize, body: u32, standing: Standing) -> Observed {
        Observed {
            subject: Subject {
                body,
                owner: GamePtr::new(owner as *const _).unwrap(),
                assembly: Assembly::Body,
            },
            standing,
        }
    }

    #[test]
    fn a_hold_ends_once_the_feet_have_stayed_over_the_body_and_only_once() {
        let flat = standing(
            &capsule(),
            &aabb([-0.6, -0.15, -0.5], [0.6, -0.05, 0.5]),
            landing(),
        );
        let far = standing(
            &capsule(),
            &aabb([-0.6, -2.0, -0.5], [0.6, -landing().above_m - 0.1, 0.5]),
            landing(),
        );
        let mut watches = Watches::new();
        let t0 = Stamp::now();
        let dwell = Duration::from_secs_f32(landing().dwell_s);
        let above = [observed(8, 7, far)];
        let held = [observed(8, 7, flat)];
        // The feet come down from above the body onto it.
        assert!(watches.step(t0, &above, true, landing()).is_empty());
        assert!(watches.step(t0, &held, true, landing()).is_empty());
        assert!(
            watches
                .step(t0 + dwell / 2, &held, true, landing())
                .is_empty()
        );
        let notes = watches.step(t0 + dwell, &held, true, landing());
        assert_eq!(notes, [Note::Landed(held[0])]);
        assert!(
            watches
                .step(t0 + dwell * 2, &held, true, landing())
                .is_empty()
        );
        // Feet that leave the top before the dwell is up start it again.
        let mut watches = Watches::new();
        let off = standing(
            &capsule(),
            &aabb([-0.6, 0.0, -0.5], [0.6, 1.0, 0.5]),
            landing(),
        );
        watches.step(t0, &above, true, landing());
        watches.step(t0, &held, true, landing());
        watches.step(t0 + dwell / 2, &[observed(8, 7, off)], true, landing());
        watches.step(t0 + dwell * 3 / 4, &above, true, landing());
        assert!(watches.step(t0 + dwell, &held, true, landing()).is_empty());
        assert_eq!(
            watches.step(t0 + dwell * 2, &held, true, landing()),
            [Note::Landed(held[0])]
        );
        // With the feature off nothing lands.
        let mut watches = Watches::new();
        watches.step(t0, &above, false, landing());
        watches.step(t0, &held, false, landing());
        assert!(
            watches
                .step(t0 + dwell * 3, &held, false, landing())
                .is_empty()
        );
        // A body that is no longer held is forgotten.
        watches.step(t0 + dwell * 4, &[], true, landing());
        assert!(watches.watches.is_empty());
    }

    #[test]
    fn a_body_under_grounded_feet_never_lands_without_a_descent() {
        let flat = standing(
            &capsule(),
            &aabb([-0.6, -0.15, -0.5], [0.6, -0.05, 0.5]),
            landing(),
        );
        let beside = standing(
            &capsule(),
            &aabb([0.5, -0.1, -0.5], [1.5, 0.0, 0.5]),
            landing(),
        );
        let mut watches = Watches::new();
        let t0 = Stamp::now();
        let dwell = Duration::from_secs_f32(landing().dwell_s);
        // Moved under the feet from beside them at the same height: no descent, no landing.
        assert!(
            watches
                .step(t0, &[observed(8, 7, beside)], true, landing())
                .is_empty()
        );
        assert!(
            watches
                .step(t0 + dwell, &[observed(8, 7, flat)], true, landing())
                .is_empty()
        );
        assert!(
            watches
                .step(t0 + dwell * 3, &[observed(8, 7, flat)], true, landing())
                .is_empty()
        );
        // Already under the feet when first seen: still no descent and no landing.
        let mut watches = Watches::new();
        assert!(
            watches
                .step(t0, &[observed(8, 7, flat)], true, landing())
                .is_empty()
        );
        assert!(
            watches
                .step(t0 + dwell * 3, &[observed(8, 7, flat)], true, landing())
                .is_empty()
        );
    }

    #[test]
    fn an_overlap_is_noted_when_it_starts_and_at_most_once_in_a_period() {
        let hip = standing(
            &capsule(),
            &aabb([-0.1, 0.4, -0.9], [0.1, 1.4, 0.1]),
            landing(),
        );
        let clear = standing(
            &capsule(),
            &aabb([2.0, 0.4, -0.9], [2.2, 1.4, 0.1]),
            landing(),
        );
        let mut watches = Watches::new();
        let t0 = Stamp::now();
        let note_period = Duration::from_secs_f32(landing().overlap_note_s);
        let mut step = |at: Duration, standing| {
            watches.step(t0 + at, &[observed(8, 7, standing)], true, landing())
        };
        assert_eq!(
            step(Duration::ZERO, hip),
            [Note::Overlap {
                observed: observed(8, 7, hip),
                suppressed: 0
            }]
        );
        // Still overlapping: no new note. Out and in again within the period: counted, not noted.
        assert!(step(Duration::from_millis(30), hip).is_empty());
        assert!(step(Duration::from_millis(60), clear).is_empty());
        assert!(step(Duration::from_millis(90), hip).is_empty());
        assert!(step(Duration::from_millis(120), clear).is_empty());
        // After the period the next overlap is noted, with the one it suppressed counted.
        assert_eq!(
            step(note_period + Duration::from_millis(150), hip),
            [Note::Overlap {
                observed: observed(8, 7, hip),
                suppressed: 1
            }]
        );
    }

    #[test]
    fn the_body_under_the_feet_stands_for_an_object_of_several_bodies_held() {
        let flat = standing(
            &capsule(),
            &aabb([-0.6, -0.15, -0.5], [0.6, -0.05, 0.5]),
            landing(),
        );
        let hip = standing(
            &capsule(),
            &aabb([-0.1, 0.4, -0.9], [0.1, 1.4, 0.1]),
            landing(),
        );
        let mut watches = Watches::new();
        let t0 = Stamp::now();
        let far = standing(
            &capsule(),
            &aabb([-0.6, -2.0, -0.5], [0.6, -landing().above_m - 0.1, 0.5]),
            landing(),
        );
        watches.step(t0, &[observed(8, 2, far)], true, landing());
        let both = [observed(8, 1, hip), observed(8, 2, flat)];
        watches.step(t0, &both, true, landing());
        let notes = watches.step(
            t0 + Duration::from_secs_f32(landing().dwell_s * 2.0),
            &both,
            true,
            landing(),
        );
        assert_eq!(notes, [Note::Landed(observed(8, 2, flat))]);
    }

    #[test]
    fn a_landing_subject_covers_only_its_own_body() {
        let owner = GamePtr::new(0x80 as *const _).unwrap();
        let other = GamePtr::new(9 as *const _).unwrap();
        let body = Subject {
            body: 7,
            owner,
            assembly: Assembly::Body,
        };
        assert!(body.covers(7, Some(owner)));
        assert!(!body.covers(8, Some(owner)));
        assert!(!body.covers(7, Some(other)));
        assert!(!body.covers(7, None));
        let character = Subject {
            assembly: Assembly::Character,
            ..body
        };
        assert!(character.covers(9, Some(owner)));
    }
}
