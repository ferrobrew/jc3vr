//! The `VR: DISPLAY` page: the headset's render resolution, the anti-aliasing and FSR's
//! sharpening, the foveated rendering, where the floating panel sits, and the HUD drawn at the
//! hands. The rendering internals (FSR's and the temporal resolves' inputs, the TAA's tuning, the
//! foveation's mask view, and the mirror) and the HUD's redirect are in the debug UI, and the
//! panel's placement tuning is in the HUD's tuning file.
//!
//! Every setting applies on the next frame, except the size of the headset's own image: it keeps
//! the size it was created at until the game restarts, so a resolution change resizes the scene at
//! once and the image the headset is sent after a restart.

use jc3vr_hud::hud::config::HUD_CONFIG;
use jc3vr_view::{
    fsr::{AntiAliasing, FSR_CONFIG},
    vr::{FOVEATION_CONFIG, VR_CONFIG},
};
#[cfg(not(test))]
use parking_lot::Mutex;

use crate::{
    controllers::menu::{config_choice, config_slider, config_toggle, read},
    pause_menu::model::{
        page::{ButtonOutcome, Page, PageDef},
        slider::{SliderFormat, SliderRange},
    },
};

/// The `VR: DISPLAY` page.
pub(crate) const PAGE: PageDef = PageDef {
    tab: "DISPLAY",
    build,
    on_close: None,
    on_frame: Some(on_frame),
};

fn build() -> Page {
    let page = Page::new("VR: DISPLAY")
        .keeping_focus()
        .header("RENDERING")
        .item(config_slider!(
            "RESOLUTION",
            RESOLUTION_RANGE,
            SliderFormat::new(2, "X"),
            VR_CONFIG,
            |c| c.resolution_scale
        ))
        .text("THE SCENE RESIZES AT ONCE, THE")
        .text("HEADSET IMAGE AFTER A RESTART.")
        .item(config_choice!(
            "ANTI-ALIASING",
            &ANTI_ALIASING,
            &ANTI_ALIASING_LABELS,
            FSR_CONFIG,
            |c| c.antialiasing
        ))
        .text("NONE IS SHARPEST IN MOTION; TAA")
        .text("AND FSR SMOOTH FOLIAGE AT REST.");
    let page = sharpening_rows(page);
    page.item(config_toggle!(
        "FOVEATED RENDERING",
        FOVEATION_CONFIG,
        |c| c.enabled
    ))
    .header("FLOATING PANEL")
    .item(config_slider!(
        "PANEL DISTANCE",
        PANEL_DISTANCE_RANGE,
        SliderFormat::new(1, " M"),
        HUD_CONFIG,
        |c| c.distance
    ))
    .item(config_slider!(
        "PANEL SIZE",
        PANEL_SCALE_RANGE,
        SliderFormat::new(2, "X"),
        HUD_CONFIG,
        |c| c.panel_scale
    ))
    .header("HUD")
    .item(config_toggle!("HUD ON THE HANDS", HUD_CONFIG, |c| c
        .atlas
        .enabled))
}

/// FSR's sharpening rows, shown only while FSR is the anti-aliasing: no other choice runs the
/// sharpening pass.
fn sharpening_rows(page: Page) -> Page {
    let shown = shows_sharpening(read(&FSR_CONFIG, |c| c.antialiasing));
    set_built_sharpening(shown);
    if !shown {
        return page;
    }
    page.item(config_toggle!("FSR SHARPENING", FSR_CONFIG, |c| c.sharpen))
        .item(config_slider!(
            "SHARPNESS",
            UNIT_RANGE,
            SliderFormat::new(2, ""),
            FSR_CONFIG,
            |c| c.sharpness
        ))
}

/// Rebuild the page when the anti-aliasing changed since it was built in a way that shows or hides
/// FSR's sharpening rows.
fn on_frame() -> ButtonOutcome {
    let shown = shows_sharpening(read(&FSR_CONFIG, |c| c.antialiasing));
    if built_sharpening() == Some(shown) {
        ButtonOutcome::Stay
    } else {
        ButtonOutcome::Rebuild
    }
}

