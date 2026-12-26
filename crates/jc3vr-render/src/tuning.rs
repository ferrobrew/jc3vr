//! The render layer's tuning, read from the shipped `data/render/render.toml` ([`RENDER`]): the scope
//! lens's source staleness and depth test, the temporal resolve's weights, clipping, and rejection, the camera-cut test FSR
//! and the temporal resolve reset on, the cull camera's size-cull field of view, the spawn and
//! terrain detail budgets' scales, the ambient occlusion's working scale, the menu blur's far focus,
//! the near-eye stipple's band, the extra views' schedule and test view, the diagnostic log intervals,
//! and the size of the resource cache's handle table.

use jc3vr_core::{
    config::{Invalid, positive, range},
    data::Data,
};
use serde::Deserialize;

use crate::views::MAX_DRAWN;

jc3vr_core::data_file! {
    /// The render layer's tuning file.
    pub static RENDER: RenderTuning = "render/render.toml";
}

/// How the stereo rendering resolves, culls, and scales the game's effects for the headset. Lengths
/// are metres, angles degrees, and times milliseconds where the key says so.
///
/// The render layer's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderTuning {
    /// The image seen through a weapon's scope.
    pub(crate) scope_lens: ScopeLensTuning,
    /// The camera screen in the cabin of a vehicle without windows.
    pub(crate) cabin_screen: CabinScreenTuning,
    /// How the anti-aliasing blends each frame with the frames before it.
    pub taa: TaaTuning,
    /// When a jump of the camera counts as a cut, so the anti-aliasing and upscaling start afresh.
    pub(crate) camera_cut: CameraCutTuning,
    /// Which objects are drawn and spawned for the headset's wider view.
    pub culling: CullingTuning,
    /// How much terrain detail the headset's view can hold.
    pub terrain: TerrainTuning,
    /// The ambient occlusion, the soft shadowing in corners and creases.
    pub(crate) ssao: SsaoTuning,
    /// The volumetric fog.
    pub(crate) fog_volume: FogVolumeTuning,
    /// How the view crosses the surface of the water.
    pub(crate) waterline: WaterlineTuning,
    /// The blur behind the in-game menus.
    pub(crate) menu_blur: MenuBlurTuning,
    /// How the player's own body, wingsuit, and weapons turn see-through when they come too close
    /// to the eyes.
    pub(crate) near_stipple: NearStippleTuning,
    /// The extra views of the world, such as the picture in a scope.
    pub(crate) views: ViewsTuning,
    /// How often the diagnostic log lines are written.
    pub(crate) diagnostics: DiagnosticsTuning,
    /// How much the game's store of loaded resources has room for.
    pub(crate) resource_cache: ResourceCacheTuning,
}

impl RenderTuning {
    /// This tuning with another temporal resolve's weights, for a caller that stages a variant in
    /// the file's place ([`jc3vr_core::data::DataFile::replace`]).
    pub fn with_taa(self, taa: TaaTuning) -> Self {
        Self { taa, ..self }
    }
}

