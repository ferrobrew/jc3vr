//! Taking hold of characters with an empty hand. A grip on a character on foot throws them into
//! their ragdoll at once by the character's own hit reaction ([`topples`]), and the hand takes
//! hold of the bone of that ragdoll nearest the anatomical contact, which it drags and throws
//! through the hand body's joint; the game's own get-up takes them back once they lie still. For a
//! character whose state keeps it on its feet, the grip holds the hand on them instead: a yank
//! throws a character the player is hostile to off their feet, and letting go with a push shoves
//! them. A character the game protects, mission-critical or in a scripted sequence, is not
//! taken. A grip on an enclosed vehicle occupant requires an open door, a window of the vehicle
//! the glass brought down that the hand came in through, or a cabin with nothing of the vehicle in
//! the hand's way ([`pane`]). A motorcycle occupant needs no door; a yank requests the character's
//! hit reaction and retains the anatomical contact for the resulting ragdoll. A yank on a mounted
//! gun's gunner takes them out of the seat as a ragdoll where they sit ([`gunner_out`]), and so
//! does a yank on any other occupant ([`unseat`]); the hand takes hold of it as of a fallen
//! character. Where the seat keeps an occupant from that, the yank uses the vehicle-entry action,
//! which hijacks an occupied seat; a gunner is never hijacked. The design is
//! in `docs/mod/input/character-grabs.md`, the engine side in
//! `docs/engine/gameplay/melee-and-damage.md` and `docs/engine/gameplay/vehicle-doors.md`.
//!
//! - [`engine`]: a character's capsule body, the player's hostility to it, and whether it is dead
//!   (in [`jc3vr_body::controllers::physics`]);
//! - `acquisition`: the grip a hand takes on a character, and the seat access it keeps;
//! - [`get_up`]: holding a held ragdoll's get-up off, and what ended a hold;
//! - [`leaving`]: getting a pulled occupant out past the vehicle they leave;
//! - [`pane`]: reaching an occupant through a window the glass brought down, or an open cabin;
//! - [`pull`]: the hands' pull on a held ragdoll as a whole, which one hand drags and two carry;
//! - [`ragdoll`]: a ragdolling character's bodies, the bone nearest a point, and the whole
//!   ragdoll's mass;
//! - [`tuning`]: the tuning of the character grips, the stunt positions, and the held objects'
//!   impacts.
//!
//! A ragdolling character, fallen or dead, is taken by the dynamic body of its ragdoll nearest the
//! point the reach hit, whichever of the character's bodies the hit was on. The hand holds that
//! bone through the hand body's joint when it has one, the rest of the ragdoll hanging from it by
//! the ragdoll's own constraints, and the hands pull the whole body after them besides
//! ([`pull`], [`move_held_ragdoll`]); without a body, the hand carries the bone within the scoped
//! ragdoll strength.
//!
//! The pickup's reach ([`crate::controllers::physical_hands::pickup::reach`]) asks [`reach`] about
//! every ray hit on a character. The pickup tick
//! ([`crate::controllers::physical_hands::pickup::tick`]) keeps a grip on a character
//! ([`Seize`]): the hand stays at its grab point on the character ([`SeizeStep::Pin`]) until it
//! pulls away past [`tuning::CharacterGripTuning::yank_m`] ([`SeizeStep::Yank`]). The yank's and
//! the shove's hit reactions are dealt by the hand bodies' blows on the next frame tick
//! ([`crate::controllers::physical_hands::physics::queue_shove`]), outside the game's update.

mod acquisition;
pub(crate) mod get_up;
pub mod leaving;
pub(crate) mod pane;
pub mod pull;
pub mod ragdoll;
pub mod tuning;

