//! Which single-pass transform each vertex shader gets, and the census that measures the answer.
//!
//! The choice is made by name, because the bytecode alone cannot tell a scene family that should be
//! reprojected from an NDC writer that must not be: the name tables here are the record of which
//! families are which, built from a census over the game's own shader set. A shader is remapped,
//! reprojected, eye-injected for the terrain tessellation path, or deliberately left pristine for a
//! render block that re-issues its draws instead -- and that decision is cached against the blob so
//! both creation paths reach the same answer.

use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicUsize, Ordering},
};

use dxbc_stereo::{Applicable, DxbcError, DxbcErrorKind};
use jc3vr_view::stereo::config::SinglePassSwitch;
use parking_lot::Mutex;

use crate::{
    hooks::graphics_engine::ss_decal,
    stereo::single_pass::{
        DEFERRED, ERRORED, NO_REFS, PATCHED, TERRAIN_DS_REPROJECTED, TERRAIN_HS_FORWARDED, active,
        config_flags,
    },
};

/// Vertex-shader name prefixes whose no-`cb0` shaders are reprojected for single-pass: the scene
/// geometry that writes clip as `scene-VP · world` (skinned characters/NPCs, static and dynamic
/// models, roads). NDC writers -- sky, UI, post, the particle flares and glows, water -- are
/// deliberately absent, so they stay double-drawn; `M_eye` would corrupt them and the bytecode can't
/// tell them apart. The particle families that write a world-space clip are in
/// [`is_particle_family`]. Terrain and vegetation are absent too: the terrain VS writes no position
/// (its clip is built in the domain shader, and the terrain path eye-injects it) and vegetation is
/// GPU-indirect, which the vegetation paths handle. Names come from
/// `CreateVertexProgramParams.m_Name`; matched by prefix to cover each family's permutations.
const REPROJECT_NAME_PREFIXES: &[&str] = &[
    // Skinned and rigid characters, creatures (the NPCs).
    "character",
    "creature",
    // Static and dynamic scene models.
    "prop",
    "general",
    "buildingjc3",
    "buildingrsm",
    // The `landmark` and `layered` model families, structurally identical to `generaljc3`: clip is
    // `cb1[0..3] · objectPosition` (a baked world-view-projection), and the only `cb0` row they touch
    // is `cb0[4]`, differenced against the world position to drive a distance fade. `layered` also
    // covers `layeredblend` and `layeredrsm`; `layeredroad` reads the real `cb0[29..32]` and so keeps
    // the remap, which already gives it a per-eye clip.
    "landmark",
    "layered",
    "window",
    "materialtune",
    "open",
    "flag",
    "snow",
    "skidmarks",
    // Roads.
    "junctionroad",
    "splineroad",
    "dirtroad",
];

/// The cloud layers' vertex shaders, gated by the
/// [`clouds_per_eye`](jc3vr_view::stereo::config::SinglePassConfig::clouds_per_eye) flag. Each takes its
/// clip position from the full view-projection (`cb0[0..3]`), which the remap leaves alone, so under
/// the collapse both eyes would draw the clouds through the centred render camera. Matched by exact name,
/// because the `cloud` name space also holds the cloud-shadow pass. `clouds` and `cirrusclouds` also
/// read the camera position (`cb0[4]`) for their shading, which claims them for the remap, so they
/// reach the reprojection through [`should_reproject_camera_only`]; `softclouds` reads no other
/// per-eye row and reaches it directly.
const CLOUD_REPROJECT_NAMES: &[&str] = &["clouds", "cirrusclouds", "cloudflythrough", "softclouds"];

/// The stars' vertex shader: a billboard per star, placed by a baked view-projection at vertex `cb1`
/// with its clip depth pinned to the far plane, which the promoted draw keeps through the
/// reprojection.
const STARS_REPROJECT_NAME: &str = "starsshader";

/// Vertex-shader name prefixes of the far-distance tree impostors (`CTreeImpostorRB`). The impostor
/// VS writes `SV_Position` from the global billboard view-projection and draws a single
/// non-instanced `DrawIndexed` -- no GPU-indirect path shares it -- so the same reprojection
/// rewrite the scene families take covers it completely. The other vegetation families
/// (`vegetationfoliage*`, `vegetationbark*`, `grass`, `leaves`) are deliberately absent: their
/// dominant draw is GPU-indirect and shares the VS, so reprojecting it would break the indirect
/// path -- they need the coordinated indirect handling (see
/// `docs/mod/stereo/single-pass-render-blocks.md`).
const VEGETATION_REPROJECT_NAME_PREFIXES: &[&str] = &["treeimpostor"];

