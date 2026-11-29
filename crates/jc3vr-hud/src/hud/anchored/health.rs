//! The wrist's health bar: the player character's health as a bar the mod draws, with a trail
//! that shows the last hit before it drains. The game has no compact health readout (its health is
//! the full-screen vignette, which the floating HUD suppresses), so the bar is the player's only
//! health display in VR.

use crate::hud::{
    palette::{ACCENT, ALERT, BACKING, FRAME, Rgba8, TEXT, premultiply, with_alpha},
    tuning::HealthTrailTuning,
};

/// The bar texture's size, texels. Small: the bar is a few centimetres on the wrist.
pub(crate) const BAR_TEXELS: (u32, u32) = (320, 32);

/// The trail behind the health: where the bar stood before the last hit, held briefly and then
/// drained toward the health, so a hit reads as the piece it took.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct HealthTrail {
    trail: Option<f32>,
    /// Seconds the trail has held since the last drop.
    held_s: f32,
}

impl HealthTrail {
    pub const fn new() -> Self {
        Self {
            trail: None,
            held_s: 0.0,
        }
    }

    /// Advance by `dt` seconds with the health fraction `health`, and return the trail, never below
    /// the health.
    pub fn step(&mut self, health: f32, dt: f32, tuning: &HealthTrailTuning) -> f32 {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let trail = match self.trail {
            Some(trail) if trail > health => {
                if self.held_s < tuning.hold_s {
                    self.held_s += dt;
                    trail
                } else {
                    (trail - tuning.drain_per_s * dt).max(health)
                }
            }
            _ => {
                self.held_s = 0.0;
                health
            }
        };
        self.trail = Some(trail);
        trail
    }

    /// Restart the hold: health just dropped.
    pub fn hit(&mut self) {
        self.held_s = 0.0;
    }
}

/// What the bar shows, quantised to its texels, so it is repainted only when a texel changes.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct BarKey {
    pub fill: u32,
    pub trail: u32,
    pub low: bool,
}

impl BarKey {
    /// The key for a bar of `width` texels showing `health` and `trail` (fractions), drawn as low
    /// when `low`.
    pub fn new(width: u32, health: f32, trail: f32, low: bool) -> Self {
        let inner = width.saturating_sub(2 * (BORDER + PAD));
        let texels = |f: f32| (f.clamp(0.0, 1.0) * inner as f32).round() as u32;
        let fill = texels(health);
        Self {
            fill,
            trail: texels(trail).max(fill),
            low,
        }
    }
}

/// Paint the bar into premultiplied RGBA texels, row by row: a dark translucent backing with a
/// light border, the health in white (red while low), and the trail in the HUD's accent red.
pub(crate) fn paint(width: u32, height: u32, key: BarKey) -> Vec<u8> {
    let mut texels = Vec::with_capacity((width * height * 4) as usize);
    let inset = BORDER + PAD;
    for y in 0..height {
        for x in 0..width {
            let border = x < BORDER || y < BORDER || x >= width - BORDER || y >= height - BORDER;
            let inside = x >= inset && y >= inset && x < width - inset && y < height - inset;
            let colour = if border {
                FRAME
            } else if inside && x - inset < key.fill {
                if key.low { ALERT } else { TEXT }
            } else if inside && x - inset < key.trail {
                TRAIL
            } else {
                BACKING
            };
            texels.extend_from_slice(&premultiply(colour));
        }
    }
    texels
}

/// The frame's width, texels.
const BORDER: u32 = 2;
/// The gap between the frame and the bar, texels.
const PAD: u32 = 2;

/// The trail: the accent red, translucent.
const TRAIL: Rgba8 = with_alpha(ACCENT, 200);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::tuning::HAND_ANCHORED;

    #[test]
    fn the_trail_holds_then_drains_to_the_health() {
        let tuning = &HAND_ANCHORED.get().anchored.health_trail;
        let mut trail = HealthTrail::new();
        assert_eq!(trail.step(1.0, 0.016, tuning), 1.0);
        trail.hit();
        // The hit: the trail holds where the bar stood.
        assert_eq!(trail.step(0.6, 0.1, tuning), 1.0);
        assert_eq!(trail.step(0.6, tuning.hold_s, tuning), 1.0);
        // Then drains.
        let drained = trail.step(0.6, 0.1, tuning);
        assert!((drained - (1.0 - tuning.drain_per_s * 0.1)).abs() < 1e-5);
        for _ in 0..100 {
            trail.step(0.6, 0.1, tuning);
        }
        assert_eq!(trail.step(0.6, 0.1, tuning), 0.6);
        // Healing moves the trail with the health.
        assert_eq!(trail.step(0.9, 0.1, tuning), 0.9);
    }

    #[test]
    fn the_key_quantises_to_texels() {
        let inner = (320 - 8) as f32;
        let key = BarKey::new(320, 0.5, 0.75, false);
        assert_eq!(key.fill, (0.5 * inner).round() as u32);
        assert_eq!(key.trail, (0.75 * inner).round() as u32);
        // The trail is never shorter than the fill, and fractions clamp.
        assert_eq!(
            BarKey::new(320, 0.8, 0.2, false).trail,
            BarKey::new(320, 0.8, 0.2, false).fill
        );
        assert_eq!(BarKey::new(320, 2.0, 2.0, false).fill, inner as u32);
    }

    fn texel(texels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        texels[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn the_bar_paints_fill_trail_and_backing() {
        let (w, h) = (100, 12);
        let key = BarKey {
            fill: 40,
            trail: 60,
            low: false,
        };
        let texels = paint(w, h, key);
        assert_eq!(texels.len(), (w * h * 4) as usize);
        let mid = h / 2;
        assert_eq!(texel(&texels, w, 0, mid), premultiply(FRAME));
        assert_eq!(texel(&texels, w, 4 + 10, mid), premultiply(TEXT));
        assert_eq!(texel(&texels, w, 4 + 50, mid), premultiply(TRAIL));
        assert_eq!(texel(&texels, w, 4 + 70, mid), premultiply(BACKING));
        let low = paint(w, h, BarKey { low: true, ..key });
        assert_eq!(texel(&low, w, 4 + 10, mid), premultiply(ALERT));
    }

    /// Premultiplied texels never carry more colour than coverage.
    #[test]
    fn texels_are_premultiplied() {
        let texels = paint(
            64,
            8,
            BarKey {
                fill: 20,
                trail: 30,
                low: true,
            },
        );
        let (texels, rest) = texels.as_chunks::<4>();
        assert!(rest.is_empty());
        for [r, g, b, a] in texels {
            assert!(r <= a && g <= a && b <= a, "{r} {g} {b} {a}");
        }
    }
}
