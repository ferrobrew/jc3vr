//! The engine side of C4 by hand, on [`PlantedExplosiveWeapon`] and [`PlantedExplosive`]: the
//! weapon's serial update, which carries out the throw's action and the detonation request, and its
//! attachment update, which places the held charge and the act's detonator in the hand.

use std::{ptr::NonNull, time::Instant};

use detours_macro::detour;
use glam::{Mat4, Vec3};
use jc3gi::{
    character::{
        character::{Character, WeaponInput},
        inventory::WeaponSlot,
    },
    equipment::{
        explosive::{Explosive, PlantedExplosive},
        weapon::{PlantedExplosiveWeapon, WeaponBase, WeaponData, WeaponInputs, WeaponState},
    },
    types::math::{Matrix4, Vector3},
};
use jc3vr_body::controllers::{
    aim::targets::weak_target,
    haptics,
    held::{native, native::object_of},
    physics, scheme,
};
use jc3vr_input::{
    frame::{Hand, Pose},
    haptics::cues::Event,
    motion,
};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::controllers::weapons::{
    c4::{
        C4Event, Detonation, DetonationSource, InFlight, STATE, State, hold_local, placed,
        placed::TakeStep,
        stage,
        stage::{Outcome, Refusal, Stage, WeaponAction, WeaponView},
        tuning::C4,
    },
    grenade::{Release, catch::body_of},
    in_hand,
    in_hand::{Held, Slot},
    inventory::slots,
};

/// The C4 weapon's hooks, aggregated by [`crate::controllers::weapons::c4::hook_library`].
pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&UPDATE_FROM_USER_SERIAL_BINDER)
        .with_static_binder(&UPDATE_ATTACHMENT_TRANSFORMS_BINDER)
}

/// The held charge's world matrix in a hand whose grip is `grip`.
pub(super) fn held_matrix(grip: Pose, local: Pose) -> Matrix4 {
    Matrix4::from(in_hand::held_matrix(grip, local))
}

/// Record a throw step's outcome.
fn report(state: &mut State, hand: Option<Hand>, outcome: Outcome) {
    tracing::debug!(target: "controllers", ?hand, outcome = %outcome.label(), "c4");
    match outcome {
        Outcome::Primed => state.status.primed += 1,
        Outcome::Thrown(_) => {
            state.status.thrown += 1;
            if let Some(hand) = hand {
                state.thrown[hand.index()] = true;
            }
        }
        _ => {}
    }
    state.status.events.push(C4Event { hand, outcome });
}