/// Vertex-shader name prefixes of the static light sprites (`RenderBlockTypeLights`). Unlike the
/// other screen-space effects, `lightsource` and `lightsource_fakelight` project a world position
/// through the scene view-projection and only then expand the sprite in clip space, by a size
/// scaled by the clip `w`; post-multiplying that clip position by `M_eye` moves the whole sprite
/// into the eye, offset included, because `M_eye` is linear. Their draw is non-indexed, which the
/// draw path promotes to two instances for a patched shader (`draw_detour`).
const STATIC_LIGHT_REPROJECT_NAME_PREFIXES: &[&str] = &["lightsource"];

/// The vertex shader of the ambient-occlusion volumes (`CRenderBlockAOBox`), gated by the
/// [`ao_volumes_per_eye`](jc3vr_view::stereo::config::SinglePassConfig::ao_volumes_per_eye) flag. It
/// projects the box's corners through the full view-projection (`cb0[0..3]`), which the remap leaves
/// alone, and hands the pixel shader a projective screen UV derived from that clip position; the
/// reprojection moves the box into each eye, and the pixel-shader rewrite stops reading that UV.
const AO_VOLUME_REPROJECT_NAME: &str = "aobox";

/// The vertex shader of the water reflection planes' proxy quad and the water mask volumes
/// (`CRenderBlockWaterReflectionPlane`, `CRenderBlockWaterMask`). Both
/// blocks stage an offset world-view-projection at vertex `cb1[0..3]` and the shader is a bare
/// multiply-add chain over it, so the reprojection moves either into each eye.
const WATER_PLANE_REPROJECT_NAME: &str = "watermask";

/// The screen-space decals' vertex shader, which builds the decal box's clip position from a baked
/// world-view-projection in its own constant buffer. Reprojected under `single_pass.ssdecal_once`,
/// so one instance-doubled draw lands the box in each eye; the block's pixel shaders are localized
/// alongside it (`hooks::graphics_engine::screen::ss_decal`).
const SSDECAL_REPROJECT_NAME: &str = "ssdecal";

/// The particle vertex shaders, besides the `particleeffect` permutations, that write clip as a
/// view-projection times a world position: through a matrix baked into the block's own constant
/// buffer (`meshparticle`, `fxmeshfire`) or through the full view-projection in `cb0`
/// (`distortionparticle`, `bulletsmoke`). Matched by exact name, because the bundle names the effect
/// shaders that write screen-space positions (`halo`, `halomask`, `lensflare`, `lightglow`) alike.
const PARTICLE_EXACT_NAMES: &[&str] = &[
    "distortionparticle",
    "meshparticle",
    "bulletsmoke",
    "fxmeshfire",
];

/// The `particleeffect` permutations that are not on the reprojection. The flares
/// (`particleeffectflare*`) write a screen-space position scaled by a size in their own constants,
/// with depth zero and `w` one, so `M_eye` would move them off the screen. The tessellated
/// permutations (`particleeffecttess*`) build clip in a domain shader and write no `SV_Position`;
/// they stay with the remap, and their domain shaders take the pinned-eye reprojection
/// ([`should_pin_particle_domain`]) for the per-eye re-issue of the draws a domain shader feeds.
const PARTICLE_EXCLUDED_PREFIXES: &[&str] = &["particleeffectflare", "particleeffecttess"];

/// Whether `name` is a particle vertex shader that takes the per-eye transform under
/// [`ParticlesPerEye`](SinglePassSwitch::ParticlesPerEye): a `particleeffect` permutation that is not
/// a flare or tessellated, or one of [`PARTICLE_EXACT_NAMES`].
fn is_particle_family(name: &str) -> bool {
    PARTICLE_EXACT_NAMES.contains(&name)
        || (name.starts_with("particleeffect")
            && !PARTICLE_EXCLUDED_PREFIXES
                .iter()
                .any(|excluded| name.starts_with(excluded)))
}

