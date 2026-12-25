//! The cabins a driver cannot see out of: a camera on the hull shows the road on a screen inside.
//!
//! A tank or an armoured carrier has no windows, and the player's eyes are inside its mesh. The cabin
//! table ([`table`]) says where each one's screen is and where its camera sits. The bindings' game stage
//! finds on every tick whether the seat is in such a cabin ([`tick`]). For each frame, [`request`] asks for the camera's
//! picture as an [extra view](jc3vr_view::views) and hands the screen to its pass
//! ([`cabin_screen`]).
//!
//! While the eyes are inside the walls, the engine picks its world for the camera, and the eyes draw only
//! what reaches into the cabin: the world outside is drawn once, for the screen, instead of twice more
//! behind steel. An eye that leans out through the wall sees the world again.
//!
//! Where a frame draws the vehicle comes from the vehicle's own render update ([`note_render`]), which
//! the camera and the screen both ride. A cabin in a turret turns with it, as the driver's seat does
//! ([`crate::vehicles::turret`]).

pub mod table;

use std::sync::atomic::{AtomicUsize, Ordering};

use glam::{Mat4, Vec2, Vec3};
use jc3gi::{types::math::Matrix4, vehicle::vehicle::Vehicle};
use jc3vr_body::controllers::mode::Mode;
use jc3vr_core::game_tick::GameTick;
use jc3vr_view::{
    controllers::cabin_screen,
    hooks::camera::{config::CAMERA_CONFIG, eye_point},
    views::{
        Enclosure, Exclude, Pose, ViewClient, ViewExposure, ViewQuality, ViewRequest, WorldPick,
    },
};
use parking_lot::Mutex;

use crate::vehicles::{
    cabin::table::{CABINS, CabinEntry, PictureTuning},
    config::VEHICLES_CONFIG,
    entry::VehicleEntry,
    parts::named_parts,
    turret,
};

/// The screens' picture. Registered once at startup.
pub const CLIENT: ViewClient = ViewClient {
    id: cabin_screen::VIEW,
    name: "cabin screen",
    request,
    refine,
};

/// What the last input tick found, for the debug UI.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CabinStatus {
    /// The seat is not in a cabin of the table.
    None,
    /// The eyes are inside the cabin's walls, and draw only what is in there.
    Inside,
    /// The seat is in a cabin whose eyes draw the world: they lean out of it, or the setting is off.
    SeesOut,
}

pub fn status() -> CabinStatus {
    match PLAN.lock().as_ref() {
        None => CabinStatus::None,
        Some(plan) if plan.enclosed => CabinStatus::Inside,
        Some(_) => CabinStatus::SeesOut,
    }
}

/// Find whether the vehicle the player sits in has a cabin of the table, and whether the eyes are inside
/// it. Game thread, on every input tick, whether or not there are hands: a player whose controllers sleep
/// still sees the road.
pub fn tick(game: &GameTick<'_>, mode: Mode) {
    let config = VEHICLES_CONFIG.lock().cabin;
    // A menu or the debug panel leaves the player in the seat, and the head still moves.
    let seated = matches!(mode, Mode::Vehicle(_) | Mode::Ui);
    // The eyes are only in the cabin while the camera is at them.
    let hide_outside = config.hide_outside && CAMERA_CONFIG.query(|camera| camera.enabled);
    let entry = (seated && config.camera_screens)
        .then(|| VehicleEntry::read(game))
        .flatten();
    set(entry.and_then(|entry| plan(entry.vehicle(), eye_point(), hide_outside)));
}

/// Forget the cabin.
pub fn stand_down() {
    set(None);
}

fn plan(vehicle: &Vehicle, eyes: Vec3, hide_outside: bool) -> Option<Plan> {
    let cabin = find(vehicle)?;
    // SAFETY: a live vehicle, on the game thread outside the world update.
    let world = unsafe { place(vehicle, cabin.turret_axis, vehicle.m_WorldMatrixT1, 1.0) };
    let picture = CABINS.get().picture;
    let was_inside = PLAN.lock().as_ref().is_some_and(|plan| plan.enclosed);
    // Eyes that got out come back in only through the wall itself, so they do not flicker at the margin.
    let margin = if was_inside { picture.lean_out_m } else { 0.0 };
    let placed = world.is_finite() && world.determinant().abs() > f32::EPSILON;
    let eyes = placed.then(|| world.inverse().transform_point3(eyes))?;
    let inside = cabin.holds(eyes, margin);
    Some(Plan {
        vehicle: std::ptr::from_ref(vehicle) as usize,
        world,
        // A room of the mod's own cannot be seen with the hull still around the eyes.
        enclosed: inside && (hide_outside || cabin.room),
        eyes,
        cabin,
        picture,
    })
}

