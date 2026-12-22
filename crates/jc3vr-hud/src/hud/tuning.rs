//! The HUD's tuning (`docs/mod/tuning.md`), read from four files: `data/hud/panel.toml` ([`HUD`]),
//! the floating panel's shape and follow, the cursor, the aim depth, the controls map's pointer and
//! zoom, the game's reticles, and the restart notice; `data/hud/hand_anchored.toml`
//! ([`HAND_ANCHORED`]), the body-anchored readouts and the controls summary's timing;
//! `data/hud/world_markers.toml` ([`WORLD_MARKERS`]), the world markers, the grip markers' labels,
//! the lost weapons' markers, and the grab hints; and `data/ui/panel.toml` ([`EGUI_PANEL_TUNING`]), the
//! debug panel's placement and pointer.

use std::time::Duration;

use glam::{Vec2, Vec3};
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range, vec3},
    data::Data,
    published::Window,
};
use jc3vr_gameplay::controllers::summary::config::{GlanceConfig, WristPlacement};
use serde::Deserialize;

use crate::hud::lost_weapons::MAX_TEXTURES;

jc3vr_core::data_file! {
    /// The HUD's tuning file.
    pub static HUD: HudTuning = "hud/panel.toml";
}

jc3vr_core::data_file! {
    /// The hand-anchored widgets' tuning file.
    pub static HAND_ANCHORED: HandAnchoredFile = "hud/hand_anchored.toml";
}

jc3vr_core::data_file! {
    /// The world markers' tuning file.
    pub static WORLD_MARKERS: WorldMarkersFile = "hud/world_markers.toml";
}

jc3vr_core::data_file! {
    /// The debug panel's placement tuning file.
    pub static EGUI_PANEL_TUNING: EguiPanelFile = "ui/panel.toml";
}

/// The readouts that ride on the hands, the guns, and the forearm: the ammunition counters, the
/// tether, the weapon cross, the wrist readouts, and the controls summary.
///
/// The hand-anchored tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandAnchoredFile {
    /// The readouts anchored to the hands, the guns, and the forearm.
    pub anchored: AnchoredTuning,
    /// The controls summary shown on a glance at the back of the off-hand.
    pub summary: SummaryTuning,
}

impl Data for HandAnchoredFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.anchored.validate()?;
        self.summary.validate()
    }
}

/// The markers drawn in the world: the game's markers for objectives, waypoints, and the like,
/// the grip markers' labels, the lost weapons' markers, and the grab hints.
///
/// The world markers tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldMarkersFile {
    /// How the game's markers for objectives, waypoints, and the like are placed in the world.
    pub world_markers: WorldMarkersTuning,
    /// The labels beside the markers on things a hand can grab.
    pub(crate) mark_labels: MarkLabelsTuning,
    /// The markers over the weapons the player let go of.
    pub lost_weapons: LostWeaponsTuning,
    /// The hints toward the lower corners of the view that say what a grip does. Their lengths are
    /// shares of the panel's height.
    pub grab_hint: GrabHintTuning,
}

impl Data for WorldMarkersFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.world_markers.validate()?;
        self.mark_labels.validate()?;
        self.lost_weapons.validate()?;
        self.grab_hint.validate()
    }
}

/// Where the debug panel floats, how big it is, and how it is grabbed and clicked.
///
/// The debug panel tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EguiPanelFile {
    /// The debug panel floating in the world.
    pub egui_panel: EguiPanelTuning,
}

impl Data for EguiPanelFile {
    fn validate(&self) -> Result<(), Invalid> {
        self.egui_panel.validate()
    }
}

/// The floating panel that carries the game's HUD and menus: its shape and follow, the cursor,
/// the aim depth, the map's controls, and the restart notice. A share is a fraction from 0 to 1.
///
/// The HUD's tuning file's root.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HudTuning {
    /// The floating panel's shape, sharpness, and follow.
    pub panel: PanelTuning,
    /// Full-screen UI with no world behind it, held in the room.
    pub(crate) room_panel: RoomPanelTuning,
    /// The darkening the pause menu lays over the scene.
    pub(crate) screen_dim: ScreenDimTuning,
    /// The mouse cursor drawn on the panel.
    pub cursor: CursorTuning,
    /// How the depth of what is aimed at is tracked and smoothed.
    pub aim: AimTuning,
    /// Pointing at and zooming the map with a controller.
    pub map: MapTuning,
    /// When the game's own reticles are hidden.
    pub(crate) game_reticle: GameReticleTuning,
    /// The notice in front of the head that says the game must restart for a changed controller
    /// setting to apply. Its offset is in the head's frame (+X right, +Y up, -Z ahead).
    pub(crate) restart_notice: RestartNoticeTuning,
}

impl Data for HudTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.panel.validate()?;
        self.room_panel.validate()?;
        millis("screen_dim.stale_ms", self.screen_dim.stale_ms)?;
        positive("cursor.size", self.cursor.size, 1.0)?;
        nonnegative("cursor.lift_m", self.cursor.lift_m, 1.0)?;
        self.aim.validate()?;
        self.map.validate()?;
        millis(
            "game_reticle.aim_max_age_ms",
            self.game_reticle.aim_max_age_ms,
        )?;
        self.restart_notice.validate()
    }
}

