//! The single-pass stereo rewrite layer.
//!
//! Rewrites DXBC shader bytecode so one instance-doubled draw renders both eyes. Three functional
//! areas each target a different pre-rasterization shader family: `remap` retargets an opaque model
//! VS's per-eye `cb0` rows to a mod-owned `cb13`, `reproject` post-multiplies a baked-WVP VS's clip
//! position by a per-eye `M_eye` (or reads the eye's copy of the full view-projection in place of
//! `cb0`'s), and `terrain` carries the eye from the tessellation VS through the HS to the DS, which
//! reads its camera rows from the eye's `cb13` slot through `domain_rows`. `pinned` and `full_vp`
//! serve a vertex or domain shader that cannot learn its eye and is drawn once per eye instead,
//! reading whichever eye the payload pinned `cb13` to. The shared DXBC scaffolding lives in
//! `common`.
//!
//! `ssdecal` is a pixel-shader rewrite: it separates the screen-space decal permutations'
//! depth-texture UV from the viewport-normalized UV their reconstruction basis needs, so the two can
//! address differently-sized spaces. `overlay` maps the final composite's screen-space overlays over
//! one eye of a double-wide target, and `planar` does the same for the WaveWorks water's planar
//! reflection lookup. `ambient` runs the ambient-occlusion generation pass over each eye's half of a
//! double-wide target, and `seam` keeps the post chain's screen-mapped filters and the composite's
//! bloom lookups inside each eye's half, along with the screen-space reflection blur's taps.
//! `water` keeps the scene and the reflections the WaveWorks water bends inside each eye's half.
//! `reflection` traces the screen-space reflections over each eye's half of a double-wide target.
//! `camera` gives every pixel shader that reads the camera position the position of the eye whose
//! half of a double-wide target the pixel lies in, and `lights` measures the clustered local lights
//! from that eye in the same shaders. `volume` maps each pixel of the ambient-occlusion volumes through
//! its own eye's camera. `screen_door` lays the screen-door pattern the alpha-tested and
//! fading materials discard by out from each eye's own origin, reading the eye-camera rewrite's
//! boundary. `velocity` measures the motion vectors the velocity pass writes in the screen space of
//! the eye whose half the pixel lies in, from the same buffer.
//! `refraction` halves the lake permutation's refraction displacement for the water's per-eye
//! re-issue. `distortion` addresses the distortion particles' scene-colour lookup by the pixel
//! position, kept to the eye's half. `impostor_depth` writes the depth the tree impostors push back
//! from their cards in the eye's depth rather than the render camera's.
//!
//! `lake` and `resolve` hold the rewrites only the capture harness's experiments request (the lake
//! traces and planar lookups, and the resolve, reflection-ray, impostor, bark, fog, depth-of-field,
//! and anti-aliasing trials). They compile only under the `capture-rewrites` feature.