/// Note that the frame being prepared draws `vehicle` at `world`, `share` of the way through the last
/// tick. Costs one load for a vehicle whose cabin the player is not in.
///
/// # Safety
///
/// `vehicle` must be null or live, in its own render update; any thread.
#[inline]
pub(crate) unsafe fn note_render(vehicle: *const Vehicle, world: Matrix4, share: f32) {
    let address = vehicle as usize;
    if address == 0 || VEHICLE.load(Ordering::Acquire) != address {
        return;
    }
    let axis = PLAN
        .lock()
        .as_ref()
        .filter(|plan| plan.vehicle == address)
        .and_then(|plan| plan.cabin.turret_axis);
    // SAFETY: forwarded from the caller; the weapons change only on the game thread's ticks.
    let placed = unsafe { place(&*vehicle, axis, world, share) };
    cabin_screen::set_vehicle(address, placed);
}

/// Where a cabin is for its vehicle at `world`: with the vehicle, and with its turret when it turns
/// about `axis`, `share` of the way through the last tick.
///
/// # Safety
///
/// `vehicle` must be live, while nothing changes its weapons.
unsafe fn place(vehicle: &Vehicle, axis: Option<Vec2>, world: Matrix4, share: f32) -> Mat4 {
    let world = Mat4::from(world);
    axis.map_or(world, |axis| {
        // SAFETY: forwarded from the caller.
        world * turret::about(axis, unsafe { turret::yaw(vehicle, share) })
    })
}

/// The cabin the player sits in.
#[derive(Clone, Debug)]
struct Plan {
    /// The vehicle's address, which only tells it from another.
    vehicle: usize,
    /// Where the input tick found the cabin, until the vehicle's first render update.
    world: Mat4,
    enclosed: bool,
    /// The eyes in the cabin's own space, which is what a screen is placed by.
    eyes: Vec3,
    cabin: CabinEntry,
    picture: PictureTuning,
}

static PLAN: Mutex<Option<Plan>> = Mutex::new(None);
/// The plan's vehicle, or zero.
static VEHICLE: AtomicUsize = AtomicUsize::new(0);

fn set(plan: Option<Plan>) {
    let mut held = PLAN.lock();
    let part = |plan: &Option<Plan>| plan.as_ref().map(|plan| plan.cabin.part.clone());
    let enclosed = |plan: &Option<Plan>| plan.as_ref().is_some_and(|plan| plan.enclosed);
    if part(&held) != part(&plan) || enclosed(&held) != enclosed(&plan) {
        tracing::info!(
            target: "controllers",
            cabin = plan.as_ref().map(|plan| plan.cabin.part.as_str()),
            enclosed = enclosed(&plan),
            eyes = ?plan.as_ref().map(|plan| plan.eyes),
            "vehicles: the cabin's camera screen"
        );
    }
    VEHICLE.store(
        plan.as_ref().map_or(0, |plan| plan.vehicle),
        Ordering::Release,
    );
    *held = plan;
}

/// The table's cabin among `vehicle`'s parts.
fn find(vehicle: &Vehicle) -> Option<CabinEntry> {
    // SAFETY: the caller's vehicle is live on the game thread outside the world update, and so is its
    // physics body.
    let parts = unsafe { named_parts(vehicle.m_PfxVehicle.as_ref()?) };
    let table = CABINS.get();
    parts
        .filter_map(|part| table.cabin.iter().find(|cabin| cabin.part == part.name))
        .next()
        .cloned()
}

fn request() -> Option<ViewRequest> {
    let plan = PLAN.lock();
    let screen = plan.as_ref().map(|plan| {
        // From outside it, the eyes see the vehicle's own hull again.
        let room = plan.cabin.room().filter(|_| plan.enclosed);
        let screen = plan.cabin.screen.placed(plan.picture.brightness, room);
        (plan.vehicle, screen)
    });
    cabin_screen::set_screen(screen);
    plan.as_ref().map(of_plan)
}

