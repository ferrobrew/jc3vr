//! The vehicle behind a physics game object or a body: the vehicle a ray hit on a vehicle or one of
//! its loosened parts belongs to, the vehicle that owns a body, the vehicle's native rigid body, and
//! its world transform.
//!
//! Every function here runs on the game thread outside the physics step.

use glam::Mat4;
use jc3gi::{
    physics::{PfxRigidBody, PhysicsGameObject},
    vehicle::{parts::VehiclePartGameObject, vehicle::Vehicle},
};
use jc3vr_core::game_ptr::GamePtr;

use crate::controllers::physics::bodies::owner_of;

/// The vehicle a ray hit on `object` belongs to: the vehicle itself, or the vehicle a loosened
/// part such as an open door came from.
///
/// It takes the physics game object. A reference names the `CGameObject` subobject instead, which
/// is converted first ([`GamePtr::owning_physics_object`]):
///
/// ```no_run
/// # use jc3gi::{game::GameObject, vehicle::vehicle::Vehicle};
/// # use jc3vr_body::controllers::physics::vehicles::vehicle_of;
/// # use jc3vr_core::game_ptr::GamePtr;
/// unsafe fn of_holder(holder: GamePtr<GameObject>) -> Option<GamePtr<Vehicle>> {
///     unsafe { vehicle_of(holder.owning_physics_object()?) }
/// }
/// ```
///
/// ```compile_fail,E0308
/// # use jc3gi::{game::GameObject, vehicle::vehicle::Vehicle};
/// # use jc3vr_body::controllers::physics::vehicles::vehicle_of;
/// # use jc3vr_core::game_ptr::GamePtr;
/// unsafe fn of_holder(holder: GamePtr<GameObject>) -> Option<GamePtr<Vehicle>> {
///     unsafe { vehicle_of(holder) }
/// }
/// ```
///
/// # Safety
///
/// `object` must be a live physics game object, from a cast this tick.
#[inline]
pub unsafe fn vehicle_of(object: GamePtr<PhysicsGameObject>) -> Option<GamePtr<Vehicle>> {
    if let Some(vehicle) = unsafe { object.downcast::<Vehicle>() } {
        return Some(vehicle);
    }
    let part = unsafe { object.downcast::<VehiclePartGameObject>() }?;
    GamePtr::new(unsafe { (*part.as_ptr()).GetVehicle() })
}

/// Whether the physics game object `object` is a loosened vehicle part.
///
/// # Safety
///
/// `object` must be a live physics game object.
#[inline]
pub unsafe fn is_vehicle_part(object: GamePtr<PhysicsGameObject>) -> bool {
    unsafe { object.is_type(VehiclePartGameObject::TYPE_ID()) }
}

/// The vehicle that owns the body `body`, if a vehicle does.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub unsafe fn vehicle_owning(body: u32) -> Option<GamePtr<Vehicle>> {
    unsafe { owner_of(body)?.downcast() }
}

/// The vehicle's world transform at the end of the current simulation step.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
#[inline]
pub unsafe fn vehicle_frame(vehicle: GamePtr<Vehicle>) -> Mat4 {
    let vehicle = unsafe { &*vehicle.as_ptr() };
    Mat4::from(vehicle.m_WorldMatrixT1)
}

/// Whether `vehicle` still owns its body `vehicle_body`, which proves it is alive.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub unsafe fn owns_body(vehicle: GamePtr<Vehicle>, vehicle_body: u32) -> bool {
    (unsafe { owner_of(vehicle_body) }) == Some(vehicle.physics_object())
}

/// The vehicle's native rigid body, verified against its current owner.
///
/// # Safety
///
/// The game thread, outside the physics step; `vehicle` must be a live vehicle.
#[inline]
pub unsafe fn vehicle_body(vehicle: GamePtr<Vehicle>) -> Option<u32> {
    let vehicle_ref = unsafe { &*vehicle.as_ptr() };
    let pfx = unsafe { vehicle_ref.m_PfxVehicle.cast::<PfxRigidBody>().as_ref() }?;
    let body = pfx.m_BodyId;
    unsafe { owns_body(vehicle, body) }.then_some(body)
}