/// The floating panel's shape, sharpness, and follow.
///
/// See [`crate::hud`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanelTuning {
    /// The gameplay HUD's width over its height; one is square.
    ///
    /// The effective aspect for the frame (this, or the movies' 16:9 for full-screen UI) is the
    /// single source of truth for the HUD's shape: the render-target dimensions, the floating
    /// panel, the marker projection, and the Scaleform viewport all derive from it, so they cannot
    /// drift out of sync.
    pub(crate) hud_aspect: f32,
    /// How sharp the HUD is drawn, relative to the headset's resolution. Higher is sharper and
    /// costs more.
    ///
    /// The HUD render target's scale, applied to the geometric mean of the per-eye render
    /// resolution: the texture's longer axis is `render_scale * sqrt(eye_width * eye_height)`
    /// pixels, and the shorter axis follows from the effective aspect. The geometric mean, rather
    /// than the larger axis, keeps the HUD's pixel budget stable as the render target's shape
    /// changes: a per-eye target is much taller than it is wide, and keying off the longer axis
    /// would inflate the HUD for a shape the HUD does not share.
    pub(crate) render_scale: f32,
    /// How quickly the panel turns to follow the head, as a half-life in seconds. Lower is a
    /// snappier follow.
    pub(crate) follow_rotation_halflife_s: f32,
    /// How fast the head's turn has to be for the panel to take it as a cut and not follow it,
    /// degrees per second.
    ///
    /// A step of the follow's target faster than a head can turn, such as the game's camera cut at
    /// a respawn or the end of a fast travel, would swing the panel across the view. It is held
    /// still and fades out instead, jumps to the new target while dark, and fades back in.
    pub(crate) follow_snap_deg_per_s: f32,
    /// How long each leg of the fade around a cut takes, seconds.
    pub(crate) follow_cut_fade_s: f32,
    /// How the panel comes nearer while riding a vehicle.
    ///
    /// See [`crate::hud::depth`].
    pub(crate) depth_shift: DepthShiftTuning,
    /// How long the game's last measured safe area for the HUD stays in use without a newer one.
    ///
    /// A sampled stage safe area.
    pub(crate) stage_safe_area_stale_ms: u64,
}

impl PanelTuning {
    /// [`PanelTuning::stage_safe_area_stale_ms`] as a duration.
    pub(crate) fn stage_safe_area_stale(&self) -> Duration {
        Duration::from_millis(self.stage_safe_area_stale_ms)
    }

    fn validate(&self) -> Result<(), Invalid> {
        positive("panel.hud_aspect", self.hud_aspect, 10.0)?;
        positive("panel.render_scale", self.render_scale, 8.0)?;
        positive(
            "panel.follow_rotation_halflife_s",
            self.follow_rotation_halflife_s,
            10.0,
        )?;
        positive(
            "panel.follow_snap_deg_per_s",
            self.follow_snap_deg_per_s,
            100_000.0,
        )?;
        nonnegative("panel.follow_cut_fade_s", self.follow_cut_fade_s, 5.0)?;
        positive(
            "panel.depth_shift.near_distance_m",
            self.depth_shift.near_distance_m,
            100.0,
        )?;
        positive(
            "panel.depth_shift.halflife_s",
            self.depth_shift.halflife_s,
            10.0,
        )?;
        millis(
            "panel.stage_safe_area_stale_ms",
            self.stage_safe_area_stale_ms,
        )
    }
}

/// Full-screen UI with no world behind it, held in the room.
///
/// The boot, the legal screen, and the loads, shown as a quad layer in the tracking space (see
/// [`crate::hud::room`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoomPanelTuning {
    /// How far the gaze must be from the panel's centre for the panel to count as looked away
    /// from, degrees.
    pub(crate) replace_angle_deg: f32,
    /// How long the gaze must stay that far from the panel before the panel moves in front of the
    /// head again, seconds.
    pub(crate) replace_after_s: f32,
    /// How long each leg of the fade around that move takes, seconds. The panel also fades in
    /// from dark when it first appears.
    pub(crate) fade_s: f32,
    /// The width of the quad layer's image, pixels. The height follows from the panel's aspect.
    ///
    /// A layer sharper than the headset can show costs memory and is resampled with no gain, so
    /// this caps the HUD's own texture.
    pub(crate) texture_width_px: u32,
    /// How long the main menu's camera must go without a cut before the menu leaves the room,
    /// seconds.
    ///
    /// The main menu's first frames cut through other viewpoints before the camera settles on
    /// Rico's head; the menu stays in the room until then, so it latches in front of the settled
    /// view.
    pub(crate) menu_settle_s: f32,
    /// The longest the main menu is held in the room waiting for its camera to settle, seconds.
    pub(crate) menu_settle_max_s: f32,
    /// A camera turn faster than this between frames is a cut, not a turn of the head, degrees
    /// per second.
    pub(crate) menu_cut_deg_per_s: f32,
    /// A camera move faster than this between frames is a cut, not a step of the head, metres
    /// per second.
    pub(crate) menu_cut_mps: f32,
    /// The longest the panel is held off at the end of a load, waiting for the loading screen to
    /// close, seconds. Past it the panel comes back with whatever the game still draws.
    ///
    /// The game's own close takes a quarter of a second and the movie's unload; one that never
    /// finishes would otherwise keep the panel, and every menu on it, hidden.
    pub(crate) load_hold_max_s: f32,
}