/// Whether a no-`cb0` vertex shader named `name` should be reprojected for single-pass: the
/// `reproject` switch is on and the name is on [`REPROJECT_NAME_PREFIXES`], the particle switch is on
/// and the name passes [`is_particle_family`], the name is on
/// [`VEGETATION_REPROJECT_NAME_PREFIXES`] or [`STATIC_LIGHT_REPROJECT_NAME_PREFIXES`], the
/// ambient-occlusion volume switch is on and the name is [`AO_VOLUME_REPROJECT_NAME`], the name is
/// [`WATER_PLANE_REPROJECT_NAME`] or [`STARS_REPROJECT_NAME`], the cloud switch is on and the name
/// is one of [`CLOUD_REPROJECT_NAMES`], or the decals are drawn once and the name is
/// [`SSDECAL_REPROJECT_NAME`].
/// Called from the `CreateVertexProgram` hook when `patch_vertex_shader` reports no per-eye `cb0`
/// operands.
pub(crate) fn should_reproject(name: Option<&str>) -> bool {
    let Some(name) = name else {
        return false;
    };
    let flags = config_flags();
    (flags.has(SinglePassSwitch::Reproject)
        && REPROJECT_NAME_PREFIXES.iter().any(|p| name.starts_with(p)))
        || VEGETATION_REPROJECT_NAME_PREFIXES
            .iter()
            .any(|p| name.starts_with(p))
        || STATIC_LIGHT_REPROJECT_NAME_PREFIXES
            .iter()
            .any(|p| name.starts_with(p))
        || (flags.has(SinglePassSwitch::AoVolumesPerEye) && name == AO_VOLUME_REPROJECT_NAME)
        || (flags.has(SinglePassSwitch::ParticlesPerEye) && is_particle_family(name))
        || name == WATER_PLANE_REPROJECT_NAME
        || (flags.has(SinglePassSwitch::CloudsPerEye) && CLOUD_REPROJECT_NAMES.contains(&name))
        || name == STARS_REPROJECT_NAME
        || (ss_decal::once_enabled() && name == SSDECAL_REPROJECT_NAME)
}

/// Whether a scene family the `cb0` remap *claims* should be reprojected instead, because the only
/// `cb0` row it reads is the camera position and its clip position therefore comes from a baked
/// matrix like the no-`cb0` families'.
///
/// The remap's candidacy test is "references one of `cb0[{4, 29..32}]`", but those rows are not one
/// thing. `cb0[29..32]` can only be a clip transform; `cb0[4]` is a camera *position*, which a shader
/// may read for a view vector or a distance fade while taking its clip from a constant buffer of its
/// own. `generaljc3` does exactly that -- `add r1.xyz, r0.xyzx, -cb0[4].xyzx` feeds a `dp3` whose
/// result is a LOD fade, and clip comes from a baked `cb1[0..3]`. Claimed by the remap, such a shader
/// gets viewport routing and instance doubling but no per-eye clip: under the collapse the render
/// camera is centred, so *both* eye halves are drawn from the centre viewpoint, and the family sits at
/// a rigid half-IPD offset from everything around it. That is visible in a single eye, not only in
/// stereo.
///
/// Reprojection fixes it, and this check routes such a shader to it even though the remap's
/// candidacy test claims it, which would otherwise keep [`should_reproject`] from being consulted.
/// Routing it there costs nothing extra -- the shader still resolves its eye from
/// `SV_InstanceID & 1` and the draw is still the one instance-doubled submission.
///
/// Gated on the family also being on [`REPROJECT_NAME_PREFIXES`], so this only ever moves a shader
/// between two per-eye transforms, never off one: an unrecognised family keeps the remap rather than
/// falling through to being drawn once. The `cb0[4]` reference is deliberately left un-remapped, which
/// leaves the fade distance measured from the centre camera -- the same in both eyes, so a LOD does
/// not pop between them.
///
/// The families this reaches in the shipped bundle are `generaljc3`, `landmark`, `layered` and
/// `layeredblend`, which share one body: `clip = cb1[0..3] · objectPosition`, a distance fade off
/// `cb0[4]`, and a depth bias applied *after* the projection (`o0.z += cb2[0].x · o0.w`). The
/// reprojection folds that bias into the clip position it then transforms by `M_eye`; `M_eye` is near
/// identity so it survives approximately, and it is the first thing to suspect if z-fighting shows up
/// on any of them.
pub(crate) fn should_reproject_camera_only(name: Option<&str>, code: &[u8]) -> bool {
    should_reproject(name)
        && dxbc_stereo::reads_global_view_projection(code).is_ok_and(|reads| !reads)
}

/// Vertex-shader name prefixes of the tessellated base terrain, whose VS originates the single-pass
/// eye index on the free `TEXCOORD3.z` lane (it writes no `SV_Position`, so it takes neither the `cb0`
/// remap nor the reprojection). The hull and domain shaders that pair with these are transformed
/// structurally -- gated on the transform succeeding, not by name -- since they are created through
/// separate calls that do not carry a paired-VS identity. Names come from
/// `CreateVertexProgramParams.m_Name`.
const TERRAIN_VS_NAME_PREFIXES: &[&str] = &[
    "volumetricterrain",
    "terrainscroller",
    "terrainshaderforest",
    "controlpoint",
    // `terraindetailrt*` is deliberately absent: the terrain-detail render block is GPU-indirect and is
    // reprojected per-eye by a render-block intercept (`terrain_detail_per_eye`) that rebuilds its `cb1`,
    // so its vertex shader must stay pristine -- reprojecting it here would double-transform.
];

