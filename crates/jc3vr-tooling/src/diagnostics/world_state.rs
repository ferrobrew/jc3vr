//! The controller state's world groups: where the cockpit and the camera sit in the world, the
//! grapple's line, the vehicle, and the frame's place in the engine's sequence. Each is read on the
//! game thread after the render update, beside the rest of the controller state.

use std::num::NonZeroUsize;

use glam::{Mat4, Quat, Vec3};
use jc3gi::{
    camera::camera_manager::CameraManager, character::character::Character,
    equipment::wire_end::WireEnd, graphics_engine::graphics_engine::get_render_frame_counters,
    vehicle::vehicle::Vehicle,
};
use jc3vr_body::controllers::{
    haptics,
    physics::{grapple_hook as hook, vehicles as body_vehicles, world::World},
};
use jc3vr_core::frame_timing;
use jc3vr_grapple::{controllers::snatch, grapple::physical::lock};
use jc3vr_input::frame::Hand;
use jc3vr_vehicles::vehicles;
use jc3vr_view::{
    headpose,
    hooks::camera::{eye_point, last_dtf},
    recorder::format::debug_label,
    vr::VR_CONFIG,
};
use tracking_format::{
    event::{
        CameraState, FrameState, GrappleState, Label, LockState, SlingState, VehicleState,
        ViewFollowState, ViewState, WireEndSample,
    },
    model::Pose,
};

/// The cockpit's placement in the world, from the rendered eye midpoint the hands compose from
/// ([`jc3vr_view::controllers::cockpit::CockpitTransform::current`]), and the active camera,
/// while the cockpit is placed.
pub(super) fn view_state() -> Option<ViewState> {
    let cockpit = headpose::xr::cockpit_pose()?;
    let head = headpose::query();
    let world_scale = VR_CONFIG.lock().world_scale;
    // SAFETY: the game thread after the render update, where the camera manager and its active
    // camera are stable for the read.
    let camera = unsafe { CameraManager::get() }
        .and_then(|manager| unsafe { manager.m_ActiveCamera.as_ref() })
        .map(|camera| CameraState {
            previous: pose_of(Mat4::from(camera.m_TransformT0)),
            current: pose_of(Mat4::from(camera.m_TransformT1)),
            fraction: last_dtf(),
            rendered: pose_of(Mat4::from(camera.m_TransformF)),
        });
    let (mode, offset_rad) = headpose::xr::follow_state();
    let (thrown, tipped) = headpose::xr::follow_flags();
    Some(ViewState {
        head_world: Pose {
            position: eye_point(),
            orientation: head.orientation,
        },
        head_cockpit: cockpit.position,
        view: headpose::xr::body_rotation(),
        world_scale,
        camera,
        rendered_camera: jc3vr_view::hud::panel::rendered_camera().map(|camera| camera.head),
        loading_view: jc3vr_view::hooks::camera::loading_view_active(),
        follow: Some(ViewFollowState {
            mode: Label::Borrowed(mode.label()),
            offset_rad,
            thrown,
            tipped,
        }),
    })
}

/// The local player's grapple, while its hook has a wire out.
pub(super) fn grapple_state(character: &Character) -> Option<GrappleState> {
    // SAFETY: the game thread after the render update; the hook and its wire are the local
    // player's, alive for the read.
    let hook = unsafe { hook::of(character) }?;
    let wire = unsafe { hook.m_ActiveWire.px.as_ref() }
        .or(unsafe { hook.m_AttachmentWire.px.as_ref() })?;
    let hook_end = hook::hook_end(wire);
    Some(GrappleState {
        hook_state: debug_label(&hook.m_State),
        wire_state: debug_label(&wire.m_WireState),
        max_length_m: wire.m_MaxLength,
        hook: wire_end(hook_end),
        device: wire_end(hook::device_end(wire)),
        target_object: std::num::NonZeroUsize::new(
            hook_end.m_TargetInfo.m_TargetGameObject.px as usize,
        )
        .map(|object| object.get() as u64),
        sling: snatch::status().swing.map(|swing| SlingState {
            length_m: swing.length_m,
            tension_n: swing.tension_n,
            max_tension_n: swing.max_tension_n,
            mass_kg: swing.mass_kg,
            braced: swing.braced,
            tethered: swing.tethered,
            anchor: swing.anchor,
            centre: swing.centre,
        }),
        lock: Some(lock::status())
            .filter(|lock| lock.locked)
            .map(|lock| LockState {
                braking: lock.braking,
                length_m: lock.length_m,
                stretch_m: lock.stretch_m,
                tension_n: lock.tension_n,
                max_tension_n: lock.max_tension_n,
                target_mass_kg: lock.target.and_then(|t| t.mass_kg),
                hook: lock.hook,
                rider: lock.rider,
            }),
    })
}