/// The C4 weapon's serial update from its user: the throw's action and the detonation request
/// before it, and both settled after it.
#[detour(address = jc3gi::equipment::weapon::PlantedExplosiveWeapon::UpdateFromUserPostSim_Serial_ADDRESS)]
fn update_from_user_serial(
    weapon: *mut PlantedExplosiveWeapon,
    dt: f32,
    aim_position: *const Vector3,
    input: *const WeaponInputs,
) {
    let original = move || {
        UPDATE_FROM_USER_SERIAL
            .get()
            .unwrap()
            .call(weapon, dt, aim_position, input)
    };
    // SAFETY: the weapon is live for its own update.
    let Some(user) = (unsafe { local_user(weapon) }) else {
        return original();
    };
    let enabled = scheme::enabled();
    let tuning = C4.get();
    let acting = enabled && scheme::is_controllers();

    // SAFETY: the weapon and its user are live, on the thread that updates the weapon; the
    // references end before the original update runs.
    let (reading, pulses, raised, previous) = unsafe {
        let (w, user) = (&mut *weapon, &mut *user);
        let mut state = STATE.lock();
        let take = placed::before_update(&mut state, w);
        let reading = read_weapon(w, user);
        state.status.weapon_seen = true;
        state.status.charges = Some((reading.live, reading.max));
        state.status.may_plant = reading.may_plant;
        state.status.may_detonate = reading.may_detonate;
        state.status.planting_mode = reading.view.planting;
        let mut pulses = Vec::new();
        if let TakeStep::Refused(hand, refusal) = take {
            report(&mut state, Some(hand), Outcome::Refused(refusal));
            pulses.extend(outcome_pulse(Some(hand), Outcome::Refused(refusal)));
        }
        if acting || state.stage != Stage::Idle {
            let hand = state.stage.hand();
            let (next, action, outcome) =
                stage::before_update(state.stage, take.view(reading.view));
            if let Some(outcome) = outcome {
                report(&mut state, hand, outcome);
                pulses.extend(outcome_pulse(hand, outcome));
            }
            let grip = hand.and_then(|h| {
                state.grips[h.index()].map(|g| held_matrix(g, hold_local(h, tuning)))
            });
            // A charge pressed onto a surface leaves from just off it, turned as the hand holds it.
            let stick = state
                .stick
                .filter(|_| matches!(action, WeaponAction::Throw(_)));
            let grip = match (stick, grip) {
                (Some(at), Some(grip)) => Some(with_translation(grip, at.position)),
                (Some(at), None) => {
                    Some(with_translation(Matrix4::from(Mat4::IDENTITY), at.position))
                }
                (None, grip) => grip,
            };
            let primed = act(w, user, action, grip, stick.is_some());
            let primed = if action == WeaponAction::Prime {
                placed::after_prime(&mut state, w, take, primed)
            } else {
                primed
            };
            let charge = primed_charge(w).map(|charge| charge as usize);
            let (next, outcome) = stage::after_action(next, action, primed);
            state.stage = next;
            state.status.stage = next;
            state.primed = charge.filter(|_| next.charge_in_hand());
            if let Some(outcome) = outcome {
                report(&mut state, hand, outcome);
                pulses.extend(outcome_pulse(hand, outcome));
                if outcome == Outcome::Primed {
                    state.held_since = Some(Instant::now());
                    state.held_since_s = motion::latest_time();
                    state.placed.from_surface = matches!(take, TakeStep::Ready(..));
                }
                if let (Outcome::Thrown(_), Some(at)) = (outcome, stick) {
                    state.status.stuck += 1;
                    state.status.stuck_on_objects += u64::from(at.on_object);
                    tracing::info!(target: "controllers", ?hand, on_object = at.on_object, "c4: stuck the charge where it was pressed");
                    if let Some(hand) = hand {
                        pulses.push((hand, Event::C4Stick));
                    }
                }
            }
            if !next.charge_in_hand() {
                state.stick = None;
                state.held_since = None;
                state.held_since_s = None;
            }
        }
        let mut reading = reading;
        reading.live = w.NumActiveExplosives();
        state.status.charges = Some((reading.live, reading.max));
        // The detonate input is raised for the weapon's update only, and the game's own value is
        // put back after it.
        let raised = state.detonation.is_some() && acting;
        let previous = user.m_WeaponInputs[DETONATE_INPUT];
        if raised {
            user.m_WeaponInputs[DETONATE_INPUT] = previous.max(1.0);
        }
        (reading, pulses, raised, previous)
    };

    original();

    // SAFETY: as above, after the original update.
    let detonating = unsafe {
        if raised {
            (*user).m_WeaponInputs[DETONATE_INPUT] = previous;
        }
        (*weapon).m_AlreadyDetonatedOnThisInput
    };
    let mut state = STATE.lock();
    // SAFETY: as above, after the original update.
    state.placed.charges = unsafe { placed::read(&*weapon) };
    let started = detonating && !state.was_detonating;
    state.was_detonating = detonating;
    if started || state.detonation.is_some() {
        settle_detonation(&mut state, started, reading.live, dt);
    }
    let in_flight = started
        .then(|| InFlight::start(reading.live))
        .flatten()
        .or(state.in_flight);
    state.in_flight = in_flight.and_then(|f| f.step(reading.live, dt));
    state.status.detonation_in_flight = state.in_flight.is_some();
    drop(state);
    for (hand, event) in pulses {
        haptics::play(hand, event);
    }
    if started {
        haptics::play_hands(Hand::BOTH, Event::C4Detonate);
    }
}