/// Whether a no-`cb0` vertex shader named `name` should be eye-injected for the single-pass terrain
/// path: the `single_pass.terrain` switch is on and the name is on [`TERRAIN_VS_NAME_PREFIXES`].
/// Called from the `CreateVertexProgram` hook when `patch_vertex_shader` reports no per-eye `cb0`
/// operands and the name is not a reprojection candidate.
pub(crate) fn should_eye_inject(name: Option<&str>) -> bool {
    let Some(name) = name else {
        return false;
    };
    config_flags().has(SinglePassSwitch::Terrain)
        && TERRAIN_VS_NAME_PREFIXES.iter().any(|p| name.starts_with(p))
        && !is_terrain_shadow_pass(Some(name))
}

/// Whether a terrain shader named `name` takes the pinned-eye reprojection
/// (`dxbc_stereo::reproject_pinned_eye`) when the per-eye transforms decline it: the
/// `single_pass.terrain` and `single_pass.terrain_patch_per_eye` switches are on, the name is a terrain
/// family, and it is not a shadow pass. The vertex hook applies it to a terrain shader that already
/// reads `SV_InstanceID` (the GPU-indirect basemesh permutations), and the domain hook to a terrain
/// domain shader with no free eye lane (the patch system's tessellated permutations, whose vertex
/// shaders fill all of `TEXCOORD3`). Both are drawn once per eye, never instance-doubled, so the pin
/// the per-eye re-issue places on `cb13` gives each submission its eye.
pub(crate) fn should_pin_terrain(name: Option<&str>) -> bool {
    let flags = config_flags();
    flags.has(SinglePassSwitch::Terrain)
        && flags.has(SinglePassSwitch::TerrainPatchPerEye)
        && name.is_some_and(|n| TERRAIN_VS_NAME_PREFIXES.iter().any(|p| n.starts_with(p)))
        && !is_terrain_shadow_pass(name)
}

/// Whether a domain shader named `name` takes the pinned-eye reprojection
/// (`dxbc_stereo::reproject_pinned_eye`): single-pass is [`active`], the
/// [`ParticlesPerEye`](SinglePassSwitch::ParticlesPerEye) switch is on, and the name is a particle
/// domain shader ([`is_particle_domain`]).
///
/// The tessellated particles (the large lit smoke and dust of explosions, fires, and rocket trails)
/// build clip in the domain shader from the world-view-projection baked into the block's own
/// constant buffer, which is the render camera's. Behind a domain shader the vertex shader's
/// viewport index never reaches the rasteriser, so their draws are re-issued once per eye with the
/// viewport pinned to the eye's half, and with the domain shader left alone both eyes drew each
/// sprite from the render camera: at one eye-local position in both eyes, with no parallax and no
/// display cant. Rewritten, the domain shader multiplies its clip position by the `M_eye` of the eye
/// the re-issue pins `cb13` to. Outside the routed range `cb13`'s `M_eye` is the identity, so the
/// shadow and reflection passes draw what the engine's shader draws.
pub(crate) fn should_pin_particle_domain(name: Option<&str>) -> bool {
    active()
        && config_flags().has(SinglePassSwitch::ParticlesPerEye)
        && name.is_some_and(is_particle_domain)
}

/// Whether `name` is one of the bundle's particle domain shaders: the tessellated permutations
/// (`particleeffecttess*`) and the distance-lit one (`particleeffectdistancelight`).
fn is_particle_domain(name: &str) -> bool {
    name.starts_with(PARTICLE_DOMAIN_PREFIX)
}

/// The prefix every particle domain shader's name carries.
const PARTICLE_DOMAIN_PREFIX: &str = "particleeffect";

/// Record that a particle domain shader was given the pinned-eye reprojection, logging the first.
pub(crate) fn record_particle_domain_pinned() {
    if PARTICLE_DS_PINNED.fetch_add(1, Ordering::Relaxed) == 0 {
        tracing::info!(
            target: "single_pass",
            "particles: the tessellated particles' domain shaders draw each eye of their per-eye \
             re-issue through that eye's view",
        );
    }
}

/// How many particle domain shaders have been given the pinned-eye reprojection since injection.
pub fn particle_domain_count() -> usize {
    PARTICLE_DS_PINNED.load(Ordering::Relaxed)
}

static PARTICLE_DS_PINNED: AtomicUsize = AtomicUsize::new(0);

/// The reprojection of a vertex shader whose clip position comes from a scene view-projection: a
/// shader that projects through the full view-projection (`cb0[0..3]`) reads the eye's copy of it
/// from `cb13` (`dxbc_stereo::remap_full_view_projection`), and any other shader takes the `M_eye`
/// reprojection.
fn reproject_or_remap_full_view_projection(code: &[u8]) -> Result<Vec<u8>, DxbcError> {
    match dxbc_stereo::remap_full_view_projection(code) {
        Err(DxbcError::NoFullViewProjection) => dxbc_stereo::reproject_vertex_shader(code),
        result => result,
    }
}

