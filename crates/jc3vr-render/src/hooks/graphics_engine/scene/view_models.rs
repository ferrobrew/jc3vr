//! The two moments of the engine's own draw-list build at which an extra view's lists are made and
//! completed ([`crate::views::own`]).
//!
//! [`ModelInstance::ProcessInstancing`] ends the build of the eyes' lists: every cull is done, the
//! instances stand still, and the previous frame's draw task may still be running.
//! [`RenderEngine::CalculateConstantBufferIndices`] runs as the frame is dispatched, once that task is
//! done, and records what the frame's draws read.

use detours_macro::detour;
use jc3gi::graphics_engine::{
    graphics_engine::{HContext_t, HDevice_t},
    model_instance::ModelInstance,
    render_engine::RenderEngine,
};
use re_utilities::hook_library::HookLibrary;

use crate::views;

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&PROCESS_INSTANCING_BINDER)
        .with_static_binder(&CALCULATE_CONSTANT_BUFFER_INDICES_BINDER)
}

#[detour(address = ModelInstance::ProcessInstancing_ADDRESS)]
fn process_instancing() {
    PROCESS_INSTANCING.get().unwrap().call();
    // SAFETY: the engine calls this on the game thread, after the frame's model culls and before its
    // dispatch.
    unsafe { views::build_models() };
}

#[detour(address = RenderEngine::CalculateConstantBufferIndices_ADDRESS)]
fn calculate_constant_buffer_indices(
    this: *mut RenderEngine,
    context: *mut HContext_t,
    device: *mut HDevice_t,
) {
    CALCULATE_CONSTANT_BUFFER_INDICES
        .get()
        .unwrap()
        .call(this, context, device);
    // SAFETY: the engine calls this on the game thread, between the last frame's draw task and the next.
    unsafe { views::latch_models() };
}
