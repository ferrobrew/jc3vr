//! The physics bodies around Rico as recording events, once per simulation step: the dynamic bodies
//! near him and his hands ([`BodiesSample`]), the mod's own keyframed bodies ([`ModBodiesSample`]),
//! each introduced with its identity and shape when it joins ([`BodyIntro`]), and what each hand
//! holds ([`HeldSample`]). With the forces the mod applies
//! ([`jc3vr_body::controllers::telemetry::note_force`]), a viewer can show what Rico touches and
//! how it moves.
//!
//! A walk of every body slot streams the world's whole body array, so each step walks a share of the
//! slots to discover bodies ([`walk_steps`](crate::tuning::BodiesTuning::walk_steps)) and reads
//! only the kept set otherwise: a body is found within that many steps of coming near, and a held
//! body joins at once. The step's cost is recorded with it.

use std::time::{Duration, Instant};

use glam::{Affine3A, Quat, Vec3};
use jc3gi::character::character::Character;
use jc3vr_body::controllers::physics::{
    havok::affine as havok_affine,
    scan::{self, Aabb, MotionKind},
    world::World,
};
use jc3vr_core::{
    frame_timing::{self, Slot},
    hooks,
};
use jc3vr_input::frame::Hand;
use jc3vr_physical::controllers::physical_hands::{
    self, HeldBody,
    collider_view::nearby::{self, BodyState},
    physics,
    physics::drawn_body_ids,
};
use jc3vr_view::recorder::{events, events::EventKind, format::hand_to_file};
use parking_lot::Mutex;
use tracking_format::{
    event::{
        BodiesSample, BodyIntro, BodySample, HeldMotion, HeldSample, HoldReport, Label,
        ModBodiesSample, ModBodySample,
    },
    model::Pose,
};

use crate::tuning::TOOLING;