/// Whether a terrain shader named `name` is a shadow-pass variant. Shadow passes render the terrain
/// from the light's view into the shadow atlas, not per eye, so the single-pass eye transforms
/// (reprojection and viewport routing) must skip them: eye-transforming a shadow-pass draw corrupts
/// the shadow map, dropping large areas into shadow and blacking out the geometry that samples it.
///
/// The substring is the engine's own naming convention, readable in the shader bundle's name table:
/// the terrain families that have a shadow permutation spell it out --
/// `volumetricterrain4shadow`, `volumetricterrain4shadowblend[instanced]`,
/// `volumetricterrain4notessellationshadow*`, `terrainshaderforestshadow`, `terrainshadowsimple` --
/// and no non-shadow terrain permutation contains it (`terrainshaderforest` is the near miss, and it
/// is "shader", not "shadow").
///
/// An **unnamed** shader counts as a shadow pass. The name is the only thing distinguishing the two,
/// and the hull and domain hooks are reached without a paired-VS identity, so failing closed costs a
/// terrain draw its single-pass treatment (it stays double-drawn -- correct, just slower) where
/// failing open would silently eye-transform a shadow-atlas draw.
pub(crate) fn is_terrain_shadow_pass(name: Option<&str>) -> bool {
    name.is_none_or(|n| n.contains("shadow"))
}

/// Whether the single-pass terrain path is live: single-pass is [`active`] and the
/// `single_pass.terrain` switch is on. Gates the hull-forward and domain-reproject substitutions in
/// the shader-creation hooks.
pub(crate) fn terrain_active() -> bool {
    active() && config_flags().has(SinglePassSwitch::Terrain)
}

/// Record that a terrain hull shader's eye lane was forwarded (its `TEXCOORD3.z` widened), for the
/// debug UI's is-the-terrain-path-catching-anything readout.
pub(crate) fn record_hull_forwarded() {
    TERRAIN_HS_FORWARDED.fetch_add(1, Ordering::Relaxed);
}

/// Record that a terrain domain shader was reprojected, for the debug UI.
pub(crate) fn record_domain_reprojected() {
    TERRAIN_DS_REPROJECTED.fetch_add(1, Ordering::Relaxed);
}

/// The number of terrain hull shaders forwarded and domain shaders reprojected since injection (reset
/// on a shader reload alongside the vertex census).
pub fn terrain_counts() -> (usize, usize) {
    (
        TERRAIN_HS_FORWARDED.load(Ordering::Relaxed),
        TERRAIN_DS_REPROJECTED.load(Ordering::Relaxed),
    )
}

/// Which single-pass transform a vertex shader is to be given, resolved at `CreateVertexProgram` time
/// (see [`decide_vs_transform`]) and applied by [`apply_vs_transform`].
///
/// The decision needs the shader's engine name, which only the `CreateVertexProgram` hook has: the
/// D3D layer sees a bare blob. So the decision is made once, where the name is, and carried to the
/// D3D layer through [`remember_vs_transform`] rather than guessed at again from the bytecode --
/// guessing can only ever produce the `cb0` remap, which for the reprojection families is the wrong
/// transform and for the intercept-owned families is one transform too many.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum VsTransform {
    /// The `cb0` per-eye remap ([`dxbc_stereo::patch_vertex_shader`]).
    Remap,
    /// The `M_eye` reprojection, keeping the remap if the reprojection bows out. For a family the
    /// remap claims on a `cb0[4]` camera-position reference alone (see
    /// [`should_reproject_camera_only`]) -- reprojection is the transform it should have had, and the
    /// remap is still better than no per-eye transform at all.
    ReprojectOrRemap,
    /// The `M_eye` reprojection alone, for an allowlisted family the remap found no per-eye operand in.
    Reproject,
    /// The `M_eye` reprojection, falling back to originating the eye index on the free `TEXCOORD3.z`
    /// lane. The terrain families split by whether they tessellate: the non-tessellated variants write
    /// `SV_Position` and reproject like the model families, and only the tessellated ones (whose clip
    /// is built in the domain shader) need the eye-lane inject.
    ReprojectOrEyeInject,
    /// The `M_eye` reprojection read from `cb13`'s first eye slot ([`should_pin_terrain`]), for a
    /// shader whose draws are submitted once per eye with `cb13` pinned to that eye. The shader stays
    /// out of the patched set, so its draws keep that per-eye submission.
    Pinned,
    /// Leave the shader pristine. Either no transform applies to it, or a render-block intercept
    /// owns its draws
    /// ([`baked_cb_block_owns_vs`](crate::stereo::single_pass::baked_cb_block_owns_vs)) and the two
    /// mechanisms must not both claim the same geometry.
    None,
}

