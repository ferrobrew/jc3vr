//! DXBC bytecode surgery for single-pass stereo.
//!
//! Rewrites an opaque model vertex shader so one instanced draw renders both eyes: the per-eye data
//! in the position path is five `cb0` rows -- the camera position (`cb0[4]`) and the view-projection
//! (`cb0[29..32]`) -- so the transform binds a mod-owned `cb13` holding both eyes' five rows
//! (`[eye0: 0..4][eye1: 5..9]`) and rewrites the shader to index it per eye by `SV_InstanceID & 1`,
//! emitting `SV_ViewportArrayIndex`. See `docs/mod/stereo/single-pass-stereo.md`. The rewrites for
//! the other shader families, and for the hull, domain, and pixel stages, live beside it in
//! `rewrite`.
//!
//! Two layers: the *analysis* foundation (parse the DXBC container and the SM5 token stream, and
//! locate the operands the rewrite must remap -- [`per_eye_refs`]) and the *rewrite* built on it
//! ([`patch_vertex_shader`]). Kept pure and portable so it unit-tests natively against the game's
//! shaders; the payload runs it in-flight in the `CreateVertexProgram` hook.

mod checksum;
mod container;
mod isa;
mod rewrite;
mod tokens;

pub use checksum::refresh_checksum;
pub use container::{Applicable, Chunk, Dxbc, DxbcError, DxbcErrorKind};
pub use rewrite::{
    AMBIENT_OCCLUSION_CB_REGISTER, AMBIENT_OCCLUSION_ROWS_PER_EYE,
    AMBIENT_OCCLUSION_VOLUME_BOUNDARY_ROW, AMBIENT_OCCLUSION_VOLUME_CB_REGISTER,
    AMBIENT_OCCLUSION_VOLUME_CB_ROWS, AMBIENT_OCCLUSION_VOLUME_DEPTH_UV_ROW,
    AMBIENT_OCCLUSION_VOLUME_ROWS_PER_EYE, AmbientOcclusionSampling, CLIP_ORIGIN_CB0_ROW,
    CLIP_ORIGIN_ROW_BASE, ClipOrigin, EYE_CAMERA_BOUNDARY_ROW, EYE_CAMERA_CB_REGISTER,
    EYE_CAMERA_CB_ROWS, EYE_CAMERA_LIGHT_OFFSET_ROW, EYE_CAMERA_ROWS_PER_EYE,
    EYE_CAMERA_SOURCE_ROWS, EYE_ROWS_SELECT_ROW, EyeRays, EyeWindow, FULL_VIEW_PROJECTION_ROW_BASE,
    LocalLights, MEYE_ROW_BASE, SCREEN_SPACE_REFLECTION_CB_REGISTER,
    SCREEN_SPACE_REFLECTION_ROWS_PER_EYE, SSDECAL_EYE_BIAS_REGISTER, SSDECAL_EYES_CB_REGISTER,
    SSDECAL_EYES_CB_ROWS, SSDECAL_ROWS_PER_EYE, SSDECAL_TARGET_ROW, STEREO_CB_REGISTER,
    STEREO_CB_ROWS, STEREO_FULL_CB_ROWS, STEREO_ORIGIN_CB_ROWS, STEREO_REPROJ_CB_ROWS,
    STEREO_SELECT_CB_ROWS, STIPPLE_CB_REGISTER, STIPPLE_CB_ROWS, ScreenSpaceReflectionRow,
    SolidBall, SolidReach, StippleBand, StippleConstants, VELOCITY_ORIGIN_ROW, VELOCITY_PIXEL_ROW,
    VELOCITY_REPROJECTION_ROW, VELOCITY_REPROJECTION_ROWS_PER_EYE, bias_ssdecal_depth_uv,
    forward_eye_hull_shader, inject_eye_forward_vertex_shader, localize_ambient_occlusion,
    localize_ambient_occlusion_filter, localize_ambient_occlusion_volume, localize_composite_bloom,
    localize_distortion, localize_eye_camera, localize_impostor_depth, localize_planar_reflection,
    localize_post_filter, localize_projected_screen_door, localize_reflection_blur,
    localize_screen_door, localize_screen_overlays, localize_screen_space_reflection,
    localize_ssdecal, localize_velocity, localize_water_lookups, patch_vertex_shader,
    patch_vertex_shader_with, rebase_domain_shader, rebase_pinned_domain_shader,
    remap_full_view_projection, remap_pinned_full_view_projection,
    reproject_instanced_vertex_shader, reproject_pinned_eye, reproject_vertex_shader,
    scale_lake_refraction, snap_ambient_occlusion_uv, stipple_near_eye, stipple_threshold,
};
#[cfg(feature = "capture-rewrites")]
pub use rewrite::{
    bound_lake_candidate_depth, capture_lake_planar_uv, impostor_atlas_scale,
    isolate_lake_reflection, local_aa_neighbor, local_bark_dither, local_dof_edge,
    local_fog_reconstruction, mirror_lake_color_overflow, mirror_lake_reflection,
    offset_lake_reflection, physical_impostor_fade, reproject_lake_reflection,
    trace_deferred_samples, trace_lake_displacement, trace_lake_gradients, trace_lake_inner_edge,
    trace_lake_lighting, trace_lake_normals, trace_lake_response, trace_lake_samples,
    trace_lake_waves, trace_ssr_ray,
};
pub use tokens::{Operand, OperandKind, ShaderStage, TokenStream};

