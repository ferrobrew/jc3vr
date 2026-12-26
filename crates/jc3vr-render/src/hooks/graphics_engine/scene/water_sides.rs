//! Each side of the water's surface with the shader for that side, while the eyes are at the surface.
//!
//! The ocean has one pixel shader for its surface seen from above and one for it seen from below, and the
//! block picks one of them for the whole surface and for both eyes, by the height of the water it measures at
//! the camera ([`NvWaterHighEndRenderBlock::m_UnderWater`]). That height strays a few centimetres from the
//! surface it draws. With the eyes that close to it, the surface was drawn green from above, or bright from
//! below, for up to seconds, and a wave between the eyes showed one of them the wrong side.
//!
//! Near the surface the block is therefore drawn once for each side ([`each_side`]). Each run has the shader
//! and the constants for its side, and leaves out the triangles that turn the other one to the eye. The
//! rasterizer decides that for every triangle and eye, so nothing has to be measured. The block binds its three
//! surfaces (the ocean, the lakes, and the far sea) without culling, and [`set_cull_face`] puts the run's own in
//! its place.
//!
//! The flag is read on the game thread too, by the fog and the sky. [`is_camera_below_water_level`] gives them
//! the engine's own answer while the runs change it.

use std::{
    cell::Cell,
    sync::atomic::{AtomicU8, Ordering},
};

use detours_macro::detour;
use jc3gi::{
    graphics_engine::{
        draw::CullFace,
        graphics_engine::{HContext_t, RenderContext},
        render_block::NvWaterHighEndRenderBlock,
    },
    water_patch_manager::WaterPatchManager,
};
use re_utilities::hook_library::HookLibrary;

use crate::hooks::graphics_engine::post::waterline;

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&SET_CULL_FACE_BINDER)
        .with_static_binder(&IS_CAMERA_BELOW_WATER_LEVEL_BINDER)
}

/// How many times a surface has to be drawn for one view, and which side the engine takes the view to be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sides {
    /// The engine's own answer: the view is under the water.
    under: bool,
    /// The view is near enough to the surface to see either side of it.
    both: bool,
}

impl Sides {
    /// What the ocean's `block` needs for the view `rc` draws.
    ///
    /// # Safety
    ///
    /// Both are live, on the draw thread, outside [`each_side`].
    pub(super) unsafe fn of(
        block: *const NvWaterHighEndRenderBlock,
        rc: *const RenderContext,
    ) -> Self {
        // SAFETY: per this function's contract.
        let (under, both) = unsafe { ((*block).m_UnderWater, waterline::at_surface(&*rc)) };
        BELOW.store(1 + u8::from(under), Ordering::Relaxed);
        Self { under, both }
    }

    /// Whether the surface has to be drawn once for each side.
    pub(super) fn both(self) -> bool {
        self.both
    }

    /// The sides to draw, in order. The far sea is one flat sheet, whose sides the rasterizer may take for
    /// either, so the side the engine picked comes last and stays.
    fn order(self) -> impl Iterator<Item = Side> {
        let own = if self.under { Side::Below } else { Side::Above };
        let other = if self.under { Side::Above } else { Side::Below };
        self.both.then_some(other).into_iter().chain([own])
    }
}

/// Call `run`, which sets the ocean's `block` up and draws it, for each of `sides`, with whether it is the
/// first. Near the surface, each draws only what turns its side to the eye.
///
/// # Safety
///
/// `block` is live and this is the draw thread, where alone the block is set up and drawn.
pub(super) unsafe fn each_side(
    block: *const NvWaterHighEndRenderBlock,
    sides: Sides,
    mut run: impl FnMut(bool),
) {
    if !sides.both {
        return run(true);
    }
    let _restore = Restore {
        block: block.cast_mut(),
        under: sides.under,
    };
    for (index, side) in sides.order().enumerate() {
        // SAFETY: per this function's contract; the game thread reads the flag through the detour alone.
        unsafe { (*block.cast_mut()).m_UnderWater = side == Side::Below };
        CULL.set(Some(side.culled()));
        run(index == 0);
    }
}

/// A side of the surface, as the eye sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Above,
    Below,
}

impl Side {
    /// The triangles that turn the other side to the eye.
    fn culled(self) -> CullFace {
        match self {
            Side::Above => CullFace::CULLFACE_FRONT,
            Side::Below => CullFace::CULLFACE_BACK,
        }
    }
}

/// Puts the engine's own state back once the sides are drawn.
struct Restore {
    block: *mut NvWaterHighEndRenderBlock,
    under: bool,
}

impl Drop for Restore {
    fn drop(&mut self) {
        CULL.set(None);
        // SAFETY: per the contract of `each_side`, which made it.
        unsafe { (*self.block).m_UnderWater = self.under };
    }
}

thread_local! {
    /// What the surfaces drawn on this thread cull instead of nothing, during a run for one side.
    static CULL: Cell<Option<CullFace>> = const { Cell::new(None) };
}

/// The engine's own answer to whether the camera is below the water, plus one, or zero before the ocean was
/// first drawn.
static BELOW: AtomicU8 = AtomicU8::new(0);

#[detour(address = jc3gi::graphics_engine::draw::SetCullFace_ADDRESS)]
fn set_cull_face(ctx: *mut HContext_t, face: i32) {
    let face = match CULL.get() {
        Some(cull) if face == CullFace::CULLFACE_NONE as i32 => cull as i32,
        _ => face,
    };
    SET_CULL_FACE.get().unwrap().call(ctx, face);
}

#[detour(address = jc3gi::water_patch_manager::WaterPatchManager::IsCameraBelowWaterLevel_ADDRESS)]
fn is_camera_below_water_level(this: *const WaterPatchManager) -> bool {
    match BELOW.load(Ordering::Relaxed) {
        0 => IS_CAMERA_BELOW_WATER_LEVEL.get().unwrap().call(this),
        below => below == 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn away_from_the_surface_only_the_engines_side_is_drawn() {
        for under in [false, true] {
            let sides: Vec<_> = Sides { under, both: false }.order().collect();
            assert_eq!(sides, [if under { Side::Below } else { Side::Above }]);
        }
    }

    #[test]
    fn at_the_surface_both_sides_are_drawn_and_the_engines_comes_last() {
        for under in [false, true] {
            let sides: Vec<_> = Sides { under, both: true }.order().collect();
            assert_eq!(sides.len(), 2);
            assert_ne!(sides[0], sides[1]);
            assert_eq!(sides[1] == Side::Below, under);
        }
    }
}