/// The `cb0` per-eye remap of a vertex shader, reading the render camera's position per eye where
/// the shader takes its clip origin from it and
/// [`clip_origin_per_eye`](jc3vr_view::stereo::config::SinglePassConfig::clip_origin_per_eye) is on.
/// Decided at shader creation, so a change to the switch applies at the next shader reload.
pub(crate) fn remap_vertex_shader(code: &[u8]) -> Result<Vec<u8>, DxbcError> {
    let origin = if config_flags().has(SinglePassSwitch::ClipOriginPerEye) {
        dxbc_stereo::ClipOrigin::PerEye
    } else {
        dxbc_stereo::ClipOrigin::Unchanged
    };
    dxbc_stereo::patch_vertex_shader_with(code, origin)
}

/// A creation-time rewrite's output, or `None` when the rewrite does not apply to the shader. A
/// malformed shader also yields `None`, leaving it as the engine compiled it, and is reported
/// through [`report_malformed`]: it never falls through to another rewrite.
pub(crate) fn applied(
    rewrite: &'static str,
    result: Result<Vec<u8>, DxbcError>,
) -> Option<Vec<u8>> {
    result.applicable().unwrap_or_else(|error| {
        report_malformed(rewrite, error);
        None
    })
}

/// Report a rewrite's error when it says the engine's bytecode is malformed rather than that the
/// rewrite does not apply. The game's shaders are all well formed, so this names a defect in the
/// parser or in a shader patched before the rewrite.
pub(crate) fn report_malformed(rewrite: &'static str, error: DxbcError) {
    if error.kind() == DxbcErrorKind::Malformed {
        tracing::error!(
            target: "single_pass",
            rewrite,
            "shader rewrite: malformed bytecode, so the shader is left as compiled: {error}",
        );
    }
}

/// Resolve which single-pass transform a vertex shader is to be given, from its engine name and the
/// outcome of the `cb0` remap on its bytecode. Callers that a block intercept owns must pass
/// [`VsTransform::None`] to [`remember_vs_transform`] instead of consulting this.
///
/// Decided independently of [`active`]: the `CreateVertexProgram` hook decides for every shader while
/// the master switch is configured, session or not, alongside the census.
pub(crate) fn decide_vs_transform(
    name: Option<&str>,
    code: &[u8],
    remap: &Result<Vec<u8>, DxbcError>,
) -> VsTransform {
    match remap {
        Ok(_) if should_reproject_camera_only(name, code) => VsTransform::ReprojectOrRemap,
        Ok(_) => VsTransform::Remap,
        Err(DxbcError::NoPerEyeReferences) if should_reproject(name) => VsTransform::Reproject,
        Err(DxbcError::NoPerEyeReferences) if should_eye_inject(name) => {
            VsTransform::ReprojectOrEyeInject
        }
        Err(DxbcError::InstanceIdAlreadyDeclared) if should_pin_terrain(name) => {
            VsTransform::Pinned
        }
        Err(_) => VsTransform::None,
    }
}

/// Rewrite `code` per `transform`, or `None` when the shader is to be left pristine (either the
/// decision was [`VsTransform::None`] or every rewrite the decision allows bowed out). `remapped` is
/// the `cb0` remap's output where the caller already has it, so the creation path does not run the
/// rewrite twice; pass `None` to have it run on demand. `name` is used only for the terrain log line.
pub(crate) fn apply_vs_transform(
    transform: VsTransform,
    code: &[u8],
    remapped: Option<Vec<u8>>,
    name: Option<&str>,
) -> Option<Vec<u8>> {
    let remap = || remapped.or_else(|| applied("cb0 remap", remap_vertex_shader(code)));
    match transform {
        VsTransform::Remap => remap(),
        VsTransform::ReprojectOrRemap => {
            match dxbc_stereo::reproject_vertex_shader(code).applicable() {
                Ok(Some(blob)) => Some(blob),
                Ok(None) => remap(),
                Err(error) => {
                    report_malformed("reprojection", error);
                    None
                }
            }
        }
        VsTransform::Reproject => applied(
            "reprojection",
            reproject_or_remap_full_view_projection(code),
        ),
        VsTransform::ReprojectOrEyeInject => {
            let (out, path) = match reproject_or_remap_full_view_projection(code).applicable() {
                Ok(Some(blob)) => (Some(blob), "reproject"),
                Ok(None) => (
                    applied(
                        "terrain eye inject",
                        dxbc_stereo::inject_eye_forward_vertex_shader(code),
                    ),
                    "eye-inject",
                ),
                Err(error) => {
                    report_malformed("reprojection", error);
                    (None, "reproject")
                }
            };
            tracing::info!(
                target: "single_pass", stage = "vertex", name = ?name, path,
                transformed = out.is_some(), "terrain: VS transform",
            );
            out
        }
        VsTransform::Pinned => {
            // The pinned slot's full view-projection replaces the reprojection.
            let out = applied(
                "pinned full view-projection",
                dxbc_stereo::remap_pinned_full_view_projection(code),
            );
            tracing::info!(
                target: "single_pass", stage = "vertex", name = ?name, path = "pinned",
                transformed = out.is_some(), "terrain: VS transform",
            );
            out
        }
        VsTransform::None => None,
    }
}

