//! World-geometry and culling detours: the render blocks that draw the scene, and the visibility
//! gates that decide what reaches them.

use re_utilities::hook_library::HookLibrary;

// The VR two-eye cull-frustum widening (`GetBFBCFrustumParamsForCameraAndTime`).
pub(crate) mod culling;
// The lens flares, for each eye and for the extra views.
pub(crate) mod lens_flare;
// The beams of lamps, for each eye.
mod light_beam;
// The outlines of what a hand can take.
pub(crate) mod outline;
// The near-eye stipple of the player's own geometry: the stippled pixel-shader variants and the
// fragment-program bind that swaps them in.
pub(crate) mod near_stipple;
// The character render blocks' head hide and palette edit.
pub mod render_block;
// The visibility tests' answers for the cameras of the extra views.
mod shared_cull;
// The terrain detail block's per-eye re-issue and the detail-tessellation budget fix (black cliff-wall
// tiles).
pub mod terrain;
// The stereo relaxation of the volumetric-patch terrain's view-dependent hull culls (black terrain
// patch gaps).
pub(crate) mod terrain_cull;
// Finer models in a zoomed extra view's field.
mod view_detail;
// The two moments of the engine's own draw-list build at which an extra view's is made and completed.
mod view_models;
// The water blocks' per-eye re-issues under the collapse: the legacy family's screen-UV bias and the
// WaveWorks family's per-eye camera.
pub(crate) mod water;
// Each side of the water's surface with its own shader, while the eyes are at the surface.
mod water_sides;

/// Bundle the world-geometry detours into one hook library.
pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_hook_library(render_block::hook_library())
        .with_hook_library(lens_flare::hook_library())
        .with_hook_library(light_beam::hook_library())
        .with_hook_library(near_stipple::hook_library())
        .with_hook_library(outline::hook_library())
        .with_hook_library(culling::hook_library())
        .with_hook_library(shared_cull::hook_library())
        .with_hook_library(terrain::hook_library())
        .with_hook_library(terrain_cull::hook_library())
        .with_hook_library(view_detail::hook_library())
        .with_hook_library(view_models::hook_library())
        .with_hook_library(water::hook_library())
        .with_hook_library(water_sides::hook_library())
}
