//! Which of the engine's passes an extra view draws.
//!
//! The walk asks the engine for its whole G-buffer and scene ranges, and the pass range detour draws
//! them in runs around the passes a view draws itself ([`OWN`]) and the ones left out. Of the latter there
//! are four kinds:
//!
//! - what is laid out for the eyes' screen, or keeps a history of it (the effects over the whole screen);
//! - what the eyes' next frame reads (the capture the eyes' reflections look things up in, the indirect
//!   light's update, and the occlusion queries);
//! - what is drawn into the small target the low-resolution particles and the spotlights' cones share, and the
//!   pass that puts it over the scene: the target is laid out for the eyes and holds what they last drew;
//! - what the request's [`ViewQuality`] turns off.
//!
//! The characters' skin, the blended foliage, and the volumetric fog draw into targets the engine does not
//! scale to the view's corner, and are seen to on their own ([`skin`](crate::views::skin),
//! [`corner`](crate::views::corner), and the fog volume detour).

use std::ops::Range;

use jc3gi::graphics_engine::render_engine::RenderPassId;
use jc3vr_view::views::ViewQuality;

/// One step of a view's walk over a range of passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// The engine draws the passes from the first up to the second.
    Engine(i32, i32),
    /// The view draws this in the place of the engine's pass.
    Own(RenderPassId),
}

/// Calls `take` with each step of `range` for a view of `quality`, in order.
pub(super) fn steps(range: Range<i32>, quality: ViewQuality, mut take: impl FnMut(Step)) {
    let mut start = range.start;
    for pass in range.clone() {
        let own = OWN.iter().find(|&&id| id as i32 == pass);
        if own.is_none() && !skipped(pass, quality) {
            continue;
        }
        if start < pass {
            take(Step::Engine(start, pass));
        }
        if let Some(&own) = own.filter(|_| quality.effects) {
            take(Step::Own(own));
        }
        start = pass + 1;
    }
    if start < range.end {
        take(Step::Engine(start, range.end));
    }
}

/// Calls `draw` with each run of passes of `range` between the ones `skip` names, from the first up to the
/// one after the last.
pub(super) fn runs(range: Range<i32>, skip: impl Fn(i32) -> bool, draw: &mut dyn FnMut(i32, i32)) {
    let mut start = range.start;
    for pass in range.clone().filter(|&pass| skip(pass)) {
        if start < pass {
            draw(start, pass);
        }
        start = pass + 1;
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
        || (!quality.effects && among(&EFFECTS))
}

/// The passes a view draws itself.
const OWN: [RenderPassId; 3] = [
    RenderPassId::RP_SSAO,
    RenderPassId::RP_SCREEN_SPACE_REFLECTIONS,
    RenderPassId::RP_FOG_VOLUME_UPSAMPLE,
];

const NEVER: [RenderPassId; 15] = [
    RenderPassId::RP_GLOBAL_ILLUMINATION,
    RenderPassId::RP_DEBUG_GI,
    RenderPassId::RP_OCCLUSION_QUERY,
    RenderPassId::RP_LENSFLARE,
    RenderPassId::RP_SCENE_CAPTURE,
    RenderPassId::RP_GHOST_EFFECT,
    RenderPassId::RP_OUTLINE_MASK,
    RenderPassId::RP_OUTLINE_EFFECT,
    RenderPassId::RP_OUTLINE_EFFECT_NO_DEPTH,
    RenderPassId::RP_OUTLINE_EFFECT_BLUR,
    RenderPassId::RP_PARTICLE_ONSCREEN,
    RenderPassId::RP_CLEAR_SCREEN_SPACE_SUBSURFACE_SKIN,
    RenderPassId::RP_PARTICLE_LOWRES,
    RenderPassId::RP_SPOTLIGHT_VOLUMETRICS,
    RenderPassId::RP_PARTICLE_LOWRES_OVERLAY,
];

const EFFECTS: [RenderPassId; 5] = [
    RenderPassId::RP_AO_VOLUMES,
    RenderPassId::RP_COPY_FRAMEBUFFER,
    RenderPassId::RP_FOG_VOLUME_GENERATE,
    RenderPassId::RP_FOG_VOLUME_APPLY,
    RenderPassId::RP_VEGETATION_TRANSPARENT_AOIT,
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

const TRANSPARENTS: [RenderPassId; 19] = [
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
    RenderPassId::RP_WINDOW_DECALS,
    RenderPassId::RP_MODELS_REFRACT,
    RenderPassId::RP_PARTICLE_GENERAL,
    RenderPassId::RP_PARTICLE_DISTORT,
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
        steps(range, quality, |step| match step {
            Step::Engine(lo, hi) => {
                assert!(lo < hi);
                drawn.extend(lo..hi);
            }
            Step::Own(id) => drawn.push(id as i32),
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
        let capture = RenderPassId::RP_SCENE_CAPTURE as i32;
        let range = capture..capture + 1;
        assert_eq!(drawn(range, ViewQuality::FULL), Vec::<i32>::new());
    }

    #[test]
    fn a_view_draws_its_own_effects_between_the_engines_passes() {
        let ssao = RenderPassId::RP_SSAO as i32;
        let mut taken = Vec::new();
        steps(ssao - 1..ssao + 3, ViewQuality::FULL, |step| {
            taken.push(step);
        });
        assert_eq!(
            taken,
            [
                Step::Engine(ssao - 1, ssao),
                Step::Own(RenderPassId::RP_SSAO),
                Step::Own(RenderPassId::RP_SCREEN_SPACE_REFLECTIONS),
            ]
        );
        let plain = ViewQuality {
            effects: false,
            ..ViewQuality::FULL
        };
        assert!(drawn(ssao - 1..ssao + 3, plain).is_empty());
    }
}
