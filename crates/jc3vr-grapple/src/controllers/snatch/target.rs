//! What the grapple's aim offers the snatch: when the grapple hand may snatch at all, and the one
//! target under the aim or near its line.

use glam::Vec3;
use jc3gi::{
    character::character::Character,
    equipment::{explosive::Explosive, weapon::WeaponBase},
    physics::{PfxLayer, PhysicsGameObject, PhysicsSystem},
};
use jc3vr_body::controllers::{
    aim::{grapple_weapons, ray::Ray, raycast, raycast::CastOptions},
    grab::{RemoteKind, models::ModelSet, world_reach::DoorTarget},
    physics,
    physics::{
        grapple_hook::{BodyHit, local_hook},
        refs::Weak,
        scan::Aabb,
        vehicles::is_vehicle_part,
    },
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_physical::controllers::{
    physical_hands,
    physical_hands::{
        doors::engine::{broken_off, part_models},
        remote,
        remote::{NearBody, NearKind, RagdollTarget},
    },
};
use jc3vr_weapons::controllers::weapons::{
    c4::{
        placed as placed_charges,
        placed::{ChargeIdentity, PlacedCharge},
    },
    grenade,
    hold::{
        rack,
        rack::remote::RemoteRack,
        steal,
        steal::HolsteredTarget,
        world::{TargetKind, WorldTarget},
    },
};

use crate::controllers::snatch::{
    OfferInput, Refusal, SNATCH, engine, rules,
    rules::{Candidate, PropHandling},
};

/// Revalidate a recent offer without selecting a different object.
///
/// # Safety
///
/// The game thread, before the world update and the physics step.
pub(super) unsafe fn refresh(offer: &mut Offer, ray: &Ray) -> bool {
    let point = match &mut offer.kind {
        OfferKind::WorldGrenade { weapon, body, weak } => {
            let Some(_alive) = weak.lock() else {
                return false;
            };
            if !unsafe { grapple_weapons::is_dropped_weapon(weapon.physics_object()) }
                || unsafe { engine::hand_grenade(*weapon) } != Some(true)
            {
                return false;
            }
            let Ok((point, _)) = (unsafe { physics::body_pose(*body, weapon.physics_object()) })
            else {
                return false;
            };
            point
        }
        OfferKind::Ground {
            weapon,
            body,
            local_point,
            weak,
        } => {
            let Some(_alive) = weak.lock() else {
                return false;
            };
            if !unsafe { grapple_weapons::is_dropped_weapon(weapon.physics_object()) } {
                return false;
            }
            let Ok((centre, orientation)) =
                (unsafe { physics::body_pose(*body, weapon.physics_object()) })
            else {
                return false;
            };
            centre + orientation * *local_point
        }
        OfferKind::Held(target) => {
            let Some(current) = steal::targets(|p| p)
                .into_iter()
                .find(|current| current.weapon == target.weapon && current.kind == target.kind)
            else {
                return false;
            };
            let TargetKind::Held { character } = current.kind else {
                return false;
            };
            if !unsafe { in_sight(ray, current.points[0], Some(character.physics_object())) } {
                return false;
            }
            *target = current;
            current.points[0]
        }
        OfferKind::Holstered(target) => {
            let Some(current) = steal::holstered_targets().into_iter().find(|current| {
                current.weapon == target.weapon && current.character == target.character
            }) else {
                return false;
            };
            if !unsafe { in_sight(ray, current.point, Some(current.character.physics_object())) } {
                return false;
            }
            *target = current;
            current.point
        }
        OfferKind::Rack { weapon, weak, gun } => {
            let Some(point) = (unsafe { rack::remote::current(*weapon, *gun, weak) }) else {
                return false;
            };
            if !unsafe { in_sight(ray, point, Some(weapon.physics_object())) } {
                return false;
            }
            point
        }
        OfferKind::Prop {
            object,
            body,
            handling,
            weak,
            ..
        } => {
            let Some(_alive) = weak.lock() else {
                return false;
            };
            if unsafe { prop_handling(*object, *body) }.map(|(_, h)| h) != Some(*handling) {
                return false;
            }
            let Ok(point) = (unsafe { physics::bodies::position(*body, *object) }) else {
                return false;
            };
            point
        }
        OfferKind::Ragdoll {
            character,
            owner,
            body,
            mass_kg,
            weak,
        } => {
            let Some(_alive) = weak.lock() else {
                return false;
            };
            let Some(current) =
                (unsafe { ragdoll_offer(character.physics_object(), *body, offer.point) })
            else {
                return false;
            };
            if current.bone.body != *body || current.bone.owner != *owner {
                return false;
            }
            *mass_kg = current.mass_kg;
            current.bone.centre
        }
        OfferKind::Grenade { object, body, weak } => {
            let Some(_alive) = weak.lock() else {
                return false;
            };
            if !grenade::inert_in_world(*object, *body) {
                return false;
            }
            let Ok((point, _)) = (unsafe { physics::body_pose(*body, *object) }) else {
                return false;
            };
            point
        }
        OfferKind::PlacedCharge { identity } => {
            let Some(current) = placed_charges::charges()
                .into_iter()
                .find(|c| c.identity == *identity)
            else {
                return false;
            };
            if !unsafe { in_sight(ray, current.position, start_as_owner(identity.charge)) } {
                return false;
            }
            current.position
        }
        OfferKind::Door { door, handle, weak } => {
            let Some(_alive) = weak.lock() else {
                return false;
            };
            if unsafe { remote::door_moving(door, SNATCH.get().door_max_vehicle_speed_mps) } {
                return false;
            }
            let Some(body) = door.vehicle_body else {
                return false;
            };
            let Some((current, point)) = (unsafe {
                remote::closed_door(
                    door.vehicle.physics_object(),
                    body,
                    *handle,
                    door.outward,
                    SNATCH.get().door_reach_m,
                )
            }) else {
                return false;
            };
            if current.part_index != door.part_index || current.slot != door.slot {
                return false;
            }
            // The door's own vehicle hides it from the far side.
            if !unsafe { in_sight(ray, point, None) } {
                return false;
            }
            *door = current;
            *handle = point;
            point
        }
    };
    let point = if let Some(hit) = offer.hit {
        let Some(point) = (unsafe { hit.point() }) else {
            return false;
        };
        point
    } else if let Some(local) = offer.object_local {
        let Some(object) = offer.kind.object() else {
            return false;
        };
        let Some(frame) = (unsafe { engine::object_frame(object) }) else {
            return false;
        };
        frame.transform_point3(local)
    } else {
        point
    };
    let Some(object) = offer.kind.sight_object() else {
        return false;
    };
    if !unsafe { in_sight(ray, point, Some(object)) } {
        return false;
    }
    let ground = matches!(
        offer.kind,
        OfferKind::Ground { .. }
            | OfferKind::WorldGrenade { .. }
            | OfferKind::Rack { .. }
            | OfferKind::PlacedCharge { .. }
    );
    let chosen = rules::choose(
        ray,
        [Candidate { kind: (), point }],
        |_, distance| cone(ground, distance) + SNATCH.get().retain_cone_deg.to_radians(),
        SNATCH.get().range_m,
    );
    let Some(chosen) = chosen else { return false };
    offer.point = point;
    offer.distance = chosen.distance;
    true
}

/// A remote target offered to the grip.
pub(super) struct Offer {
    pub kind: OfferKind,
    /// Where the hook goes, world space.
    pub point: Vec3,
    /// How far it is from the grapple's ray origin, metres.
    pub distance: f32,
    pub hit: Option<BodyHit>,
    pub(crate) object_local: Option<Vec3>,
}

pub(super) enum OfferKind {
    /// A weapon lying in the world.
    Ground {
        weapon: GamePtr<WeaponBase>,
        body: u32,
        local_point: Vec3,
        weak: Weak,
    },
    /// A gun in a character's hands.
    Held(WorldTarget),
    /// A gun holstered on a character's body.
    Holstered(HolsteredTarget),
    /// A gun on a rack (`gun`, the first, or the second of a pistol pair), or lying where a
    /// locker's placement rule set it down.
    Rack {
        weapon: GamePtr<WeaponBase>,
        weak: Weak,
        gun: u8,
    },
    /// A loose object: one a hand can carry, or one heavier, up to the swing's ceiling, which the
    /// line swings.
    Prop {
        object: GamePtr<PhysicsGameObject>,
        body: u32,
        mass_kg: f32,
        handling: PropHandling,
        weak: Weak,
    },
    /// A ragdolling character, fallen, knocked down, or dead, pulled by the body of its ragdoll
    /// the aim hit, `body` of `owner`, which drags the whole ragdoll of `mass_kg`. Always swung,
    /// within the swing's ceiling.
    Ragdoll {
        character: GamePtr<Character>,
        owner: GamePtr<PhysicsGameObject>,
        body: u32,
        mass_kg: f32,
        weak: Weak,
    },
    /// A grenade lying inert in the world, its pin in: the loadout's still, and taken into the
    /// hand through it.
    Grenade {
        object: GamePtr<PhysicsGameObject>,
        body: u32,
        weak: Weak,
    },
    /// A finite native hand grenade lying in the world, which the game would collect by proximity:
    /// the hand takes it on the catch.
    WorldGrenade {
        weapon: GamePtr<WeaponBase>,
        body: u32,
        weak: Weak,
    },
    PlacedCharge {
        identity: ChargeIdentity,
    },
    /// A vehicle's closed door, pulled at its handle, world space.
    Door {
        door: DoorTarget,
        handle: Vec3,
        weak: Weak,
    },
}

impl OfferKind {
    /// The physics game object the hook goes to, or `None` for a charge, whose own address is not one.
    fn object(&self) -> Option<GamePtr<PhysicsGameObject>> {
        match self {
            Self::Ground { weapon, .. }
            | Self::Rack { weapon, .. }
            | Self::WorldGrenade { weapon, .. } => Some(weapon.physics_object()),
            Self::Held(target) => Some(target.weapon.physics_object()),
            Self::Holstered(target) => Some(target.weapon.physics_object()),
            Self::Prop { object, .. } | Self::Grenade { object, .. } => Some(*object),
            Self::Ragdoll { character, .. } => Some(character.physics_object()),
            Self::Door { door, .. } => Some(door.vehicle.physics_object()),
            Self::PlacedCharge { .. } => None,
        }
    }

    /// The models of what the hand would catch, for its glow; empty once it is gone.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update and the physics step.
    pub(super) unsafe fn models(&self) -> ModelSet {
        let weak = match self {
            Self::Ground { weak, .. }
            | Self::Rack { weak, .. }
            | Self::Prop { weak, .. }
            | Self::Ragdoll { weak, .. }
            | Self::Grenade { weak, .. }
            | Self::WorldGrenade { weak, .. }
            | Self::Door { weak, .. } => Some(weak),
            Self::Held(_) | Self::Holstered(_) | Self::PlacedCharge { .. } => None,
        };
        let alive = weak.map(Weak::lock);
        if matches!(alive, Some(None)) {
            return ModelSet::EMPTY;
        }
        // SAFETY: per this function's contract, and `alive` holds what the offer refers to weakly.
        unsafe {
            match self {
                Self::Held(target) => target.models,
                Self::Holstered(target) => target.models,
                Self::Ground { weapon, .. } | Self::WorldGrenade { weapon, .. } => {
                    ModelSet::of_weapon(weapon.as_ptr())
                }
                Self::Rack { weapon, gun, .. } => {
                    ModelSet::of_gun(weapon.as_ptr(), usize::from(*gun))
                }
                Self::Prop { object, .. } | Self::Grenade { object, .. } => {
                    ModelSet::of_object(*object)
                }
                Self::Ragdoll { character, .. } => ModelSet::of_object(character.physics_object()),
                Self::Door { door, .. } => part_models(door.vehicle, door.part_index),
                Self::PlacedCharge { identity } => placed_charges::charges()
                    .iter()
                    .find(|charge| charge.identity == *identity)
                    .map_or(ModelSet::EMPTY, |charge| charge.models),
            }
        }
    }

    /// What a sight line to it passes through, as [`in_sight`] takes it.
    fn sight_object(&self) -> Option<GamePtr<PhysicsGameObject>> {
        match self {
            Self::Held(target) => match target.kind {
                TargetKind::Held { character } => Some(character.physics_object()),
                _ => None,
            },
            Self::Holstered(target) => Some(target.character.physics_object()),
            Self::PlacedCharge { identity } => start_as_owner(identity.charge),
            _ => self.object(),
        }
    }

    /// What it is to the grip, for its marker's colour.
    pub(super) const fn remote(&self) -> RemoteKind {
        match self {
            OfferKind::Ground { .. }
            | OfferKind::Held(_)
            | OfferKind::Holstered(_)
            | OfferKind::Rack { .. } => RemoteKind::Weapon,
            OfferKind::Prop { .. }
            | OfferKind::Ragdoll { .. }
            | OfferKind::Grenade { .. }
            | OfferKind::WorldGrenade { .. }
            | OfferKind::PlacedCharge { .. } => RemoteKind::Object,
            OfferKind::Door { .. } => RemoteKind::Door,
        }
    }

    pub(super) const fn label(&self) -> &'static str {
        match self {
            OfferKind::Ground { .. } => "weapon on the ground",
            OfferKind::Held(_) => "weapon in hands",
            OfferKind::Holstered(_) => "holstered weapon",
            OfferKind::Rack { .. } => "weapon on a rack",
            OfferKind::Prop {
                handling: PropHandling::Carry,
                ..
            } => "object",
            OfferKind::Prop {
                handling: PropHandling::Swing,
                ..
            } => "heavy object",
            OfferKind::Ragdoll { .. } => "body",
            OfferKind::Grenade { .. } | OfferKind::WorldGrenade { .. } => "grenade",
            OfferKind::PlacedCharge { .. } => "C4 charge",
            OfferKind::Door { .. } => "car door",
        }
    }
}

