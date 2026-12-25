//! The extra views: their switch, the draw-list filter, and the test view with the parts of the scene
//! it draws.

use jc3vr_render::views::config::ViewsConfig;

pub(super) fn section(ui: &mut egui::Ui, views: &mut ViewsConfig) {
    ui.collapsing("Extra views (a second camera after the eyes)", |ui| {
        ui.label(
            "The test view looks straight ahead through a narrow field. The log regularly carries its \
             cost and each pass's kept models, and a snapshot's view plane holds its image.",
        );
        ui.checkbox(
            &mut views.enabled,
            "Draw views (off, a scope enlarges a piece of an eye's image)",
        );
        ui.checkbox(&mut views.test.enabled, "Draw the test view");
        ui.checkbox(
            &mut views.filter,
            "Filter the draw lists to the view (off draws the eyes' whole lists)",
        );
        ui.add_enabled(
            views.filter,
            egui::Checkbox::new(
                &mut views.own_models,
                "Find each view's own models (off, a view shows only what the eyes see)",
            ),
        );
        ui.checkbox(
            &mut views.shared_world,
            "Pick the world for every view's camera (off, a view that looks elsewhere lacks the ground)",
        );
        ui.checkbox(
            &mut views.monitor_look,
            "Make a cabin's monitor look like one (glass, pixels, noise at night)",
        );
        ui.add_enabled_ui(views.test.enabled, |ui| {
            let test = &mut views.test;
            ui.checkbox(&mut test.exclude_player, "Leave the player out");
            ui.checkbox(&mut test.decals, "Decals");
            ui.checkbox(&mut test.water, "Water");
            ui.checkbox(&mut test.transparents, "Glass, particles, and clouds");
            ui.checkbox(&mut test.effects, "Its own effects (occlusion, reflections, fog, bloom)");
            ui.checkbox(
                &mut test.world,
                "Pick the world for the test view (the eyes lose what it does not see)",
            );
        });
    });
}
