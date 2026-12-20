//! The core stereo widgets: the temporal resolves' inputs, the shadow fit, and the shader reload that applies the shader patches.

use jc3vr_core::config::Parts;
use jc3vr_render::hooks::graphics_engine::{shader, shadow_fit_gap_m};
use jc3vr_view::{fsr::FSR_CONFIG, stereo::config::STEREO_CONFIG};

pub(super) fn section(ui: &mut egui::Ui, cfg: &mut impl Parts) {
    // The anti-aliasing itself is chosen on the pause menu's `VR: DISPLAY` page; TAA's weights are
    // data (Tools > Data files, `render/render.toml`).
    ui.checkbox(
        &mut cfg.part_mut(&FSR_CONFIG).jitter,
        "Sub-pixel jitter (FSR and TAA)",
    )
    .on_hover_text(
        "Moves each eye's projection by a sub-pixel offset of FSR's Halton sequence every frame \
             and tells the temporal resolve the offset, so its accumulation gathers new sample \
             positions rather than filtering one. Only while FSR or TAA runs. Off for an A/B.",
    );
    ui.checkbox(
        &mut cfg.part_mut(&FSR_CONFIG).stereo_mv_correction,
        "FSR stereo motion-vector correction",
    )
    .on_hover_text(
        "Adds the parallax between each eye and the centre camera to FSR's motion vectors, for a \
         velocity buffer written against the centre camera's previous frame. Only the velocity \
         pass's own draws write that buffer; every other pixel holds zero motion, which this turns \
         into the parallax. Off for an A/B.",
    );
    ui.checkbox(
        &mut cfg.part_mut(&FSR_CONFIG).hybrid_velocity,
        "FSR hybrid motion vectors (camera motion from depth)",
    )
    .on_hover_text(
        "Gives every pixel the velocity pass does not draw, and every pixel whose encoded motion hit \
         the encoding's clamp, the camera's motion from its depth through each eye's own previous \
         view-projection, keeping the engine's object motion where it wrote some. Off for an A/B.",
    );
    ui.checkbox(
        &mut cfg.part_mut(&STEREO_CONFIG).shadow_anchor_to_fit,
        "Anchor shadows to the cascade fit's camera",
    )
    .on_hover_text(
        "Re-anchors the sun-shadow lookup at the camera position the cascade fit read, so a gap \
         between it and the render camera does not shift every shadow off its object. Off for an \
         A/B of shadows detached from distant objects while moving fast.",
    );
    ui.label(format!(
        "Render camera to the shadow fit's camera: {:.2} m",
        shadow_fit_gap_m()
    ));
    ui.checkbox(
        &mut cfg.part_mut(&STEREO_CONFIG).shadow_fit_unpadded,
        "Fit shadow cascades to the eyes' exact field of view",
    )
    .on_hover_text(
        "Fits the sun-shadow cascades to the union of the two eyes' fields of view instead of the \
         padded cull frustum, for finer shadow texels. Off for an A/B.",
    );
    ui.checkbox(
        &mut cfg.part_mut(&STEREO_CONFIG).near_stipple,
        "Stipple the player's geometry near the eyes",
    )
    .on_hover_text(
        "Turns the player's body, wingsuit, and weapons into a see-through screen door where they \
         come too close to an eye, so a wing or an arm across the view reads as too close instead \
         of filling it. The band is data (Tools > Data files, `render/render.toml`, \
         `near_stipple`). Off for an A/B.",
    );
    ui.horizontal(|ui| {
        if ui.button("Reload shaders").clicked() {
            shader::request_reload();
        }
        let patched = shader::patched_count();
        ui.label(if patched == 0 {
            "0 shadow PCF sites patched".to_string()
        } else {
            format!("{patched} shadow PCF sites patched")
        });
    })
    .response
    .on_hover_text(
        "Re-creates every shader so the shader patches take effect on shaders created before \
         injection.",
    );
}