impl Data for RenderTuning {
    fn validate(&self) -> Result<(), Invalid> {
        if !(1..=1000).contains(&self.scope_lens.max_copy_age_ms) {
            return Err(Invalid(format!(
                "scope_lens.max_copy_age_ms must be in [1, 1000], got {}",
                self.scope_lens.max_copy_age_ms
            )));
        }
        range(
            "scope_lens.depth_tolerance_m",
            self.scope_lens.depth_tolerance_m,
            0.0,
            0.5,
        )?;
        self.cabin_screen.validate()?;
        range("taa.history_weight", self.taa.history_weight, 0.0, 0.99)?;
        range(
            "taa.motion_history_weight",
            self.taa.motion_history_weight,
            0.0,
            0.99,
        )?;
        positive("taa.clip_gamma", self.taa.clip_gamma, 8.0)?;
        positive("taa.clip_gamma_rest", self.taa.clip_gamma_rest, 8.0)?;
        positive("taa.current_sharpness", self.taa.current_sharpness, 64.0)?;
        range("taa.depth_tolerance", self.taa.depth_tolerance, 0.0, 1.0)?;
        positive("camera_cut.ndc", self.camera_cut.ndc, 2.0)?;
        range(
            "waterline.wave_slack_m",
            self.waterline.wave_slack_m,
            0.0,
            1.0,
        )?;
        range(
            "waterline.both_sides_m",
            self.waterline.both_sides_m,
            0.0,
            10.0,
        )?;
        range(
            "waterline.glow_depth_m",
            self.waterline.glow_depth_m,
            0.01,
            10.0,
        )?;
        range(
            "waterline.glow_reach_m",
            self.waterline.glow_reach_m,
            1.0,
            1000.0,
        )?;
        positive(
            "camera_cut.probe_depth_m",
            self.camera_cut.probe_depth_m,
            1000.0,
        )?;
        range(
            "culling.size_cull_fov_deg",
            self.culling.size_cull_fov_deg,
            1.0,
            179.0,
        )?;
        range(
            "culling.spawn_budget_scale",
            self.culling.spawn_budget_scale,
            1.0,
            8.0,
        )?;
        range(
            "terrain.detail_budget_scale",
            self.terrain.detail_budget_scale as f32,
            1.0,
            16.0,
        )?;
        range("ssao.resolution", self.ssao.resolution, 0.25, 1.0)?;
        range(
            "fog_volume.resolution",
            self.fog_volume.resolution,
            0.25,
            1.0,
        )?;
        range(
            "menu_blur.far_focus_m",
            self.menu_blur.far_focus_m,
            0.01,
            100.0,
        )?;
        range(
            "near_stipple.stippled_within_m",
            self.near_stipple.stippled_within_m,
            0.0,
            1.0,
        )?;
        range(
            "near_stipple.opaque_from_m",
            self.near_stipple.opaque_from_m,
            0.01,
            2.0,
        )?;
        if self.near_stipple.opaque_from_m <= self.near_stipple.stippled_within_m {
            return Err(Invalid(format!(
                "near_stipple.opaque_from_m ({}) must be beyond near_stipple.stippled_within_m ({})",
                self.near_stipple.opaque_from_m, self.near_stipple.stippled_within_m
            )));
        }
        range(
            "near_stipple.fsr_reactive",
            self.near_stipple.fsr_reactive,
            0.0,
            1.0,
        )?;
        range(
            "near_stipple.min_coverage",
            self.near_stipple.min_coverage,
            0.0,
            1.0,
        )?;

        range(
            "near_stipple.hand_whole_m",
            self.near_stipple.hand_whole_m,
            0.0,
            1.0,
        )?;
        range(
            "near_stipple.hand_none_m",
            self.near_stipple.hand_none_m,
            self.near_stipple.hand_whole_m + f32::EPSILON,
            2.0,
        )?;
        if !(1..=1000).contains(&self.views.max_age_frames) {
            return Err(Invalid(format!(
                "views.max_age_frames must be in [1, 1000], got {}",
                self.views.max_age_frames
            )));
        }
        range(
            "views.bounds_margin_m",
            self.views.bounds_margin_m,
            0.0,
            100.0,
        )?;
        range(
            "views.character_reach_m",
            self.views.character_reach_m,
            0.0,
            100.0,
        )?;
        range(
            "views.eye_match_share",
            self.views.eye_match_share,
            0.0,
            1.0,
        )?;
        range("views.steady_share", self.views.steady_share, 0.01, 1.0)?;
        range("views.steady_width", self.views.steady_width, 0.0, 10.0)?;
        if !(1..=MAX_DRAWN).contains(&self.views.per_frame) {
            return Err(Invalid(format!(
                "views.per_frame must be in [1, {MAX_DRAWN}], got {}",
                self.views.per_frame
            )));
        }
        if !(1..=1000).contains(&self.views.history_frames) {
            return Err(Invalid(format!(
                "views.history_frames must be in [1, 1000], got {}",
                self.views.history_frames
            )));
        }
        if !(1..=100).contains(&self.views.settling_readings) {
            return Err(Invalid(format!(
                "views.settling_readings must be in [1, 100], got {}",
                self.views.settling_readings
            )));
        }
        positive("views.shared_reach_m", self.views.shared_reach_m, 1000.0)?;
        range("views.test_fov_deg", self.views.test_fov_deg, 0.1, 170.0)?;
        for offset in self.views.test_offset_m {
            range("views.test_offset_m", offset, -100.0, 100.0)?;
        }
        if !(16..=4096).contains(&self.views.test_size_px) {
            return Err(Invalid(format!(
                "views.test_size_px must be in [16, 4096], got {}",
                self.views.test_size_px
            )));
        }
        positive(
            "diagnostics.views_interval_s",
            self.diagnostics.views_interval_s,
            3600.0,
        )?;
        positive(
            "diagnostics.cb13_interval_s",
            self.diagnostics.cb13_interval_s,
            3600.0,
        )?;
        positive(
            "diagnostics.shadow_refit_interval_s",
            self.diagnostics.shadow_refit_interval_s,
            3600.0,
        )?;
        positive(
            "diagnostics.single_pass_interval_s",
            self.diagnostics.single_pass_interval_s,
            3600.0,
        )?;
        positive(
            "diagnostics.stipple_unopened_s",
            self.diagnostics.stipple_unopened_s,
            3600.0,
        )?;
        if self.resource_cache.min_handles > 16_777_216 {
            return Err(Invalid(format!(
                "resource_cache.min_handles must be at most 16777216, got {}",
                self.resource_cache.min_handles
            )));
        }
        Ok(())
    }
}

