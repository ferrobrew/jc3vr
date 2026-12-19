//! The HUD's side of the room-locked panel: when full-screen UI with no world behind it is held in
//! the room as a quad layer, and what the post-draw does for it.
//!
//! The boot, the legal screen, and the loads are shown by the VR runtime's quad layer
//! ([`jc3vr_view::vr::room_panel`]), which the runtime composites at the display's rate through
//! the stalls of a load. The view crate asks [`request`] each rendered frame whether the panel is
//! wanted and how it is laid out. While it is, the post-draw copies the HUD's texture into the
//! quad's image and draws the panel into the eye images through each eye's located view, so the
//! recording and the desktop mirror show what the headset shows.
//!
//! Two edges of a load are handled here too. When the frontend's main menu first puts the world
//! behind the UI, the camera cuts through other viewpoints for a few frames before it settles on
//! Rico's head, so the room panel holds the UI until the camera has gone a moment without a cut
//! ([`MenuSettle`]); the floating panel then latches in front of the settled view. And when a load
//! ends in play, the game keeps drawing the loading screen for its timed close
//! ([`LoadUI::m_DeactivateTime`]), which the floating panel would show over the world, so the
//! panel is held off until the loading screen is gone ([`loading_screen_lingers`]).

use std::{
    ptr::addr_of,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

use glam::{Quat, Vec3};
use jc3gi::{
    graphics_engine::{device::Device, texture::Texture},
    ui::{load_ui::LoadUI, overlay_ui::UIBaseState},
};
use jc3vr_core::{clean_view, hooks::in_gameplay};
use jc3vr_view::{
    hooks::camera::world_ticks,
    hud::{
        panel::{note_panel, publish_panel},
        render_camera_pose,
    },
    stereo::{dispatch::first_ui_eye, layout::collapse_active},
    vr::room_panel::{Layout, ReplacePolicy, RoomFrame, RoomRequest, RoomSource, blit_room},
};
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext;

use crate::hud::{
    atlas,
    config::HUD_CONFIG,
    panel_height, reticle,
    state::{self, HudState, PanelPlacement},
    tuning::{HUD, RoomPanelTuning},
    world_markers,
};

/// The room panel's source, which the HUD registers with the view crate.
pub(crate) static SOURCE: RoomSource = RoomSource { request };

/// Whether the loading screen is still drawn in play: a load that has ended arms the screen's timed
/// close, and until it runs out, and while the screen's movie unloads, the game draws the loading
/// movie into the UI the floating panel shows. A loading screen the mission system holds in play
/// has no timed close and is not counted. Any thread; the fields are read as plain values, so a
/// frame's lag is the worst a torn read costs.
pub(crate) fn loading_screen_lingers() -> bool {
    if !in_gameplay() {
        return false;
    }
    // SAFETY: the loading screen is the game's singleton or absent. Its state is read as its
    // integer, so a value outside the enum cannot be observed as one.
    let Some((current, close_s)) = (unsafe {
        LoadUI::get().map(|load| {
            (
                addr_of!(load.base.m_Current).cast::<i32>().read_volatile(),
                addr_of!(load.m_DeactivateTime).read_volatile(),
            )
        })
    }) else {
        return false;
    };
    let lingers = lingering(current, close_s);
    if LINGERING.swap(lingers, Ordering::Relaxed) != lingers {
        if lingers {
            tracing::info!(
                target: "hud",
                close_s,
                "hud: the loading screen is still drawn in play; the panel is held off until it \
                 is gone"
            );
        } else {
            tracing::info!(target: "hud", "hud: the loading screen is gone; the panel is back");
        }
        note_panel("loading screen", || format!("lingers={lingers}"));
    }
    lingers
}

/// Whether a loading screen in the state `current`, with `close_s` left on its timed close, is the
/// leftover of a load that has ended.
fn lingering(current: i32, close_s: f32) -> bool {
    match current {
        c if c == UIBaseState::DEACTIVATING as i32 => true,
        c if c == UIBaseState::ACTIVATING as i32 || c == UIBaseState::ACTIVE as i32 => {
            close_s > 0.0
        }
        _ => false,
    }
}

/// The panel to hold in the room this frame, or `None` while the world is behind the UI, the HUD is
/// not redirected into its texture, or the clean view hides the panel.
fn request() -> Option<RoomRequest> {
    let cfg = *HUD_CONFIG.lock();
    if !cfg.redirect || !cfg.room_panel || clean_view::hides_everything() {
        return None;
    }
    let tuning = &HUD.get().room_panel;
    if world_ticks() && !menu_settling(tuning) {
        return None;
    }
    let (texture_width, texture_height) = state::applied_redirect()?.texture;
    let aspect = texture_width as f32 / texture_height.max(1) as f32;
    let width = texture_width.min(tuning.texture_width_px).max(1);
    let height = ((width as f32 / aspect).round() as u32).max(1);
    Some(RoomRequest {
        height_m: panel_height(cfg.panel_scale, cfg.distance, aspect),
        aspect,
        texture_px: (width, height),
        layout: Layout {
            distance_m: cfg.distance,
            replace: ReplacePolicy {
                look_away_deg: tuning.replace_angle_deg,
                look_away_s: tuning.replace_after_s,
                fade_s: tuning.fade_s,
            },
        },
    })
}

/// Whether the frontend's main menu has just put the world behind the UI and its camera has not
/// settled, so the UI stays in the room. Logs when the hold ends. Game thread, once per rendered
/// frame.
fn menu_settling(tuning: &RoomPanelTuning) -> bool {
    let frontend_world = !in_gameplay();
    let mut settle = MENU_SETTLE.lock();
    let now = Instant::now();
    let dt = settle
        .last_update
        .replace(now)
        .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
    let params = MenuSettleParams::from(tuning);
    let outcome = settle
        .state
        .step(frontend_world, render_camera_pose(), dt, &params);
    if let Step::Released {
        held_s,
        cuts,
        settled,
    } = outcome
    {
        if settled {
            tracing::info!(
                target: "hud",
                held_s,
                cuts,
                "hud: the main menu's camera settled; the UI leaves the room in front of it"
            );
        } else {
            tracing::warn!(
                target: "hud",
                held_s,
                cuts,
                "hud: the main menu's camera did not settle within the hold; the UI leaves the room"
            );
        }
        note_panel("menu settle", || {
            format!("held_s={held_s:.2} cuts={cuts} settled={settled}")
        });
    }
    outcome.holds()
}

/// What the main menu's settle is tuned by.
#[derive(Copy, Clone, Debug, PartialEq)]
struct MenuSettleParams {
    /// How long the camera must go without a cut, seconds.
    settle_s: f32,
    /// The longest the UI is held, seconds.
    max_hold_s: f32,
    /// A camera turn faster than this is a cut, degrees per second.
    cut_deg_per_s: f32,
    /// A camera move faster than this is a cut, metres per second.
    cut_mps: f32,
}

impl From<&RoomPanelTuning> for MenuSettleParams {
    fn from(tuning: &RoomPanelTuning) -> Self {
        Self {
            settle_s: tuning.menu_settle_s,
            max_hold_s: tuning.menu_settle_max_s,
            cut_deg_per_s: tuning.menu_cut_deg_per_s,
            cut_mps: tuning.menu_cut_mps,
        }
    }
}

/// The main menu's settle: from the frame the world first ticks behind the frontend, the UI is held
/// in the room until the camera has gone [`settle_s`](MenuSettleParams::settle_s) without a cut,
/// or for at most [`max_hold_s`](MenuSettleParams::max_hold_s). It holds once per stay in the
/// frontend.
#[derive(Debug, Default)]
struct MenuSettle {
    /// How long the current stay has held the UI, seconds; `None` outside the frontend.
    held_s: Option<f32>,
    /// How long the camera has gone without a cut, seconds.
    quiet_s: f32,
    /// The camera's pose at the last step.
    last_pose: Option<(Vec3, Quat)>,
    /// The cuts seen in this hold.
    cuts: u32,
    /// Whether this stay's hold has ended.
    released: bool,
}

/// What a step of the settle decided.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Step {
    /// No hold: outside the frontend, or this stay's hold has ended.
    Idle,
    /// The UI stays in the room.
    Holding,
    /// The hold ended this step, after `held_s`, with `cuts` cuts; `settled` is false when it ran
    /// out instead.
    Released {
        held_s: f32,
        cuts: u32,
        settled: bool,
    },
}