impl RoomPanelTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive(
            "room_panel.replace_angle_deg",
            self.replace_angle_deg,
            180.0,
        )?;
        positive("room_panel.replace_after_s", self.replace_after_s, 600.0)?;
        nonnegative("room_panel.fade_s", self.fade_s, 5.0)?;
        positive("room_panel.menu_settle_s", self.menu_settle_s, 5.0)?;
        positive("room_panel.menu_settle_max_s", self.menu_settle_max_s, 30.0)?;
        positive(
            "room_panel.menu_cut_deg_per_s",
            self.menu_cut_deg_per_s,
            100_000.0,
        )?;
        positive("room_panel.menu_cut_mps", self.menu_cut_mps, 1000.0)?;
        positive("room_panel.load_hold_max_s", self.load_hold_max_s, 30.0)?;
        crate::hud::config::dimension("room_panel.texture_width_px", self.texture_width_px)
    }
}

/// The darkening the pause menu lays over the scene.
///
/// The pause movie's dims, drawn across each eye (see [`crate::hud::screen_dim`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScreenDimTuning {
    /// How long the scene stays dark after the pause menu last asked for it, milliseconds.
    ///
    /// The menu asks every frame it is up, so a longer wait only matters for a menu that stops
    /// updating, which would otherwise leave the world dark.
    pub(crate) stale_ms: u64,
}

/// How the panel comes nearer while riding a vehicle and goes back after.
///
/// How the panel distance follows the vehicle state (see [`crate::hud::depth`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DepthShiftTuning {
    /// How far away the panel floats while riding a vehicle, metres.
    pub(crate) near_distance_m: f32,
    /// How quickly the panel moves between its distances, as a half-life in seconds.
    pub(crate) halflife_s: f32,
}

/// The mouse cursor drawn on the panel.
///
/// The virtual mouse cursor (see [`crate::hud::cursor`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CursorTuning {
    /// The cursor's size, as a share of the panel's distance, so it looks the same size at any
    /// distance.
    ///
    /// The cursor's diameter, for a constant apparent (angular) size like the panel itself.
    pub size: f32,
    /// How far the cursor floats off the panel toward the eyes, metres, so it stands out from the
    /// menus beneath it.
    pub(crate) lift_m: f32,
}

/// How the depth of what is aimed at is tracked and smoothed, for what is drawn at the aim.
///
/// The aim depth (see [`crate::hud::aim`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AimTuning {
    /// The nearest aim depth taken, metres.
    pub(crate) min_depth_m: f32,
    /// The farthest aim depth taken, metres. Beyond it, depth cannot be told apart from infinity
    /// in the headset.
    pub(crate) max_depth_m: f32,
    /// The distance the aim depth eases back to while nothing has been aimed at recently, metres.
    pub(crate) rest_distance_m: f32,
    /// How long an aimed point stays in use, seconds. After that the depth eases back to rest
    /// and nothing counts as aimed at.
    ///
    /// Beyond this, the smoothed depth eases back to the caller's base distance and the aim point
    /// reads as none (the reticle is not targeting anything).
    pub(crate) stale_after_s: f32,
    /// How smoothly the aim depth follows, as a half-life in seconds.
    ///
    /// Long enough to swallow surface noise as the aim sweeps across geometry, short enough to
    /// track a real target change quickly.
    pub(crate) halflife_s: f32,
}

impl AimTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("aim.max_depth_m", self.max_depth_m, 10_000.0)?;
        range("aim.min_depth_m", self.min_depth_m, 0.0, self.max_depth_m)?;
        range(
            "aim.rest_distance_m",
            self.rest_distance_m,
            self.min_depth_m,
            self.max_depth_m,
        )?;
        nonnegative("aim.stale_after_s", self.stale_after_s, 10.0)?;
        positive("aim.halflife_s", self.halflife_s, 10.0)
    }
}

