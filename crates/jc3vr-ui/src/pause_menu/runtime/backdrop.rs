//! The pause movie's letterbox bars and scrims, held off the floating panel and drawn across the
//! eyes instead.
//!
//! The movie was authored for a flat screen. It lays two black bars over the top and bottom of the
//! stage (`MCI_letterbox_top` and `MCI_letterbox_bottom`), a low-opacity scrim over the scene
//! behind its lists (`MCI_scrim`), and, behind a message box, a heavy one (`MCI_msgbox.MCI_scrim`).
//! The movie is rendered into the HUD texture that the floating panel shows, so on the panel the
//! bars are two planks at its edges and the scrims darken only its own rectangle, while the world
//! around it stays lit.
//!
//! While the HUD is redirected onto the panel, each frame after the movie's update this hides the
//! bars and the scrims' clips, and publishes the scrims the movie wants shown to the HUD, which
//! draws them across the whole of each eye under the panel
//! ([`jc3vr_hud::hud::screen_dim`]). The scrims are held by their opacity, not their visibility,
//! since the movie writes the visibility itself: it is the movie's own request to dim. Off the
//! panel, the clips are given back as the movie leaves them.
//!
//! The screen the movie shows is logged when it changes: which of its menus, and whether a message
//! box is open.

use std::sync::atomic::{AtomicBool, Ordering};

use jc3gi::ui::pause_ui::PauseMenuType;
use jc3vr_hud::hud::{
    redirect_applied,
    screen_dim::{self, Dim, DimLayer, MAX_LAYERS},
};
use parking_lot::Mutex;

use crate::{
    pause_menu::gfx::{CaptureThread, GfxValue, Param, Screen},
    tuning::{ScrimTuning, UI},
};

/// The two letterbox bars, children of the movie's document.
const BARS: [&str; 2] = ["MCI_letterbox_top", "MCI_letterbox_bottom"];

/// The scrim over the scene behind the movie's lists, a child of the document.
const LISTS_SCRIM: &str = "MCI_scrim";

/// The scrim behind the message box, a child of the message box.
const MESSAGE_BOX_SCRIM: &str = "MCI_msgbox.MCI_scrim";

/// Hold the bars and scrims off the panel (or give them back), publish the dim the movie wants,
/// and log the screen it shows. Runs on the capture thread after the screen's update. `menu` is the
/// engine's current menu type for the screen.
pub(super) fn tick(thread: &CaptureThread, screen: &Screen, menu: i32) {
    let Some(clip) = screen.is_active().then(|| screen.clip(thread)).flatten() else {
        released();
        return;
    };
    let hold = redirect_applied();
    if !hold && !HELD.swap(false, Ordering::Relaxed) {
        // Never held, so nothing was changed and nothing is to be given back.
        screen_dim::clear();
        note_screen(menu, Shown::default(), false);
        return;
    }
    HELD.store(hold, Ordering::Relaxed);

    let tuning = &UI.get().pause_backdrop;
    for bar in BARS {
        if let Some(bar) = clip.path(bar) {
            bar.set(c"visible", Param::Bool(!hold));
        }
    }
    let lists = scrim(&clip, LISTS_SCRIM, &tuning.lists, hold);
    let message_box = scrim(&clip, MESSAGE_BOX_SCRIM, &tuning.message_box, hold);
    if hold {
        let mut dim: Dim = [None; MAX_LAYERS];
        dim[0] = lists;
        dim[1] = message_box;
        screen_dim::publish(dim);
    } else {
        screen_dim::clear();
    }
    note_screen(
        menu,
        Shown {
            lists_scrim: lists.is_some(),
            message_box: message_box.is_some(),
        },
        hold,
    );
}

/// The screen is not loaded or not active: nothing is dimmed, and the next screen is logged anew.
pub(super) fn released() {
    HELD.store(false, Ordering::Relaxed);
    screen_dim::clear();
    if LAST_SHOWN.lock().take().is_some() {
        tracing::info!(target: "pause_menu", "pause menu: closed");
    }
}

/// Hold the scrim clip at `path` off the panel, or give it back, and return the dim it asks for
/// now: `Some` while the movie has it visible.
fn scrim(clip: &GfxValue<'_>, path: &str, tuning: &ScrimTuning, hold: bool) -> Option<DimLayer> {
    let scrim = clip.path(path)?;
    let visible = scrim
        .member(c"visible")
        .and_then(|visible| visible.as_bool())
        .unwrap_or(false);
    let alpha = if hold { 0.0 } else { tuning.clip_alpha };
    scrim.set(c"alpha", Param::Number(f64::from(alpha)));
    visible.then_some(DimLayer {
        rgb: tuning.rgb,
        alpha: tuning.fill_alpha * tuning.clip_alpha,
    })
}

/// Which of the movie's darkening is on, for the log.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
struct Shown {
    /// The scrim behind the menu's lists is visible.
    lists_scrim: bool,
    /// A message box is open: its scrim is visible.
    message_box: bool,
}

/// Log the screen the movie shows when it changes: which menu, and the darkening it asks for.
fn note_screen(menu: i32, shown: Shown, held: bool) {
    let screen = (menu, shown, held);
    let mut last = LAST_SHOWN.lock();
    if *last == Some(screen) {
        return;
    }
    *last = Some(screen);
    tracing::info!(
        target: "pause_menu",
        menu = menu_name(menu),
        lists_scrim = shown.lists_scrim,
        message_box = shown.message_box,
        held_off_the_panel = held,
        "pause menu: the movie shows"
    );
}

/// The name of the engine's menu type `menu`.
fn menu_name(menu: i32) -> &'static str {
    [
        (PauseMenuType::PAUSE_SHIP, "in-game"),
        (PauseMenuType::PAUSE_DEV, "developer"),
        (PauseMenuType::PAUSE_PROCTOR, "proctor"),
        (PauseMenuType::PAUSE_OPTIONS, "options"),
        (PauseMenuType::PAUSE_FRONTEND, "front-end"),
        (PauseMenuType::PAUSE_MAIN_MENU, "main-menu"),
        (PauseMenuType::PAUSE_CONTROLS, "controller-mapping"),
    ]
    .into_iter()
    .find(|(kind, _)| *kind as i32 == menu)
    .map_or("unknown", |(_, name)| name)
}

/// Whether the clips are held off the panel, so they are given back once they need not be.
static HELD: AtomicBool = AtomicBool::new(false);

/// The screen last logged (the menu, what is dimmed, and whether the clips are held), `None` while
/// the menu is closed.
static LAST_SHOWN: Mutex<Option<(i32, Shown, bool)>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_menu_types_have_names() {
        assert_eq!(menu_name(PauseMenuType::PAUSE_SHIP as i32), "in-game");
        assert_eq!(menu_name(PauseMenuType::PAUSE_FRONTEND as i32), "front-end");
        assert_eq!(
            menu_name(PauseMenuType::PAUSE_CONTROLS as i32),
            "controller-mapping"
        );
        assert_eq!(menu_name(99), "unknown");
    }
}