/// The vehicle the local player rides, while in one.
pub(super) fn vehicle_state(character: &Character) -> Option<VehicleState> {
    let status = vehicles::status();
    // SAFETY: the game thread after the render update; the local player's vehicle is alive while
    // he is attached to it.
    let vehicle: Option<&Vehicle> = unsafe { character.GetVehiclePtr().as_ref() };
    if vehicle.is_none() && status.seat.is_none() {
        return None;
    }
    let transform = vehicle.map(|v| pose_of(Mat4::from(v.m_WorldMatrixT1)));
    Some(VehicleState {
        class: status
            .seat
            .map_or(Label::Borrowed("unknown"), |seat| debug_label(&seat.class)),
        driver: status.seat.is_some_and(|seat| seat.driver),
        object: vehicle.map(|v| std::ptr::from_ref(v) as u64),
        transform,
        rendered: vehicle.map(|v| pose_of(Mat4::from(v.m_InterpolatedWorldMatrix))),
        step_m: vehicle.map(|v| {
            Mat4::from(v.m_WorldMatrixT1).w_axis.truncate()
                - Mat4::from(v.m_WorldMatrixT0).w_axis.truncate()
        }),
        steering: vehicle.map(|v| {
            Vec3::new(
                v.m_SteeringAcceleration,
                v.m_SteeringBrake,
                v.m_SteeringTurn,
            )
        }),
        handling: status.active,
        holds: status.holds.map(|hold| hold.map(|kind| debug_label(&kind))),
        mounted: status.mounted.is_some(),
        mounted_holds: status.mounted_holds,
        mounted_aim: status
            .mounted
            .is_some()
            .then(vehicles::mounted_aim_point)
            .flatten(),
        incapacitated: vehicle.is_some_and(|v| v.m_Incapacitated),
        linear_velocity_mps: vehicle.and_then(vehicle_velocity),
    })
}

/// The vehicle body's linear velocity, world metres per second.
fn vehicle_velocity(vehicle: &Vehicle) -> Option<Vec3> {
    let handle = NonZeroUsize::new(std::ptr::from_ref(vehicle) as usize)?;
    // SAFETY: the game thread after the render update; the vehicle is alive, and the body owner
    // check proves its physics body is still the vehicle's.
    let body = unsafe { body_vehicles::vehicle_body(handle) }?;
    let world = unsafe { World::get() }?;
    let slot = world.slot(body)?;
    let motion = world.motion(slot)?;
    let velocity = Vec3::from_array(motion.m_linearVelocity.data);
    velocity.is_finite().then_some(velocity)
}

/// The engine's render frame index, the last game frame's interval and ticks, and the haptics the
/// hands last played.
pub(super) fn frame_state() -> FrameState {
    // SAFETY: a static the engine owns, read on the game thread.
    let render_frame = unsafe { get_render_frame_counters() }.m_FrameIndex;
    let (interval, ticks) = frame_timing::last_frame();
    let played = haptics::status().last_output;
    FrameState {
        render_frame: Some(render_frame),
        mirror_frame: jc3vr_view::vr::latest_present().map(u64::from),
        interval_ms: interval.map(|d| d.as_secs_f32() * 1000.0),
        ticks,
        haptics: Hand::BOTH.map(|hand| played[hand.index()]),
    }
}

fn wire_end(end: &WireEnd) -> WireEndSample {
    WireEndSample {
        state: Label::Owned(format!("{:?}", end.m_WireEndState)),
        position: Vec3::from_array(end.m_WorldPositionT1.data),
        attached: !end.m_PointProxy.is_null(),
    }
}

/// A world transform as a position and an orientation, the orientation normalized and the identity
/// when the transform has none to give.
pub(super) fn pose_of(matrix: Mat4) -> Pose {
    let (_, rotation, translation) = matrix.to_scale_rotation_translation();
    Pose {
        position: translation,
        orientation: if rotation.is_finite() {
            rotation.normalize()
        } else {
            Quat::IDENTITY
        },
    }
}
