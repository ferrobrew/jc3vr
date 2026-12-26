//! Whether the view is under the water, waves and all.
//!
//! The engine flags every pass drawn from under water
//! ([`m_CameraUnderwater`](RenderContextFlags::m_CameraUnderwater)), and the lighting then adds the fog of
//! the water to what lies below the surface. It compares the camera with the calm sea alone
//! ([`PostEffectsManager::IsUnderWater`]), and hands the lighting's shader the height of the calm sea too
//! while a wave covers the camera ([`RenderEngine::m_ActiveWaterPlaneLevel`]). A swimmer's eyes ride the
//! waves, a few centimetres from the surface. A crest passed over them without the fog, and showed the
//! bottom as through air, and as the head bobbed about the calm level the fog flickered.
//!
//! Both now go by the surface as it stands at the camera ([`water_level_at_camera`]), which the engine
//! measures every frame for other uses.
//!
//! The near edge of the picture is cut out of the water a little before the eye is under. So the lighting
//! has the fog from the moment the surface can reach that edge ([`light_from_under`]), in the colour it has
//! under water, since the engine blackens it for a camera that is above.
//!
//! The volumetric fog lights up the water around an eye below that height, and ends at that height for an
//! eye above it. So the glow came and went at once, and was missing under a crest, which shows at night. It
//! now comes up with the depth of the eye below the waves ([`fog_from_under`]).
//!
//! [`water_level_at_camera`]: jc3gi::water_patch_manager::get_water_level_at_camera

use detours_macro::detour;
use glam::Vec3;
use jc3gi::{
    graphics_engine::{
        graphics_engine::{RenderContext, RenderContextFlags},
        post_effects::PostEffectsManager,
        render_engine::RenderEngine,
    },
    landscape_manager::LandscapeManager,
    types::math::{Matrix4, Vector4},
    water_patch_manager::{get_average_water_level_at_camera, get_water_level_at_camera},
};
use re_utilities::hook_library::HookLibrary;

use crate::{
    hooks::graphics_engine::{config::POST_FX_CONFIG, upload_global_constants},
    stereo::single_pass::eye_camera,
    tuning::{RENDER, WaterlineTuning},
};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&IS_UNDER_WATER_BINDER)
}

/// The lighting's context and constants while it is drawn from under water, put back when this drops.
pub(crate) struct LitFromUnder {
    rc: *mut RenderContext,
    flags: RenderContextFlags,
    _rows: Staged,
}

impl Drop for LitFromUnder {
    fn drop(&mut self) {
        // SAFETY: per the contract of `light_from_under`, which made it.
        unsafe { (*self.rc).m_Flags = self.flags };
    }
}

/// The rows the engine had, put back when this drops.
pub(crate) struct Staged(WaterRows);

impl Drop for Staged {
    fn drop(&mut self) {
        self.0.stage();
    }
}

/// Have the lighting drawn with `rc` add the fog of the water as deep as the waves stand, while its view is
/// under the surface or cuts it, until the guard drops.
///
/// # Safety
///
/// `rc` is null, or live and used by this thread alone until the guard drops, which draws the frame.
pub(crate) unsafe fn light_from_under(rc: *mut RenderContext) -> Option<LitFromUnder> {
    if !POST_FX_CONFIG.query(|config| config.underwater_by_waves) {
        return None;
    }
    // SAFETY: per this function's contract.
    let context = unsafe { rc.as_mut() }?;
    if height(context) >= surface() + reach(context) {
        return None;
    }
    let rows = WaterRows::staged()?
        .under(calm_surface(), fog_colour()?)
        .stage()?;
    let flags = context.m_Flags;
    context.m_Flags |= RenderContextFlags::m_CameraUnderwater;
    Some(LitFromUnder {
        rc,
        flags,
        _rows: Staged(rows),
    })
}

/// Have the volumetric fog drawn with `rc` light up the water around a view by how deep below the waves it
/// is, until the guard drops.
///
/// # Safety
///
/// As [`light_from_under`].
pub(crate) unsafe fn fog_from_under(rc: *const RenderContext) -> Option<Staged> {
    if !POST_FX_CONFIG.query(|config| config.underwater_by_waves) {
        return None;
    }
    // SAFETY: per this function's contract.
    let context = unsafe { rc.as_ref() }?;
    let level = glow_level(
        height(context),
        surface(),
        reach(context),
        &RENDER.get().waterline,
    )?;
    WaterRows::staged()?.up_to(level).stage().map(Staged)
}

/// Whether the view `rc` draws is so near the surface of the water that it may see either side of it.
pub(crate) fn at_surface(rc: &RenderContext) -> bool {
    POST_FX_CONFIG.query(|config| config.underwater_by_waves)
        && (height(rc) - surface()).abs() < RENDER.get().waterline.both_sides_m
}

#[detour(
    address = jc3gi::graphics_engine::post_effects::PostEffectsManager::IsUnderWater_ADDRESS
)]
fn is_under_water(this: *const PostEffectsManager, rc: *const RenderContext) -> bool {
    // SAFETY: the engine passes the live context it is setting up.
    match unsafe { rc.as_ref() } {
        Some(context) if POST_FX_CONFIG.query(|config| config.underwater_by_waves) => {
            height(context) < surface()
        }
        _ => IS_UNDER_WATER.get().unwrap().call(this, rc),
    }
}