/// The debug panel floating in the world.
///
/// The interactive debug panel (see [`crate::hud::egui_panel`] and [`crate::hud::pointer`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EguiPanelTuning {
    /// How far in front of the head the panel is placed when it is summoned, metres.
    ///
    /// The panel's physical size is the one that gives it the apparent size
    /// [`scale`](EguiPanelTuning::scale) at this distance.
    pub(crate) summon_distance_m: f32,
    /// How big the panel looks where it is summoned; one is the comfortable baseline.
    ///
    /// The apparent-size multiplier at the summoning distance (see `crate::hud::panel_height`).
    pub scale: f32,
    /// The nearest a summoned or grabbed panel is placed, metres.
    pub min_distance_m: f32,
    /// The farthest the thumbstick pushes a grabbed panel along the hand's aim ray, metres.
    pub(crate) max_push_depth_m: f32,
    /// How fast a full thumbstick push moves a grabbed panel nearer or further, as a share of its
    /// distance per second, so it feels as quick at arm's length as across a room.
    pub(crate) push_rate_per_s: f32,
    /// How long a press on the panel may be held and still click, seconds.
    ///
    /// egui's [`max_click_duration`](egui::InputOptions::max_click_duration), while the panel is
    /// shown. egui's own default is under a second, which a deliberate press in the headset
    /// outlasts.
    pub(crate) click_duration_s: f64,
    /// How far the controller's pointer must move, as a share of the panel's size, before it takes
    /// over from the desktop mouse.
    ///
    /// Measured in panel UV from where the ray rested while the desktop owned the pointer.
    pub(crate) controller_move_uv: f32,
}

impl EguiPanelTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive(
            "egui_panel.summon_distance_m",
            self.summon_distance_m,
            100.0,
        )?;
        positive("egui_panel.scale", self.scale, 100.0)?;
        positive("egui_panel.max_push_depth_m", self.max_push_depth_m, 1000.0)?;
        range(
            "egui_panel.min_distance_m",
            self.min_distance_m,
            f32::EPSILON,
            self.max_push_depth_m,
        )?;
        positive("egui_panel.push_rate_per_s", self.push_rate_per_s, 100.0)?;
        positive(
            "egui_panel.click_duration_s",
            self.click_duration_s as f32,
            60.0,
        )?;
        nonnegative(
            "egui_panel.controller_move_uv",
            self.controller_move_uv,
            1.0,
        )
    }
}

/// Pointing at and zooming the map with a controller.
///
/// The controls map's pointer and stick zoom (see [`crate::controllers::map`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapTuning {
    /// How far the pointer may wander from a trigger press on the map, as a share of the panel's
    /// size, before the map sees it move. Too small and a click becomes a drag.
    ///
    /// Measured in panel UV. The map turns a held press into a drag once its cursor leaves the
    /// press point by a few stage pixels, and a hand-held ray moves further than that from tremor
    /// and from the trigger pull itself, so without the slop nearly every trigger pull would start
    /// a drag, and its release would end the drag instead of selecting.
    pub click_slop_uv: f32,
    /// How far the stick must be pushed to start zooming, from 0 to 1.
    pub(crate) zoom_engage: f32,
    /// How far back the stick must return before a new push counts, from 0 to 1. Keep it below
    /// the zoom push so a stick resting near it does not chatter.
    ///
    /// The gap to [`zoom_engage`](MapTuning::zoom_engage) is the hysteresis.
    pub(crate) zoom_release: f32,
    /// How long a held push waits before it repeats, milliseconds.
    pub(crate) zoom_repeat_delay_ms: u64,
    /// The interval between repeated steps while the push is held, milliseconds.
    pub(crate) zoom_repeat_interval_ms: u64,
}

impl MapTuning {
    /// [`MapTuning::zoom_repeat_delay_ms`] as a duration.
    pub(crate) fn zoom_repeat_delay(&self) -> Duration {
        Duration::from_millis(self.zoom_repeat_delay_ms)
    }

    /// [`MapTuning::zoom_repeat_interval_ms`] as a duration.
    pub(crate) fn zoom_repeat_interval(&self) -> Duration {
        Duration::from_millis(self.zoom_repeat_interval_ms)
    }

    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("map.click_slop_uv", self.click_slop_uv, 1.0)?;
        positive("map.zoom_engage", self.zoom_engage, 1.0)?;
        range("map.zoom_release", self.zoom_release, 0.0, self.zoom_engage)?;
        millis("map.zoom_repeat_delay_ms", self.zoom_repeat_delay_ms)?;
        millis("map.zoom_repeat_interval_ms", self.zoom_repeat_interval_ms)?;
        if self.zoom_repeat_interval_ms == 0 {
            return Err(Invalid(
                "map.zoom_repeat_interval_ms must be above zero".to_owned(),
            ));
        }
        Ok(())
    }
}

/// The readouts anchored to the hands, the guns, and the forearm.
///
/// The body-anchored readouts (see [`crate::hud::anchored`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchoredTuning {
    /// How far the forearm may jump against the head in a frame before the tether readout snaps
    /// instead of easing, metres.
    ///
    /// The readout eases in the head's frame, so the body's own travel, however fast, is no jump.
    pub snap_m: f32,
    /// How long an ammunition counter takes to fade out as the gun is raised to the eye, and back
    /// in, seconds.
    pub(crate) sight_fade_s: f32,
    /// Between which two steepnesses of looking down or up at an upright readout it turns from
    /// standing straight to facing the head. Values near one are near straight down or up.
    ///
    /// The range of the vertical component of the direction to the eye over which an upright
    /// quad's up blends from the world's up to the head's (`0.95` is about 18 degrees off vertical,
    /// `0.995` about 6).
    pub(crate) upright_blend: (f32, f32),
    /// The ammunition counter above each gun.
    pub ammo: AmmoTuning,
    /// The tether readout above the off-hand's forearm.
    pub tether: TetherTuning,
    /// The weapon selection cross.
    pub cross: CrossTuning,
    /// The readouts on the inside of the off-hand's wrist. Its offset is in the hand's grip frame:
    /// +X out of the palm and +Z back along the forearm.
    pub wrist: WristTuning,
    /// The health bar's trail.
    pub(crate) health_trail: HealthTrailTuning,
}