fn shows_sharpening(antialiasing: AntiAliasing) -> bool {
    antialiasing == AntiAliasing::Fsr
}

/// The anti-aliasing choices, the default first.
const ANTI_ALIASING: [AntiAliasing; 4] = [
    AntiAliasing::None,
    AntiAliasing::Engine,
    AntiAliasing::Taa,
    AntiAliasing::Fsr,
];
const ANTI_ALIASING_LABELS: [&str; 4] = ["NONE", "SMAA", "TAA", "FSR"];

/// Whether the page's rows were last built with FSR's sharpening rows.
#[cfg(not(test))]
static BUILT_SHARPENING: Mutex<Option<bool>> = Mutex::new(None);

#[cfg(not(test))]
fn built_sharpening() -> Option<bool> {
    *BUILT_SHARPENING.lock()
}

#[cfg(not(test))]
fn set_built_sharpening(shown: bool) {
    *BUILT_SHARPENING.lock() = Some(shown);
}

// Tests build pages on threads of their own, against configurations of their own.
#[cfg(test)]
thread_local! {
    static BUILT_SHARPENING: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn built_sharpening() -> Option<bool> {
    BUILT_SHARPENING.get()
}

#[cfg(test)]
fn set_built_sharpening(shown: bool) {
    BUILT_SHARPENING.set(Some(shown));
}

// Slider notch counts are multiples of ten: the movie's keyboard step is a tenth of the notches,
// truncated to an integer.

/// The per-eye resolution scale on the runtime's recommendation, in twentieths: from a quarter of
/// the pixels to four times as many.
const RESOLUTION_RANGE: SliderRange = SliderRange::new(0.5, 2.0, 30);
/// A strength, `0..=1` in hundredths.
const UNIT_RANGE: SliderRange = SliderRange::new(0.0, 1.0, 100);
/// The panel's distance from the eyes, metres, in tenths. The panel keeps its apparent size at any
/// distance, so this moves only its depth.
const PANEL_DISTANCE_RANGE: SliderRange = SliderRange::new(1.0, 10.0, 90);
/// The panel's apparent size, in fiftieths.
const PANEL_SCALE_RANGE: SliderRange = SliderRange::new(0.4, 2.0, 80);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        controllers::menu::{edit, tests::exercise_page},
        pause_menu::model::page::Item,
    };

    #[test]
    fn the_page_edits_valid_settings_and_resets_to_the_defaults() {
        exercise_page(&build());
        edit(&FSR_CONFIG, |c| c.antialiasing = AntiAliasing::Fsr);
        exercise_page(&build());
    }

    #[test]
    fn the_choice_lists_line_up_and_open_on_none() {
        assert_eq!(ANTI_ALIASING.len(), ANTI_ALIASING_LABELS.len());
        assert_eq!(ANTI_ALIASING[0], AntiAliasing::None);
        assert_eq!(read(&FSR_CONFIG, |c| c.antialiasing), AntiAliasing::None);
    }

    #[test]
    fn the_sharpening_rows_show_only_with_fsr() {
        let has_sharpening = |page: &Page| {
            page.items
                .iter()
                .any(|item| matches!(item, Item::Toggle(t) if t.label == "FSR SHARPENING"))
        };
        for choice in ANTI_ALIASING {
            edit(&FSR_CONFIG, |c| c.antialiasing = choice);
            let page = build();
            assert_eq!(
                has_sharpening(&page),
                choice == AntiAliasing::Fsr,
                "{choice:?}"
            );
            assert_eq!(on_frame(), ButtonOutcome::Stay, "{choice:?}");
        }
        edit(&FSR_CONFIG, |c| c.antialiasing = AntiAliasing::None);
        assert_eq!(on_frame(), ButtonOutcome::Rebuild);
        build();
        edit(&FSR_CONFIG, |c| c.antialiasing = AntiAliasing::Taa);
        assert_eq!(on_frame(), ButtonOutcome::Stay);
    }
}