/// The height of the view `context` draws.
fn height(context: &RenderContext) -> f32 {
    context.m_RenderCameraPosition.data[1]
}

/// How far below the eye of the view the water may stand and still cut the near edge of its picture.
fn reach(context: &RenderContext) -> f32 {
    near_reach(&context.m_ProjectionF, context.CameraNear) + RENDER.get().waterline.wave_slack_m
}

/// The height of the water at the camera this frame.
fn surface() -> f32 {
    // SAFETY: a static of the game's, which one thread writes once a frame. A float is read whole.
    unsafe { std::ptr::read_volatile(get_water_level_at_camera()) }
}

/// The height the water has at the camera without its waves.
fn calm_surface() -> f32 {
    // SAFETY: as for `surface`.
    unsafe { std::ptr::read_volatile(get_average_water_level_at_camera()) }
}

/// The colour of the water's fog seen from under it, in the scene's range of light.
fn fog_colour() -> Option<Vec3> {
    // SAFETY: the landscape manager lives as long as a world is drawn, and owns its atmosphere. The colour
    // changes with the hour, and one torn between two updates is still one of the water's.
    let fog = unsafe { &LandscapeManager::get()?.m_Atmosphere.as_ref()?.m_Fog };
    Some(Vec3::from(fog.m_WaterFogBelowColor) * fog.m_HdrMultiplier)
}

/// The rows of the fragment `GlobalConstants` that hold the water, by [`WATER_ROWS`].
#[derive(Copy, Clone)]
struct WaterRows([Vector4; WATER_ROWS.len()]);

impl WaterRows {
    /// The rows as the engine has them.
    fn staged() -> Option<Self> {
        // SAFETY: the render engine singleton is live on the render thread during a pass.
        let engine = unsafe { RenderEngine::get() }?;
        Some(Self(WATER_ROWS.map(|row| engine.m_FPGlobalConstData[row])))
    }

    /// These rows for a view under water whose calm surface is at `calm` and whose fog is of `colour`. The
    /// density stays.
    ///
    /// The shader fogs what lies below the height it is given and a little above. That is the calm surface
    /// here whatever the wave, so that a wave under the eyes does not take the hull of a far boat or a
    /// shore for under water, and the bottom is below it all the same. It fogs nothing for an eye above that
    /// height, so the eye is given as just below. The shader has no other use for that row, and the distance
    /// it measures from there is off by no more than the wave is high.
    fn under(mut self, calm: f32, colour: Vec3) -> Self {
        let [eye, height, fog, tint] = &mut self.0;
        let level = calm - SHADER_BAND_M;
        height.data[3] = level;
        eye.data[1] = eye.data[1].min(level - JUST_UNDER_M);
        fog.data[..3].copy_from_slice(&colour.to_array());
        tint.data[..3].copy_from_slice(&colour.normalize_or_zero().to_array());
        self
    }

    /// These rows with the water standing up to `level`.
    fn up_to(mut self, level: f32) -> Self {
        self.0[1].data[3] = level;
        self
    }

    /// Give the shaders these rows, and return those they had. `None`, with nothing changed, when that
    /// cannot be.
    fn stage(self) -> Option<Self> {
        let had = Self::staged()?;
        // SAFETY: as in `staged`.
        let engine = unsafe { RenderEngine::get() }?;
        self.write(engine);
        if upload_global_constants(engine) {
            // The shaders that are drawn for both eyes at once read the camera's rows from there.
            eye_camera::sync(engine);
            return Some(had);
        }
        had.write(engine);
        None
    }

    fn write(self, engine: &mut RenderEngine) {
        for (row, value) in WATER_ROWS.into_iter().zip(self.0) {
            engine.m_FPGlobalConstData[row] = value;
        }
    }
}

/// The height to give the shader of the volumetric fog as the water's, for an eye at `eye` and water that
/// stands at `surface` there. `None` for an eye far enough above it, where the engine's own is right.
///
/// The shader stops at this height on its way to what lies below it, unless the eye is below it too. A height
/// below the eye thus lights up only so much of the water, and lowering it brings up the glow.
fn glow_level(eye: f32, surface: f32, reach: f32, tuning: &WaterlineTuning) -> Option<f32> {
    let depth = surface - eye;
    if depth <= -reach {
        return None;
    }
    let share = depth / tuning.glow_depth_m;
    if share >= 1.0 {
        return Some(surface + reach);
    }
    // Each step of the depth lights up a like share more of the water, as the eye sees it.
    let lit = (1.0 + tuning.glow_reach_m).powf(share.max(0.0)) - 1.0;
    // Below both eyes of a tilted head, or one alone would have the whole glow.
    Some(eye - reach - lit)
}

