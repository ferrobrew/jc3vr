//! What the eyes draw while they are inside something closed.
//!
//! A view that has the world can say that the eyes are in a closed space
//! ([`jc3vr_view::views::WorldPick::enclosure`]), as in the cabin of a tank. The engine then picks its
//! world for the view, and of that the eyes draw only the models that reach into the space, and none of
//! the passes that draw the world outside ([`OUTSIDE`]). What is left of the scene is lit, reflected, and
//! resolved as always.
//!
//! The eyes' lists hold whatever the engine picked, which reaches back past the space for its sake
//! ([`jc3vr_view::views::WorldPick::behind_m`]). For a pass's draw the pass is pointed at a shorter list, as
//! for a view ([`crate::views::lists`]).

use std::{
    ops::Range,
    sync::atomic::{AtomicU8, Ordering},
};

use glam::Vec3;
use jc3gi::graphics_engine::{
    graphics_engine::{GraphicsEngine, RenderContext},
    render_engine::RenderPassId,
    render_pass::RenderPass,
};
use jc3vr_core::render_frame::RenderFrameSlot;
use jc3vr_view::{hooks::graphics_engine::player_draw::player_draw, views::Enclosure};

use crate::{
    tuning::RENDER,
    views::{
        cone::PlacedBox,
        lists::{self, Space},
        own::takes_models,
        passes::runs,
        wait_for_sort,
    },
};

/// Enclose the eyes of the frame being prepared, or let them out. Game thread, every frame.
pub(super) fn set(enclosure: Option<Enclosure>) {
    let live = ENCLOSED.load(Ordering::Acquire);
    if enclosure.is_some() {
        ENCLOSURE.set(enclosure);
        ENCLOSED.store(LIVE_FRAMES, Ordering::Release);
    } else if live > 0 {
        // The frame before is still being drawn, and reads its own enclosure to the end.
        ENCLOSURE.set(None);
        ENCLOSED.store(live - 1, Ordering::Release);
    }
}

/// Run the passes of `range` the eyes draw, through `draw`, the engine's own draw of the passes between
/// two. The pass range detour's half; costs one load while the eyes see out.
pub(crate) fn draw_eye_passes(range: Range<i32>, mut draw: impl FnMut(i32, i32)) {
    if current().is_none() {
        draw(range.start, range.end);
        return;
    }
    runs(range, outside, &mut draw);
}

/// Run `walk`, the engine's walk of a pass's draw list for the eyes, over what of it they can see. The
/// pass walk detour's half; costs one load while the eyes see out.
///
/// # Safety
///
/// `pass` and `rc` are the live pass and render context `walk` draws, on the draw thread, inside a dispatch
/// that has started its sort.
pub(crate) unsafe fn walk_eye_list<R>(
    pass: *mut RenderPass,
    rc: *const RenderContext,
    walk: impl FnOnce() -> R,
) -> R {
    // SAFETY: per this function's contract.
    let index = unsafe { pass.as_ref() }.map(|pass| pass.m_Index);
    let Some(enclosure) = current().filter(|_| index.is_some_and(takes_models)) else {
        return walk();
    };
    // SAFETY: the engine is live on the draw thread.
    let Some(engine) = (unsafe { GraphicsEngine::get() }) else {
        return walk();
    };
    let space = space_of(&enclosure);
    // SAFETY: per this function's contract, which holds for the list's entries. The sort runs beside the
    // dispatch and reads the list through the pass, so it has to be done before the pass is pointed at
    // another one.
    unsafe {
        wait_for_sort(engine);
        lists::walk_kept(
            pass,
            rc,
            |entry, frame| {
                let info = entry.m_Info as usize;
                player_draw(info).is_some() || space.has(info, || lists::bounds(entry, frame, 0.0))
            },
            walk,
        )
    }
}

/// The closed space of the frame this thread draws that `point` is in with the eyes, if any: a view from
/// there sees what the eyes do of it.
pub(super) fn around(point: Vec3) -> Option<Space> {
    current()
        .filter(|enclosure| enclosure.holds(point))
        .map(|enclosure| space_of(&enclosure))
}

/// Run the passes of `range` a view from inside the space draws, through `draw`.
pub(super) fn draw_view_passes(range: Range<i32>, mut draw: impl FnMut(i32, i32)) {
    runs(range, outside, &mut draw);
}

fn space_of(enclosure: &Enclosure) -> Space {
    Space {
        bounds: PlacedBox::of_enclosure(enclosure, RENDER.get().views.enclosure_margin_m),
        own_walls: enclosure.own_walls,
    }
}

fn current() -> Option<Enclosure> {
    (ENCLOSED.load(Ordering::Acquire) > 0)
        .then(|| ENCLOSURE.get().flatten())
        .flatten()
}

fn outside(pass: i32) -> bool {
    OUTSIDE.iter().any(|&id| id as i32 == pass)
}

static ENCLOSURE: RenderFrameSlot<Option<Enclosure>> = RenderFrameSlot::new();
/// For how many more prepared frames one that is still being drawn may have its eyes enclosed, so that open
/// ones are told by a load.
static ENCLOSED: AtomicU8 = AtomicU8::new(0);
/// The frame being prepared and the one being drawn.
const LIVE_FRAMES: u8 = 2;