pub use engine::{GunnerOut, Protection, SeatOut};
use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::{Character, SafeBoneIndex},
    physics::PhysicsGameObject,
    vehicle::vehicle::{DoorSlot, Vehicle},
};
use jc3vr_body::controllers::{
    clock::TimeScale,
    grab::world_reach::{CharacterTarget, Reach, SeatAccess, Seated, TargetKind},
    physics::{bodies, bodies::owner_of, characters as engine},
};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::physical_hands::{
    characters::{
        pull::{Grab, Pull},
        ragdoll::Ragdoll,
        tuning::CHARACTERS,
    },
    contact::SurfaceHit,
    doors::engine as door_engine,
};

/// Why a character the reach hit is not one a hand takes.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Unavailable {
    /// The character is seated in a vehicle with no door open beside the hand, and the hand did not
    /// come in through a window the glass brought down.
    NoOpening,
    /// The character is dead but not yet a ragdoll: the death animation still drives it.
    Dying,
    /// The character ragdolls but none of its ragdoll's bodies could be read.
    NoBody,
    /// The game protects the character.
    Protected(Protection),
}

impl Unavailable {
    pub const fn label(self) -> &'static str {
        match self {
            Unavailable::NoOpening => "seated with no open door, broken window, or open cabin",
            Unavailable::Dying => "dying, not yet a ragdoll",
            Unavailable::NoBody => "no body of its ragdoll could be read",
            Unavailable::Protected(protection) => protection.label(),
        }
    }
}

/// Whether a grip that took `target` throws the character into their ragdoll at once, held by the
/// bone nearest the palm, rather than holding on until a yank: a character on foot, alive, and not
/// one whose state keeps it out of its ragdoll, so that the game's own hit reaction ragdolls it.
///
/// # Safety
///
/// The game thread, outside the physics step. The target need not still be live: its body's owner
/// is checked before the character is read.
pub(crate) unsafe fn topples(target: CharacterTarget) -> bool {
    if target.seated.is_some() || target.ragdoll {
        return false;
    }
    if unsafe { owner_of(target.body) } != Some(target.character.physics_object()) {
        return false;
    }
    let character = unsafe { &*target.character.as_ptr() };
    !unsafe { engine::keeps_footing(character) } && !unsafe { engine::dead(character) }
}

/// The way a grip throws a character it takes into their ragdoll: along the palm's motion
/// `palm_velocity` when the hand moves at least
/// [`tuning::CharacterGripTuning::shove_min_speed_mps`], or else toward the palm
/// along the touched surface's normal `normal`, held level so that the character folds toward the
/// hand rather than being lifted or driven into the ground. `None` when neither gives a way.
pub(crate) fn topple_direction(palm_velocity: Vec3, normal: Vec3) -> Option<Vec3> {
    let shove_min_speed_mps = CHARACTERS.get().characters.shove_min_speed_mps;
    if palm_velocity.is_finite() && palm_velocity.length() >= shove_min_speed_mps {
        return palm_velocity.try_normalize();
    }
    Vec3::new(normal.x, 0.0, normal.z)
        .try_normalize()
        .filter(|d| d.is_finite())
}

