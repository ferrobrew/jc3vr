//! Finer models in a zoomed extra view's field.
//!
//! The engine chooses each model's level of detail once a frame, for the eyes. A view that shows the
//! scene larger than life would show it coarse with those: at four times the size, a man a hundred
//! metres off is as large as one at twenty-five, and has the model of one at a hundred. Both choices come
//! from a distance, so inside such a view's field they are given the distance over the zoom
//! ([`detail_zoom`]). The eyes draw those few models finer too.
//!
//! [`Character::CalculateModelLod`] chooses for a character, whose level is part of its pose and so one
//! for every camera. [`ModelInstanceManager::ShowUpdate`] chooses for the static and the dynamic models,
//! on the workers that build the draw lists; a view that finds its own models chooses their levels itself
//! ([`crate::views::own`]), and only one that draws the eyes' lists needs theirs finer. The detour also
//! notes for such a view which models the eyes' lists are given.
//!
//! The draw-list build is also where a model gets an outline ([`outline`]), so the detour asks for one.
//!
//! [`outline`]: crate::hooks::graphics_engine::scene::outline

use detours_macro::detour;
use glam::Vec3;
use jc3gi::{
    camera::camera_manager::CameraManager,
    character::character::Character,
    graphics_engine::{
        model_instance::{ModelInstance, ModelInstanceManager},
        render_pass::RenderPass,
    },
    types::math::Vector3,
};
use jc3vr_view::views::{detail_zoom, detail_zoomed};
use re_utilities::hook_library::HookLibrary;

use crate::{hooks::graphics_engine::scene::outline, tuning::RENDER, views};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&SHOW_UPDATE_BINDER)
        .with_static_binder(&CALCULATE_MODEL_LOD_BINDER)
}

#[allow(clippy::too_many_arguments)]
#[detour(
    address = jc3gi::graphics_engine::model_instance::ModelInstanceManager::ShowUpdate_ADDRESS
)]
fn show_update(
    this: *mut ModelInstanceManager,
    instance: *mut ModelInstance,
    opaque_pass: *mut RenderPass,
    transparent_pass: *mut RenderPass,
    camera_position: *const Vector3,
    sq_distance: f32,
    use_velocity: bool,
    global_lod_factor: f32,
) -> bool {
    let sq_distance = if detail_zoomed()
        && !views::finds_own_models()
        // SAFETY: the engine passes a live instance, whose box it has just measured the distance from.
        && let Some(instance) = unsafe { instance.as_ref() }
    {
        let min = Vec3::from(instance.m_BoundingBox.min);
        let max = Vec3::from(instance.m_BoundingBox.max);
        let zoom = detail_zoom((min + max) * 0.5, (max - min).length() * 0.5);
        sq_distance / (zoom * zoom)
    } else {
        sq_distance
    };
    // SAFETY: the engine passes a live instance, which this worker alone prepares, and the guard drops
    // before the detour returns.
    let _outline = unsafe { outline::prepare(instance) };
    let shown = SHOW_UPDATE.get().unwrap().call(
        this,
        instance,
        opaque_pass,
        transparent_pass,
        camera_position,
        sq_distance,
        use_velocity,
        global_lod_factor,
    );
    if shown {
        // SAFETY: the engine passes a live instance; only the address of its info is taken.
        views::own::note_seen(unsafe { &raw const (*instance).m_RBIInfo });
    }
    shown
}

#[detour(address = jc3gi::character::character::Character::CalculateModelLod_ADDRESS)]
fn calculate_model_lod(this: *const Character, position: *const Vector3) -> f32 {
    let original = CALCULATE_MODEL_LOD.get().unwrap();
    if !detail_zoomed() {
        return original.call(this, position);
    }
    // SAFETY: the engine passes a live position, and measures from the active camera's current
    // transform, which is set before anything asks.
    let (Some(&at), Some(camera)) = (unsafe {
        (
            position.as_ref(),
            CameraManager::get().and_then(|manager| manager.m_ActiveCamera.as_ref()),
        )
    }) else {
        return original.call(this, position);
    };
    let at = Vec3::from(at);
    let zoom = detail_zoom(at, RENDER.get().views.character_reach_m);
    if zoom <= 1.0 {
        return original.call(this, position);
    }
    let from = &camera.m_TransformT1.data;
    let from = Vec3::new(from[12], from[13], from[14]);
    let nearer = Vector3::from(from + (at - from) / zoom);
    original.call(this, &nearer)
}
