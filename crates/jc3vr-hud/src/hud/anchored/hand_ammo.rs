//! The ammunition counter the mod draws above a hand holding a gun: its magazine and its reserve,
//! painted from the input tick's sample of each hand's gun
//! ([`jc3vr_weapons::controllers::weapons::hud_feed::hand_ammo`]).
//!
//! The game's weapon readout shows the wielded weapon alone, and the game wields nothing in the
//! seats whose update skips the wielded weapon. Each hand holds a weapon of its own under the
//! two-handed inventory, so every gun gets the mod's counter, in every mode, and the game's readout
//! is not drawn: the two hands' guns read alike. The HUD draws a counter above each hand holding
//! one: the wielded weapon, a gun armed beside it, and each gun of the game's own dual-wield pair,
//! which share one magazine. A magazine out of its gun reads as empty.
//!
//! The counter is set like the game's readout, so it reads as part of the game: the magazine in
//! large bold figures, as the game sets its own, and the reserve beneath it, smaller and a step
//! dimmer, in an open revival of the game's HUD face ([`crate::hud::label`]), with the soft dark
//! halo of the mod's other unbacked readouts rather than a backing. The two sizes are fixed, the
//! reserve's two thirds of the magazine's, so a two-digit magazine stands about as wide as the
//! three-digit reserve under it. An empty or absent magazine reads in red.

use jc3vr_weapons::controllers::weapons::hud_feed::hand_ammo::HandAmmo;

use crate::hud::{
    canvas::{Canvas, HALO_REACH},
    label::{self, Coverage},
    palette::{ALERT, TEXT, TEXT_DIM, linear},
    tuning::HAND_ANCHORED,
};

/// The counter texture's size, texels.
pub(crate) const COUNT_TEXELS: (u32, u32) = (176, 104);

/// The room under the figures for their halo, texels: how far they stand above the texture's lower
/// edge.
pub(crate) const FIGURES_MARGIN: u32 = HALO_REACH + 1;

/// What a counter shows, so it is repainted only when it changes.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct CountKey {
    /// The rounds in the magazine, zero while the magazine is out.
    pub magazine: u32,
    pub reserve: u32,
}

impl CountKey {
    pub fn new(ammo: &HandAmmo) -> Self {
        let clamp = |n: i32| u32::try_from(n).unwrap_or(0).min(MAX_SHOWN);
        Self {
            magazine: if ammo.out { 0 } else { clamp(ammo.magazine) },
            reserve: clamp(ammo.reserve),
        }
    }
}

/// Paint the counter for `key` into otherwise transparent premultiplied RGBA texels, `width` by
/// `height`, row by row: the magazine centred over the reserve, the pair standing on the texture's
/// bottom edge with room for the halo, so the gap to the gun below is the same for every count.
pub(crate) fn paint(width: u32, height: u32, key: CountKey) -> Vec<u8> {
    let magazine = figures(key.magazine, MAGAZINE_PX, MAGAZINE_BOLD);
    let reserve = figures(key.reserve, RESERVE_PX, RESERVE_BOLD);
    let (magazine_ink, reserve_ink) = (Ink::of(MAGAZINE_PX), Ink::of(RESERVE_PX));
    let reserve_bottom = i64::from(height) - i64::from(FIGURES_MARGIN);
    let reserve_top = reserve_bottom - i64::from(reserve_ink.height());
    let magazine_top = reserve_top - i64::from(ROW_GAP) - i64::from(magazine_ink.height());
    let centred = |mask: &Coverage| (i64::from(width) - i64::from(mask.width)) / 2;
    let magazine_colour = if key.magazine == 0 { ALERT } else { TEXT };
    let mut canvas = Canvas::clear(width, height);
    canvas.coverage(
        &magazine,
        centred(&magazine),
        magazine_top - i64::from(magazine_ink.top),
        linear(magazine_colour),
    );
    canvas.coverage(
        &reserve,
        centred(&reserve),
        reserve_top - i64::from(reserve_ink.top),
        linear(TEXT_DIM),
    );
    canvas
        .haloed(HAND_ANCHORED.get().anchored.ammo.halo_gain)
        .into_texels()
}

/// The largest count drawn; more shows as this.
const MAX_SHOWN: u32 = 9999;