/// The pulse a throw step's `outcome` gives the throwing `hand`: a prime and a throw pulse it, and
/// a refusal buzzes it and is logged at info level.
fn outcome_pulse(hand: Option<Hand>, outcome: Outcome) -> Option<(Hand, Event)> {
    let event = match outcome {
        Outcome::Primed => Event::C4Prime,
        Outcome::Thrown(_) => Event::C4Throw,
        Outcome::Refused(_) | Outcome::SpawnFailed => {
            tracing::info!(target: "controllers", ?hand, outcome = %outcome.label(), "c4 pouch");
            Event::PouchRefused
        }
        Outcome::Gone | Outcome::Cancelled => return None,
    };
    Some((hand?, event))
}

/// The character's detonate input's slot in its weapon inputs.
const DETONATE_INPUT: usize = WeaponInput::E_INPUT_DETONATE_EXPLOSIVES as usize;

/// Settle the detonation after the weapon's update: a started detonation is credited to the
/// pending request, or to the game's own input without one; a request that has waited too long is
/// dropped.
pub(super) fn settle_detonation(state: &mut State, started: bool, charges: i32, dt: f32) {
    let pending = state.detonation.take();
    let event = if started {
        Some(Detonation {
            source: pending.map_or(DetonationSource::GameInput, |p| p.source),
            started: true,
            charges,
        })
    } else if let Some(mut pending) = pending {
        pending.remaining_s -= if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        if pending.remaining_s > 0.0 {
            state.detonation = Some(pending);
            None
        } else {
            Some(Detonation {
                source: pending.source,
                started: false,
                charges,
            })
        }
    } else {
        None
    };
    state.status.detonation_pending = state.detonation.is_some();
    if let Some(event) = event {
        tracing::debug!(target: "controllers", ?event, "c4 detonation");
        if event.started {
            state.status.detonations += 1;
        }
        state.status.last_detonation = Some(event);
    }
}

/// The weapon's attachment update: a charge held by the throw rides the hand rather than the
/// character's right-hand bone.
#[detour(address = jc3gi::equipment::weapon::PlantedExplosiveWeapon::UpdateAttachmentTransforms_ADDRESS)]
fn update_attachment_transforms(
    weapon: *mut PlantedExplosiveWeapon,
    p2: f32,
    p3: f32,
    transform_type: u32,
) {
    UPDATE_ATTACHMENT_TRANSFORMS
        .get()
        .unwrap()
        .call(weapon, p2, p3, transform_type);
    // SAFETY: the weapon is live for its own update.
    let Some(user) = (unsafe { local_user(weapon) }) else {
        return;
    };
    // SAFETY: as above; the user is the live local player.
    unsafe { place_act_detonator(&mut *weapon, &*user) };
    let (stage, grips) = {
        let state = STATE.lock();
        (state.stage, state.grips)
    };
    let Some(hand) = stage.hand().filter(|_| stage.charge_in_hand()) else {
        in_hand::hold(Slot::Charge, None);
        return;
    };
    let Some(grip) = grips[hand.index()] else {
        in_hand::hold(Slot::Charge, None);
        return;
    };
    let local = hold_local(hand, C4.get());
    let matrix = held_matrix(grip, local);
    // SAFETY: the primed charge is live while the weak reference locks, on this thread.
    let charge = unsafe { primed_charge(&*weapon) };
    // The place below moves the charge's transform; its in-hand model is drawn at the hand's
    // render-time grip.
    in_hand::hold(
        Slot::Charge,
        charge.map(|charge| Held {
            explosive: charge as usize,
            hand,
            local,
        }),
    );
    if let Some(charge) = charge {
        unsafe { place(charge, &matrix) };
    }
}

