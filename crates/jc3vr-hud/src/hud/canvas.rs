//! The CPU canvas the mod's texel-by-texel HUD textures are painted on (the grab hint, the
//! lost-weapon markers, the tags, and the ammunition counter): premultiplied RGBA in linear 0 to 1,
//! composited front to back with `over`, and finished with a soft dark halo of its own coverage, so
//! white marks drawn without a backing read against a bright sky or sand.

use crate::hud::{
    label::Coverage,
    palette::{self, premultiply_linear as premultiply},
};

/// Premultiplied RGBA texels being painted, in linear 0 to 1, row by row.
pub(crate) struct Canvas {
    pub width: u32,
    pub height: u32,
    texels: Vec<[f32; 4]>,
}

impl Canvas {
    /// A transparent canvas.
    pub fn clear(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            texels: vec![[0.0; 4]; (width * height) as usize],
        }
    }

    /// Draw `mask` with its top left at (`left`, `top`) in the straight colour `colour`, clipped to
    /// the canvas.
    pub fn coverage(&mut self, mask: &Coverage, left: i64, top: i64, colour: [f32; 4]) {
        let colour = premultiply(colour);
        for y in 0..mask.height {
            for x in 0..mask.width {
                let coverage = mask.at(x, y);
                let (cx, cy) = (left + i64::from(x), top + i64::from(y));
                if coverage <= 0.0 || cx < 0 || cy < 0 {
                    continue;
                }
                self.over(cx as u32, cy as u32, colour.map(|c| c * coverage));
            }
        }
    }

    /// Composite the premultiplied `colour` over the texel at (`x`, `y`).
    pub fn over(&mut self, x: u32, y: u32, colour: [f32; 4]) {
        if x >= self.width || y >= self.height {
            return;
        }
        let texel = &mut self.texels[(y * self.width + x) as usize];
        let keep = 1.0 - colour[3];
        for (dst, src) in texel.iter_mut().zip(colour) {
            *dst = src + *dst * keep;
        }
    }

    /// The canvas over a soft dark halo of its own coverage: the alpha blurred by two box blurs,
    /// strengthened by `gain`, and composited under every texel.
    pub fn haloed(self, gain: f32) -> Self {
        let alpha = self.texels.iter().map(|t| t[3]).collect::<Vec<_>>();
        let mut blurred = box_blur(&alpha, self.width, self.height, HALO_RADIUS);
        blurred = box_blur(&blurred, self.width, self.height, HALO_RADIUS);
        let halo = premultiply(HALO);
        let texels = self
            .texels
            .iter()
            .zip(blurred)
            .map(|(texel, strength)| {
                let under = halo.map(|c| c * (strength * gain).min(1.0));
                let keep = 1.0 - texel[3];
                std::array::from_fn(|i| texel[i] + under[i] * keep)
            })
            .collect();
        Self { texels, ..self }
    }

    /// The texels as premultiplied RGBA bytes, row by row.
    pub fn into_texels(self) -> Vec<u8> {
        self.texels
            .into_iter()
            .flat_map(|texel| texel.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8))
            .collect()
    }
}

/// How far the halo reaches past what it surrounds, texels: twice the radius of its box blurs.
pub(crate) const HALO_REACH: u32 = 2 * HALO_RADIUS;

/// The halo's colour, straight.
const HALO: [f32; 4] = palette::linear(palette::HALO);

/// The radius of each of the halo's two box blurs, texels.
const HALO_RADIUS: u32 = 4;

/// `values` (a `width` by `height` grid, row by row) averaged over a square `2 * radius + 1` texels
/// across, horizontally then vertically, with zero outside the grid.
fn box_blur(values: &[f32], width: u32, height: u32, radius: u32) -> Vec<f32> {
    let (w, h, r) = (width as usize, height as usize, radius as usize);
    let span = (2 * r + 1) as f32;
    let pass = |source: &[f32], along_rows: bool| {
        let (lines, length) = if along_rows { (h, w) } else { (w, h) };
        let index = |line: usize, i: usize| {
            if along_rows {
                line * w + i
            } else {
                i * w + line
            }
        };
        let mut out = vec![0.0; source.len()];
        for line in 0..lines {
            let mut sum = (0..=r.min(length - 1))
                .map(|i| source[index(line, i)])
                .sum::<f32>();
            for i in 0..length {
                out[index(line, i)] = sum / span;
                if i + r + 1 < length {
                    sum += source[index(line, i + r + 1)];
                }
                if i >= r {
                    sum -= source[index(line, i - r)];
                }
            }
        }
        out
    };
    if w == 0 || h == 0 {
        return values.to_vec();
    }
    pass(&pass(values, true), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_blur_spreads_and_keeps_the_mass_inside() {
        let mut values = vec![0.0; 9 * 9];
        values[4 * 9 + 4] = 1.0;
        let blurred = box_blur(&values, 9, 9, 1);
        assert!((blurred[4 * 9 + 4] - 1.0 / 9.0).abs() < 1e-6);
        assert!((blurred[3 * 9 + 3] - 1.0 / 9.0).abs() < 1e-6);
        assert_eq!(blurred[2 * 9 + 2], 0.0);
        assert!((blurred.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(box_blur(&[], 0, 0, 2).is_empty());
    }

    /// The halo darkens around a mark, leaves the mark's own texels alone, and does not reach
    /// farther than its stated reach.
    #[test]
    fn the_halo_surrounds_a_mark_within_its_reach() {
        let size = 2 * HALO_REACH + 5;
        let mut canvas = Canvas::clear(size, size);
        let mid = size / 2;
        canvas.over(mid, mid, [1.0; 4]);
        let texels = canvas.haloed(2.5).into_texels();
        let at = |x: u32, y: u32| {
            let i = ((y * size + x) * 4) as usize;
            [texels[i], texels[i + 1], texels[i + 2], texels[i + 3]]
        };
        assert_eq!(at(mid, mid), [255; 4]);
        let beside = at(mid + 1, mid);
        assert!(beside[3] > 0 && beside[0] == 0, "{beside:?}");
        assert_eq!(at(mid + HALO_REACH + 1, mid), [0; 4]);
        assert_eq!(at(0, 0), [0; 4]);
    }

    #[test]
    fn coverage_is_drawn_in_its_colour_and_clipped() {
        let mask = Coverage {
            width: 2,
            height: 1,
            alpha: vec![1.0, 0.5],
        };
        let mut canvas = Canvas::clear(3, 1);
        canvas.coverage(&mask, 2, 0, [1.0, 0.0, 0.0, 1.0]);
        canvas.coverage(&mask, -1, 0, [1.0, 0.0, 0.0, 1.0]);
        let texels = canvas.into_texels();
        assert_eq!(&texels[0..4], &[128, 0, 0, 128]);
        assert_eq!(&texels[4..8], &[0; 4]);
        assert_eq!(&texels[8..12], &[255, 0, 0, 255]);
    }
}