impl AnchoredTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("anchored.snap_m", self.snap_m, 10.0)?;
        nonnegative("anchored.sight_fade_s", self.sight_fade_s, 10.0)?;
        let (level, vertical) = self.upright_blend;
        range("anchored.upright_blend[0]", level, 0.0, 1.0)?;
        range(
            "anchored.upright_blend[1]",
            vertical,
            level + f32::EPSILON,
            1.0,
        )?;

        let ammo = &self.ammo;
        nonnegative("anchored.ammo.gun_clearance_m", ammo.gun_clearance_m, 1.0)?;
        nonnegative("anchored.ammo.clearance_m", ammo.clearance_m, 1.0)?;
        positive("anchored.ammo.width_m", ammo.width_m, 1.0)?;
        positive("anchored.ammo.halo_gain", ammo.halo_gain, 20.0)?;

        let tether = &self.tether;
        range("anchored.tether.back_m", tether.back_m, -1.0, 1.0)?;
        range("anchored.tether.clearance_m", tether.clearance_m, -1.0, 1.0)?;
        positive("anchored.tether.width_m", tether.width_m, 1.0)?;
        positive(
            "anchored.tether.follow_halflife_s",
            tether.follow_halflife_s,
            10.0,
        )?;

        positive("anchored.cross.width_m", self.cross.width_m, 1.0)?;
        nonnegative("anchored.cross.pull_m", self.cross.pull_m, 1.0)?;

        let wrist = &self.wrist;
        vec3("anchored.wrist.offset_m", wrist.offset_m, 1.0)?;
        positive("anchored.wrist.width_m", wrist.width_m, 1.0)?;
        validate_glance("anchored.wrist.glance", &wrist.glance)?;
        nonnegative("anchored.wrist.gap_m", wrist.gap_m, 1.0)?;
        positive(
            "anchored.wrist.grenades_height_m",
            wrist.grenades_height_m,
            1.0,
        )?;
        nonnegative("anchored.wrist.fade_s", wrist.fade_s, 10.0)?;
        nonnegative("anchored.wrist.after_damage_s", wrist.after_damage_s, 60.0)?;
        range("anchored.wrist.low_health", wrist.low_health, 0.0, 1.0)?;

        nonnegative(
            "anchored.health_trail.hold_s",
            self.health_trail.hold_s,
            10.0,
        )?;
        positive(
            "anchored.health_trail.drain_per_s",
            self.health_trail.drain_per_s,
            100.0,
        )
    }
}

/// The ammunition counter above a gun in a hand.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AmmoTuning {
    /// The gap between the top of the gun, its sights included, and the counter's figures, metres.
    ///
    /// Above the model's local top, measured along the rendered gun's up axis, to the lowest row the
    /// reserve's figures reach.
    pub(crate) gun_clearance_m: f32,
    /// The gap above the gun's middle when the gun's size is unknown, metres.
    ///
    /// Above the rendered gun's origin when its model box is unknown.
    pub clearance_m: f32,
    /// The counter's width, metres; its height follows the texture's aspect.
    pub width_m: f32,
    /// How dark and dense the halo behind the counter's figures is. Higher keeps it solid further
    /// out from the figures.
    ///
    /// How much stronger than the blurred coverage the halo is, as for the grab hint's
    /// (`grab_hint.halo_gain` in `hud/world_markers.toml`).
    pub(crate) halo_gain: f32,
}

/// The tether readout above the off-hand's forearm.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TetherTuning {
    /// How far back along the forearm from the wrist the readout sits, metres.
    pub back_m: f32,
    /// How far above the forearm the readout's lower edge sits, metres, straight up in the world.
    pub clearance_m: f32,
    /// The readout's width, metres; its height follows the cell's aspect.
    pub width_m: f32,
    /// How smoothly the readout follows the forearm, as a half-life in seconds.
    pub(crate) follow_halflife_s: f32,
}

/// The weapon selection cross, where the hand steering the weapon wheel was when it opened.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrossTuning {
    /// The cross's width, metres; its height follows the cell's aspect.
    pub width_m: f32,
    /// How far the cross is pulled from the hand toward the head, metres, so the hand does not
    /// cover it.
    pub pull_m: f32,
}

