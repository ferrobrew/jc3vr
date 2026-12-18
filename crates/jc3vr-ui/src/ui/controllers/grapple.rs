//! The grapple feature's swing: the swing boost's switch, and the readouts of the lock's ground
//! clearance, its boost, and the tether swing.

use egui::Ui;
use jc3vr_grapple::grapple::physical::{lock, settings::GrappleConfig};

/// The swing boost's and the tether swing's switches; the tether swing's is also the pause menu's
/// (`VR: CONTROLS`, `GRAPPLE`).
pub(super) fn swing_settings(ui: &mut Ui, grapple: &mut GrappleConfig) {
    ui.checkbox(&mut grapple.swing_boost, "Swing boost")
        .on_hover_text(
            "With the boost wingsuit, the turn stick boosts a locked swing in bursts of the suit's \
             thrusters instead of turning.",
        );
    ui.checkbox(&mut grapple.tether_swing, "Tether swing")
        .on_hover_text(
            "A jump or a fall holding the grapple button on a tether's first end stiffens the line \
         into a swing at its length.",
        );
}

/// The lock's ground clearance, boost, and tether swing.
pub(super) fn swing_readout(ui: &mut Ui) {
    let status = lock::status();
    ui.label(match (status.locked, status.clear_m) {
        (false, _) => "Swing clearance: no line held".to_owned(),
        (true, Some(clear)) => format!(
            "Swing clearance: the ground leaves a {clear:.1} m line, holding {:.1} m",
            status.length_m
        ),
        (true, None) => format!(
            "Swing clearance: nothing under the arc, holding {:.1} m",
            status.length_m
        ),
    });
    ui.label(format!(
        "Swing boost: {} · {} bursts",
        if lock::boost_owns_stick() {
            "owns the turn stick"
        } else {
            "idle"
        },
        status.boosts
    ));
    ui.label(format!("Tether swing: {} taken", status.tether_swings));
}