impl Step {
    fn holds(self) -> bool {
        self == Self::Holding
    }
}

impl MenuSettle {
    const fn new() -> Self {
        Self {
            held_s: None,
            quiet_s: 0.0,
            last_pose: None,
            cuts: 0,
            released: false,
        }
    }

    /// Advance by `dt` seconds with the camera at `pose`, while `frontend_world` says whether the
    /// world ticks behind the frontend's UI.
    fn step(
        &mut self,
        frontend_world: bool,
        pose: Option<(Vec3, Quat)>,
        dt: f32,
        params: &MenuSettleParams,
    ) -> Step {
        if !frontend_world {
            *self = Self::new();
            return Step::Idle;
        }
        if self.released {
            return Step::Idle;
        }
        let held_s = self.held_s.map_or(0.0, |held| held + dt);
        self.held_s = Some(held_s);
        let previous = std::mem::replace(&mut self.last_pose, pose);
        match (previous, pose) {
            (Some((from, from_rotation)), Some((to, to_rotation))) if dt > 1e-4 => {
                let turn = from_rotation.angle_between(to_rotation).to_degrees() / dt;
                let travel = from.distance(to) / dt;
                if turn > params.cut_deg_per_s || travel > params.cut_mps {
                    self.cuts += 1;
                    self.quiet_s = 0.0;
                } else {
                    self.quiet_s += dt;
                }
            }
            (_, None) => self.quiet_s = 0.0,
            _ => {}
        }
        let settled = self.quiet_s >= params.settle_s;
        if settled || held_s >= params.max_hold_s {
            self.released = true;
            return Step::Released {
                held_s,
                cuts: self.cuts,
                settled,
            };
        }
        Step::Holding
    }
}