/// Why the grapple hand cannot snatch now, if it cannot.
pub(super) fn offerable(game: &GameTick<'_>, input: &OfferInput) -> Result<(), &'static str> {
    if !crate::controllers::snatch::available_in(game, input.detection) {
        return Err("snatch unavailable");
    }
    let i = input.hand.index();
    if !physical_hands::free_hands()[i] || physical_hands::held_props()[i].is_some() {
        return Err("hand not empty");
    }
    if input.button_held {
        return Err("grapple button held");
    }
    let hook = unsafe { local_hook() }.ok_or("no hook")?;
    match engine::busy(hook) {
        Some(Refusal::LineOut) => Err("line out"),
        Some(_) => Err("hook busy"),
        None => Ok(()),
    }
}

/// The target the grapple's aim picks along `ray`: the weapon, object, or car door under it, or a
/// weapon, a loose object, an inert grenade, or a placed C4 charge lying in the world or a gun in a
/// character's hands or holster near its line, within the range, in sight. A loose object is the
/// player's other hand's own only while that hand does not hold it.
///
/// # Safety
///
/// The game thread, before the world update.
pub(super) unsafe fn choose(ray: &Ray) -> Option<Offer> {
    #[derive(Copy, Clone)]
    enum Kind {
        Aimed,
        Floor(usize),
        Prop(usize),
        Charge(usize),
        Loose(usize),
        Held(usize),
        Holstered(usize),
        Rack(usize),
    }
    let aimed = grapple_weapons::aimed()
        .and_then(|(aimed, alive)| unsafe { aimed_offer(&aimed) }.map(|k| (aimed, k, alive)));
    let aimed_weapon = aimed
        .as_ref()
        .and_then(|(aimed, _, _)| aimed.weapon.then_some(aimed.object));
    let aimed_object = aimed.as_ref().map(|(aimed, _, _)| aimed.object);
    let held = physical_hands::held_props();
    let (floor, props): (Vec<NearBody>, Vec<NearBody>) =
        unsafe { remote::dynamic_near(|aabb| near_aim(ray, aabb)) }
            .into_iter()
            .filter(|near| {
                Some(near.object) != aimed_weapon
                    && Some(near.object) != aimed_object
                    && !held.contains(&Some(near.object))
            })
            .partition(|near| near.kind == NearKind::Weapon);
    // A loose object off the ray is offered within the floor's cone as a weapon lying there is, by
    // what the snatch would do with its mass.
    let props: Vec<(NearBody, f32, PropHandling)> = props
        .into_iter()
        .filter_map(|near| {
            let NearKind::Prop { mass_kg } = near.kind else {
                return None;
            };
            handling(mass_kg).map(|handling| (near, mass_kg, handling))
        })
        .collect();
    // An inert grenade lying in the world is small, so it is offered within the floor's cone as a
    // weapon lying there is, not only under a direct hit of the aim.
    let loose: Vec<(GamePtr<PhysicsGameObject>, u32, Vec3)> = grenade::inert_lying()
        .into_iter()
        .filter(|(object, _, _)| Some(*object) != aimed_object)
        .collect();
    // A placed charge is small and stuck to a surface, so it is offered within the floor's cone.
    let charges: Vec<PlacedCharge> = placed_charges::charges()
        .into_iter()
        .filter(|c| near_point(ray, c.position))
        .collect();
    // A weapon its rule set down that lies in the world with its body is the floor's already.
    let mut racks: Vec<RemoteRack> = unsafe { rack::remote::near(|point| near_point(ray, point)) }
        .into_iter()
        .filter(|rack| {
            let weapon = rack.weapon.physics_object();
            Some(weapon) != aimed_weapon && !floor.iter().any(|w| w.object == weapon)
        })
        .collect();
    let in_hands: Vec<WorldTarget> = steal::targets(|p| p)
        .into_iter()
        .filter(|t| matches!(t.kind, TargetKind::Held { .. }))
        .collect();
    let holstered = steal::holstered_targets();
    let candidates = aimed
        .iter()
        .map(|(aimed, kind, _)| Candidate {
            kind: Kind::Aimed,
            point: match kind {
                OfferKind::Door { handle, .. } => *handle,
                _ => aimed.point,
            },
        })
        .chain(floor.iter().enumerate().map(|(i, weapon)| Candidate {
            kind: Kind::Floor(i),
            point: weapon.centre,
        }))
        .chain(props.iter().enumerate().map(|(i, (near, _, _))| Candidate {
            kind: Kind::Prop(i),
            point: near.centre,
        }))
        .chain(charges.iter().enumerate().map(|(i, c)| Candidate {
            kind: Kind::Charge(i),
            point: c.position,
        }))
        .chain(
            loose
                .iter()
                .enumerate()
                .map(|(i, (_, _, centre))| Candidate {
                    kind: Kind::Loose(i),
                    point: *centre,
                }),
        )
        .chain(in_hands.iter().enumerate().map(|(i, target)| Candidate {
            kind: Kind::Held(i),
            point: target.points[0],
        }))
        .chain(holstered.iter().enumerate().map(|(i, target)| Candidate {
            kind: Kind::Holstered(i),
            point: target.point,
        }))
        .chain(racks.iter().enumerate().map(|(i, rack)| Candidate {
            kind: Kind::Rack(i),
            point: rack.point,
        }));
    let chosen = rules::choose(
        ray,
        candidates,
        |kind, distance| {
            cone(
                matches!(
                    kind,
                    Kind::Floor(_)
                        | Kind::Prop(_)
                        | Kind::Charge(_)
                        | Kind::Loose(_)
                        | Kind::Rack(_)
                ),
                distance,
            )
        },
        SNATCH.get().range_m,
    )?;
    let mut point = chosen.candidate.point;
    let direct = matches!(chosen.candidate.kind, Kind::Aimed);
    let kind = match chosen.candidate.kind {
        Kind::Aimed => aimed.map(|(_, kind, _alive)| kind)?,
        Kind::Floor(i) => {
            let weapon = floor[i];
            // SAFETY: the near bodies' weapons were classified as weapons by the type test.
            let gun = unsafe { weapon.object.downcast_unchecked::<WeaponBase>() };
            if !unsafe { in_sight(ray, point, Some(weapon.object)) }
                || unsafe { engine::on_mount(gun) }
            {
                return None;
            }
            // SAFETY: its body was read as its own on this thread this tick.
            let weak = unsafe { weak_of(weapon.object) };
            match unsafe { engine::hand_grenade(gun) } {
                None => OfferKind::Ground {
                    weapon: gun,
                    body: weapon.body,
                    local_point: Vec3::ZERO,
                    weak,
                },
                Some(true) => OfferKind::WorldGrenade {
                    weapon: gun,
                    body: weapon.body,
                    weak,
                },
                Some(false) => return None,
            }
        }
        Kind::Prop(i) => {
            let (near, mass_kg, handling) = props[i];
            if !unsafe { in_sight(ray, point, Some(near.object)) } {
                return None;
            }
            OfferKind::Prop {
                object: near.object,
                body: near.body,
                mass_kg,
                handling,
                // SAFETY: its body was read as its own on this thread this tick.
                weak: unsafe { weak_of(near.object) },
            }
        }
        Kind::Charge(i) => {
            let identity = charges[i].identity;
            if !unsafe { in_sight(ray, point, start_as_owner(identity.charge)) } {
                return None;
            }
            OfferKind::PlacedCharge { identity }
        }
        Kind::Loose(i) => {
            let (object, body, _) = loose[i];
            if !unsafe { in_sight(ray, point, Some(object)) } {
                return None;
            }
            OfferKind::Grenade {
                object,
                body,
                // SAFETY: the grenade's pool holds a strong reference to it this tick.
                weak: unsafe { weak_of(object) },
            }
        }
        Kind::Held(i) => {
            let target = in_hands[i];
            let TargetKind::Held { character } = target.kind else {
                return None;
            };
            unsafe { in_sight(ray, point, Some(character.physics_object())) }
                .then_some(OfferKind::Held(target))?
        }
        Kind::Holstered(i) => {
            let target = holstered[i];
            unsafe { in_sight(ray, point, Some(target.character.physics_object())) }
                .then_some(OfferKind::Holstered(target))?
        }
        Kind::Rack(i) => {
            let rack = racks.swap_remove(i);
            if !unsafe { in_sight(ray, point, Some(rack.weapon.physics_object())) } {
                return None;
            }
            OfferKind::Rack {
                weapon: rack.weapon,
                weak: rack.weak,
                gun: rack.gun,
            }
        }
    };
    let body = match &kind {
        OfferKind::Ground { weapon, body, .. } | OfferKind::WorldGrenade { weapon, body, .. } => {
            Some((*body, weapon.physics_object()))
        }
        OfferKind::Prop { object, body, .. } | OfferKind::Grenade { object, body, .. } => {
            Some((*body, *object))
        }
        OfferKind::Ragdoll { owner, body, .. } => Some((*body, *owner)),
        _ => None,
    };
    // A weapon or grenade lying in the world is reached at its own body: the surface cast aims at
    // the body's point, but a cast on a weapon body reports no game object, so the surface gate
    // would reject every ground weapon. An inert grenade of the mod's own, such as one a dead
    // character dropped, is as small and meets the cast no better. The body hit supplies the
    // anchor instead.
    if !direct
        && !matches!(
            kind,
            OfferKind::PlacedCharge { .. }
                | OfferKind::Ground { .. }
                | OfferKind::WorldGrenade { .. }
                | OfferKind::Grenade { .. }
        )
    {
        let surface_ray = Ray::new(ray.origin, point - ray.origin)?;
        let surface = unsafe {
            raycast::cast_on(
                &surface_ray,
                ray.origin.distance(point) + SNATCH.get().sight_tolerance_m,
                &CastOptions::ignoring_player(None).seeing_through(),
                surface_layer(matches!(
                    kind,
                    OfferKind::Ground { .. } | OfferKind::WorldGrenade { .. }
                )),
            )
        }
        .ok()?;
        if let Some((body, owner)) = body {
            let surface = surface?;
            if surface.body != body || surface.object != Some(owner) {
                return None;
            }
            point = surface.position;
        } else if let Some(surface) = surface
            && surface.object == kind.object()
        {
            point = surface.position;
        }
    }
    let hit = body.and_then(|(body, owner)| unsafe { BodyHit::at(body, owner, point) });
    if hit.is_none()
        && matches!(
            kind,
            OfferKind::Ground { .. } | OfferKind::WorldGrenade { .. } | OfferKind::Grenade { .. }
        )
    {
        return None;
    }
    let object_local = match kind {
        OfferKind::PlacedCharge { .. } | OfferKind::Door { .. } => None,
        _ if hit.is_some() => None,
        _ => Some(unsafe { engine::object_local(kind.object()?, point) }?),
    };
    Some(Offer {
        kind,
        point,
        distance: ray.origin.distance(point),
        hit,
        object_local,
    })
}

fn surface_layer(weapon: bool) -> i32 {
    if weapon {
        PfxLayer::VEHICLE_RAYCAST as i32
    } else {
        PhysicsSystem::QUERY_LAYER
    }
}

/// The cone, radians, of a candidate `distance` metres off: a weapon lying in the world's widens
/// with its distance ([`rules::floor_cone`]), and every other's is the snatch's cone.
fn cone(on_ground: bool, distance: f32) -> f32 {
    let base = SNATCH.get().cone_deg.to_radians();
    if on_ground {
        rules::floor_cone(
            distance,
            base,
            SNATCH.get().floor_cone_widen_deg.to_radians(),
            SNATCH.get().range_m,
        )
    } else {
        base
    }
}

/// Whether a dynamic body's box could hold a weapon lying in the world or a loose object that
/// [`choose`] would take from `ray`: within the range and the widest floor cone, allowing for the
/// box's own size.
fn near_aim(ray: &Ray, aabb: &Aabb) -> bool {
    let half_size = (aabb.max - aabb.min).length() * 0.5;
    if !half_size.is_finite() {
        return false;
    }
    let Some(offset) = ray.offset(aabb.centre()) else {
        // The box's centre is at the ray's origin, so the box holds it, or is not finite.
        return aabb.centre().is_finite();
    };
    if offset.distance - half_size > SNATCH.get().range_m {
        return false;
    }
    if offset.distance <= half_size {
        return true;
    }
    let slack = (half_size / offset.distance).asin();
    offset.angle <= cone(true, SNATCH.get().range_m) + slack
}

/// Whether `point` could be a candidate [`choose`] would take from `ray`: within the range and the
/// widest floor cone.
fn near_point(ray: &Ray, point: Vec3) -> bool {
    ray.offset(point)
        .is_some_and(|offset| offset.within(SNATCH.get().range_m, cone(true, SNATCH.get().range_m)))
}

/// What the object under the aim is to the snatch: a weapon lying in the world, a loose object a
/// hand can carry or the line can swing, or a vehicle's closed door near the aim's point.
///
/// # Safety
///
/// The game thread, before the world update; the object must be held alive.
unsafe fn aimed_offer(aimed: &grapple_weapons::Aimed) -> Option<OfferKind> {
    // SAFETY: the caller's strong reference keeps the object, and its weak reference, alive.
    let weak = || unsafe { weak_of(aimed.object) };
    if aimed.weapon {
        if !unsafe { grapple_weapons::is_dropped_weapon(aimed.object) } {
            return None;
        }
        // SAFETY: a weapon lying in the world, by the test just above.
        let weapon = unsafe { aimed.object.downcast_unchecked::<WeaponBase>() };
        if unsafe { engine::on_mount(weapon) } {
            return None;
        }
        let (centre, orientation) = unsafe { physics::body_pose(aimed.body, aimed.object) }.ok()?;
        match unsafe { engine::hand_grenade(weapon) } {
            None => {}
            Some(true) => {
                return Some(OfferKind::WorldGrenade {
                    weapon,
                    body: aimed.body,
                    weak: weak(),
                });
            }
            Some(false) => return None,
        }
        return Some(OfferKind::Ground {
            weapon,
            body: aimed.body,
            local_point: orientation.inverse() * (aimed.point - centre),
            weak: weak(),
        });
    }
    if grenade::inert_in_world(aimed.object, aimed.body) {
        return Some(OfferKind::Grenade {
            object: aimed.object,
            body: aimed.body,
            weak: weak(),
        });
    }
    if let Some(ragdoll) = unsafe { ragdoll_offer(aimed.object, aimed.body, aimed.point) } {
        return Some(OfferKind::Ragdoll {
            // SAFETY: only a character has a ragdoll to offer, by the type test.
            character: unsafe { aimed.object.downcast_unchecked() },
            owner: ragdoll.bone.owner,
            body: ragdoll.bone.body,
            mass_kg: ragdoll.mass_kg,
            weak: weak(),
        });
    }
    // A part still on its vehicle (a turret, a door on its hinge) is the vehicle's to the hook,
    // whose attachment then selects the vehicle's body and refuses the snatch: offered as an
    // object, a turret would arm the snatch and every yank would fire nothing. A door is offered
    // as a door below.
    // SAFETY: the caller's strong reference keeps the object alive, before the world update.
    let attached_part =
        unsafe { is_vehicle_part(aimed.object) && !broken_off(aimed.object, aimed.body) };
    if !attached_part
        && let Some((mass_kg, handling)) = unsafe { prop_handling(aimed.object, aimed.body) }
    {
        return Some(OfferKind::Prop {
            object: aimed.object,
            body: aimed.body,
            mass_kg,
            handling,
            weak: weak(),
        });
    }
    let (door, handle) = unsafe {
        remote::closed_door(
            aimed.object,
            aimed.body,
            aimed.point,
            aimed.normal,
            SNATCH.get().door_reach_m,
        )
    }?;
    if unsafe { remote::door_moving(&door, SNATCH.get().door_max_vehicle_speed_mps) } {
        return None;
    }
    // SAFETY: the door's vehicle is the object under the aim, or the vehicle of a part of it,
    // live for this tick.
    let weak = unsafe { weak_of(door.vehicle.physics_object()) };
    Some(OfferKind::Door { door, handle, weak })
}

/// The mass of the loose object under the grapple's aim, whatever the snatch would do with it, for
/// the readout.
///
/// # Safety
///
/// The game thread, before the world update.
pub(super) unsafe fn aimed_mass() -> Option<f32> {
    let (aimed, _alive) = grapple_weapons::aimed()?;
    if aimed.weapon {
        return None;
    }
    unsafe { remote::loose_mass(aimed.object, aimed.body) }.or_else(|| {
        unsafe { remote::ragdoll_target(aimed.object, aimed.body, aimed.point) }.map(|r| r.mass_kg)
    })
}

/// The ragdoll of the character `object` the aim hit on its body `body` at `point`, when the
/// snatch offers it: the character ragdolls, and the whole ragdoll is within the swing's ceiling.
///
/// # Safety
///
/// The game thread, before the world update; the object must be held alive.
unsafe fn ragdoll_offer(
    object: GamePtr<PhysicsGameObject>,
    body: u32,
    point: Vec3,
) -> Option<RagdollTarget> {
    let ragdoll = unsafe { remote::ragdoll_target(object, body, point) }?;
    (ragdoll.mass_kg <= SNATCH.get().swing.ceiling_kg).then_some(ragdoll)
}

/// The mass of `object`'s body `body` and what the snatch does with it, when it is a loose object
/// the snatch offers: one a hand can carry, or one up to the swing's ceiling.
///
/// # Safety
///
/// The game thread, before the world update; the object must be held alive.
unsafe fn prop_handling(
    object: GamePtr<PhysicsGameObject>,
    body: u32,
) -> Option<(f32, PropHandling)> {
    let mass_kg = unsafe { remote::loose_mass(object, body) }?;
    handling(mass_kg).map(|h| (mass_kg, h))
}

/// What the snatch does with a loose object of `mass_kg`: carried when one hand could carry it,
/// swung up to the swing's ceiling.
fn handling(mass_kg: f32) -> Option<PropHandling> {
    rules::prop_handling(
        mass_kg,
        remote::carry_max_kg(),
        SNATCH.get().swing.ceiling_kg,
    )
}

/// A weak reference to the physics game object at `object`, from its own.
///
/// # Safety
///
/// `object` must be a live physics game object.
pub(super) unsafe fn weak_of(object: GamePtr<PhysicsGameObject>) -> Weak {
    unsafe { Weak::of(&(*object.game_object().as_ptr()).m_WeakThis) }
}

/// A placed charge's own start under the type of a body's owner, which it is not: a cast meets the
/// charge under its [`GamePtr::<Explosive>::body_owner`], so a sight line given this one does not
/// pass through the charge, and the sight tolerance alone lets it end there.
fn start_as_owner(charge: GamePtr<Explosive>) -> Option<GamePtr<PhysicsGameObject>> {
    GamePtr::new(charge.as_ptr().cast())
}

/// Whether `point`, on the snatch's target, is in sight from `ray`'s origin: a ghost hook flies
/// through walls, so the snatch checks the sight line itself. `object` is what the line passes
/// through besides the player and what the game's aim ray sees through: the character holding or
/// wearing a gun, or else the target itself (but see [`start_as_owner`] for a placed charge). With
/// `None` it passes through nothing more, as for a door, whose own vehicle must block the line from
/// its far side.
///
/// # Safety
///
/// The game thread, before the world update.
unsafe fn in_sight(ray: &Ray, point: Vec3, object: Option<GamePtr<PhysicsGameObject>>) -> bool {
    let options = unsafe { CastOptions::ignoring_player(object) }.seeing_through();
    unsafe { raycast::line_of_sight(ray.origin, point, SNATCH.get().sight_tolerance_m, &options) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_floor_surface_query_meets_weapon_bodies_without_changing_other_queries() {
        assert_eq!(surface_layer(true), PfxLayer::VEHICLE_RAYCAST as i32);
        assert_eq!(surface_layer(false), PhysicsSystem::QUERY_LAYER);
        assert_ne!(surface_layer(true), surface_layer(false));
    }
}