/// Record the bodies near Rico and what his hands hold, after a simulation step.
///
/// # Safety
///
/// The game thread, after the step's physics and outside it.
pub(crate) unsafe fn after_step() {
    if !events::collecting() || !hooks::in_gameplay() {
        *NEAR.lock() = Near::EMPTY;
        return;
    }
    let _timing = frame_timing::scope(Slot::Recorder);
    let started = Instant::now();
    let tuning = &TOOLING.get().bodies;
    // SAFETY: the game thread outside the physics step, where the local player is stable.
    let Some(character) = (unsafe { Character::GetLocalPlayerCharacter().as_ref() }) else {
        return;
    };
    let origin = glam::Mat4::from(character.m_WorldMatrixT1)
        .w_axis
        .truncate();
    let hands = Hand::BOTH.map(|hand| physics::body_pose(hand).map(|(position, _)| position));
    let held = physical_hands::held_bodies();
    let near = |aabb: &Aabb| {
        aabb.distance(origin) <= tuning.rico_radius_m
            || hands
                .iter()
                .flatten()
                .any(|hand| aabb.distance(*hand) <= tuning.hand_radius_m)
    };

    let mut state = NEAR.lock();
    let state = &mut *state;
    state.step += 1;
    let slice_len = (state.peak.saturating_add(1))
        .div_ceil(tuning.walk_steps)
        .max(tuning.min_slice);
    let mut candidates: Vec<u32> = state.kept.iter().map(|(id, _)| *id).collect();
    let start = state.cursor;
    // SAFETY: forwarded from the caller.
    let slice = unsafe {
        scan::walk_dynamic(start, slice_len, |id, aabb| {
            if near(aabb) && !candidates.contains(&id) {
                candidates.push(id);
            }
        })
    };
    let (walked, peak) = match slice {
        Ok(slice) => {
            state.cursor = slice.next;
            state.peak = slice.peak;
            (slice.walked, slice.peak)
        }
        Err(_) => {
            state.kept.clear();
            return;
        }
    };
    for held in held.iter().flatten() {
        if !candidates.contains(&held.body) {
            candidates.push(held.body);
        }
    }

    let mut read: Vec<Reading> = candidates
        .into_iter()
        .filter_map(|id| {
            // SAFETY: forwarded from the caller.
            let body = unsafe { nearby::dynamic_state(id) }?;
            let holding =
                Hand::BOTH.map(|hand| held[hand.index()].is_some_and(|h: HeldBody| h.body == id));
            // A hand's reach is the shorter, so its distance counts from the edge of its own
            // radius as Rico's does from his.
            let distance = hands
                .iter()
                .flatten()
                .map(|hand| {
                    body.aabb.distance(*hand) - (tuning.hand_radius_m - tuning.rico_radius_m)
                })
                .fold(body.aabb.distance(origin), f32::min);
            (holding[0] || holding[1] || near(&body.aabb)).then_some(Reading {
                id,
                body,
                distance,
                holding,
            })
        })
        .collect();
    // Held bodies first, then the nearest.
    read.sort_by(|a, b| {
        let unheld = |r: &Reading| !(r.holding[0] || r.holding[1]);
        unheld(a)
            .cmp(&unheld(b))
            .then(a.distance.total_cmp(&b.distance))
    });
    read.truncate(tuning.max_bodies);

    let now = Instant::now();
    let intro_repeat = Duration::from_secs_f32(tuning.intro_repeat_s);
    let mut kept = Vec::with_capacity(read.len());
    let mut samples = Vec::with_capacity(read.len());
    let mut intros = Vec::new();
    for Reading {
        id, body, holding, ..
    } in &read
    {
        let resting = body.linear.length_squared() < tuning.rest_speed_sq
            && body.angular.length_squared() < tuning.rest_speed_sq;
        let previous = state
            .kept
            .iter()
            .find(|(kept, _)| kept == id)
            .map(|(_, kept)| *kept);
        let introduced = match previous {
            Some(p) if now.saturating_duration_since(p.introduced) < intro_repeat => p.introduced,
            _ => {
                intros.push((*id, previous.is_some()));
                now
            }
        };
        kept.push((
            *id,
            Kept {
                introduced,
                resting,
            },
        ));
        // A body at rest since the last step is left out, but for a step that introduces it, so a
        // stretch of the recording places every body it names.
        if resting
            && previous.is_some_and(|p| p.resting)
            && introduced != now
            && !holding[0]
            && !holding[1]
        {
            continue;
        }
        samples.push(BodySample {
            id: *id,
            offset: body.position - origin,
            orientation: body.orientation,
            linear: body.linear,
            angular: body.angular,
            resting,
            held: *holding,
        });
    }
    state.kept = kept;
    let step = state.step;

    for (id, repeat) in intros {
        // SAFETY: forwarded from the caller.
        let Some(description) = (unsafe { nearby::describe(id) }) else {
            continue;
        };
        events::note(EventKind::BodyIntro(Box::new(BodyIntro {
            id,
            object: description.object.map(|object| object.address() as u64),
            kind: Label::Borrowed(description.kind),
            mass_kg: description.mass_kg,
            shape: Label::Borrowed(description.shape),
            half_extents: description.half_extents,
            filter: description.filter,
            repeat,
        })));
    }
    for (hand, held) in Hand::BOTH.into_iter().zip(held) {
        if let Some(held) = held {
            note_held(hand, held, &read);
        }
    }
    let mod_bodies: Vec<ModBodySample> = drawn_body_ids()
        .into_iter()
        .flatten()
        .filter_map(|id| {
            // SAFETY: forwarded from the caller.
            unsafe { mod_body_state(id, origin) }
        })
        .collect();
    events::note(EventKind::Bodies(Box::new(BodiesSample {
        step,
        origin,
        walked,
        peak,
        cost_us: u32::try_from(started.elapsed().as_micros()).unwrap_or(u32::MAX),
        bodies: samples,
    })));
    events::note(EventKind::ModBodies(Box::new(ModBodiesSample {
        step,
        origin,
        bodies: mod_bodies,
    })));
}