/// The health bar and the heat and grenade readouts on the inside of the off-hand's wrist.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WristTuning {
    /// Where the wrist panel's centre sits on the hand, metres: +X out of the palm, +Z back along
    /// the forearm.
    ///
    /// In the grip frame, mirrored on X between the hands, so +X is the palm side of either.
    pub offset_m: Vec3,
    /// The wrist panel's width, metres.
    pub width_m: f32,
    /// The glance at the inside of the wrist that shows the wrist readout.
    pub glance: GlanceConfig,
    /// The gap between the stacked readouts, metres.
    pub gap_m: f32,
    /// The grenade readout's height, metres; its width follows from it.
    ///
    /// Its width follows the cell's aspect. The readout is a narrow column of icons, so it is
    /// sized by its height rather than the wrist's width.
    pub(crate) grenades_height_m: f32,
    /// The wrist readout's fade in and out, seconds.
    pub(crate) fade_s: f32,
    /// How long the wrist readout shows on its own after damage, seconds.
    pub(crate) after_damage_s: f32,
    /// The share of health at and below which the wrist readout shows on its own and the bar
    /// reads as low.
    pub(crate) low_health: f32,
}

/// The trail behind the health bar: where the bar stood before the last hit, held briefly and then
/// drained toward the health.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HealthTrailTuning {
    /// How long the trail holds after a hit before draining, seconds.
    pub hold_s: f32,
    /// How fast the trail drains, as shares of full health per second.
    pub(crate) drain_per_s: f32,
}

/// How the game's markers are placed in the world in depth, so they sit on or in front of what
/// they mark.
///
/// The world markers drawn at their world points (see [`crate::hud::world_markers`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldMarkersTuning {
    /// The nearest a marker is drawn, metres.
    pub min_distance_m: f32,
    /// Surfaces nearer the eye than this are ignored when placing a marker, metres.
    ///
    /// The player's own gun and hands, and foliage brushing the head, would otherwise pull every
    /// marker behind them onto them.
    pub(crate) surface_min_m: f32,
    /// How far a surface-placed marker is pulled toward the eye from the surface, metres, so it is
    /// not coplanar with it.
    pub(crate) surface_pull_m: f32,
    /// A surface in front of a marker nearer than this share of the marker's distance moves the
    /// marker onto it.
    pub(crate) surface_engage: f32,
    /// A marker on a surface leaves it once the surface is further than this share of the
    /// marker's distance.
    pub(crate) surface_release: f32,
    /// How smoothly a marker's distance changes, as a half-life in seconds, so something
    /// flickering in front of it does not make it pop.
    pub(crate) depth_halflife_s: f32,
    /// The farthest a marker is placed, metres. A farther marker is drawn at this distance in its
    /// direction, where it already looks infinitely far.
    ///
    /// Its stereo disparity there is already indistinguishable from infinity.
    pub max_distance_m: f32,
    /// How long a marker's placement is remembered after it was last seen, seconds.
    pub(crate) forget_s: f32,
    /// How long a depth reading from the rendered image stays usable, seconds, after which the
    /// marker falls back to a ray test.
    ///
    /// A depth probe result; the fallback is the raycast.
    pub(crate) probe_ttl_s: f32,
    /// How long a ray test's result is kept, seconds.
    pub(crate) raycast_ttl_s: f32,
    /// How far apart the depth samples around a marker are taken, in pixels.
    ///
    /// The probe footprint's neighbour spacing, in depth-buffer pixels.
    pub(crate) probe_spread_px: f32,
    /// A surface counts as hiding a marker only when nearer than this share of the marker's
    /// distance, so the object the marker is on does not move it.
    pub(crate) block_fraction: f32,
    /// Half the field of view used to tell whether a marker is on screen when there is no
    /// headset, degrees.
    ///
    /// The half-angle of the classification field of view, used when no headset frame supplies
    /// one (the flat desktop).
    pub(crate) fallback_half_fov_deg: f32,
    /// How far inside the headset's view a marker must be to count as on screen, degrees, so a
    /// marker at the very edge of the lenses keeps its arrow.
    pub(crate) fov_inset_deg: f32,
}

impl WorldMarkersTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive(
            "world_markers.max_distance_m",
            self.max_distance_m,
            10_000.0,
        )?;
        range(
            "world_markers.min_distance_m",
            self.min_distance_m,
            f32::EPSILON,
            self.max_distance_m,
        )?;
        nonnegative("world_markers.surface_min_m", self.surface_min_m, 100.0)?;
        nonnegative("world_markers.surface_pull_m", self.surface_pull_m, 100.0)?;
        range(
            "world_markers.surface_engage",
            self.surface_engage,
            0.0,
            1.0,
        )?;
        range(
            "world_markers.surface_release",
            self.surface_release,
            self.surface_engage,
            1.0,
        )?;
        positive(
            "world_markers.depth_halflife_s",
            self.depth_halflife_s,
            10.0,
        )?;
        positive("world_markers.forget_s", self.forget_s, 60.0)?;
        positive("world_markers.probe_ttl_s", self.probe_ttl_s, 10.0)?;
        positive("world_markers.raycast_ttl_s", self.raycast_ttl_s, 60.0)?;
        nonnegative("world_markers.probe_spread_px", self.probe_spread_px, 64.0)?;
        range(
            "world_markers.block_fraction",
            self.block_fraction,
            0.0,
            1.0,
        )?;
        positive(
            "world_markers.fallback_half_fov_deg",
            self.fallback_half_fov_deg,
            89.0,
        )?;
        nonnegative("world_markers.fov_inset_deg", self.fov_inset_deg, 45.0)
    }
}

