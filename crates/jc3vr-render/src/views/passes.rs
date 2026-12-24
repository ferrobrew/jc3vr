//! Which of the engine's passes an extra view draws.
//!
//! The walk asks the engine for its whole G-buffer and scene ranges, and the pass range detour draws
//! them in runs around the passes left out here. Five kinds are:
//!
//! - what is laid out for the eyes' frustum or screen, or keeps a history of it (the ambient
//!   occlusion, the screen-space reflections, the volumetric fog, and the effects over the whole
//!   screen);
//! - what the eyes' next frame reads (the scene copy, the capture the screen-space reflections march
//!   through, the indirect light's update, and the occlusion queries);
//! - what draws into targets of its own that the engine does not scale to the view's corner (the
//!   order-independent foliage): it would land elsewhere. The characters' skin is drawn so too, and is
//!   seen to on its own ([`skin`](crate::views::skin));
//! - what only the post effects put over the scene (the low-resolution particles);
//! - what the request's [`ViewQuality`] turns off.

use std::ops::Range;

use jc3gi::graphics_engine::render_engine::RenderPassId;
use jc3vr_view::views::ViewQuality;

/// Calls `draw` with each run of consecutive passes of `range` a view of `quality` draws.
pub(super) fn runs(range: Range<i32>, quality: ViewQuality, mut draw: impl FnMut(i32, i32)) {
    let mut start = range.start;
    for pass in range.clone() {
        if skipped(pass, quality) {
            if start < pass {
                draw(start, pass);
            }
            start = pass + 1;
        }
    }
    if start < range.end {
        draw(start, range.end);
    }
}

fn skipped(pass: i32, quality: ViewQuality) -> bool {
    let among = |passes: &[RenderPassId]| passes.iter().any(|&id| id as i32 == pass);
    among(&NEVER)
        || (!quality.decals && among(&DECALS))
        || (!quality.water && among(&WATER))
        || (!quality.transparents && among(&TRANSPARENTS))
}

const NEVER: [RenderPassId; 20] = [
    RenderPassId::RP_SSAO,
    RenderPassId::RP_SCREEN_SPACE_REFLECTIONS,
    RenderPassId::RP_GLOBAL_ILLUMINATION,
    RenderPassId::RP_DEBUG_GI,
    RenderPassId::RP_OCCLUSION_QUERY,
    RenderPassId::RP_COPY_FRAMEBUFFER,
    RenderPassId::RP_LENSFLARE,
    RenderPassId::RP_FOG_VOLUME_GENERATE,
    RenderPassId::RP_FOG_VOLUME_UPSAMPLE,
    RenderPassId::RP_FOG_VOLUME_APPLY,
    RenderPassId::RP_SCENE_CAPTURE,
    RenderPassId::RP_GHOST_EFFECT,
    RenderPassId::RP_OUTLINE_MASK,
    RenderPassId::RP_OUTLINE_EFFECT,
    RenderPassId::RP_OUTLINE_EFFECT_NO_DEPTH,
    RenderPassId::RP_OUTLINE_EFFECT_BLUR,
    RenderPassId::RP_PARTICLE_ONSCREEN,
    RenderPassId::RP_CLEAR_SCREEN_SPACE_SUBSURFACE_SKIN,
    RenderPassId::RP_VEGETATION_TRANSPARENT_AOIT,
    RenderPassId::RP_PARTICLE_LOWRES,
];

const DECALS: [RenderPassId; 3] = [
    RenderPassId::RP_DECALS,
    RenderPassId::RP_SCREEN_SPACE_DECALS,
    RenderPassId::RP_SCREEN_SPACE_ROAD_DECALS,
];

const WATER: [RenderPassId; 5] = [
    RenderPassId::RP_REFLECTIVE_WATER_PLANES,
    RenderPassId::RP_WATER,
    RenderPassId::RP_POST_WATER,
    RenderPassId::RP_MASK_WATER,
    RenderPassId::RP_WATER_GODRAYS,
];

const TRANSPARENTS: [RenderPassId; 21] = [
    RenderPassId::RP_PRE_CLOUDS,
    RenderPassId::RP_POST_CLOUDS,
    RenderPassId::RP_APPLY_CLOUDS,
    RenderPassId::RP_MODELS_TRANSPARENT,
    RenderPassId::RP_VEGETATION_TRANSPARENT,
    RenderPassId::RP_VEGETATION_POST_DRAW,
    RenderPassId::RP_BB_RAIN,
    RenderPassId::RP_MODELS_GLINT,
    RenderPassId::RP_BULLETS,
    RenderPassId::RP_CONTRAILS,
    RenderPassId::RP_GROUNDHAZE,
    RenderPassId::RP_PARTICLE_RIBBON,
    RenderPassId::RP_MODEL_HALO_POST,
    RenderPassId::RP_SPOTLIGHT_VOLUMETRICS,
    RenderPassId::RP_WINDOW_DECALS,
    RenderPassId::RP_MODELS_REFRACT,
    RenderPassId::RP_PARTICLE_GENERAL,
    RenderPassId::RP_PARTICLE_DISTORT,
    RenderPassId::RP_PARTICLE_LOWRES_OVERLAY,
    RenderPassId::RP_Z_FINAL_TRANSPARENT,
    RenderPassId::RP_FINAL_TRANSPARENT,
];

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: Range<i32> =
        RenderPassId::RP_REFLECTIVE_WATER_PLANES as i32..RenderPassId::RP_POSTEFFECTS as i32;

    fn drawn(range: Range<i32>, quality: ViewQuality) -> Vec<i32> {
        let mut drawn = Vec::new();
        runs(range, quality, |lo, hi| {
            assert!(lo < hi);
            drawn.extend(lo..hi);
        });
        drawn
    }

    #[test]
    fn a_view_draws_every_pass_it_does_not_skip_once_and_in_order() {
        let passes = drawn(SCENE, ViewQuality::FULL);
        let expected: Vec<i32> = SCENE
            .filter(|&pass| !NEVER.iter().any(|&id| id as i32 == pass))
            .collect();
        assert_eq!(passes, expected);
        assert!(passes.contains(&(RenderPassId::RP_DEFERRED_LIGHTS as i32)));
    }

    #[test]
    fn the_quality_turns_its_passes_off() {
        let passes = drawn(
            SCENE,
            ViewQuality {
                water: false,
                ..ViewQuality::FULL
            },
        );
        assert!(!passes.contains(&(RenderPassId::RP_WATER as i32)));
        assert!(passes.contains(&(RenderPassId::RP_MODELS_TRANSPARENT as i32)));
    }

    #[test]
    fn a_range_of_skipped_passes_draws_nothing() {
        let ssao = RenderPassId::RP_SSAO as i32;
        assert_eq!(drawn(ssao..ssao + 1, ViewQuality::FULL), Vec::<i32>::new());
    }
}