/// The magazine's size, texels per em.
const MAGAZINE_PX: f32 = 56.0;

/// The reserve's size, texels per em: two thirds of the magazine's, so a two-digit magazine is
/// about as wide as a three-digit reserve.
const RESERVE_PX: f32 = MAGAZINE_PX * 2.0 / 3.0;

/// How far the faux bold widens the magazine's and the reserve's strokes, texels.
const MAGAZINE_BOLD: u32 = 2;
const RESERVE_BOLD: u32 = 1;

/// The gap between the magazine's figures and the reserve's, texels.
const ROW_GAP: u32 = 4;

/// `count` in figures at `size_px` texels per em, emboldened by `bold` texels.
fn figures(count: u32, size_px: f32, bold: u32) -> Coverage {
    label::rasterise(&count.to_string(), size_px).emboldened(bold)
}

/// The rows the figures' ink spans in their line at one size, from every figure, so a row's place
/// does not move as its count changes.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct Ink {
    top: u32,
    bottom: u32,
}

impl Ink {
    fn of(size_px: f32) -> Self {
        let (top, bottom) = label::rasterise(FIGURES, size_px)
            .ink_rows()
            .unwrap_or((0, size_px.ceil() as u32));
        Self { top, bottom }
    }

    fn height(self) -> u32 {
        self.bottom - self.top
    }
}

/// Every figure, for the ink's rows.
const FIGURES: &str = "0123456789";

#[cfg(test)]
mod tests {
    use jc3vr_core::game_ptr::GamePtr;

    use super::*;
    use crate::hud::palette::premultiply;

    #[test]
    fn an_out_magazine_reads_as_empty() {
        let ammo = HandAmmo {
            weapon: GamePtr::new(std::ptr::dangling()).unwrap(),
            magazine: 12,
            out: true,
            reserve: 90,
            model: None,
        };
        let key = CountKey::new(&ammo);
        assert_eq!(key.magazine, 0);
        assert_eq!(key.reserve, 90);
        let seated = CountKey::new(&HandAmmo { out: false, ..ammo });
        assert_eq!(seated.magazine, 12);
    }

    #[test]
    fn the_key_clamps_the_counts() {
        let key = CountKey::new(&HandAmmo {
            weapon: GamePtr::new(std::ptr::dangling()).unwrap(),
            magazine: -3,
            out: false,
            reserve: 123_456,
            model: None,
        });
        assert_eq!(key.magazine, 0);
        assert_eq!(key.reserve, MAX_SHOWN);
    }

    /// The widest counts fit the texture with room for the halo on every side, so it never reaches
    /// the texture's edge.
    #[test]
    fn the_widest_count_fits_its_texture() {
        let (width, height) = COUNT_TEXELS;
        for digit in 0..=9 {
            let count = digit * 1111;
            for (size, bold) in [(MAGAZINE_PX, MAGAZINE_BOLD), (RESERVE_PX, RESERVE_BOLD)] {
                let mask = figures(count, size, bold);
                assert!(
                    mask.width + 2 * (HALO_REACH + 1) <= width,
                    "{count}: {}",
                    mask.width
                );
            }
        }
        let stack = Ink::of(MAGAZINE_PX).height() + ROW_GAP + Ink::of(RESERVE_PX).height();
        assert!(stack + 2 * (HALO_REACH + 1) <= height, "{stack}");
    }

    /// The sizes are fixed so that a two-digit magazine is about as wide as a three-digit reserve.
    #[test]
    fn a_two_digit_magazine_is_about_as_wide_as_a_three_digit_reserve() {
        for (magazine, reserve) in [(30, 450), (12, 180), (99, 999)] {
            let magazine = figures(magazine, MAGAZINE_PX, MAGAZINE_BOLD).width as f32;
            let reserve = figures(reserve, RESERVE_PX, RESERVE_BOLD).width as f32;
            assert!(
                (magazine / reserve - 1.0).abs() < 0.2,
                "{magazine} {reserve}"
            );
        }
    }