/// What a palm centred at `palm` reaches of the character `object` through the ray hit `hit` on
/// its body `body`: a character on foot, by its capsule, a ragdolling character, by the body of
/// its ragdoll nearest the hit, or a vehicle occupant accessible through an open door, a window
/// the glass brought down that the hand came in through ([`pane::reached_through`]), an open cabin
/// ([`pane::open_to`]), or an exposed motorcycle seat; or why it reaches none of these. An open door
/// is preferred over a window, and a window over an open cabin. A
/// character the game protects ([`engine::protection`]) is never reached.
///
/// # Safety
///
/// The game thread, outside the physics step; `object` must be a live character from a cast this
/// tick.
pub(crate) unsafe fn reach(
    object: GamePtr<Character>,
    body: u32,
    hit: &SurfaceHit,
    palm: Vec3,
    world_scale: f32,
) -> Result<Reach, Unavailable> {
    let character = unsafe { &*object.as_ptr() };
    if let Some(protection) = unsafe { engine::protection(character) } {
        return Err(Unavailable::Protected(protection));
    }
    let hostile = unsafe { engine::hostile(character) };
    let distance = hit.position.distance(palm);
    let reach = |reached: GamePtr<PhysicsGameObject>,
                 body: u32,
                 seated: Option<Seated>,
                 mass_kg: Option<f32>| Reach {
        object: reached,
        body,
        point: hit.position,
        distance,
        normal: hit.normal,
        kind: TargetKind::Character(CharacterTarget {
            character: object,
            body,
            seated,
            ragdoll: mass_kg.is_some(),
            hostile,
            mass_kg: mass_kg.unwrap_or(0.0),
        }),
    };
    if unsafe { character.IsAttachedToVehicle() } {
        let vehicle =
            GamePtr::new(unsafe { character.GetVehiclePtr() }).ok_or(Unavailable::NoOpening)?;
        let access = if unsafe { character.IsRidingMC() } {
            SeatAccess::Exposed
        } else if let Some((slot, open_deg)) = unsafe { open_door_near(vehicle, palm, world_scale) }
        {
            SeatAccess::Door { slot, open_deg }
        } else if unsafe { pane::reached_through(vehicle, pane::eyes(), palm, hit.position) } {
            SeatAccess::Pane
        } else if unsafe { pane::open_to(vehicle, pane::eyes(), palm) } {
            SeatAccess::Open
        } else {
            return Err(Unavailable::NoOpening);
        };
        return Ok(reach(
            object.physics_object(),
            body,
            Some(Seated { vehicle, access }),
            None,
        ));
    }
    if let Some(ragdoll) = unsafe { Ragdoll::of(character) } {
        let bone = ragdoll
            .bone_at(body, hit.position)
            .ok_or(Unavailable::NoBody)?;
        return Ok(reach(bone.owner, bone.body, None, Some(ragdoll.mass_kg())));
    }
    if unsafe { engine::dead(character) } {
        return Err(Unavailable::Dying);
    }
    let identity = standing_body(
        body,
        unsafe { engine::proxy_body(character) },
        |body| unsafe { owner_of(body) == Some(object.physics_object()) },
    )
    .ok_or(Unavailable::NoBody)?;
    Ok(reach(object.physics_object(), identity, None, None))
}

/// The ragdoll body a hand that reached `target` at `point` takes when the character has fallen
/// since the reach: the body the reach hit when it is one of the ragdoll's, or else the bone
/// nearest `point`, as [`reach`] would have found it. `None` when the reached body no longer proves
/// the character live, the game protects it, it is not ragdolling, or none of its ragdoll's bodies
/// could be read.
///
/// # Safety
///
/// The game thread, outside the physics step; the reached body's owner is checked before the
/// character is read, which need not still be live.
pub(crate) unsafe fn fallen_reach(
    target: CharacterTarget,
    point: Vec3,
    palm: Vec3,
) -> Option<Reach> {
    if unsafe { owner_of(target.body) } != Some(target.character.physics_object()) {
        return None;
    }
    let character = unsafe { &*target.character.as_ptr() };
    if unsafe { engine::protection(character) }.is_some() {
        return None;
    }
    let ragdoll = unsafe { Ragdoll::of(character) }?;
    let bone = ragdoll.bone_at(target.body, point)?;
    Some(Reach {
        object: bone.owner,
        body: bone.body,
        point,
        distance: point.distance(palm),
        normal: Vec3::ZERO,
        kind: TargetKind::Character(CharacterTarget {
            body: bone.body,
            seated: None,
            ragdoll: true,
            mass_kg: ragdoll.mass_kg(),
            ..target
        }),
    })
}

/// A hand holding on to a character.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Seize {
    pub target: CharacterTarget,
    /// The grab point in the character's frame.
    pub grab: Vec3,
    pub bone: Option<SafeBoneIndex>,
    /// The original contact in the palm's frame, retained through toppling.
    pub(crate) in_palm: Vec3,
}

