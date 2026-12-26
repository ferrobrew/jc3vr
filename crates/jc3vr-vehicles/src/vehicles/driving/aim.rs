//! The driver's vehicle weapons aimed by the dominant hand under the controller scheme.
//!
//! The player's post-camera update hands the vehicle the aim control's weapon point through
//! [`Vehicle::SetAimTargetPosition`] only while the player drives, and every built-in weapon of the
//! vehicle aims from the stored point ([`Vehicle::m_AimingTargetPosition`]); turrets turn toward it
//! at their own limited rate, so a hand-aimed turret trails the hand as it trails the gaze. The
//! detour substitutes the dominant hand's aim point, cast by the aim update earlier in the same
//! tick ([`jc3vr_body::controllers::aim`]), for the local player's vehicle. With no hand aim, the
//! gaze point goes through unchanged. A driver who sits in the turret he aims, as a tank's does, turns
//! with it, so there the point is where [`gunner`] sends the gun.

use detours_macro::detour;
use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::Character,
    equipment::weapon::WeaponBase,
    types::math::Vector3,
    vehicle::vehicle::{Seat, Vehicle},
};
use jc3vr_body::controllers::{body_frame, scheme};
use jc3vr_core::{
    game_ptr::GamePtr,
    published::{Counter, Stamp},
};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

use crate::vehicles::{
    driving::gunner::{Aim, Gunner},
    state::STATE,
    tuning::VEHICLES,
    turret,
};

pub(crate) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&SET_AIM_TARGET_POSITION_BINDER)
}

/// The vehicle the local player drives, when `weapon` is built into it and the hand aims it. A hand
/// that steers or works a lever does not, and the turret stays where it is. A mech's gun turns the
/// mech's whole upper body with it, so its turning stays with the look stick.
///
/// # Safety
///
/// The game thread, outside the parallel phases.
pub(crate) unsafe fn hand_aimed_vehicle(weapon: GamePtr<WeaponBase>) -> Option<GamePtr<Vehicle>> {
    if holds_control() {
        return None;
    }
    hand_point()?;
    // SAFETY: forwarded from the caller; a character's vehicle is live while it rides it.
    let vehicle = unsafe {
        Character::GetLocalPlayerCharacter()
            .as_ref()
            .and_then(|character| character.GetVehiclePtr().as_ref())
    }?;
    // SAFETY: the list is the live vehicle's, which changes only on this thread.
    let built_in = unsafe { vehicle.m_BuiltInWeapons.as_slice() }
        .iter()
        .any(|built_in| GamePtr::new(built_in.px) == Some(weapon));
    // SAFETY: a live vehicle.
    let aimed =
        built_in && vehicle.m_LocalPlayerSeat == Seat::EDriverSeat && !unsafe { vehicle.IsMech() };
    aimed.then_some(GamePtr::from_ref(vehicle))
}

/// How many vehicle aim points the hand replaced, for the debug UI.
pub fn substitutions() -> u64 {
    SUBSTITUTIONS.get()
}

#[detour(address = jc3gi::vehicle::vehicle::Vehicle::SetAimTargetPosition_ADDRESS)]
fn set_aim_target_position(vehicle: *mut Vehicle, position: *const Vector3) {
    let original = |position: *const Vector3| {
        SET_AIM_TARGET_POSITION
            .get()
            .unwrap()
            .call(vehicle, position)
    };
    // The local player's seat is recorded on the vehicle itself, so this also rules out every
    // vehicle an AI drives.
    // SAFETY: the game passes its live vehicle.
    let driven = unsafe { vehicle.as_ref() }.filter(|v| v.m_LocalPlayerSeat == Seat::EDriverSeat);
    match driven.zip(hand_point()) {
        Some((vehicle, point)) => {
            SUBSTITUTIONS.bump();
            // SAFETY: the vehicle is live, on the game thread, outside the parallel phases.
            let point = unsafe { gunners_point(vehicle, point) }.unwrap_or(point);
            let point = Vector3 {
                data: point.to_array(),
            };
            original(&point);
        }
        None => original(position),
    }
}

/// The dominant hand's aim point from the last aim update, while the hand aims.
fn hand_point() -> Option<Vec3> {
    let enabled = scheme::enabled();
    let dominant = scheme::acting_hand();
    if !(enabled && scheme::is_controllers()) {
        return None;
    }
    let aim = body_frame::aim();
    if aim.idle.is_some() {
        return None;
    }
    aim.hands[dominant.index()].map(|h| h.target)
}

/// Where the gun is to point for a driver who sits in the turret he aims and whose hand aims at
/// `point`; `None` for any other driver, whose gun goes straight to it.
///
/// # Safety
///
/// `vehicle` must be the live vehicle the local player drives, on the game thread, outside the parallel
/// phases.
unsafe fn gunners_point(vehicle: &Vehicle, point: Vec3) -> Option<Vec3> {
    let tuning = &VEHICLES.get().gunner;
    // SAFETY: forwarded from the caller.
    let (gun, turret_yaw, rider, mech) = unsafe {
        (
            turret::gun(vehicle)?,
            turret::yaw(vehicle, 1.0),
            Character::GetLocalPlayerCharacter().as_ref()?,
            vehicle.IsMech(),
        )
    };
    if mech {
        return None;
    }
    let address = std::ptr::from_ref(vehicle) as usize;
    let mut held = GUNNER.lock();
    // Until the turret has been aside, he may sit in it. The gunner's aim suits a driver in the hull as
    // well, so far.
    let within = tuning.rides_within_deg.to_radians();
    let rides = turret::rides(vehicle, rider, turret_yaw, within)
        .or(held
            .filter(|held| held.vehicle == address)
            .map(|held| held.rides))
        .unwrap_or(true);
    let last = held.filter(|held| held.vehicle == address && held.rides);
    let hull = Mat4::from(vehicle.m_WorldMatrixT1);
    let into_hull = hull.inverse();
    let mount = Mat4::from(gun.m_WorldMatrixT1).w_axis.truncate();
    let (gunner, sent) = Gunner::step(
        last.map(|last| last.gunner),
        Aim {
            vehicle: address,
            mount: into_hull.transform_point3(mount),
            turret_yaw,
            point: (!holds_control()).then(|| into_hull.transform_point3(point)),
            dt: last
                .map(|last| last.at.elapsed().as_secs_f32())
                .filter(|dt| *dt <= tuning.longest_tick_s),
        },
        tuning,
    );
    *held = Some(Seated {
        vehicle: address,
        rides,
        gunner,
        at: Stamp::now(),
    });
    rides
        .then(|| hull.transform_point3(sent))
        .filter(|sent| sent.is_finite())
}

/// Whether the hand that aims holds one of the driver's controls.
fn holds_control() -> bool {
    STATE.lock().controls.holds[scheme::acting_hand().index()].is_some()
}

/// The driver whose hand aims a turret, as the last tick left him.
#[derive(Copy, Clone)]
struct Seated {
    /// The vehicle's address, which only tells it from another.
    vehicle: usize,
    /// Whether he sits in the turret.
    rides: bool,
    gunner: Gunner,
    at: Stamp,
}

static GUNNER: Mutex<Option<Seated>> = Mutex::new(None);

static SUBSTITUTIONS: Counter = Counter::new();