fn of_plan(plan: &Plan) -> ViewRequest {
    let Plan { cabin, picture, .. } = plan;
    let vehicle = cabin_screen::vehicle(plan.vehicle).unwrap_or(plan.world);
    let size = cabin.camera.size(&cabin.screen);
    ViewRequest {
        pose: carried(vehicle, cabin.camera.pose()),
        fov_y: cabin.camera.fov_y(size),
        size,
        near: None,
        exclude: Exclude {
            player: true,
            model: None,
        },
        zoom: 1.0,
        margin: 0.0,
        rate: 1,
        priority: PRIORITY,
        quality: ViewQuality::FULL,
        exposure: ViewExposure::Own,
        world: plan.enclosed.then(|| WorldPick {
            behind_m: picture.world_behind_m,
            enclosure: Some(Enclosure {
                pose: carried(vehicle, Pose::IDENTITY),
                min: cabin.inside_min,
                max: cabin.inside_max,
                own_walls: cabin.room,
            }),
        }),
    }
}

/// The request with its camera where the frame being drawn has the vehicle.
fn refine(request: ViewRequest) -> Option<ViewRequest> {
    let plan = PLAN.lock();
    let plan = plan.as_ref()?;
    let vehicle = cabin_screen::vehicle(plan.vehicle)?;
    Some(ViewRequest {
        pose: carried(vehicle, plan.cabin.camera.pose()),
        ..request
    })
}

/// `pose`, given in the space `vehicle` places, in the world.
fn carried(vehicle: Mat4, pose: Pose) -> Pose {
    let (_, orientation, _) = vehicle.to_scale_rotation_translation();
    Pose {
        position: vehicle.transform_point3(pose.position),
        orientation: (orientation * pose.orientation).normalize(),
    }
}

/// Below the scope's, which is in the player's hands.
const PRIORITY: i32 = 5;

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    fn plan(enclosed: bool) -> Plan {
        let table = CABINS.get();
        Plan {
            vehicle: 0x40,
            world: Mat4::from_rotation_translation(
                Quat::from_rotation_y(1.0),
                Vec3::new(100.0, 20.0, -50.0),
            ),
            enclosed,
            eyes: Vec3::ZERO,
            cabin: table.cabin[0].clone(),
            picture: table.picture,
        }
    }

    /// The field the engine picks the world with holds the whole cabin, which the eyes draw from it.
    #[test]
    fn the_picked_world_holds_every_cabin() {
        for cabin in &CABINS.get().cabin {
            let plan = Plan {
                cabin: cabin.clone(),
                ..plan(true)
            };
            let view = of_plan(&plan);
            let world = view.world.unwrap();
            let box_ = world.enclosure.unwrap();
            let up = (view.fov_y * 0.5).tan();
            let across = up * view.size[0] as f32 / view.size[1] as f32;
            let apex = view.pose.position + view.pose.orientation * Vec3::Z * world.behind_m;
            for corner in 0..8 {
                let pick = |bit: usize, low: f32, high: f32| {
                    if corner >> bit & 1 == 0 { low } else { high }
                };
                let local = Vec3::new(
                    pick(0, box_.min.x, box_.max.x),
                    pick(1, box_.min.y, box_.max.y),
                    pick(2, box_.min.z, box_.max.z),
                );
                let point = box_.pose.position + box_.pose.orientation * local;
                let seen = view.pose.orientation.inverse() * (point - apex);
                assert!(
                    seen.z < 0.0
                        && seen.x.abs() <= -seen.z * across
                        && seen.y.abs() <= -seen.z * up,
                    "{}: {local} is outside the picked field at {seen}",
                    cabin.part
                );
            }
        }
    }

    #[test]
    fn only_eyes_inside_the_walls_give_the_world_away() {
        assert!(of_plan(&plan(true)).world.is_some());
        let out = of_plan(&plan(false));
        assert!(out.world.is_none());
        assert!(out.exclude.player);
    }

    #[test]
    fn the_camera_rides_the_vehicle() {
        let plan = plan(true);
        let view = of_plan(&plan);
        let camera = plan.cabin.camera;
        assert!(
            view.pose
                .position
                .distance(plan.world.transform_point3(camera.position))
                < 1e-3
        );
        let ahead = view.pose.orientation * Vec3::NEG_Z;
        let vehicle_ahead = plan.world.transform_vector3(Vec3::NEG_Z);
        let angle = ahead.angle_between(vehicle_ahead).to_degrees();
        assert!((angle - camera.pitch_deg.abs()).abs() < 1e-2);
    }
}