/// A hand that threw a character off their feet, by the grip's topple or a yank, waiting to take
/// hold of the ragdoll they fall as: it stays at the grab point on the character until its reach
/// finds one of the character's ragdoll's bodies, or until it gives up.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Regrip {
    pub(crate) seize: Seize,
    /// The game time left before the hand gives up, seconds.
    pub remaining_s: f32,
    /// Whether the ragdoll act was retried for a character the topple left standing.
    pub retried: bool,
}

impl Regrip {
    /// A regrip of `seize` that waits [`tuning::CharacterGripTuning::regrip_s`].
    pub fn new(seize: Seize) -> Self {
        Self {
            seize,
            remaining_s: CHARACTERS.get().characters.regrip_s,
            retried: false,
        }
    }

    /// Whether the wait has run long enough, with no ragdoll, to retry the ragdoll act once.
    pub(crate) fn retry_due(&self) -> bool {
        let tuning = &CHARACTERS.get().characters;
        !self.retried && tuning.regrip_s - self.remaining_s >= tuning.ragdoll_retry_after_s
    }

    /// Count `dt` seconds of game time off the wait, and return whether it has run out.
    pub(crate) fn run_down(&mut self, dt: f32) -> bool {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.remaining_s -= dt;
        self.expired()
    }

    /// Whether the wait has run out.
    pub fn expired(&self) -> bool {
        self.remaining_s <= 0.0
    }
}

/// What a grip on a character does on a tick.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum SeizeStep {
    /// The hand holds on at this world point.
    Pin(Vec3),
    /// The hand yanked from the grab point at `at` along `direction`, a unit vector.
    Yank { at: Vec3, direction: Vec3 },
    /// The character is gone.
    Lost,
}

impl Seize {
    pub(crate) unsafe fn point(&self) -> Option<Vec3> {
        if unsafe { owner_of(self.target.body) } != Some(self.target.character.physics_object()) {
            return None;
        }
        let character = unsafe { &*self.target.character.as_ptr() };
        if unsafe { engine::protection(character) }.is_some() {
            return None;
        }
        unsafe { self.frame_point(character) }
    }

    /// The grab point in the world from the character's frames, once its body's owner has proved
    /// it live: the bone's frame while it is readable, or else the character's.
    unsafe fn frame_point(&self, character: &Character) -> Option<Vec3> {
        let matrix = match self.bone {
            Some(bone) => unsafe { bone_frame(character, bone) }?,
            None => unsafe { frame(self.target.character) },
        };
        let point = matrix.transform_point3(self.grab);
        point.is_finite().then_some(point)
    }

    /// The ragdoll body this grip takes once the character ragdolls: the body the reach hit when
    /// it is one of the ragdoll's, or else the bone nearest the grab point, or the palm's point
    /// when the bone's frame is no longer readable, since the hand is where it took hold. `None`
    /// when the reached body no longer proves the character live, the game protects it, or none of
    /// its ragdoll's bodies could be read.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step. The reached body's owner is checked before the
    /// character is read.
    pub(crate) unsafe fn ragdoll_reach(&self, palm: Vec3) -> Option<Reach> {
        // A ragdoll's bones need not be owned by the character object; the ragdoll itself and the
        // bone read prove the character live. Every other target still needs the owner proof.
        if !self.target.ragdoll
            && unsafe { owner_of(self.target.body) } != Some(self.target.character.physics_object())
        {
            return None;
        }
        let character = unsafe { &*self.target.character.as_ptr() };
        if unsafe { engine::protection(character) }.is_some() {
            return None;
        }
        let ragdoll = unsafe { Ragdoll::of(character) }?;
        let at = unsafe { self.frame_point(character) }.unwrap_or(palm);
        let bone = ragdoll.bone_at(self.target.body, at)?;
        Some(Reach {
            object: bone.owner,
            body: bone.body,
            point: at,
            distance: at.distance(palm),
            normal: Vec3::ZERO,
            kind: TargetKind::Character(CharacterTarget {
                body: bone.body,
                seated: None,
                ragdoll: true,
                mass_kg: ragdoll.mass_kg(),
                ..self.target
            }),
        })
    }