/// How far the corners of the near edge of a picture are from the eye, for a projection whose near plane is
/// `near` away.
fn near_reach(projection: &Matrix4, near: f32) -> f32 {
    // Half the width and half the height of the plane at a distance of one, on the longer side of an
    // off-axis projection.
    let half = |axis: usize| {
        let scale = projection.data[axis * 5];
        let centre = projection.data[8 + axis];
        (1.0 + centre.abs()) / scale.abs().max(f32::EPSILON)
    };
    let (x, y) = (half(0), half(1));
    near * (1.0 + x * x + y * y).sqrt()
}

/// The rows of the fragment `GlobalConstants` the lighting reads the water from: the camera's position, the
/// one whose last component is the water's height, the fog's colour and density, and the colour's direction.
const WATER_ROWS: [usize; 4] = [5, 7, 13, 44];
/// How far above the height it is given the shader still adds the fog.
const SHADER_BAND_M: f32 = 0.3;
/// Enough below a height for the shader to see it, at the precision of a height above the sea.
const JUST_UNDER_M: f32 = 0.01;

#[cfg(test)]
mod tests {
    use super::*;

    const CALM: f32 = 1024.0;

    #[test]
    fn the_near_edge_reaches_past_the_near_plane_and_further_off_the_axis() {
        let projection = |centre: f32| {
            let mut data = [0.0; 16];
            (data[0], data[5], data[8]) = (1.0, 1.0, centre);
            Matrix4 { data }
        };
        let straight = near_reach(&projection(0.0), 0.1);
        assert!((straight - 0.1 * 3.0f32.sqrt()).abs() < 1e-6, "{straight}");
        assert!(near_reach(&projection(0.25), 0.1) > straight);
    }

    fn rows(eye: f32) -> WaterRows {
        WaterRows(
            [
                [1.0, eye, 2.0, 0.0],
                [3.0, 4.0, 5.0, CALM + 0.4],
                [0.0, 0.0, 0.0, 0.03],
                [0.0; 4],
            ]
            .map(|data| Vector4 { data }),
        )
    }

    #[test]
    fn a_blackened_fog_has_its_colour_back_and_keeps_its_density() {
        let [_, _, fog, tint] = rows(CALM).under(CALM, Vec3::new(0.0, 0.3, 0.4)).0;
        assert_eq!(fog.data, [0.0, 0.3, 0.4, 0.03]);
        assert_eq!(tint.data[3], 0.0);
        assert!((tint.data[1] - 0.6).abs() < 1e-6 && (tint.data[2] - 0.8).abs() < 1e-6);
    }

    const TUNING: WaterlineTuning = WaterlineTuning {
        wave_slack_m: 0.1,
        both_sides_m: 0.5,
        glow_depth_m: 0.5,
        glow_reach_m: 100.0,
    };
    const REACH: f32 = 0.13;

    #[test]
    fn the_glow_comes_up_without_a_step_as_the_eye_goes_down() {
        let level = |depth: f32| glow_level(CALM - depth, CALM, REACH, &TUNING);
        assert_eq!(level(-REACH - 0.01), None);
        // Where the engine's own height gives way, it is the surface, as the engine has it.
        assert!((level(-REACH + 0.001).unwrap() - CALM).abs() < 0.01);
        let lit = |depth: f32| CALM - depth - level(depth).unwrap();
        let steps: Vec<f32> = (-12..50).map(|cm| lit(cm as f32 / 100.0)).collect();
        assert!(steps.windows(2).all(|pair| pair[1] >= pair[0] - 1e-3));
        assert!(steps.windows(2).all(|pair| pair[1] <= pair[0] * 1.2 + 0.1));
        assert!(steps[61] > 80.0, "{}", steps[61]);
    }

    #[test]
    fn both_eyes_of_a_tilted_head_are_on_the_same_side_of_the_glows_height() {
        for depth in [-0.1, 0.0, 0.2, 0.49, 0.5, 3.0] {
            let eye = CALM - depth;
            let level = glow_level(eye, CALM, REACH, &TUNING).unwrap();
            assert_eq!(eye - 0.03 > level, eye + 0.03 > level, "{depth}");
        }
    }

    #[test]
    fn raising_the_water_leaves_the_rest_of_the_rows() {
        let (had, raised) = (rows(CALM).0, rows(CALM).up_to(CALM + 0.7).0);
        assert_eq!(raised[1].data, [3.0, 4.0, 5.0, CALM + 0.7]);
        for row in [0, 2, 3] {
            assert_eq!(raised[row].data, had[row].data);
        }
    }

    #[test]
    fn the_shader_fogs_up_to_the_calm_surface_for_an_eye_on_a_crest_and_a_deep_one() {
        for eye in [CALM + 0.9, CALM - 6.0] {
            let [camera, height, ..] = rows(eye).under(CALM, Vec3::ONE).0;
            assert_eq!(height.data[3] + SHADER_BAND_M, CALM);
            assert!(camera.data[1] < height.data[3], "{eye}");
            assert_eq!([camera.data[0], camera.data[2]], [1.0, 2.0]);
        }
        assert_eq!(
            rows(CALM - 6.0).under(CALM, Vec3::ONE).0[0].data[1],
            CALM - 6.0
        );
    }
}