/// Record the transform decided for the pristine blob `code`, so the `CreateVertexShader` detour can
/// apply the same decision to a shader that reaches D3D without passing the `CreateVertexProgram`
/// hook. Overwrites any previous decision for the same blob, so a re-created program re-decides under
/// the current config rather than being pinned by the first pass.
pub(crate) fn remember_vs_transform(code: &[u8], transform: VsTransform) {
    VS_TRANSFORM_CACHE
        .lock()
        .insert(vs_blob_key(code), transform);
}

/// The transform decided at `CreateVertexProgram` time for each pristine vertex-shader blob, keyed by
/// the blob's content.
///
/// **Keyed by content, not by pointer.** The engine owns the bytecode and frees and reuses those
/// allocations, so a blob address is not a stable identity for a decision that has to survive until
/// some later `ResourceCacheReCreateResource` hands the same bytecode to D3D. Hashing every blob costs
/// one pass over a few hundred kilobytes per bundle load -- next to nothing beside the DXBC parse the
/// rewrite does on the same blob, and on the re-create path it *replaces* a parse.
///
/// The bytes the two layers see are the same bytes: `CreateVertexShader` is handed
/// `CreateVertexProgramParams.m_Code` and `m_Size` verbatim, which is the whole reason repointing them
/// substitutes a shader at all. So a shader that passes the hook and is then created unsubstituted --
/// the declined families -- hits its own entry on the very next call, on the same thread.
///
/// **Shared across threads, unlike `PATCH_PENDING`.** That flag has to be thread-local because it
/// carries no identity: a free-threaded `ID3D11Device` and a streaming loader mean a process-global
/// flag can be consumed by whatever shader another thread creates next. This map is the opposite --
/// the key *is* the identity, so a concurrent creation on another thread can only ever match its own
/// entry, and it must be shared precisely because the deciding thread and the re-creating thread need
/// not be the same one. Both sides are shader-creation paths (load time), never a draw path, so the
/// lock is uncontended in practice.
///
/// Cleared with the patched-shader set in
/// [`reset_patched_vs`](crate::stereo::single_pass::reset_patched_vs), which is also where a bundle
/// bounce re-creates every shader through the hook and so repopulates it; that bounds the map at
/// one entry per distinct vertex shader in a bundle (a few hundred).
pub(super) static VS_TRANSFORM_CACHE: Mutex<BTreeMap<(usize, u64), VsTransform>> =
    Mutex::new(BTreeMap::new());

/// The transform [`remember_vs_transform`] recorded for this blob, or `None` if the
/// `CreateVertexProgram` hook never saw it. A recorded [`VsTransform::None`] is a *decision* to leave
/// the shader pristine and is deliberately distinct from never having seen it.
pub(super) fn cached_vs_transform(code: &[u8]) -> Option<VsTransform> {
    VS_TRANSFORM_CACHE.lock().get(&vs_blob_key(code)).copied()
}