/// The image seen through a weapon's scope.
///
/// The scope lens's source images and depth test (see [`crate::controllers::scope`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScopeLensTuning {
    /// How old an eye's copy of the view may be and still be shown in the scope, milliseconds. A
    /// frame or two at any usable frame rate.
    ///
    /// The other eye's copy is the previous frame's when the first eye is at the scope in two-pass
    /// stereo.
    pub(crate) max_copy_age_ms: u64,
    /// How much nearer the eye than the scope's glass a thing must be to cover the picture in it,
    /// metres, so that the gun's own glass, at the same place, does not.
    pub(crate) depth_tolerance_m: f32,
}

/// The camera screen in the cabin of a vehicle without windows.
///
/// How the screen and the room around it look (see [`crate::controllers::cabin_screen`]). Where each screen
/// is comes from the vehicles' own table.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CabinScreenTuning {
    /// How much nearer the eye than the screen a thing must be to cover it, metres, so that the dashboard
    /// the screen is set in does not.
    pub(crate) depth_tolerance_m: f32,
    /// How much light the walls give off in the dark, in a cabin that has none of its own, as a share of
    /// white.
    pub(crate) room_base: f32,
    /// How much of the light that reaches those walls from the screen they give back, as a fraction.
    /// Higher makes the cabin brighter in the colours of the picture.
    pub(crate) room_glow: f32,
    /// How much of the screen's light the driver and the wall behind him throw back into the cabin, as a
    /// fraction. Higher lifts the walls the screen does not shine on.
    pub(crate) room_bounce: f32,
    /// How bright the lamp behind the driver is in those cabins, as a share of white. The screen's glass
    /// mirrors it.
    pub(crate) room_lamp: f32,
    /// How much light a black part of the picture gives off, as a share of white.
    pub(crate) black_level: f32,
    /// How much of the cabin the screen's glass mirrors when looked at straight on, as a fraction.
    pub(crate) reflectance: f32,
    /// How much darker the picture is in its corners than in its middle, as a fraction.
    pub(crate) edge_darkening: f32,
    /// How large one of the screen's pixels is, metres. Larger shows the pixels from further away.
    pub(crate) pixel_m: f32,
    /// How dark the gaps between the screen's pixels are when seen from close by, as a fraction.
    pub(crate) pixel_grid: f32,
    /// How strong the camera's noise is in the dark, as a share of the screen's range.
    pub(crate) noise: f32,
    /// The exposure at which the noise begins, and the one at which it is at its full strength. The
    /// camera's exposure rises as the outside gets darker.
    pub(crate) noise_exposure: [f32; 2],
}