/// The labels beside the markers on things a hand can grab.
///
/// The grip markers' labels (see [`crate::hud::mark_labels`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MarkLabelsTuning {
    /// A label's height, metres.
    pub height_m: f32,
    /// The gap between the marker's edge and the label's lower edge, metres.
    pub gap_m: f32,
    /// How long the labels stay up without an update before they are hidden.
    ///
    /// How long a published list stays current without a newer one.
    pub stale_ms: u64,
}

impl MarkLabelsTuning {
    /// [`MarkLabelsTuning::stale_ms`] as a duration.
    pub fn stale(&self) -> Duration {
        Duration::from_millis(self.stale_ms)
    }

    fn validate(&self) -> Result<(), Invalid> {
        positive("mark_labels.height_m", self.height_m, 1.0)?;
        nonnegative("mark_labels.gap_m", self.gap_m, 1.0)?;
        millis("mark_labels.stale_ms", self.stale_ms)
    }
}

/// The markers over the weapons the player let go of.
///
/// See `crate::hud::lost_weapons`.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LostWeaponsTuning {
    /// A marker is not drawn this near the eye, metres: within reach the grip's own markers show
    /// the weapon.
    pub near_m: f32,
    /// How far beyond the near distance a marker takes to fade in, metres.
    ///
    /// Past [`near_m`](LostWeaponsTuning::near_m).
    pub(crate) fade_m: f32,
    /// The most markers drawn, the nearest first.
    pub(crate) max_drawn: usize,
    /// How tall a marker looks, as an angle in radians, so it keeps its size at any distance.
    pub(crate) angular_height: f32,
    /// How far above the weapon a marker's lower edge sits, metres.
    pub(crate) raise_m: f32,
    /// How long the markers stay up without an update before they are hidden.
    ///
    /// How long a published list stays current without a newer one.
    pub stale_ms: u64,
}

impl LostWeaponsTuning {
    /// [`LostWeaponsTuning::stale_ms`] as a duration.
    pub fn stale(&self) -> Duration {
        Duration::from_millis(self.stale_ms)
    }

    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("lost_weapons.near_m", self.near_m, 100.0)?;
        positive("lost_weapons.fade_m", self.fade_m, 100.0)?;
        if self.max_drawn > MAX_TEXTURES {
            return Err(Invalid(format!(
                "lost_weapons.max_drawn must be at most {MAX_TEXTURES}, got {}",
                self.max_drawn
            )));
        }
        positive("lost_weapons.angular_height", self.angular_height, 1.0)?;
        nonnegative("lost_weapons.raise_m", self.raise_m, 10.0)?;
        millis("lost_weapons.stale_ms", self.stale_ms)
    }
}

/// The hints toward the lower corners of the view that say what a grip does. Lengths are shares of
/// the panel's height.
///
/// The grab hints at the edge of the view (see [`crate::hud::grab_hint`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrabHintTuning {
    /// The height of a hint's icons' row.
    pub height: f32,
    /// Where a hint's icons' row is centred: how far toward the side edge and how far toward the
    /// bottom edge of the view both eyes see, as shares of the way from straight ahead. The
    /// headset shows less than the runtime reports, so these stay well short of one.
    ///
    /// Angles along the head's level and upright axes, as shares of the angles to the edges of the
    /// field the runtime reports for both eyes (see `crate::hud::grab_hint::field`). On the 18
    /// December take's headset, a half of each puts a hint about 21 degrees to the side and 24
    /// below straight ahead; the game's area name sits about 23 degrees to the left and 15 above.
    pub(crate) field_share: Vec2,
    /// The gap between two hints stacked on one side.
    pub gap: f32,
    /// How long a hint stays up without an update before it is hidden.
    ///
    /// How long a published hint stays current without a newer one: the input tick stopped
    /// publishing (a menu, or the weapon handling skipping its tick), so the hint no longer
    /// says what a grip does.
    pub stale_ms: u64,
    /// The hint's fade in and out, seconds.
    pub(crate) fade_s: f32,
    /// How dark and dense the halo behind a hint's icons and labels is. Higher keeps it solid
    /// further out from the marks.
    ///
    /// How much stronger than the blurred coverage the halo is, so it is dense next to the marks
    /// and fades out over its reach. The lost-weapon markers and the tags are painted with the
    /// same halo.
    pub(crate) halo_gain: f32,
    /// The opacity of the weapon coming out in a swap hint, against the weapon going in at full.
    pub(crate) outgoing_opacity: f32,
}

impl GrabHintTuning {
    /// [`GrabHintTuning::stale_ms`] as a duration.
    pub fn stale(&self) -> Duration {
        Duration::from_millis(self.stale_ms)
    }