/// One of the mod's keyframed bodies in world space relative to `origin`, with its raw collision
/// filter whatever its group.
///
/// # Safety
///
/// The game thread, outside the physics step.
unsafe fn mod_body_state(id: u32, origin: Vec3) -> Option<ModBodySample> {
    let world = unsafe { World::get() }?;
    let slot = world.slot(id)?;
    if scan::motion_kind(slot) != Some(MotionKind::Keyframed) {
        return None;
    }
    let filter = slot.m_collisionFilterInfo;
    let mut transform = havok_affine(&slot.m_transform);
    transform.translation += glam::Vec3A::from(world.shift);
    let (linear, angular) = world
        .motion(slot)
        .map_or((Vec3::ZERO, Vec3::ZERO), |motion| {
            let linear = Vec3::from_array(motion.m_linearVelocity.data);
            let frame = Quat::from_array(motion.m_orientation.data);
            let local = Vec3::from_array(motion.m_angularVelocity.data);
            let angular = if frame.is_finite() {
                frame.normalize() * local
            } else {
                local
            };
            (linear, angular)
        });
    mod_body_sample(id, origin, filter, transform, linear, angular)
}

/// A mod body's sample from its world transform, velocities, and raw collision-filter word.
fn mod_body_sample(
    id: u32,
    origin: Vec3,
    filter: u32,
    transform: Affine3A,
    linear: Vec3,
    angular: Vec3,
) -> Option<ModBodySample> {
    let position: Vec3 = transform.translation.into();
    let orientation = Quat::from_mat3a(&transform.matrix3).normalize();
    (position.is_finite() && orientation.is_finite() && linear.is_finite() && angular.is_finite())
        .then(|| ModBodySample {
            id,
            motion: Label::Borrowed(MotionKind::Keyframed.label()),
            filter,
            offset: position - origin,
            orientation,
            linear,
            angular,
        })
}

/// The near set between steps.
struct Near {
    step: u64,
    cursor: u32,
    peak: u32,
    /// The kept bodies by id, at most the tuning's
    /// [`max_bodies`](crate::tuning::BodiesTuning::max_bodies).
    kept: Vec<(u32, Kept)>,
}

impl Near {
    const EMPTY: Near = Near {
        step: 0,
        cursor: 0,
        peak: 0,
        kept: Vec::new(),
    };
}

/// A candidate body read after the step.
struct Reading {
    id: u32,
    body: BodyState,
    /// How near it is, for ranking: from Rico's root, or from a hand less the difference of their
    /// radii.
    distance: f32,
    holding: [bool; 2],
}

/// What the near set remembers of a kept body.
#[derive(Debug, Copy, Clone)]
struct Kept {
    introduced: Instant,
    resting: bool,
}

static NEAR: Mutex<Near> = Mutex::new(Near::EMPTY);

fn note_held(hand: Hand, held: HeldBody, read: &[Reading]) {
    let motion = read
        .iter()
        .find(|r| r.id == held.body)
        .map(|Reading { body, .. }| HeldMotion {
            pose: Pose {
                position: body.position,
                orientation: body.orientation,
            },
            linear: body.linear,
            angular: body.angular,
        });
    events::note(EventKind::Held(Box::new(HeldSample {
        hand: hand_to_file(hand),
        kind: Label::Owned(format!("{:?}", held.kind)),
        object: held.object.address() as u64,
        body: held.body,
        motion,
        report: held.report.map(|r| HoldReport {
            mass_kg: r.mass_kg,
            centre: r.centre,
            anchor: r.anchor,
            target: r.target,
            lag_m: r.lag_m,
            load: r.load,
            twist: r.twist,
            joined: r.joined,
            shared: r.shared,
            liftable: r.liftable,
        }),
    })));
}

#[cfg(test)]
mod tests {
    use jc3gi::physics::{CustomGroupCollisionFilter, PfxLayer};

    use super::*;

    /// A torso capsule left in another group is still one of the mod's bodies: its raw filter word
    /// reaches the sample, group bits included.
    #[test]
    fn a_mod_body_reports_its_raw_filter_in_any_group() {
        let filter =
            (0x9u32 << CustomGroupCollisionFilter::SYSTEM_GROUP_SHIFT) | PfxLayer::WEAPONS as u32;
        let sample = mod_body_sample(
            12,
            Vec3::ZERO,
            filter,
            Affine3A::IDENTITY,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.1, 0.2, 0.3),
        )
        .expect("a finite mod body");
        assert_eq!(sample.filter, filter);
        assert_eq!(
            sample.filter >> CustomGroupCollisionFilter::SYSTEM_GROUP_SHIFT,
            9
        );
    }
}