    /// The grip of a hand that took `target` at the world point `point`.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step. The queued target need not still be live.
    pub unsafe fn take(
        target: CharacterTarget,
        point: Vec3,
        palm: Pose,
        world_scale: f32,
    ) -> Option<Self> {
        // SAFETY: `acquisition::take` checks the body's owner before it reads the character.
        let mut seize = unsafe { acquisition::take(target, point, palm.position, world_scale) }?;
        seize.in_palm = palm.orientation.inverse() * (point - palm.position);
        seize.in_palm.is_finite().then_some(seize)
    }

    /// What the grip does with the palm at `palm`, world space, yanking at `yank_m` from the grab
    /// point.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step.
    pub unsafe fn step(&self, palm: Vec3, yank_m: f32) -> SeizeStep {
        if unsafe { owner_of(self.target.body) } != Some(self.target.character.physics_object()) {
            return SeizeStep::Lost;
        }
        let Some(at) = (unsafe { self.point() }) else {
            return SeizeStep::Lost;
        };
        match yank(at, palm, yank_m) {
            Some(direction) => SeizeStep::Yank { at, direction },
            None => SeizeStep::Pin(at),
        }
    }
}

/// Take the character `target` out of its gunner seat as a ragdoll, if it mans a mounted gun in a
/// vehicle ([`engine::gunner_out`]).
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update. The target's current owner is
/// checked first.
pub(crate) unsafe fn gunner_out(target: CharacterTarget) -> GunnerOut {
    if unsafe { owner_of(target.body) } != Some(target.character.physics_object()) {
        return GunnerOut::NotAGunner;
    }
    // SAFETY: the body's owner proves the character live.
    let character = unsafe { &mut *target.character.as_ptr() };
    unsafe { engine::gunner_out(character) }
}

/// Move the ragdoll of `character`, held by its body `body`, over a tick of `dt` game seconds at
/// `time_scale`: pull it as a whole after the hands that hold it by `grabs` ([`pull::pull`]), and
/// damp it within itself ([`Ragdoll::internal_damping`] at
/// [`tuning::CharacterGripTuning::held_ragdoll_damping_per_s`]), in one impulse on each bone. The
/// rest of the body, hung off the held bone on soft constraints, would otherwise keep its momentum
/// and orbit and thrash about the palm, a few centimetres from the camera. Returns the hands' pull,
/// or `None` when the ragdoll could not be read or nothing pulled it.
///
/// # Safety
///
/// The main thread, outside the physics step. The body's current owner is checked first.
pub(crate) unsafe fn move_held_ragdoll(
    character: GamePtr<Character>,
    body: u32,
    grabs: &[Grab],
    dt: f32,
    time_scale: TimeScale,
) -> Option<Pull> {
    if unsafe { owner_of(body) } != Some(character.physics_object()) {
        return None;
    }
    // SAFETY: the body's owner proves the character live.
    let ragdoll = unsafe { Ragdoll::of(&*character.as_ptr()) }?;
    let tuning = &CHARACTERS.get().characters;
    let damping = ragdoll.internal_damping(tuning.held_ragdoll_damping_per_s, dt);
    let pulled = pull::pull(&ragdoll, grabs, &tuning.pull, dt, time_scale);
    let bones = ragdoll.bones();
    for (i, bone) in bones.iter().enumerate() {
        // Both are in the ragdoll's own order of its bones, or empty.
        let impulse = damping.get(i).map_or(Vec3::ZERO, |(_, impulse)| *impulse)
            + pulled
                .as_ref()
                .and_then(|p| p.impulses.get(i))
                .map_or(Vec3::ZERO, |(_, impulse)| *impulse);
        if impulse == Vec3::ZERO {
            continue;
        }
        // A bone the game has freed since the read is passed over.
        let _ = unsafe { bodies::shove(bone.body, bone.owner, impulse, bone.centre) };
    }
    pulled
}