/// The `cb0` rows that carry per-eye data in the vertex position path: `cb0[4]` (camera world
/// position) and `cb0[29..32]` (the view-projection). These are the operands the single-pass
/// rewrite remaps to the per-eye `cb13`.
pub const PER_EYE_CB0_ROWS: [u32; 5] = [4, 29, 30, 31, 32];

/// The `cb0` rows holding the translation-free view-projection (`m_OffsetViewProjection`), the subset
/// of [`PER_EYE_CB0_ROWS`] that can *only* be a clip-space transform. What camera-relative opaque
/// geometry multiplies by, and the only clip transform the remap makes per-eye.
pub const OFFSET_VIEW_PROJECTION_CB0_ROWS: [u32; 4] = [29, 30, 31, 32];

/// The `cb0` rows holding the *full*, translation-bearing view-projection
/// (`RenderContext::m_ViewProjectionF`, staged into `m_VPGlobalConstData[0..3]`), which maps an
/// absolute world position to clip. A second global clip transform, distinct from
/// [`OFFSET_VIEW_PROJECTION_CB0_ROWS`] and **not** part of [`PER_EYE_CB0_ROWS`]: the water, cloud, and
/// weather families project through it, and the remap leaves it alone.
pub const FULL_VIEW_PROJECTION_CB0_ROWS: [u32; 4] = [0, 1, 2, 3];

/// Whether a vertex shader reads the *offset* view-projection
/// ([`OFFSET_VIEW_PROJECTION_CB0_ROWS`]) -- i.e. whether the `cb0` remap gives it a per-eye clip
/// position.
///
/// This is deliberately narrower than "reads a global view-projection". `cb0` carries **two** of them,
/// and only these four rows are in the remap's per-eye set; a shader projecting through
/// [`FULL_VIEW_PROJECTION_CB0_ROWS`] gets no per-eye clip from the remap either, and this returns
/// `false` for it. Use [`reads_full_view_projection`] to tell those apart.
///
/// The other per-eye row, `cb0[4]`, is the camera world position, and reading it is *not* evidence of
/// a `cb0`-driven clip position: shaders read it as a shading input (a world-space view vector), as a
/// distance for a fade, or as the origin that turns a camera-relative position back into a world-space
/// one, while taking their clip position from a CPU-baked matrix in another constant buffer. Telling
/// the two apart matters because a shader in the second group gains nothing from the `cb0` remap --
/// its position still comes from the collapsed centre view -- while being remapped makes it look like
/// a shader the remap covers.
pub fn reads_global_view_projection(blob: &[u8]) -> Result<bool, DxbcError> {
    Ok(per_eye_refs(blob)?
        .iter()
        .any(|r| OFFSET_VIEW_PROJECTION_CB0_ROWS.contains(&r.row)))
}

/// Whether a vertex shader reads the full, translation-bearing view-projection
/// ([`FULL_VIEW_PROJECTION_CB0_ROWS`]).
///
/// Not a remap candidacy test -- the remap never touches those rows -- but the discriminator between
/// the two ways a shader can end up drawn from the collapsed centre camera. One reading `cb0[4]` alone
/// takes its clip from a matrix baked into its own constant buffer; one that also reads these rows
/// takes it from a global transform the remap does not cover. Both are reprojectable (the reprojection
/// post-multiplies whatever clip the shader computed), and neither is fixed by remapping `cb0[4]`.
pub fn reads_full_view_projection(blob: &[u8]) -> Result<bool, DxbcError> {
    Ok(!cb0_refs(blob, &FULL_VIEW_PROJECTION_CB0_ROWS)?.is_empty())
}

/// A reference to a per-eye `cb0` operand found in a shader: the `cb0` row and the token index of
/// the operand within the shader chunk (for the rewrite to target).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerEyeRef {
    /// The `cb0` element index (one of [`PER_EYE_CB0_ROWS`]).
    pub row: u32,
    /// The token offset of the operand within the shader chunk's token stream.
    pub token_offset: usize,
}

/// Finds every `cb0[{4,29..32}]` operand in a vertex shader's token stream -- the per-eye view rows
/// the single-pass rewrite retargets to `cb13`. Returns them in program order.
pub fn per_eye_refs(blob: &[u8]) -> Result<Vec<PerEyeRef>, DxbcError> {
    cb0_refs(blob, &PER_EYE_CB0_ROWS)
}

/// Every `cb0` operand in a vertex shader's token stream whose element index is in `rows`, in program
/// order. The row-set filter is the caller's; the walk and the declaration skip are shared.
fn cb0_refs(blob: &[u8], rows: &[u32]) -> Result<Vec<PerEyeRef>, DxbcError> {
    let dxbc = Dxbc::parse(blob)?;
    let shex = dxbc.shader_chunk().ok_or(DxbcError::NoShaderChunk)?;
    let stream = TokenStream::new(shex.body(blob))?;

    let mut refs = Vec::new();
    for insn in stream.instructions() {
        let insn = insn?;
        // A declaration's cb operand encodes the buffer size, not a row access -- skip it so a buffer
        // declared at a per-eye size (`dcl_constantbuffer cb0[29]`) is not counted as a reference.
        if insn.is_declaration() {
            continue;
        }
        for operand in insn.operands() {
            let operand = operand?;
            if let OperandKind::ConstantBuffer {
                register: 0,
                element,
            } = operand.kind
                && rows.contains(&element)
            {
                refs.push(PerEyeRef {
                    row: element,
                    token_offset: operand.token_offset,
                });
            }
        }
    }
    Ok(refs)
}