impl CabinScreenTuning {
    /// The look of a picture that was taken at `exposure`, with what sets a monitor apart from a window only
    /// when it is to have a `monitor_look`.
    pub(crate) fn of(self, exposure: f32, monitor_look: bool) -> Self {
        if !monitor_look {
            return Self {
                black_level: 0.0,
                reflectance: 0.0,
                edge_darkening: 0.0,
                pixel_grid: 0.0,
                noise: 0.0,
                ..self
            };
        }
        let [begins, full] = self.noise_exposure;
        let share = (exposure.max(f32::MIN_POSITIVE) / begins).ln() / (full / begins).ln();
        Self {
            noise: self.noise * share.clamp(0.0, 1.0),
            ..self
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        for (key, value, max) in [
            ("depth_tolerance_m", self.depth_tolerance_m, 0.5),
            ("room_base", self.room_base, 1.0),
            ("room_glow", self.room_glow, 10.0),
            ("room_bounce", self.room_bounce, 1.0),
            ("room_lamp", self.room_lamp, 1.0),
            ("black_level", self.black_level, 1.0),
            ("reflectance", self.reflectance, 1.0),
            ("edge_darkening", self.edge_darkening, 1.0),
            ("pixel_grid", self.pixel_grid, 1.0),
            ("noise", self.noise, 1.0),
        ] {
            range(&format!("cabin_screen.{key}"), value, 0.0, max)?;
        }
        range("cabin_screen.pixel_m", self.pixel_m, 1e-5, 0.1)?;
        let [begins, full] = self.noise_exposure;
        positive("cabin_screen.noise_exposure begin", begins, 1e6)?;
        positive("cabin_screen.noise_exposure full", full, 1e6)?;
        if full <= begins {
            return Err(Invalid(format!(
                "cabin_screen.noise_exposure must rise, got {begins} then {full}"
            )));
        }
        Ok(())
    }
}

/// How the anti-aliasing blends each frame with the frames before it.
///
/// The temporal resolve's weights, clipping, and rejection (see [`crate::fsr::taa`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaaTuning {
    /// How much of each pixel comes from the past frames when it is still, as a fraction. Higher
    /// averages more frames and shimmers less, but trails more after a change.
    ///
    /// The history's share of each resolved pixel at rest: the exponential blend's feedback, which
    /// sets how many frames the accumulation averages.
    pub history_weight: f32,
    /// How much of each pixel comes from the past frames when it moves fast, as a fraction. Lower
    /// ghosts less in motion.
    ///
    /// The history's share once the pixel moves by 16 pixels a frame or more, interpolated with the
    /// motion between the two.
    pub motion_history_weight: f32,
    /// How far a still pixel's past colour may stray from its neighbours' colours before it is
    /// pulled back. Lower reduces ghosting; higher keeps more fine detail.
    ///
    /// The half-size, in standard deviations, of the current neighbourhood's colour box the history
    /// is clipped to at rest, wider than in motion to keep sub-pixel detail the current frame's
    /// neighbourhood misses at some jitter offsets.
    pub clip_gamma_rest: f32,
    /// How sharply the current frame is rebuilt from the pixels around each one. Higher is sharper
    /// and shimmers more.
    ///
    /// The falloff of the kernel that reconstructs the current colour at the pixel's unjittered
    /// centre from its neighbourhood: a neighbour `d` pixels from that centre weighs
    /// `exp(-current_sharpness * d^2)`.
    pub current_sharpness: f32,
    /// How far a moving pixel's past colour may stray from its neighbours' colours before it is
    /// pulled back. Lower reduces ghosting; higher keeps more smoothing.
    ///
    /// The half-size, in standard deviations, of the current neighbourhood's colour box the history
    /// is clipped to while the pixel moves.
    pub clip_gamma: f32,
    /// How much a pixel's depth may change before its past colour is thrown away, as a fraction.
    /// Lower drops the past more readily where objects uncover what was behind them.
    ///
    /// The relative slack of the depth test that rejects a disoccluded history.
    pub depth_tolerance: f32,
}

/// When a jump of the camera counts as a cut, so the anti-aliasing and upscaling start afresh.
///
/// When FSR and the temporal resolve call a frame a camera cut and drop their history (see
/// `crate::fsr::camera_cut`).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CameraCutTuning {
    /// How far the view's centre may move across the screen between frames before it is a cut, in
    /// screen half-widths. Lower calls more frames cuts.
    ///
    /// Measured in NDC, where the screen spans from -1 to 1.
    pub ndc: f32,
    /// How far in front of the camera the point tracked for cuts sits, metres.
    ///
    /// The view depth of the near probe.
    pub(crate) probe_depth_m: f32,
}