/// A hold on a ragdolling character without a hand: the capture harness's stand-in for one, to see a
/// body drawn out of a seat with no headset on.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct StagedGrip {
    bone: u32,
    owner: GamePtr<PhysicsGameObject>,
    point: Vec3,
}

impl StagedGrip {
    /// Take hold of the ragdoll of `character` by the bone nearest its middle, or `None` while it
    /// is no ragdoll.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step; `character` must be a live character.
    pub unsafe fn take(character: GamePtr<Character>) -> Option<Self> {
        let middle = unsafe { Self::middle(character) }?;
        let ragdoll = unsafe { Ragdoll::of(&*character.as_ptr()) }?;
        let bone = ragdoll.nearest(middle)?;
        Some(Self {
            bone: bone.body,
            owner: bone.owner,
            point: bone.centre,
        })
    }

    /// Where it took hold, world space.
    pub fn point(&self) -> Vec3 {
        self.point
    }

    /// The centre of mass of the ragdoll of `character`, world space; `None` while it is no ragdoll.
    ///
    /// # Safety
    ///
    /// As [`Self::take`].
    pub unsafe fn middle(character: GamePtr<Character>) -> Option<Vec3> {
        let ragdoll = unsafe { Ragdoll::of(&*character.as_ptr()) }?;
        let weighted: Vec3 = ragdoll.bones().iter().map(|b| b.centre * b.mass_kg).sum();
        let middle = weighted / ragdoll.mass_kg();
        middle.is_finite().then_some(middle)
    }
}

/// Pull the ragdoll of `character` by `grip` toward `target`, moving at `velocity`, as `hands` hands
/// holding it there would over `dt` seconds: the pull and the damping a held ragdoll has
/// ([`move_held_ragdoll`]), without the hand body's joint. A pulled occupant passes through the
/// vehicle meanwhile, as in a hand ([`leaving`]).
///
/// # Safety
///
/// The game thread, outside the physics step; `character` must be a live character.
pub unsafe fn staged_drag(
    character: GamePtr<Character>,
    grip: &StagedGrip,
    target: Vec3,
    velocity: Vec3,
    hands: u8,
    dt: f32,
) {
    leaving::hold(character.physics_object());
    let Ok(anchor) = (unsafe { bodies::position(grip.bone, grip.owner) }) else {
        return;
    };
    let grabs: Vec<Grab> = Hand::BOTH
        .into_iter()
        .take(usize::from(hands))
        .map(|hand| Grab {
            hand,
            anchor,
            target,
            hand_velocity: velocity,
        })
        .collect();
    // SAFETY: forwarded from the caller, whose clock runs.
    unsafe { move_held_ragdoll(character, grip.bone, &grabs, dt, TimeScale::current()) };
}

/// Take `character` out of a seat of `vehicle` as a ragdoll where it sits ([`engine::seat_out`]), to
/// pass through the vehicle while a hand draws them out ([`leaving`]).
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update; both must be live.
pub unsafe fn take_out(character: GamePtr<Character>, vehicle: GamePtr<Vehicle>) -> SeatOut {
    // SAFETY: forwarded from the caller.
    let out = unsafe { engine::seat_out(&mut *character.as_ptr()) };
    if out == SeatOut::Queued {
        unsafe { leaving::begin(character, vehicle) };
    }
    out
}

/// Take the character `target` out of its seat of `vehicle` ([`take_out`]). `None` when it is gone
/// or no longer seated.
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update. The target's current owner is
/// checked first.
pub(crate) unsafe fn unseat(target: CharacterTarget, vehicle: GamePtr<Vehicle>) -> Option<SeatOut> {
    if unsafe { owner_of(target.body) } != Some(target.character.physics_object()) {
        return None;
    }
    // SAFETY: the body's owner proves the character live.
    let character = unsafe { &*target.character.as_ptr() };
    if !unsafe { character.IsAttachedToVehicle() } {
        return None;
    }
    Some(unsafe { take_out(target.character, vehicle) })
}