/// The main menu's settle state and the instant of its last step.
struct SettleClock {
    state: MenuSettle,
    last_update: Option<Instant>,
}

static MENU_SETTLE: Mutex<SettleClock> = Mutex::new(SettleClock {
    state: MenuSettle::new(),
    last_update: None,
});

/// Whether the panel was last held off for a lingering loading screen, so each change logs once.
static LINGERING: AtomicBool = AtomicBool::new(false);

/// The post-draw for a frame that holds the panel in the room: on the first UI eye, copy the HUD's
/// texture into the quad's image; on every eye, draw the panel into the eye image through that
/// eye's located view. The caller holds the engine context mutex.
pub(super) fn draw(
    hud: &mut HudState,
    context: &ID3D11DeviceContext,
    device: &Device,
    target: &Texture,
    eye: usize,
    room: &RoomFrame,
) {
    if first_ui_eye(eye) {
        stand_down(hud);
        log_placement(hud);
        if let Some(srv) = hud.redirected_color_srv() {
            // SAFETY: the post-draw hook holds the engine context mutex, and `device` and
            // `context` are the live engine device and immediate context.
            unsafe { blit_room(device, context, &srv, room.opacity) };
        }
    }
    hud.draw_room_panel(context, device, target, room, eye);
    if !collapse_active() || eye == 1 {
        hud.clear(context);
    }
}

/// The post-draw for a frame whose UI still holds a load's leftover loading screen
/// ([`loading_screen_lingers`]): nothing of the panel is drawn, and its texture is cleared for the
/// next frame. The caller holds the engine context mutex.
pub(super) fn hold_off(hud: &mut HudState, context: &ID3D11DeviceContext, eye: usize) {
    if first_ui_eye(eye) {
        stand_down(hud);
    }
    if !collapse_active() || eye == 1 {
        hud.clear(context);
    }
}

/// The floating panel and the world-space pieces drawn with it stand down for a frame they do not
/// show: they have nothing to draw against, and the pointer has no panel to hit. The follow starts
/// afresh, and fades in, when the panel is next shown.
fn stand_down(hud: &mut HudState) {
    hud.hold_in_room();
    hud.clear_panel_corners();
    hud.set_cursor_corners(None);
    publish_panel(None);
    world_markers::clear_frame();
    atlas::clear_frame();
    reticle::clear_frame();
}

