//! The width of the sprites a per-pass setup sizes from the whole screen, staged for one eye under the
//! double-wide collapse and for the corner an extra view is drawn into.
//!
//! Two setups stage a sprite's horizontal extent in clip units from a screen width that under the
//! collapse is both eyes':
//!
//! - [`RenderBlockTypeLights::Setup`](jc3gi::graphics_engine::render_block::RenderBlockTypeLights::Setup),
//!   for the static light sprites, stages one over the width of the render context's back-buffer
//!   texture, which the vertex shader multiplies a sprite's pixel size by.
//! - [`StarsRenderBlockType::Setup`](jc3gi::graphics_engine::render_block::StarsRenderBlockType::Setup),
//!   for the stars, stages a star's height times the display's height over its width.
//!
//! Both draws are routed to the eye halves, where clip units span one eye, so left alone every sprite
//! comes out half as wide as in an eye-sized render. For the length of the setup, the upload is
//! rewritten with the size of the eye half the collapse splits the bound target into, or of the view.

use std::sync::atomic::{AtomicU32, Ordering};

use jc3vr_view::stereo::{extra_view, layout::double_wide_active};

use crate::stereo::single_pass::{collapse_eye_size, in_gbuffer_range};

/// The sprites whose setup takes their width from the whole screen's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScreenSprites {
    Lights,
    Stars,
}

impl ScreenSprites {
    /// The first row of vertex [`SPRITE_CONSTANTS_CB`] the setup's upload covers, and its row count.
    const fn upload(self) -> (u32, u32) {
        match self {
            Self::Lights => (0, 4),
            Self::Stars => (4, 1),
        }
    }

    /// What of a target's size the upload's width follows from: the inverse width for the lights, and
    /// the height over the width for the stars.
    fn factor(self, [width, height]: [f32; 2]) -> f32 {
        match self {
            Self::Lights => width.recip(),
            Self::Stars => height / width,
        }
    }

    /// Put the sprites' width for a target with [`Self::factor`] `factor` in the upload's `rows`.
    fn localize(self, rows: &mut [f32], factor: f32) {
        match self {
            // `.y` of the first row is the inverse screen width.
            Self::Lights => rows[1] = factor,
            // `.xy` is a star's extent in clip units, of which the vertical one is fixed.
            Self::Stars => rows[0] = rows[1] * factor,
        }
    }

    fn armed(self) -> &'static AtomicU32 {
        static LIGHTS: AtomicU32 = AtomicU32::new(UNARMED);
        static STARS: AtomicU32 = AtomicU32::new(UNARMED);
        match self {
            Self::Lights => &LIGHTS,
            Self::Stars => &STARS,
        }
    }
}

/// A sprite setup's upload held at one eye's width for the life of the guard.
pub(crate) struct EyeSpriteWidth(ScreenSprites);

impl EyeSpriteWidth {
    /// Arm the substitution when the double-wide collapse is drawing its routed range, or this thread
    /// an extra view; `None` leaves the upload untouched.
    pub fn stage(sprites: ScreenSprites) -> Option<Self> {
        let size = match extra_view::current() {
            Some(view) => view.size.map(|side| side as f32),
            None if double_wide_active() && in_gbuffer_range() => collapse_eye_size()?,
            None => return None,
        };
        if size.iter().any(|side| *side <= 0.0) {
            return None;
        }
        let factor = sprites.factor(size);
        sprites.armed().store(factor.to_bits(), Ordering::Release);
        Some(Self(sprites))
    }
}

impl Drop for EyeSpriteWidth {
    fn drop(&mut self) {
        self.0.armed().store(UNARMED, Ordering::Release);
    }
}

/// The sprites' constants at one eye's width, when a guard is armed and the upload is its setup's.
/// Called from the vertex-constant staging detour. The first `count` rows are the upload's.
///
/// # Safety
///
/// `data` must point to `count` float4 rows when it is non-null.
pub(super) unsafe fn substitute_upload(
    cb_index: i32,
    start_offset: u32,
    data: *const f32,
    count: u32,
) -> Option<[f32; MAX_UPLOAD_ROWS * 4]> {
    if data.is_null() || cb_index != SPRITE_CONSTANTS_CB {
        return None;
    }
    let sprites = [ScreenSprites::Lights, ScreenSprites::Stars]
        .into_iter()
        .find(|sprites| sprites.upload() == (start_offset, count))?;
    let bits = sprites.armed().load(Ordering::Acquire);
    if bits == UNARMED {
        return None;
    }
    let mut rows = [0.0f32; MAX_UPLOAD_ROWS * 4];
    // SAFETY: per this function's contract, `data` holds `count` float4 rows, and every upload in
    // `ScreenSprites::upload` fits `rows`.
    unsafe { std::ptr::copy_nonoverlapping(data, rows.as_mut_ptr(), count as usize * 4) };
    sprites.localize(&mut rows, f32::from_bits(bits));
    Some(rows)
}

/// The vertex constant buffer both setups stage their sprites' constants into.
const SPRITE_CONSTANTS_CB: i32 = 1;
/// The rows of the longer of the uploads.
const MAX_UPLOAD_ROWS: usize = 4;
/// No guard is armed. Not the bit pattern of any positive factor.
const UNARMED: u32 = 0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_width_moves_to_the_eye() {
        for (sprites, width_component, expected) in [
            (ScreenSprites::Lights, 1, 1.0 / 640.0),
            (ScreenSprites::Stars, 0, 1.0 * 720.0 / 640.0),
        ] {
            let before: Vec<f32> = (0..16).map(|i| i as f32).collect();
            let mut rows = before.clone();
            sprites.localize(&mut rows, sprites.factor([640.0, 720.0]));
            for (i, value) in rows.iter().enumerate() {
                let want = if i == width_component {
                    expected
                } else {
                    before[i]
                };
                assert_eq!(*value, want, "{sprites:?} component {i}");
            }
        }
    }

    #[test]
    fn a_star_is_square_in_the_eyes_pixels() {
        // As the engine stages it for the doubled width: half as wide as it is high in an eye's pixels.
        let height = 1.0 / 720.0;
        let mut rows = [height * 1000.0 / 1800.0, height, 0.0, 0.0];
        ScreenSprites::Stars.localize(&mut rows, ScreenSprites::Stars.factor([900.0, 1000.0]));
        assert!((rows[0] * 900.0 - rows[1] * 1000.0).abs() < 1e-6);
    }

    #[test]
    fn an_unarmed_or_foreign_upload_is_left_alone() {
        let rows = [1.0f32; 16];
        // SAFETY: `rows` holds four float4 rows.
        assert!(unsafe { substitute_upload(1, 0, rows.as_ptr(), 4) }.is_none());
        let guard = EyeSpriteWidth(ScreenSprites::Lights);
        let armed = guard.0.armed();
        armed.store((1.0f32 / 640.0).to_bits(), Ordering::Release);
        // SAFETY: as above.
        unsafe {
            assert!(substitute_upload(2, 0, rows.as_ptr(), 4).is_none());
            assert!(substitute_upload(1, 1, rows.as_ptr(), 3).is_none());
            assert!(substitute_upload(1, 4, rows.as_ptr(), 1).is_none());
            let staged = substitute_upload(1, 0, rows.as_ptr(), 4).expect("armed light upload");
            assert_eq!(staged[1], 1.0 / 640.0);
        }
        drop(guard);
        assert_eq!(armed.load(Ordering::Acquire), UNARMED);
    }
}