/// The hand the game's detonate act draws the C4 weapon's detonator in, while the act plays: the
/// late weapon render corrects the model with that hand's render-time pose, as for a gun in it.
pub(crate) fn act_detonator_hand(weapon: usize) -> Option<Hand> {
    ACT_DETONATOR
        .lock()
        .filter(|(shown, _)| *shown == weapon)
        .map(|(_, hand)| hand)
}

/// The weapon whose detonator the act shows, and the hand it is placed in.
static ACT_DETONATOR: Mutex<Option<(usize, Hand)>> = Mutex::new(None);

/// Place the detonator the game shows during its detonate act in the hand whose press asked for
/// the detonation. The game shows the weapon's own model for as long as the act plays and puts it
/// at the act's attach bone, taken raw, which on the hand the mod poses draws upside down and
/// out of the fist. The model is held at the hand's grip as the owned
/// detonator is ([`C4Tuning::detonator_hold`]), its previous transform set too on the act's first
/// update so it does not sweep in from the bone.
///
/// # Safety
///
/// `weapon` is the local player's live C4 weapon and `user` its user, inside the weapon's
/// attachment update.
unsafe fn place_act_detonator(weapon: &mut PlantedExplosiveWeapon, user: &Character) {
    let detonating = unsafe { user.IsDetonatingExplosives() };
    let address = std::ptr::from_mut(weapon) as usize;
    let mut state = STATE.lock();
    let Some((hand, placed)) = state.act.filter(|_| detonating) else {
        if !detonating && state.detonation.is_none() {
            state.act = None;
        }
        *ACT_DETONATOR.lock() = None;
        return;
    };
    let Some(grip) = state.grips[hand.index()] else {
        *ACT_DETONATOR.lock() = None;
        return;
    };
    let base = std::ptr::from_mut(weapon).cast::<WeaponBase>();
    // SAFETY: the C4 weapon's first gun is its trigger model, live with the weapon.
    let Some(gun) = (unsafe { native::gun_ptr(&*base, 0) }) else {
        return;
    };
    let matrix = Matrix4::from(in_hand::held_matrix(
        grip,
        C4.get().detonator_hold.in_hand(hand),
    ));
    // SAFETY: as above, on the weapon's own update.
    unsafe {
        let gun = &mut *gun.as_ptr();
        gun.m_WorldMatrixT1 = matrix;
        if !placed {
            gun.m_WorldMatrixT0 = matrix;
        }
    }
    if !placed {
        state.act = Some((hand, true));
        tracing::info!(target: "controllers", hand = hand.label(), "c4: the detonate act's detonator is placed in the hand");
    }
    *ACT_DETONATOR.lock() = Some((address, hand));
}

/// The weapon's user, when the weapon is the local player's.
///
/// # Safety
///
/// `weapon` must be null or a live C4 weapon.
unsafe fn local_user(weapon: *mut PlantedExplosiveWeapon) -> Option<*mut Character> {
    let base = unsafe { weapon.cast::<WeaponBase>().as_ref() }?;
    if !base.m_IsUserLocalPlayer {
        return None;
    }
    let user = base.m_User[0].cast::<Character>();
    (!user.is_null()).then_some(user)
}

/// What the serial update reads of the weapon before acting.
struct WeaponReading {
    view: WeaponView,
    live: i32,
    max: i32,
    may_plant: bool,
    may_detonate: bool,
}