/// Log the panel's move into the room.
fn log_placement(hud: &mut HudState) {
    if let Some(previous) = hud.set_placement(PanelPlacement::Room) {
        tracing::info!(
            target: "hud",
            from = ?previous,
            "hud: the panel is held in the room as a quad layer"
        );
        note_panel("placement", || {
            format!("{previous:?} -> {:?}", PanelPlacement::Room)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PARAMS: MenuSettleParams = MenuSettleParams {
        settle_s: 0.3,
        max_hold_s: 2.0,
        cut_deg_per_s: 720.0,
        cut_mps: 5.0,
    };
    const DT: f32 = 1.0 / 75.0;

    fn pose(x: f32, yaw_deg: f32) -> Option<(Vec3, Quat)> {
        Some((
            Vec3::new(x, 1.7, 0.0),
            Quat::from_rotation_y(yaw_deg.to_radians()),
        ))
    }

    /// Step `settle` with `pose` until it stops holding, returning the frames held and the last step.
    fn run(settle: &mut MenuSettle, pose: impl Fn(u32) -> Option<(Vec3, Quat)>) -> (u32, Step) {
        for frame in 0..1000 {
            let step = settle.step(true, pose(frame), DT, &PARAMS);
            if !step.holds() {
                return (frame, step);
            }
        }
        panic!("the settle never released");
    }

    #[test]
    fn a_still_camera_is_released_after_the_settle() {
        let mut settle = MenuSettle::new();
        let (frames, step) = run(&mut settle, |_| pose(0.0, 0.0));
        assert!(
            matches!(
                step,
                Step::Released {
                    cuts: 0,
                    settled: true,
                    ..
                }
            ),
            "{step:?}"
        );
        assert_eq!(frames, (PARAMS.settle_s / DT).ceil() as u32);
    }

    #[test]
    fn head_motion_is_not_a_cut() {
        let mut settle = MenuSettle::new();
        let (_, step) = run(&mut settle, |frame| {
            pose(frame as f32 * 0.01, frame as f32 * 2.0)
        });
        assert!(
            matches!(
                step,
                Step::Released {
                    cuts: 0,
                    settled: true,
                    ..
                }
            ),
            "{step:?}"
        );
    }

    #[test]
    fn cuts_restart_the_settle() {
        let mut settle = MenuSettle::new();
        // The menu's first frames: a jump of metres, then turns of tens of degrees a frame.
        let cut = |frame: u32| match frame {
            0..3 => pose(0.0, 0.0),
            3 => pose(2.5, 0.0),
            4 | 5 => pose(2.5, frame as f32 * 25.0),
            _ => pose(2.5, 125.0),
        };
        let (frames, step) = run(&mut settle, cut);
        let Step::Released {
            cuts,
            settled,
            held_s,
        } = step
        else {
            panic!("{step:?}");
        };
        assert_eq!((cuts, settled), (3, true));
        assert!(frames > 5 && held_s > PARAMS.settle_s, "{frames} {held_s}");
    }

    #[test]
    fn a_camera_that_never_settles_is_released_at_the_limit() {
        let mut settle = MenuSettle::new();
        let (_, step) = run(&mut settle, |frame| pose((frame % 2) as f32 * 3.0, 0.0));
        let Step::Released {
            settled, held_s, ..
        } = step
        else {
            panic!("{step:?}");
        };
        assert!(!settled);
        assert!((PARAMS.max_hold_s..PARAMS.max_hold_s + 2.0 * DT).contains(&held_s));
    }

    #[test]
    fn the_hold_runs_once_per_stay_in_the_frontend() {
        let mut settle = MenuSettle::new();
        run(&mut settle, |_| pose(0.0, 0.0));
        assert_eq!(settle.step(true, pose(5.0, 90.0), DT, &PARAMS), Step::Idle);
        assert_eq!(settle.step(false, pose(5.0, 90.0), DT, &PARAMS), Step::Idle);
        assert_eq!(
            settle.step(true, pose(5.0, 90.0), DT, &PARAMS),
            Step::Holding,
            "a new stay holds again"
        );
    }

    #[test]
    fn only_a_closing_loading_screen_lingers() {
        let [inactive, activating, active, deactivating] = [
            UIBaseState::INACTIVE,
            UIBaseState::ACTIVATING,
            UIBaseState::ACTIVE,
            UIBaseState::DEACTIVATING,
        ]
        .map(|state| state as i32);
        assert!(lingering(active, 0.25));
        assert!(lingering(activating, 0.25));
        assert!(lingering(deactivating, 0.0));
        assert!(
            !lingering(active, 0.0),
            "a held loading screen is not a leftover"
        );
        assert!(!lingering(inactive, 0.25));
        assert!(!lingering(42, 0.25));
    }
}
