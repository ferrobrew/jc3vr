//! The grip and the fingers: how what a hand can take is shown, the grip pose rows, and the finger curls'
//! per-hand readout.

use egui::Ui;
use jc3vr_body::controllers::{
    fingers::{HandFingersStatus, curl::Finger},
    overlay::config::OverlayConfig,
};
use jc3vr_input::frame::Hand;

use crate::{
    status::fingers::{LEFT_GRIP, RIGHT_GRIP},
    ui::{controllers::yes_no, status_row::headlines},
};

/// How what a hand can take is shown.
pub(super) fn marker_settings(ui: &mut Ui, c: &mut OverlayConfig) {
    ui.checkbox(&mut c.markers, "Grip markers").on_hover_text(
        "Shows what each hand can take. The pause menu's GRIP MARKERS is the same switch.",
    );
    ui.add_enabled(
        c.markers,
        egui::Checkbox::new(&mut c.outlines, "Glow round what a hand can take"),
    )
    .on_hover_text(
        "Guns, people, and many loose objects glow at the edge in place of a ring on them, and car \
         doors glow as well as having one. What the game cannot outline, such as most barrels and \
         crates, keeps its ring. Off, everything has a ring.",
    );
}

pub(super) fn fingers_readout(ui: &mut Ui, status: &[HandFingersStatus; 2], conforming: bool) {
    headlines(ui, &[&LEFT_GRIP, &RIGHT_GRIP]);
    ui.label(format!(
        "Joints located with the controller-conforming motion range: {}",
        yes_no(conforming)
    ));
    ui.columns(2, |columns| {
        for hand in Hand::BOTH {
            let ui = &mut columns[hand.index()];
            let s = &status[hand.index()];
            ui.strong(hand.label());
            let Some(source) = s.source else {
                continue;
            };
            ui.label(format!(
                "curls from {} · weight {:.2}",
                source.label(),
                s.weight
            ));
            if !s.unresolved && !s.applied {
                ui.label("not written");
            }
            for finger in Finger::ALL {
                let i = finger.index();
                ui.label(format!(
                    "{:<6} curl {:.2} · splay {:+.0}° · hook {:+.2}{}",
                    finger.label(),
                    s.shape.curl[i],
                    s.shape.splay[i].to_degrees(),
                    s.shape.hook[i],
                    if s.driven[i] { "" } else { " · animated" }
                ));
            }
        }
    });
}