/// Read the weapon and its user's permissions.
///
/// # Safety
///
/// The weapon and its user must be live, on the thread that updates the weapon.
unsafe fn read_weapon(weapon: &mut PlantedExplosiveWeapon, user: &Character) -> WeaponReading {
    let primed = unsafe { primed_charge(weapon) };
    let physics_ready = primed
        .and_then(|c| unsafe { c.cast::<Explosive>().as_ref() })
        .is_some_and(|e| !e.m_PfxInstance.is_null());
    let live = unsafe { weapon.NumActiveExplosives() };
    let max = unsafe { weapon.MaxActiveExplosives() };
    let may_plant = unsafe { user.m_Inventory.GetAnimationAllowsPlantingExplosives() };
    let may_detonate = unsafe { user.m_Inventory.GetAnimationAllowsTriggeringExplosives() };
    // The planting permission keeps the game's planting animation out of falls, landings,
    // ragdolls, and the like; a charge the hand takes and throws plays none, so only the live
    // charges' cap refuses it. Refusing a thrown charge for the permission would make it vanish
    // from the open hand.
    let refusal = (live >= max).then_some(Refusal::NoRoom);
    WeaponReading {
        view: WeaponView {
            primed: primed.is_some(),
            physics_ready,
            planting: weapon.m_IsInPlantingMode,
            refusal,
        },
        live,
        max,
        may_plant,
        may_detonate,
    }
}

/// Carry out `action` on the weapon, with the held charge at `grip` when the hand is known, and
/// return whether the weapon holds a primed charge afterwards.
///
/// # Safety
///
/// The weapon and its user must be live, on the thread that updates the weapon.
unsafe fn act(
    weapon: &mut PlantedExplosiveWeapon,
    user: &mut Character,
    action: WeaponAction,
    grip: Option<Matrix4>,
    pressed: bool,
) -> bool {
    match action {
        WeaponAction::None => {}
        WeaponAction::Prime => {
            if let Some(data) = unsafe { first_weapon_data(weapon) } {
                // Priming puts the weapon in its wielding state; everything else keeps reading it
                // in the state it was in.
                let base = unsafe { &mut *std::ptr::from_mut(weapon).cast::<WeaponBase>() };
                let state = base.m_State;
                unsafe { weapon.PrimeExplosive(data) };
                let base = unsafe { &mut *std::ptr::from_mut(weapon).cast::<WeaponBase>() };
                if state != WeaponState::E_WS_WIELDING {
                    base.m_State = state;
                }
                if let (Some(charge), Some(grip)) = (unsafe { primed_charge(weapon) }, grip) {
                    unsafe { place(charge, &grip) };
                }
            }
        }
        WeaponAction::Throw(release) => unsafe { throw(weapon, user, release, grip, pressed) },
        WeaponAction::Cancel => unsafe { weapon.DespawnPrimedExplosive() },
    }
    unsafe { primed_charge(weapon) }.is_some()
}

/// Make the primed charge live and drop it from the hand at `grip` (or where it is) with the
/// release's motion. A thrown release already carries the player's movement; a press's push is
/// relative to the character, so it takes the character's velocity as well.
///
/// # Safety
///
/// As [`act`], with a primed charge whose physics body exists.
unsafe fn throw(
    weapon: &mut PlantedExplosiveWeapon,
    user: &mut Character,
    release: Release,
    grip: Option<Matrix4>,
    pressed: bool,
) {
    let Some(data) = (unsafe { first_weapon_data(weapon) }) else {
        return;
    };
    let Some(charge) = (unsafe { primed_charge(weapon) }) else {
        return;
    };
    // A thrown charge is drawn where it flies from at once, not at the hand.
    in_hand::hold(Slot::Charge, None);
    // Under the parachute the weapon drops the charge itself, from the right-hand bone.
    let parachute = unsafe { user.IsUsingParachute() };
    let carried = Vec3::from_array(user.m_MeasuredWorldVelocity.data);
    unsafe { weapon.Fire_Projectile(data) };
    // The weapon made this charge live only if it moved it to the last placed one.
    let placed = unsafe { weak_target(&weapon.m_LastPlantedExplosive) }.is_some_and(|object| {
        object.cast::<u8>().wrapping_sub(GAME_OBJECT_OFFSET) == charge.cast::<u8>()
    });
    if !placed {
        return;
    }
    // SAFETY: the charge is live: the weapon's last placed charge, on this thread.
    let explosive = unsafe { &mut *charge.cast::<Explosive>() };
    if let Some(grip) = grip {
        explosive.m_WorldMatrixT1 = grip;
        unsafe { explosive.SetPhysicsTransform(&grip) };
    }
    let charge = unsafe { &mut *charge };
    if !parachute {
        unsafe { charge.DropExplosive() };
    }
    let velocity = release.velocity
        + if pressed && carried.is_finite() {
            carried
        } else {
            Vec3::ZERO
        };
    // The dropped charge's body is in the simulation, so it is set as a let-go gun's is; the
    // engine's own setter, which sets only the linear part, is the fallback.
    let explosive = unsafe { &*std::ptr::from_mut(charge).cast::<Explosive>() };
    let set = unsafe { body_of(explosive) }.is_some_and(|(body, owner)| {
        unsafe { physics::set_body_velocities(body, owner, velocity, release.angular) }
            .inspect_err(|error| {
                tracing::debug!(target: "controllers", %error, "c4: the charge's body refused the release motion");
            })
            .is_ok()
    });
    if !set {
        let velocity = Vector3 {
            data: velocity.to_array(),
        };
        unsafe { charge.SetVelocity(&velocity) };
    }
    if !parachute {
        let explosive = unsafe { &mut *std::ptr::from_mut(charge).cast::<Explosive>() };
        unsafe { explosive.PlayTrailEffect() };
    }
}

