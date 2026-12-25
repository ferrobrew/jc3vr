//! `RenderBlockSpotLightCone::Draw`: the beams of street lamps, headlights, and searchlights, for each eye.
//!
//! The draw places the cone of a beam with the render context's camera, and hands the pixel shader the
//! same camera's place inside the cone and the depth along its axis, which it follows each ray through the
//! beam with. Whether the camera is inside the beam decides which side of the cone is drawn. Under the
//! collapse that is the centre camera, with one eye's projection. So the draw runs once per eye with the
//! eye's own camera in the context, on the eye's half of whatever target the beams go to, which is half
//! the scene's size unless the engine draws them at full.
//!
//! Left alone, both eyes show the beams from between them and through the one eye's lens, which puts them
//! beside their lamps where the lenses are off their middle or turned outward.

use detours_macro::detour;
use glam::Mat4;
use jc3gi::{
    graphics_engine::{
        graphics_engine::RenderContext,
        render_block::{RBIInfo, RenderBlockSpotLightCone},
    },
    types::math::{Matrix4, Vector3},
};
use jc3vr_view::stereo::{CollapseEye, collapse_eyes, config::SinglePassSwitch};
use re_utilities::hook_library::HookLibrary;

use crate::stereo::single_pass::{config_flags, draw_per_eye_half_of_target};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&SPOT_LIGHT_CONE_DRAW_BINDER)
}

#[detour(
    address = jc3gi::graphics_engine::render_block::RenderBlockSpotLightCone::Draw_ADDRESS
)]
fn spot_light_cone_draw(
    this: *const RenderBlockSpotLightCone,
    rc: *mut RenderContext,
    info: *const RBIInfo,
) {
    let draw = || SPOT_LIGHT_CONE_DRAW.get().unwrap().call(this, rc, info);
    let split = config_flags().has(SinglePassSwitch::LightBeamsPerEye)
        && collapse_eyes().is_some_and(|eyes| {
            draw_per_eye_half_of_target(|eye| {
                // SAFETY: `rc` is the live render context the block draws with, on this thread, and the
                // camera drops before the detour returns.
                let _camera = unsafe { EyeCamera::stage(rc, &eyes[eye]) };
                draw();
            })
        });
    if !split {
        draw();
    }
}

/// The parts of a render context's camera that a beam is drawn with, held at one eye's until this drops.
struct EyeCamera {
    rc: *mut RenderContext,
    view: Matrix4,
    view_projection: Matrix4,
    position: Vector3,
}

impl EyeCamera {
    /// # Safety
    ///
    /// `rc` is live and used by this thread alone until the guard drops.
    unsafe fn stage(rc: *mut RenderContext, eye: &CollapseEye) -> Self {
        let world = eye.world();
        let view = world.inverse();
        let view_projection = Mat4::from(eye.params.projection_reverse_z) * view;
        // SAFETY: per this function's contract.
        unsafe {
            Self {
                rc,
                view: (&raw mut (*rc).m_View).replace(view.into()),
                view_projection: (&raw mut (*rc).m_ViewProjectionF).replace(view_projection.into()),
                position: (&raw mut (*rc).m_RenderCameraPosition)
                    .replace(world.w_axis.truncate().into()),
            }
        }
    }
}

impl Drop for EyeCamera {
    fn drop(&mut self) {
        // SAFETY: per `stage`'s contract.
        unsafe {
            (*self.rc).m_View = self.view;
            (*self.rc).m_ViewProjectionF = self.view_projection;
            (*self.rc).m_RenderCameraPosition = self.position;
        }
    }
}