/// Ragdoll the character `target` that a topple left standing ([`engine::retry_ragdoll`]).
/// Returns whether an act was queued.
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update. The target's current owner is
/// checked first.
pub(crate) unsafe fn retry_ragdoll(target: CharacterTarget) -> bool {
    if unsafe { owner_of(target.body) } != Some(target.character.physics_object()) {
        return false;
    }
    // SAFETY: the body's owner proves the character live.
    let character = unsafe { &mut *target.character.as_ptr() };
    unsafe { engine::retry_ragdoll(character) }
}

/// Whether the hand still has access to the character's current vehicle seat, the same way it
/// reached it. Enclosed seats require an open door, or stay reached through a window the glass
/// brought down while the character keeps that seat; motorcycle occupants are exposed.
///
/// # Safety
///
/// The game thread, outside the physics step. The target's current owner is checked first.
pub(crate) unsafe fn occupant_access(
    target: CharacterTarget,
    palm: Vec3,
    world_scale: f32,
) -> Option<Seated> {
    unsafe { acquisition::seated(target, palm, world_scale) }
}

/// The open door of `vehicle` nearest the palm at `palm`, within the hijack's reach and open at
/// least its angle, and how far it stands open, degrees.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be live.
unsafe fn open_door_near(
    vehicle: GamePtr<Vehicle>,
    palm: Vec3,
    world_scale: f32,
) -> Option<(DoorSlot, f32)> {
    let tuning = &CHARACTERS.get().characters;
    let reach_m = tuning.hijack_door_reach_m * world_scale;
    let min_open_deg = tuning.hijack_min_open_deg;
    unsafe { door_engine::doors(vehicle) }
        .into_iter()
        .filter(|d| !d.latched)
        .filter_map(|d| {
            let distance = d.door_box?.centre().distance(palm);
            let open_deg = unsafe { door_engine::open_angle(vehicle, d.part_index) }.to_degrees();
            (distance <= reach_m && open_deg >= min_open_deg)
                .then_some((d.slot, open_deg, distance))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(slot, open_deg, _)| (slot, open_deg))
}

/// The body a reach on a standing character holds by: its proxy's body while the character owns
/// it, or else the body the ray hit. The reach keeps the hit's point either way.
fn standing_body(hit: u32, proxy: Option<u32>, owned: impl Fn(u32) -> bool) -> Option<u32> {
    proxy
        .filter(|&body| owned(body))
        .or_else(|| owned(hit).then_some(hit))
}

/// The world matrix of the bone `bone` of `character`, or `None` while its animation controller
/// cannot pose the bone, or for a degenerate matrix.
///
/// # Safety
///
/// `character` must be a live character.
unsafe fn bone_frame(character: &Character, bone: SafeBoneIndex) -> Option<Mat4> {
    let controller = unsafe { character.m_AnimatedModel.m_AnimationController.as_ref() }?;
    if !controller.m_Initialized
        || controller.m_SkeletonResourceHandle.is_null()
        || controller.m_Skeleton.is_null()
        || controller.m_PoseProducer.is_null()
        || unsafe { character.GetSafeIndex(bone) } == 0
    {
        return None;
    }
    let mut matrix = Mat4::NAN.into();
    unsafe { character.GetWorldMatrixForBone(bone, &mut matrix) };
    let matrix = Mat4::from(matrix);
    (matrix.is_finite() && matrix.determinant().abs() > 1e-6).then_some(matrix)
}

/// The character's frame: its world transform at the end of the current simulation step.
///
/// # Safety
///
/// `character` must be a live character.
unsafe fn frame(character: GamePtr<Character>) -> Mat4 {
    let character = unsafe { &*character.as_ptr() };
    Mat4::from(character.m_WorldMatrixT1)
}

/// The way a palm at `palm` yanked from a grab point at `at`, once it is `yank_m` or more away.
fn yank(at: Vec3, palm: Vec3, yank_m: f32) -> Option<Vec3> {
    let pulled = palm - at;
    (pulled.is_finite() && pulled.length() >= yank_m.max(1e-3))
        .then(|| pulled.normalize_or_zero())
        .filter(|d| *d != Vec3::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(character: usize, ragdoll: bool) -> CharacterTarget {
        CharacterTarget {
            character: GamePtr::new(character as *const _).unwrap(),
            body: 7,
            seated: None,
            ragdoll,
            hostile: true,
            mass_kg: if ragdoll { 70.0 } else { 0.0 },
        }
    }

    #[test]
    fn an_animated_limb_hit_uses_the_live_proxy_without_losing_the_hit_point() {
        assert_eq!(
            standing_body(9, Some(7), |body| [7, 9].contains(&body)),
            Some(7)
        );
        assert_eq!(standing_body(9, Some(7), |body| body == 9), Some(9));
        assert_eq!(standing_body(9, None, |body| body == 9), Some(9));
        assert_eq!(standing_body(9, Some(7), |_| false), None);
    }

    #[test]
    fn a_regrip_retains_the_acquired_anatomical_anchor() {
        let seize = Seize {
            target: target(32, false),
            grab: Vec3::new(0.02, -0.03, 0.01),
            bone: Some(SafeBoneIndex::LEFT_HAND),
            in_palm: Vec3::new(0.01, 0.02, -0.03),
        };
        let mut regrip = Regrip::new(seize);
        assert!(!regrip.run_down(CHARACTERS.get().characters.regrip_s * 0.5));
        assert_eq!(regrip.seize, seize);
    }

    #[test]
    fn a_regrip_waits_on_the_game_clock() {
        let regrip_s = CHARACTERS.get().characters.regrip_s;
        let mut regrip = Regrip::new(Seize {
            target: target(32, false),
            grab: Vec3::Y,
            bone: None,
            in_palm: Vec3::ZERO,
        });
        // A second of real time at a quarter speed is a quarter of the wait.
        for _ in 0..60 {
            assert!(!regrip.run_down(0.25 / 60.0));
        }
        assert!((regrip.remaining_s - (regrip_s - 0.25)).abs() < 1e-4);
        // A paused clock, or a broken time step, waits on.
        assert!(!regrip.run_down(0.0));
        assert!(!regrip.run_down(f32::NAN));
        assert!(!regrip.run_down(-1.0));
        assert!(regrip.run_down(regrip_s));
    }

    #[test]
    fn a_topple_follows_a_moving_hand_and_otherwise_folds_toward_it() {
        let moving = topple_direction(Vec3::new(0.0, 0.0, -2.0), Vec3::X).unwrap();
        assert!((moving - Vec3::NEG_Z).length() < 1e-5);
        // A still hand pulls toward itself, level, whatever the surface's slope.
        let still = topple_direction(Vec3::new(0.1, 0.0, 0.0), Vec3::new(0.6, 0.8, 0.0)).unwrap();
        assert!((still - Vec3::X).length() < 1e-5);
        assert_eq!(topple_direction(Vec3::ZERO, Vec3::Y), None);
        assert_eq!(topple_direction(Vec3::NAN, Vec3::NAN), None);
    }

    #[test]
    fn a_hand_yanks_once_it_pulls_far_enough() {
        let at = Vec3::new(1.0, 1.4, 0.0);
        assert_eq!(yank(at, at + Vec3::X * 0.1, 0.2), None);
        let direction = yank(at, at + Vec3::new(-0.3, 0.1, 0.0), 0.2).unwrap();
        assert!(direction.x < -0.9 && (direction.length() - 1.0).abs() < 1e-5);
        assert_eq!(yank(at, Vec3::NAN, 0.2), None);
    }
}