/// How the view crosses the surface of the water.
///
/// See `crate::hooks::graphics_engine::post::waterline`.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WaterlineTuning {
    /// How far the waves as drawn may stand above the height the game measures at the eyes, metres.
    /// Too little shows the bottom without the water's fog for a moment as a wave comes over the
    /// eyes, and too much tints what stands in the trough of a wave near them.
    pub(crate) wave_slack_m: f32,
    /// How far from the surface of the water the eyes still see each side of it drawn on its own, metres. It
    /// must cover the error of the measured height and the waves right before the eyes; higher draws the water
    /// twice for longer.
    pub(crate) both_sides_m: f32,
    /// How deep below the waves the eyes have the whole of the glow of the water, metres. The glow comes up
    /// from nothing at the surface, so that it does not flicker as the waves pass over the eyes.
    pub(crate) glow_depth_m: f32,
    /// How far down the glow reaches at that depth, metres: at least the depth of the sea where one swims,
    /// or the last of it comes up at once.
    pub(crate) glow_reach_m: f32,
}

/// Which objects are drawn and spawned for the headset's wider view.
///
/// The visibility and spawn corrections for the headset's wider view (see the scene hooks'
/// `culling` module).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CullingTuning {
    /// The field of view used to decide when an object is too small to draw, degrees. Lower keeps
    /// more small and distant objects.
    ///
    /// The field of view the scene size-cull uses in place of the injected one on the main cull
    /// camera. The engine's screen-space size cull drops an object whose angular size
    /// falls below a threshold that scales with `tan(FOV/2)`, so the injected camera's wider field
    /// drops small and distant geometry and vehicle sub-meshes that flat JC3 draws; this restores
    /// flat-equivalent density.
    pub(crate) size_cull_fov_deg: f32,
    /// How many more vehicles and characters may be spawned, as a factor, so the wider view does not
    /// despawn the ones in front of the player.
    pub(crate) spawn_budget_scale: f32,
}

/// How much terrain detail the headset's view can hold.
///
/// The terrain's detail budgets (see [`crate::hooks::graphics_engine::terrain`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainTuning {
    /// How much more terrain detail may be kept than the game allows, as a factor, enough for the
    /// headset's field of view.
    ///
    /// The multiplier on the shipped detail-budget buffer sizes.
    pub(crate) detail_budget_scale: u32,
}

/// The ambient occlusion, the soft shadowing in corners and creases.
///
/// The screen-space ambient occlusion in stereo (see the screen hooks' `ssao` module).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SsaoTuning {
    /// The ambient occlusion's resolution as a fraction of the render size on each axis. Lower is
    /// faster and blurrier.
    ///
    /// The pass's working size. The pass packs the
    /// depth at that size and computes, blurs, and composites the occlusion from half of it.
    pub(crate) resolution: f32,
}

/// The volumetric fog.
///
/// The volumetric fog in stereo (see the screen hooks' `fog_volume` module).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FogVolumeTuning {
    /// The fog's resolution as a fraction of the render size on each axis. Lower is faster and
    /// blurrier.
    ///
    /// The fog's target size. The fog is marched at
    /// half of that size and upsampled to it against the depth, and the apply pass stretches the
    /// result over the scene.
    pub(crate) resolution: f32,
}

/// The blur behind the in-game menus.
///
/// The game's own depth-of-field blur behind a world-locked menu, which VR lets through (see the post
/// hooks' `post_effects` module).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MenuBlurTuning {
    /// The farthest the blur's far focus may lie behind a menu, metres: everything beyond it is
    /// blurred. Lower blurs the ground at the player's feet too; higher keeps more of the near world
    /// sharp.
    ///
    /// A menu whose own far focus lies farther (the pause menu's) is held to it.
    pub(crate) far_focus_m: f32,
}