/// The passes of the world outside: the ground, the plants, the roads and marks, the water, the clouds, and
/// the weather and particles. The passes that clear, copy, light, or measure the scene are not among
/// them, nor are the sky's, which cost nothing where a wall is.
const OUTSIDE: [RenderPassId; 50] = [
    RenderPassId::RP_ROAD_STENCIL,
    RenderPassId::RP_TERRAINPATCH_DETAIL_MID,
    RenderPassId::RP_TERRAINPATCH_DETAIL_LOW,
    RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_NEAR,
    RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR,
    RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_FAR,
    RenderPassId::RP_TERRAINPATCH_BASEMESH_FAR,
    RenderPassId::RP_TERRAINPATCH_BASEMESH_TESSELLATE_COLOR,
    RenderPassId::RP_TERRAINPATCH_BASEMESH_COLOR,
    RenderPassId::RP_TERRAIN_APPLY_NEAR_DETAILED,
    RenderPassId::RP_TERRAIN_APPLY_NEAR,
    RenderPassId::RP_TERRAIN_APPLY_FAR,
    RenderPassId::RP_UNDERWATER_VEGETATION,
    RenderPassId::RP_VEGETATION_OPAQUE,
    RenderPassId::RP_VEGETATIONFINS,
    RenderPassId::RP_VEGETATIONGROUP,
    RenderPassId::RP_VEGETATIONGROUP2,
    RenderPassId::RP_TERRAIN_FOREST,
    RenderPassId::RP_CREATURES,
    RenderPassId::RP_ROAD_JUNCTION,
    RenderPassId::RP_ROAD_LAYERS,
    RenderPassId::RP_ROAD_JUNCTION_OPAQUE,
    RenderPassId::RP_DECALS,
    RenderPassId::RP_SCREEN_SPACE_DECALS,
    RenderPassId::RP_SCREEN_SPACE_ROAD_DECALS,
    RenderPassId::RP_REFLECTIVE_WATER_PLANES,
    RenderPassId::RP_UNDERWATER_CLOUDS,
    RenderPassId::RP_UNDERWATER_VEGETATION_TRANSPARENT,
    RenderPassId::RP_WATER,
    RenderPassId::RP_POST_WATER,
    RenderPassId::RP_SKIDMARKS,
    RenderPassId::RP_PRE_CLOUDS,
    RenderPassId::RP_LENSFLARE,
    RenderPassId::RP_POST_CLOUDS,
    RenderPassId::RP_APPLY_CLOUDS,
    RenderPassId::RP_VEGETATION_TRANSPARENT_AOIT,
    RenderPassId::RP_MASK_WATER,
    RenderPassId::RP_VEGETATION_TRANSPARENT,
    RenderPassId::RP_VEGETATION_POST_DRAW,
    RenderPassId::RP_BB_RAIN,
    RenderPassId::RP_WATER_GODRAYS,
    RenderPassId::RP_BULLETS,
    RenderPassId::RP_CONTRAILS,
    RenderPassId::RP_GROUNDHAZE,
    RenderPassId::RP_PARTICLE_RIBBON,
    RenderPassId::RP_PARTICLE_LOWRES,
    RenderPassId::RP_SPOTLIGHT_VOLUMETRICS,
    RenderPassId::RP_PARTICLE_GENERAL,
    RenderPassId::RP_PARTICLE_DISTORT,
    RenderPassId::RP_PARTICLE_LOWRES_OVERLAY,
];

#[cfg(test)]
mod tests {
    use jc3vr_view::views::Pose;

    use super::*;

    /// The one test of the statics: the frame after the last enclosed one still looks the slot up, for the
    /// sake of the one being drawn.
    #[test]
    fn letting_the_eyes_out_leaves_the_frame_being_drawn_enclosed() {
        let space = Enclosure {
            pose: Pose::IDENTITY,
            min: Vec3::ZERO,
            max: Vec3::ONE,
            own_walls: false,
        };
        set(Some(space));
        assert_eq!(current(), Some(space));
        set(None);
        assert!(ENCLOSED.load(Ordering::Acquire) > 0);
        assert_eq!(current(), None);
        set(None);
        assert_eq!(ENCLOSED.load(Ordering::Acquire), 0);
        set(None);
        assert_eq!(ENCLOSED.load(Ordering::Acquire), 0);
    }

    #[test]
    fn enclosed_eyes_draw_no_ground_and_keep_the_light() {
        let scene = RenderPassId::RP_Z_OCCLUDERS as i32..RenderPassId::RP_POSTEFFECTS as i32;
        let mut drawn = Vec::new();
        runs(scene.clone(), outside, &mut |lo, hi| {
            assert!(lo < hi);
            drawn.extend(lo..hi);
        });
        let skipped = scene.clone().filter(|pass| !drawn.contains(pass)).count();
        assert_eq!(skipped, OUTSIDE.len(), "every pass outside is of the scene");
        assert!(drawn.is_sorted());
        for kept in [
            RenderPassId::RP_CLEAR,
            RenderPassId::RP_MODELS_DYNAMIC,
            RenderPassId::RP_DOWNSAMPLE_DEPTH,
            RenderPassId::RP_DEFERRED_LIGHTS,
        ] {
            assert!(drawn.contains(&(kept as i32)), "{kept:?}");
        }
    }
}