    /// The lit texels' rows, and how many are exactly `colour`.
    fn lit(texels: &[u8], colour: [u8; 4]) -> (Vec<u32>, usize) {
        let (width, _) = COUNT_TEXELS;
        let pixels = texels.as_chunks::<4>().0;
        let rows = pixels
            .iter()
            .enumerate()
            .filter(|(_, p)| **p == premultiply(colour))
            .map(|(i, _)| i as u32 / width)
            .collect::<Vec<_>>();
        let count = rows.len();
        (rows, count)
    }

    #[test]
    fn the_magazine_stands_over_a_dimmer_reserve() {
        let (w, h) = COUNT_TEXELS;
        let full = paint(
            w,
            h,
            CountKey {
                magazine: 30,
                reserve: 450,
            },
        );
        assert_eq!(full.len(), (w * h * 4) as usize);
        let pixels = full.as_chunks::<4>().0;
        assert!(pixels.iter().all(|p| p.iter().take(3).all(|c| *c <= p[3])));
        for y in 0..h {
            for x in 0..w {
                if x == 0 || x == w - 1 || y == 0 || y == h - 1 {
                    assert_eq!(pixels[(y * w + x) as usize], [0; 4], "{x} {y}");
                }
            }
        }
        assert!(pixels.iter().filter(|p| p[3] == 0).count() > pixels.len() / 3);
        let (magazine_rows, magazine) = lit(&full, TEXT);
        let (reserve_rows, reserve) = lit(&full, TEXT_DIM);
        assert!(magazine > 0 && reserve > 0);
        assert_eq!(lit(&full, ALERT).1, 0);
        // The magazine's figures are all above the reserve's, and taller.
        let span = |rows: &[u32]| (*rows.iter().min().unwrap(), *rows.iter().max().unwrap());
        let (magazine_top, magazine_bottom) = span(&magazine_rows);
        let (reserve_top, reserve_bottom) = span(&reserve_rows);
        assert!(magazine_bottom < reserve_top);
        assert!(magazine_bottom - magazine_top > reserve_bottom - reserve_top);
        // The reserve stands near the bottom edge: the halo's room and little more.
        assert!(h - 1 - reserve_bottom <= HALO_REACH + 4, "{reserve_bottom}");
        let empty = paint(
            w,
            h,
            CountKey {
                magazine: 0,
                reserve: 450,
            },
        );
        assert!(lit(&empty, ALERT).1 > 0);
        assert_eq!(lit(&empty, TEXT).1, 0);
        assert!(lit(&empty, TEXT_DIM).1 > 0);
    }

    /// The magazine's figures stand about half as far above the gun as they did as a single line, whose
    /// middle was 48 mm above it, and the reserve under them stays clear of the gun's highest point,
    /// its sights included.
    #[test]
    fn the_magazine_stands_close_over_the_gun() {
        let (w, h) = COUNT_TEXELS;
        let texels = paint(
            w,
            h,
            CountKey {
                magazine: 30,
                reserve: 450,
            },
        );
        let ammo = &HAND_ANCHORED.get().anchored.ammo;
        let metres = ammo.width_m / w as f32;
        let above =
            |row: f32| ammo.gun_clearance_m + (h as f32 - FIGURES_MARGIN as f32 - row) * metres;
        let span = |colour| {
            let rows = lit(&texels, colour).0;
            (*rows.iter().min().unwrap(), *rows.iter().max().unwrap())
        };
        let (top, bottom) = span(TEXT);
        let magazine = above((top + bottom + 1) as f32 * 0.5);
        assert!((0.022..=0.026).contains(&magazine), "{magazine}");
        let reserve = above(span(TEXT_DIM).1 as f32 + 1.0);
        assert!((0.001..=0.004).contains(&reserve), "{reserve}");
    }

    /// The rows stay put as the counts change: the magazine's ink starts on the same row whatever
    /// its figures.
    #[test]
    fn the_rows_do_not_move_with_the_count() {
        let (w, h) = COUNT_TEXELS;
        let top = |magazine: u32| {
            let texels = paint(
                w,
                h,
                CountKey {
                    magazine,
                    reserve: 100,
                },
            );
            *lit(&texels, TEXT).0.iter().min().unwrap()
        };
        let tops = [11, 30, 47, 100, 8].map(top);
        assert!(tops.iter().all(|t| t.abs_diff(tops[0]) <= 1), "{tops:?}");
    }
}