/// `matrix` with its translation replaced by `position`.
fn with_translation(matrix: Matrix4, position: Vec3) -> Matrix4 {
    let mut m = Mat4::from(matrix);
    m.w_axis = position.extend(1.0);
    Matrix4::from(m)
}

/// Put a held charge's in-hand model and its transform at `matrix`.
///
/// # Safety
///
/// `charge` must be live, on the thread that updates its weapon.
unsafe fn place(charge: *mut PlantedExplosive, matrix: &Matrix4) {
    unsafe {
        (*charge).SetInactiveModelMatrix(matrix);
        (*charge.cast::<Explosive>()).m_WorldMatrixT1 = *matrix;
    }
}

/// The offset of a charge's `CGameObject` subobject, which the weapon's weak references point at.
const GAME_OBJECT_OFFSET: usize = Explosive::GAME_OBJECT_BASE_OFFSET as usize;

/// The weapon's primed charge, while its weak reference is live.
///
/// # Safety
///
/// `weapon` must be a live C4 weapon, on the thread that updates it.
pub(super) unsafe fn primed_charge(
    weapon: &PlantedExplosiveWeapon,
) -> Option<*mut PlantedExplosive> {
    let object = unsafe { weak_target(&weapon.m_PrimedExplosive) }?;
    Some(
        object
            .cast::<u8>()
            .wrapping_sub(GAME_OBJECT_OFFSET)
            .cast::<PlantedExplosive>(),
    )
}

/// The C4 weapon in `owner`'s planted-explosive slot, when the slot holds one.
///
/// # Safety
///
/// `owner` must be the live local player character, on the game thread.
pub(super) unsafe fn slot_c4(owner: &mut Character) -> Option<&mut PlantedExplosiveWeapon> {
    let mut weapon = slots::weapon(&owner.m_Inventory, WeaponSlot::E_SLOT_PLANTED_EXPLOSIVE)?;
    let weapon = unsafe { weapon.as_mut() };
    if !unsafe { (*object_of(weapon)).IsType(PlantedExplosiveWeapon::TYPE_ID()) } {
        return None;
    }
    Some(unsafe { &mut *std::ptr::from_mut(weapon).cast::<PlantedExplosiveWeapon>() })
}

/// The weapon's first (and only) gun entry.
///
/// # Safety
///
/// `weapon` must be a live C4 weapon.
unsafe fn first_weapon_data(weapon: &mut PlantedExplosiveWeapon) -> Option<*mut WeaponData> {
    let base = unsafe { &*std::ptr::from_mut(weapon).cast::<WeaponBase>() };
    unsafe { native::gun_ptr(base, 0) }.map(NonNull::as_ptr)
}