/// How the player's own body, wingsuit, and weapons turn see-through when they come too close to
/// the eyes.
///
/// The near-eye stipple's band (see [`crate::hooks::graphics_engine::near_stipple`]): a screen door
/// over the player's geometry by its distance from each eye. A gun being aimed is left out of it.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NearStippleTuning {
    /// How close to the eye the player's geometry starts to turn see-through, metres. Higher starts
    /// the fade on a hand held up to look at, lower keeps it solid until it is nearly at the eyes.
    ///
    /// The distance from the eye beyond which every pixel is drawn.
    pub(crate) opaque_from_m: f32,
    /// How close to the eye the player's geometry is as see-through as it gets, metres. Below
    /// `opaque_from_m`.
    ///
    /// The distance from the eye within which only `min_coverage` of the pixels are drawn; the share
    /// drawn falls linearly from all of them at `opaque_from_m`.
    pub(crate) stippled_within_m: f32,
    /// How much of the player's geometry still shows at its closest, as a fraction. Lower sees more
    /// of the world through it; zero hides it entirely there.
    ///
    /// The share of the pixels the screen door keeps within `stippled_within_m`, in sixteenths of
    /// its 4x4 tile.
    pub(crate) min_coverage: f32,
    /// How far FSR follows the newest frame over the ones before it where the player's geometry is
    /// see-through, as a fraction. Higher smears it less in motion and shimmers more; zero leaves it
    /// to FSR.
    ///
    /// The value of FSR's reactive mask over whatever lies within `opaque_from_m`.
    pub(crate) fsr_reactive: f32,
    /// How far around the palm of a hand on an aimed gun nothing turns see-through, metres: a hand's
    /// length, so the fingers and the wrist stay whole.
    pub(crate) hand_whole_m: f32,
    /// How far from that palm the arm turns see-through as the rest of the body does, metres. Above
    /// `hand_whole_m`; the forearm fades between the two.
    pub(crate) hand_none_m: f32,
}

/// The extra views of the world, such as the picture in a scope.
///
/// The scheduler and the draw-list filter of [`crate::views`], and its test view.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewsTuning {
    /// How many views a frame draws at most. Each costs about as much as the scene does in its picture's
    /// size; with more asked for than this, they take turns.
    pub(crate) per_frame: usize,
    /// How long a view may wait behind more important ones before it is drawn ahead of them, frames.
    /// Higher favours the important view; lower keeps the others smoother.
    pub(crate) max_age_frames: u32,
    /// How far a model may reach beyond its bounds and still be drawn, metres. Higher keeps the limbs
    /// of moving characters at the edge of the picture; lower draws fewer models.
    ///
    /// Added to every bounding box the filter tests against a view's field.
    pub(crate) bounds_margin_m: f32,
    /// How much wider than its field a view's models are looked for, degrees to each side. Higher keeps
    /// the edge of a fast-moving view filled; lower costs less.
    ///
    /// The models are found while the frame is prepared, and the view follows the hand until it is drawn.
    pub(crate) own_margin_deg: f32,
    /// How far outside a closed cabin's walls a thing may be and still be drawn while the eyes are in there,
    /// metres. It must cover the way a fast vehicle makes in a frame; higher draws more that no one sees.
    pub(crate) enclosure_margin_m: f32,
    /// How far from where it stands a character reaches, metres, when it is given the detail a magnified
    /// view needs. Higher gives it to characters further outside the picture.
    ///
    /// Used by the character's level of detail in [`crate::hooks::graphics_engine`], which knows a
    /// character only by its position.
    pub(crate) character_reach_m: f32,
    /// How many frames old a view's last picture may be and still show in its reflections. Higher keeps the
    /// reflections of a view that is drawn seldom; lower drops them sooner after a view comes back.
    pub(crate) history_frames: u32,
    /// How much nearer or further than a view's surface what an eye sees at its place may be for the view to
    /// take the eye's reflection of it, as a share of the distance. Higher takes more, with reflections of
    /// the wrong thing at edges; lower leaves more of the ground with the sky's light alone.
    pub(crate) eye_match_share: f32,
    /// The share of a view's new picture in the blend with its last ones. Higher follows changes faster;
    /// lower leaves less shimmer on fine detail.
    pub(crate) steady_share: f32,
    /// How far from the average of the pixels about it a view's old picture may lie and still be blended
    /// in, in their standard deviations. Higher leaves less shimmer; lower leaves shorter trails behind what
    /// moves.
    pub(crate) steady_width: f32,
    /// How many readings a new view's exposure settles over before it follows the light as slowly as the
    /// eyes' does. Each at least halves how far off it is. Lower can leave a screen too bright at first.
    pub(crate) settling_readings: u32,
    /// How far out from its camera a view has to be inside the eyes' field to need no more of the world than
    /// they see, metres. Lower has the world picked for a scope that is held a little off.
    pub(crate) shared_reach_m: f32,
    /// The test view's vertical field of view, degrees.
    pub(crate) test_fov_deg: f32,
    /// How far to the left of straight ahead the test view looks, degrees. Half a turn looks behind the
    /// player, where the eyes see nothing.
    pub(crate) test_yaw_deg: f32,
    /// Where the test view's camera is from between the eyes, metres: to the right, up, and back along the
    /// way it looks. Far enough up puts it outside a vehicle the player sits in.
    pub(crate) test_offset_m: [f32; 3],
    /// The test view's width and height, pixels.
    pub(crate) test_size_px: u32,
}