    fn validate(&self) -> Result<(), Invalid> {
        positive("grab_hint.height", self.height, 1.0)?;
        range("grab_hint.field_share[0]", self.field_share.x, 0.0, 1.0)?;
        range("grab_hint.field_share[1]", self.field_share.y, 0.0, 1.0)?;
        nonnegative("grab_hint.gap", self.gap, 1.0)?;
        millis("grab_hint.stale_ms", self.stale_ms)?;
        nonnegative("grab_hint.fade_s", self.fade_s, 10.0)?;
        positive("grab_hint.halo_gain", self.halo_gain, 20.0)?;
        range(
            "grab_hint.outgoing_opacity",
            self.outgoing_opacity,
            0.0,
            1.0,
        )
    }
}

/// When the game's own reticles are hidden because the hands do the aiming.
///
/// The game's reticles' suppression (see [`crate::hud::game_reticle`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GameReticleTuning {
    /// How long after the hands last aimed a gun their aim still counts as recent, for hiding the
    /// reticle in a passenger seat.
    ///
    /// How long the aim's results count as recent after the aim's last update.
    pub(crate) aim_max_age_ms: u64,
}

impl GameReticleTuning {
    /// [`GameReticleTuning::aim_max_age_ms`] as a freshness window.
    pub(crate) fn aim_window(&self) -> Window {
        Window::from_millis(self.aim_max_age_ms)
    }
}

/// The controls summary shown on a glance at the back of the off-hand.
///
/// The controls summary on the off-hand's wrist (see [`crate::hud::summary_panel`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SummaryTuning {
    /// When a look at the back of the off-hand counts as a glance that shows the controls summary.
    pub glance: GlanceConfig,
    /// Where the controls summary sits on the off-hand. Its offset is in the hand's grip frame:
    /// -X out of the back of the hand and +Z back along the forearm.
    pub placement: WristPlacement,
    /// How long the summary shows on its own after Rico changes to a new way of moving, such as
    /// entering a vehicle.
    ///
    /// After the mode changes to one the player settles in.
    pub(crate) show_on_mode_change_ms: u64,
    /// How long the summary takes to fade in and out, seconds.
    pub(crate) fade_s: f32,
    /// How long each page stays while the summary is shown, seconds.
    pub(crate) page_dwell_s: f32,
    /// How long a trackpad touch must last before it pins the summary open, seconds.
    pub(crate) trackpad_pin_delay_s: f32,
}

impl SummaryTuning {
    /// [`SummaryTuning::show_on_mode_change_ms`] as a duration.
    pub(crate) fn show_on_mode_change(&self) -> Duration {
        Duration::from_millis(self.show_on_mode_change_ms)
    }

    fn validate(&self) -> Result<(), Invalid> {
        validate_glance("summary.glance", &self.glance)?;
        vec3("summary.placement.offset_m", self.placement.offset_m, 1.0)?;
        positive("summary.placement.width_m", self.placement.width_m, 1.0)?;
        millis(
            "summary.show_on_mode_change_ms",
            self.show_on_mode_change_ms,
        )?;
        nonnegative("summary.fade_s", self.fade_s, 10.0)?;
        positive("summary.page_dwell_s", self.page_dwell_s, 600.0)?;
        nonnegative(
            "summary.trackpad_pin_delay_s",
            self.trackpad_pin_delay_s,
            10.0,
        )
    }
}

/// The notice in front of the head that says the game must restart for a changed controller
/// setting to apply.
///
/// The restart notice (see [`crate::hud::restart_notice`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RestartNoticeTuning {
    /// The notice's width, metres.
    pub width_m: f32,
    /// Where the notice's centre sits from the head (+X right, +Y up, -Z ahead), metres: ahead,
    /// and low enough to leave the centre of the view clear.
    pub offset_m: Vec3,
}

impl RestartNoticeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("restart_notice.width_m", self.width_m, 10.0)?;
        vec3("restart_notice.offset_m", self.offset_m, 10.0)
    }
}

/// Check a glance's angles and times, under `path`.
fn validate_glance(path: &str, glance: &GlanceConfig) -> Result<(), Invalid> {
    nonnegative(
        &format!("{path}.view_cone_deg"),
        glance.view_cone_deg,
        180.0,
    )?;
    nonnegative(&format!("{path}.facing_deg"), glance.facing_deg, 180.0)?;
    nonnegative(
        &format!("{path}.hysteresis_deg"),
        glance.hysteresis_deg,
        90.0,
    )?;
    nonnegative(&format!("{path}.dwell_s"), glance.dwell_s, 10.0)?;
    nonnegative(&format!("{path}.linger_s"), glance.linger_s, 10.0)
}

/// The longest staleness window or repeat a value in milliseconds may give.
const MAX_MILLIS: u64 = 60_000;

/// Check that a time in milliseconds is at most [`MAX_MILLIS`].
fn millis(name: &str, value: u64) -> Result<(), Invalid> {
    if value > MAX_MILLIS {
        return Err(Invalid(format!(
            "{name} must be at most {MAX_MILLIS}, got {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(HUD.get().validate(), Ok(()));
        assert_eq!(HAND_ANCHORED.get().validate(), Ok(()));
        assert_eq!(WORLD_MARKERS.get().validate(), Ok(()));
        assert_eq!(EGUI_PANEL_TUNING.get().validate(), Ok(()));
    }
}