/// A pristine shader blob's identity for [`VS_TRANSFORM_CACHE`]: its length and an FNV-1a hash of its
/// bytes. The length is part of the key rather than folded into the hash so that the cheap half of the
/// comparison is exact.
///
/// FNV-1a has no collision resistance, but with ~455 shaders and 64-bit hashes the birthday-bound
/// collision probability is negligible (~1e-15), and a collision would also need the two shaders to
/// have the same length.
pub(super) fn vs_blob_key(code: &[u8]) -> (usize, u64) {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for byte in code {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    (code.len(), hash)
}

/// Record the outcome of running [`dxbc_stereo::patch_vertex_shader`] on one vertex shader, for the
/// census the debug UI reports. Classifies into four buckets: successfully patched; no per-eye
/// references (the baked-WVP / no-position families -- expected; this also covers the families
/// declined in favour of a block intercept, see
/// [`baked_cb_block_owns_vs`](crate::stereo::single_pass::baked_cb_block_owns_vs)); the
/// `SV_InstanceID`-already-declared bucket (shaders that instance themselves, which the `cb0` remap
/// leaves alone; they reach both eyes through the pinned-eye rewrite, the vegetation blocks'
/// instanced variants, or a per-eye re-issue -- also expected); and genuinely errored (an unexpected shape the rewriter could not handle -- worth
/// investigating, should be zero).
pub(crate) fn record_patch_outcome(outcome: &Result<Vec<u8>, DxbcError>) {
    let counter = match outcome {
        Ok(_) => &PATCHED,
        Err(DxbcError::NoPerEyeReferences) => &NO_REFS,
        Err(DxbcError::InstanceIdAlreadyDeclared) => &DEFERRED,
        Err(error) => {
            report_malformed("cb0 remap", *error);
            &ERRORED
        }
    };
    counter.fetch_add(1, Ordering::Relaxed);
}

/// Vertex shaders successfully rewritten for single-pass since injection.
pub fn patched_count() -> usize {
    PATCHED.load(Ordering::Relaxed)
}

/// Vertex shaders with no per-eye `cb0` references -- the baked-WVP / no-position families left
/// double-drawn. Expected, not a failure.
pub fn no_refs_count() -> usize {
    NO_REFS.load(Ordering::Relaxed)
}

/// Vertex shaders the `cb0` remap leaves alone because they already declare an `SV_InstanceID`
/// input; they reach both eyes through the pinned-eye rewrite, the vegetation blocks' instanced
/// variants, or a per-eye re-issue. Expected, not a failure.
pub fn deferred_count() -> usize {
    DEFERRED.load(Ordering::Relaxed)
}

/// Vertex shaders the rewriter could not handle, for a reason other than the expected declines. A
/// non-zero count flags shaders to investigate -- the offline corpus reports zero.
pub fn errored_count() -> usize {
    ERRORED.load(Ordering::Relaxed)
}

/// Reset the census counters (on a shader reload, so the reported numbers reflect one clean pass over
/// the shader set rather than accumulating across reloads).
pub(crate) fn reset_census() {
    PATCHED.store(0, Ordering::Relaxed);
    NO_REFS.store(0, Ordering::Relaxed);
    DEFERRED.store(0, Ordering::Relaxed);
    ERRORED.store(0, Ordering::Relaxed);
    TERRAIN_HS_FORWARDED.store(0, Ordering::Relaxed);
    TERRAIN_DS_REPROJECTED.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    /// The names the bundle gives the particle and effect vertex shaders, and whether each takes the
    /// per-eye transform: the world-space clip writers do, the flares, glows, halos, and the
    /// tessellated permutations do not.
    #[test_case("particleeffect", true; "the plain sprite")]
    #[test_case("particleeffectblend", true; "the blended sprite")]
    #[test_case("particleeffectblendnormal", true; "the normal-mapped sprite")]
    #[test_case("particleeffectdepthonly", true; "the depth-only sprite")]
    #[test_case("particleeffectdistancelight", true; "the distance-lit sprite")]
    #[test_case("particleeffectdistancelightblend", true; "the blended distance-lit sprite")]
    #[test_case("particleeffecterosion", true; "the eroding sprite")]
    #[test_case("particleeffectnormal", true; "the normal sprite")]
    #[test_case("particleeffectrefraction", true; "the refracting sprite")]
    #[test_case("distortionparticle", true; "the distortion sprite")]
    #[test_case("meshparticle", true; "the mesh particle")]
    #[test_case("bulletsmoke", true; "the bullet smoke")]
    #[test_case("fxmeshfire", true; "the mesh fire")]
    #[test_case("particleeffectflare", false; "the flare")]
    #[test_case("particleeffectflareblend", false; "the blended flare")]
    #[test_case("particleeffecttess", false; "the tessellated sprite")]
    #[test_case("particleeffecttessblendnormal", false; "the tessellated blended sprite")]
    #[test_case("halo", false; "the light halo")]
    #[test_case("halomask", false; "the halo mask")]
    #[test_case("lensflare", false; "the lens flare")]
    #[test_case("lightglow", false; "the light glow")]
    #[test_case("fxaa", false; "the anti-aliasing pass")]
    #[test_case("particle", false; "a prefix of a family is not the family")]
    fn particle_families(name: &str, expected: bool) {
        assert_eq!(is_particle_family(name), expected, "{name}");
    }

    /// The names the bundle gives its domain shaders, and whether each is a particle's: every
    /// tessellated particle permutation and the distance-lit sprite are, the terrain and water are
    /// not.
    #[test_case("particleeffecttess", true; "the tessellated sprite")]
    #[test_case("particleeffecttessblendnormalshadowsoft", true; "a lit tessellated sprite")]
    #[test_case("particleeffecttesserosion", true; "the eroding tessellated sprite")]
    #[test_case("particleeffectdistancelight", true; "the distance-lit sprite")]
    #[test_case("volumetricterrain4", false; "the terrain patch")]
    #[test_case("nvwaterhighend", false; "the water")]
    #[test_case("particle", false; "a prefix of the family is not the family")]
    fn particle_domains(name: &str, expected: bool) {
        assert_eq!(is_particle_domain(name), expected, "{name}");
    }
}
