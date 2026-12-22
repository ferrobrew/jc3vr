//! Throwing: the switch for the throws' aim.

use egui::Ui;
use jc3vr_body::controllers::physics::release::ThrowsConfig;

pub(super) fn throws_settings(ui: &mut Ui, throws: &mut ThrowsConfig) {
    ui.checkbox(
        &mut throws.aim_at_gaze,
        "Throws reach for what you looked at",
    )
    .on_hover_text(
        "A deliberate throw leaves the hand on the arc that lands near what the head was turned to \
         before the swing, when the hand throws that way and the target is within a throw's reach. \
         It never bends in flight, and a toss, a drop, or a throw to another side is left alone. \
         Off, a throw is only sped up a little along the hand's own direction.",
    );
}