mod ambient;
pub use ambient::{
    AMBIENT_OCCLUSION_CB_REGISTER, AMBIENT_OCCLUSION_ROWS_PER_EYE, AmbientOcclusionSampling,
    localize_ambient_occlusion, localize_ambient_occlusion_filter, snap_ambient_occlusion_uv,
};
mod camera;
pub use camera::{
    EYE_CAMERA_BOUNDARY_ROW, EYE_CAMERA_CB_REGISTER, EYE_CAMERA_CB_ROWS,
    EYE_CAMERA_LIGHT_OFFSET_ROW, EYE_CAMERA_ROWS_PER_EYE, EYE_CAMERA_SOURCE_ROWS, LocalLights,
    VELOCITY_ORIGIN_ROW, VELOCITY_PIXEL_ROW, VELOCITY_REPROJECTION_ROW,
    VELOCITY_REPROJECTION_ROWS_PER_EYE, localize_eye_camera,
};
mod common;
mod distortion;
pub use distortion::localize_distortion;
mod domain_rows;
mod full_vp;
mod impostor_depth;
pub use full_vp::remap_pinned_full_view_projection;
pub use impostor_depth::localize_impostor_depth;
#[cfg(feature = "capture-rewrites")]
mod lake;
mod lights;
#[cfg(feature = "capture-rewrites")]
pub use lake::{
    bound_lake_candidate_depth, capture_lake_planar_uv, isolate_lake_reflection,
    mirror_lake_color_overflow, mirror_lake_reflection, offset_lake_reflection,
    reproject_lake_reflection, trace_lake_displacement, trace_lake_gradients,
    trace_lake_inner_edge, trace_lake_lighting, trace_lake_normals, trace_lake_response,
    trace_lake_samples, trace_lake_waves,
};
mod overlay;
pub use overlay::localize_screen_overlays;
mod pinned;
pub use pinned::{rebase_pinned_domain_shader, reproject_pinned_eye};
mod planar;
pub use planar::localize_planar_reflection;
mod refraction;
pub use refraction::scale_lake_refraction;
#[cfg(feature = "capture-rewrites")]
mod resolve;
#[cfg(feature = "capture-rewrites")]
pub use resolve::{
    impostor_atlas_scale, local_aa_neighbor, local_bark_dither, local_dof_edge,
    local_fog_reconstruction, physical_impostor_fade, trace_deferred_samples, trace_ssr_ray,
};
mod reflection;
pub use reflection::{
    SCREEN_SPACE_REFLECTION_CB_REGISTER, SCREEN_SPACE_REFLECTION_ROWS_PER_EYE,
    ScreenSpaceReflectionRow, localize_screen_space_reflection,
};
mod remap;
mod reproject;
mod screen_door;
pub use screen_door::{localize_projected_screen_door, localize_screen_door};
mod seam;
pub use seam::{localize_composite_bloom, localize_post_filter, localize_reflection_blur};
mod ssdecal;
mod stipple;
pub use stipple::{
    EyeRays, EyeWindow, STIPPLE_CB_REGISTER, STIPPLE_CB_ROWS, SolidBall, SolidReach, StippleBand,
    StippleConstants, stipple_near_eye, stipple_threshold,
};
mod terrain;
mod velocity;
pub use velocity::localize_velocity;
mod volume;
mod water;
pub use common::{
    CLIP_ORIGIN_CB0_ROW, CLIP_ORIGIN_ROW_BASE, EYE_ROWS_SELECT_ROW, FULL_VIEW_PROJECTION_ROW_BASE,
    MEYE_ROW_BASE, STEREO_CB_REGISTER, STEREO_CB_ROWS, STEREO_FULL_CB_ROWS, STEREO_ORIGIN_CB_ROWS,
    STEREO_REPROJ_CB_ROWS, STEREO_SELECT_CB_ROWS,
};
pub use remap::{ClipOrigin, patch_vertex_shader, patch_vertex_shader_with};
pub use reproject::{
    remap_full_view_projection, reproject_instanced_vertex_shader, reproject_vertex_shader,
};
pub use ssdecal::{
    SSDECAL_EYE_BIAS_REGISTER, SSDECAL_EYES_CB_REGISTER, SSDECAL_EYES_CB_ROWS,
    SSDECAL_ROWS_PER_EYE, SSDECAL_TARGET_ROW, bias_ssdecal_depth_uv, localize_ssdecal,
};
pub use terrain::{
    forward_eye_hull_shader, inject_eye_forward_vertex_shader, rebase_domain_shader,
};
pub use volume::{
    AMBIENT_OCCLUSION_VOLUME_BOUNDARY_ROW, AMBIENT_OCCLUSION_VOLUME_CB_REGISTER,
    AMBIENT_OCCLUSION_VOLUME_CB_ROWS, AMBIENT_OCCLUSION_VOLUME_DEPTH_UV_ROW,
    AMBIENT_OCCLUSION_VOLUME_ROWS_PER_EYE, localize_ambient_occlusion_volume,
};
pub use water::localize_water_lookups;
