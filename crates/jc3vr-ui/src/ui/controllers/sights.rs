//! The sight tuning tool, in the aiming feature: the held weapon's sight offset and its source,
//! the line-up marker and the capture, and fine adjustment, which save into the sight table.

use egui::Ui;
use jc3vr_body::controllers::{
    aim,
    aim::{
        sights,
        sights::{config::SightOverride, tuning},
    },
};
use jc3vr_gameplay::controllers::config::ControllersConfig;

use crate::ui::controllers::vec3;

/// Called with the config locked for editing: everything read here takes other locks only.
pub(super) fn sight_tuning(ui: &mut Ui, c: &mut ControllersConfig) {
    let t = &mut c.aim.sight_tuning;
    ui.checkbox(&mut t.enabled, "Sight tuning tool")
        .on_hover_text(
            "Line the held gun's sights up on a marker and capture the sight offset that makes its \
         sight line pass through it. Arms the capture chord while the marker is placed.",
        );
    if !t.enabled {
        return;
    }

    let status = tuning::status();
    ui.horizontal(|ui| {
        let place = if status.marker.is_some() {
            "Place the marker again"
        } else {
            "Line up"
        };
        if ui
            .button(place)
            .on_hover_text("Place the marker straight ahead of the head.")
            .clicked()
        {
            tuning::place_marker();
        }
        if ui
            .add_enabled(status.marker.is_some(), egui::Button::new("Stop"))
            .clicked()
        {
            tuning::clear_marker();
        }
        if ui
            .add_enabled(status.marker.is_some(), egui::Button::new("Capture"))
            .on_hover_text(
                "Save the offset that makes the dominant hand's sight line pass through the \
                 marker into the sight table. With a controller: hold both grips (the dominant one first) and press \
                 the dominant A.",
            )
            .clicked()
        {
            tuning::request_capture();
        }
    });
    ui.label(match status.marker {
        Some(marker) => format!("Marker at {}", vec3(marker)),
        None => "No marker".to_owned(),
    });
    match &status.last {
        Some(Ok(sight)) => ui.label(format!(
            "Saved {} · offset {:+.4}, {:+.4}, {:+.4} m · {} saved",
            weapon_label(sight.weapon_hash),
            sight.offset_m.x,
            sight.offset_m.y,
            sight.offset_m.z,
            status.captures
        )),
        Some(Err(e)) => ui.label(e.to_string()),
        None => ui.label("No capture yet"),
    };

    ui.separator();
    let Some(hash) = aim::status().weapon.map(|w| w.hash) else {
        ui.label("No weapon wielded");
        return;
    };
    let resolved = sights::resolve(hash);
    ui.label(format!(
        "Wielded {} · sight from {}",
        weapon_label(hash),
        resolved.source.label()
    ));
    if let Some(entry) = sights::table_entry(hash).filter(|e| !e.grade.trusted()) {
        ui.label(format!(
            "The sight table's entry is graded {} and not used.",
            entry.grade.label()
        ));
    }

    let held = ui.id().with(("sight-adjust", hash));
    let stored = ui.data(|data| data.get_temp::<SightOverride>(held));
    let mut sight =
        stored.unwrap_or_else(|| resolved.sight.unwrap_or(SightOverride::identity(hash)));
    let mut changed = false;
    let mut commit = false;
    ui.horizontal(|ui| {
        ui.label("Offset (fire-point frame, m)");
        let mut offset = sight.offset_m.to_array();
        for (value, prefix) in offset.iter_mut().zip(["x ", "y ", "z "]) {
            let response = ui.add(egui::DragValue::new(value).speed(0.0005).prefix(prefix));
            changed |= response.changed();
            commit |= response.drag_stopped() || response.lost_focus();
        }
        sight.offset_m = offset.into();
    });
    ui.horizontal(|ui| {
        ui.label("Pitch and yaw (°)");
        for angle in [&mut sight.angles_deg.x, &mut sight.angles_deg.y] {
            let response = ui.add(egui::DragValue::new(angle).speed(0.02));
            changed |= response.changed();
            commit |= response.drag_stopped() || response.lost_focus();
        }
    });
    if changed {
        ui.data_mut(|data| data.insert_temp(held, sight));
    }
    if commit && (changed || stored.is_some()) {
        ui.data_mut(|data| data.remove::<SightOverride>(held));
        save(ui, &sight);
    }

    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                resolved.sight.is_some(),
                egui::Button::new("Reset to the fire point"),
            )
            .on_hover_text("Save an entry with no offset and no angles.")
            .clicked()
        {
            save(ui, &SightOverride::identity(hash));
        }
    });
    ui.label(
        "Adjustments are saved into data/weapons/sights.toml when the drag ends, and apply when the \
         file reloads.",
    );
    if let Some(Err(reason)) = ui.data(|data| data.get_temp::<Result<(), String>>(SAVED)) {
        ui.colored_label(egui::Color32::LIGHT_RED, reason);
    }
}

/// Where the last save's refusal is kept between frames.
const SAVED: egui::Id = egui::Id::NULL;

/// Saves a weapon's line into the sight table, and keeps the refusal to show.
fn save(ui: &Ui, sight: &SightOverride) {
    let outcome = tuning::save_line(sight).map_err(|error| error.to_string());
    if let Err(reason) = &outcome {
        tracing::warn!(target: "controllers", "sight tuning: {reason}");
    }
    ui.data_mut(|data| data.insert_temp(SAVED, outcome));
}

/// The weapon's name from the embedded table, with its hash.
fn weapon_label(hash: u32) -> String {
    match sights::table_entry(hash) {
        Some(entry) => format!("{} ({hash:08x})", entry.weapon),
        None => format!("{hash:08x}"),
    }
}