/// How often the diagnostic log lines are written.
///
/// The single-pass vertex-constant upload's eye-matrix diagnostic (see
/// [`crate::stereo::single_pass::cb13`]), which otherwise logs on every call, the shadow cascade
/// refit summary (see [`crate::hooks::graphics_engine::render_pass`]), and the single-pass draw
/// split's per-frame summaries (see [`crate::stereo::single_pass`]), the extra views' walks (see
/// [`crate::views`]), and the wait before the near-eye stipple's coverage of a carried model is
/// reported missing.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiagnosticsTuning {
    /// How often the single-pass eye-matrix diagnostic is logged, seconds. Raising it gives fewer
    /// log lines; lowering it tracks the headset's cant and eye offsets more closely.
    pub(crate) cb13_interval_s: f32,
    /// How often the shadow-cascade refit summary is logged, seconds. Raising it gives fewer log
    /// lines; lowering it resolves individual refits more finely.
    pub(crate) shadow_refit_interval_s: f32,
    /// How often the single-pass draw split's summaries (each pass range's draw counts and the
    /// already-instanced draws) are logged for one frame, seconds. Raising it gives fewer log lines;
    /// lowering it samples the draw counts more often.
    pub(crate) single_pass_interval_s: f32,
    /// How often the cost of an extra view and the models it drew are logged while one is drawn,
    /// seconds. Raising it gives fewer log lines.
    pub(crate) views_interval_s: f32,
    /// How long a model the player carries is shown before it is logged that it has never turned
    /// see-through near the eyes, seconds. Raising it waits longer for the model to come into view.
    ///
    /// The near-eye stipple's coverage line (see [`crate::hooks::graphics_engine::near_stipple`]),
    /// logged once per model.
    pub(crate) stipple_unopened_s: f32,
}

/// How much the game's store of loaded resources has room for.
///
/// The table [`crate::hooks::resource_cache`] enlarges.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResourceCacheTuning {
    /// The fewest references to loaded resources the game has room for. It crashes when they run out,
    /// which its own number of them can while a distant place loads. Each takes 28 bytes. Read when the
    /// game starts.
    ///
    /// The game asks for its own number in
    /// [`m_MaxNumHandles`](jc3gi::game::ResourceCacheCreateParams::m_MaxNumHandles).
    pub(crate) min_handles: u32,
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(RENDER.get().validate(), Ok(()));
    }

    /// The camera's noise comes with the dark, and a picture without the monitor's look has none of it.
    #[test]
    fn a_monitor_is_noisy_at_night_alone() {
        let screen = RENDER.get().cabin_screen;
        let [begins, full] = screen.noise_exposure;
        assert_eq!(screen.of(begins * 0.5, true).noise, 0.0);
        assert_eq!(screen.of(0.0, true).noise, 0.0);
        assert_eq!(screen.of(full * 2.0, true).noise, screen.noise);
        let dusk = screen.of((begins * full).sqrt(), true).noise;
        assert!((dusk - screen.noise * 0.5).abs() < 1e-4, "{dusk}");
        let clear = screen.of(full, false);
        assert_eq!(
            (clear.noise, clear.pixel_grid, clear.reflectance),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(clear.room_glow, screen.room_glow);
    }
}
