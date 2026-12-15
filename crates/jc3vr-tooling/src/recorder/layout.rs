//! Where each eye lands in the recorded frame, and how big the frame is.
//!
//! The recorder draws both eyes into one frame ([`crate::recorder::convert`]). Each eye keeps its
//! render aspect ratio and is scaled to a chosen width, so a 1920-wide eye still holds a 1920x1080
//! single-eye crop with the eye's full height around it. [`Arrangement::SideBySide`] places the two
//! eyes at that width next to each other, left eye on the left. [`Arrangement::LeftWithHalfRight`]
//! keeps the left eye at the full width and puts the right eye beside it at half size, at the top,
//! for a host that cannot take the bandwidth of the full pair: about 40 percent fewer pixels.
//!
//! Every rectangle has an even origin and an even size, since 4:2:0 chroma covers 2x2 luma blocks
//! and a block must not straddle an eye's edge.
//!
//! The layout is fixed for a take, from the eye render size at the time the format settles
//! (`crate::recorder::settle`). An eye whose render size later changes to a different aspect is
//! fitted into its rectangle rather than stretched ([`StreamLayout::fit_eyes`], [`aspect_fit`]):
//! scaled to fill one axis and centred on the other, with black bars around it.

use std::fmt;

use serde::{Deserialize, Serialize};

/// How the two eyes share the recorded frame.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrangement {
    /// Both eyes at the chosen width, side by side.
    #[default]
    SideBySide,
    /// The left eye at the chosen width, and the right eye at half size beside it, at the top.
    LeftWithHalfRight,
}

impl Arrangement {
    /// The name the debug UI uses.
    pub fn label(self) -> &'static str {
        match self {
            Self::SideBySide => "side_by_side",
            Self::LeftWithHalfRight => "left_with_half_right",
        }
    }
}

/// One eye's rectangle in the frame, in luma pixels.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct EyeRect {
    pub eye: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The recorded frame's size and where each eye is in it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct StreamLayout {
    pub width: u32,
    pub height: u32,
    pub arrangement: Arrangement,
    /// The left eye's rectangle, then the right eye's.
    pub eyes: [EyeRect; 2],
}

/// The left eye's render width and height, then the right's.
pub(crate) type EyeSizes = [(u32, u32); 2];

/// The frame a take encodes: its layout and fixed rate.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct VideoFormat {
    pub(crate) layout: StreamLayout,
    pub(crate) frame_rate: u32,
}

/// What the encoder is given: at most `pixels_per_second` of frame, at `frame_rate`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct PixelBudget {
    pub(crate) frame_rate: u32,
    pub(crate) pixels_per_second: f64,
}

/// The narrowest eye the recorder accepts.
pub const MIN_EYE_WIDTH: u32 = 320;
/// The widest eye the recorder accepts. Two eyes at this width make a 4096-wide frame, the widest
/// H.264 frame the hardware encoders take.
pub const MAX_EYE_WIDTH: u32 = 2048;
/// The default eye width: wide enough for a 1920x1080 crop of one eye.
pub(crate) const DEFAULT_EYE_WIDTH: u32 = 1920;

/// The eye render size gave no frame.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LayoutError {
    /// An eye render dimension is zero.
    EmptyEye { width: u32, height: u32 },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyEye { width, height } => write!(
                f,
                "recorder layout: the eye render size {width}x{height} is empty"
            ),
        }
    }
}

impl std::error::Error for LayoutError {}

impl StreamLayout {
    /// The layout for eyes rendered at `eye_width` x `eye_height`, with each eye scaled to
    /// `target_width` (clamped to [`MIN_EYE_WIDTH`]..=[`MAX_EYE_WIDTH`] and rounded to even).
    pub fn new(
        eye_width: u32,
        eye_height: u32,
        target_width: u32,
        arrangement: Arrangement,
    ) -> Result<Self, LayoutError> {
        if eye_width == 0 || eye_height == 0 {
            return Err(LayoutError::EmptyEye {
                width: eye_width,
                height: eye_height,
            });
        }
        let width = clamp_eye_width(target_width);
        let height = round_even(f64::from(eye_height) * f64::from(width) / f64::from(eye_width));
        let left = EyeRect {
            eye: 0,
            x: 0,
            y: 0,
            width,
            height,
        };
        let layout = match arrangement {
            Arrangement::SideBySide => Self {
                width: width * 2,
                height,
                arrangement,
                eyes: [
                    left,
                    EyeRect {
                        eye: 1,
                        x: width,
                        ..left
                    },
                ],
            },
            Arrangement::LeftWithHalfRight => {
                let half_width = round_even(f64::from(width) / 2.0);
                let half_height = round_even(f64::from(height) / 2.0);
                Self {
                    width: width + half_width,
                    height,
                    arrangement,
                    eyes: [
                        left,
                        EyeRect {
                            eye: 1,
                            x: width,
                            y: 0,
                            width: half_width,
                            height: half_height,
                        },
                    ],
                }
            }
        };
        Ok(layout)
    }

    /// The layout [`new`](Self::new) builds, narrowed when its frames at the budget's rate come to
    /// more than the budget's pixels a second: to the widest even eye width that fits, and never
    /// below [`MIN_EYE_WIDTH`].
    pub fn within_budget(
        eye_width: u32,
        eye_height: u32,
        target_width: u32,
        arrangement: Arrangement,
        budget: PixelBudget,
    ) -> Result<Self, LayoutError> {
        let layout = |width: u32| Self::new(eye_width, eye_height, width, arrangement);
        let fits = |layout: &Self| layout.pixel_rate(budget.frame_rate) <= budget.pixels_per_second;
        let full = layout(target_width)?;
        if fits(&full) {
            return Ok(full);
        }
        // Search the even widths, in steps of two: `narrow` fits or is the narrowest, `wide` does
        // not fit. The frame grows with the eye width, so the fits form one run below the misses.
        let (mut narrow, mut wide) = (MIN_EYE_WIDTH / 2, full.eyes[0].width / 2);
        while wide - narrow > 1 {
            let middle = (narrow + wide) / 2;
            if fits(&layout(middle * 2)?) {
                narrow = middle;
            } else {
                wide = middle;
            }
        }
        layout(narrow * 2)
    }

    /// The pixels a second this layout's frames come to at `frame_rate`.
    fn pixel_rate(&self, frame_rate: u32) -> f64 {
        f64::from(self.width) * f64::from(self.height) * f64::from(frame_rate)
    }

    /// The byte length of one planar 4:2:0 frame.
    pub fn frame_len(&self) -> usize {
        self.width as usize * self.height as usize * 3 / 2
    }

    /// Where each eye's image goes in the frame when the eyes render at `sizes` (the left eye's
    /// width and height, then the right's). An eye at a size this layout was built for fills its
    /// rectangle exactly, as does any size that gives the same layout; any other size is fitted
    /// into its rectangle with its aspect kept ([`aspect_fit`]).
    pub fn fit_eyes(&self, sizes: EyeSizes) -> [EyeRect; 2] {
        let mut rects = self.eyes;
        for (rect, (width, height)) in rects.iter_mut().zip(sizes) {
            let same = Self::new(width, height, self.eyes[0].width, self.arrangement)
                .is_ok_and(|layout| layout == *self);
            if !same {
                *rect = aspect_fit(*rect, width, height);
            }
        }
        rects
    }
}

/// The largest rectangle inside `slot` with the aspect of an eye rendered at `width` x `height`,
/// centred, with an even origin and an even size. It fills the slot's width and is letterboxed when
/// the eye is wider than the slot, and fills its height and is pillarboxed when the eye is taller.
/// An empty eye gets an empty rectangle, which the pack pass leaves black.
pub(crate) fn aspect_fit(slot: EyeRect, width: u32, height: u32) -> EyeRect {
    if width == 0 || height == 0 {
        return EyeRect {
            width: 0,
            height: 0,
            ..slot
        };
    }
    // The width-filling height uses the layout's own rule, so an eye at the slot's aspect fills it.
    let fitted_height = round_even(f64::from(height) * f64::from(slot.width) / f64::from(width));
    let (fit_width, fit_height) = if fitted_height <= slot.height {
        (slot.width, fitted_height)
    } else {
        let fitted_width =
            round_even(f64::from(width) * f64::from(slot.height) / f64::from(height));
        (fitted_width.min(slot.width), slot.height)
    };
    EyeRect {
        eye: slot.eye,
        x: slot.x + (((slot.width - fit_width) / 2) & !1),
        y: slot.y + (((slot.height - fit_height) / 2) & !1),
        width: fit_width,
        height: fit_height,
    }
}

/// Eye sizes for a log line: one size when both eyes share it, or each eye's.
pub(crate) fn size_label(sizes: EyeSizes) -> String {
    match sizes {
        [(width, height), right] if right == (width, height) => format!("{width}x{height}"),
        [(lw, lh), (rw, rh)] => format!("{lw}x{lh} (left) and {rw}x{rh} (right)"),
    }
}

/// Clamp a requested eye width to the accepted range, rounded to even.
pub(crate) fn clamp_eye_width(width: u32) -> u32 {
    width.clamp(MIN_EYE_WIDTH, MAX_EYE_WIDTH) & !1
}

/// The nearest even integer to `value`, at least two and saturating below `u32::MAX`.
fn round_even(value: f64) -> u32 {
    ((value / 2.0).round() as u32).clamp(1, u32::MAX / 2) * 2
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use test_case::test_case;

    use super::*;

    /// The headsets in the capture plan, at their runtime-recommended eye sizes, each eye scaled to
    /// 1920 wide.
    #[test_case(2016, 2240, 3840, 2134 ; "valve index")]
    #[test_case(2064, 2208, 3840, 2054 ; "quest 3")]
    #[test_case(1832, 1920, 3840, 2012 ; "quest 2, scaled up")]
    #[test_case(3584, 3561, 3840, 1908 ; "beyond 2e")]
    fn side_by_side_keeps_each_eyes_aspect_at_1920_wide(
        eye_width: u32,
        eye_height: u32,
        width: u32,
        height: u32,
    ) {
        let layout = StreamLayout::new(eye_width, eye_height, 1920, Arrangement::SideBySide)
            .expect("a layout");
        assert_eq!((layout.width, layout.height), (width, height));
        assert_eq!(
            layout.eyes,
            [
                EyeRect {
                    eye: 0,
                    x: 0,
                    y: 0,
                    width: 1920,
                    height,
                },
                EyeRect {
                    eye: 1,
                    x: 1920,
                    y: 0,
                    width: 1920,
                    height,
                },
            ]
        );
    }

    #[test]
    fn a_1920_wide_eye_holds_a_1920_by_1080_crop() {
        for (w, h) in [(2016, 2240), (2064, 2208), (1832, 1920), (3584, 3561)] {
            let layout = StreamLayout::new(w, h, DEFAULT_EYE_WIDTH, Arrangement::SideBySide)
                .expect("a layout");
            assert!(layout.eyes[0].width >= 1920 && layout.eyes[0].height >= 1080);
        }
    }

    #[test]
    fn left_with_half_right_puts_a_half_size_right_eye_at_the_top() {
        let layout =
            StreamLayout::new(2016, 2240, 1920, Arrangement::LeftWithHalfRight).expect("a layout");
        assert_eq!((layout.width, layout.height), (2880, 2134));
        assert_eq!(
            layout.eyes[1],
            EyeRect {
                eye: 1,
                x: 1920,
                y: 0,
                width: 960,
                height: 1068,
            }
        );
        // About 9.2 MB a frame, against 12.3 MB for the full pair.
        assert_eq!(layout.frame_len(), 2880 * 2134 * 3 / 2);
    }

    #[test]
    fn rectangles_are_even_and_inside_the_frame() {
        for target in [MIN_EYE_WIDTH, 777, 1280, 1920, 1921, MAX_EYE_WIDTH, 9000] {
            for (w, h) in [(2016, 2240), (3584, 3561), (1001, 999), (64, 4000)] {
                for arrangement in [Arrangement::SideBySide, Arrangement::LeftWithHalfRight] {
                    let layout = StreamLayout::new(w, h, target, arrangement).expect("a layout");
                    assert_eq!(layout.width % 2, 0);
                    assert_eq!(layout.height % 2, 0);
                    for rect in layout.eyes {
                        for v in [rect.x, rect.y, rect.width, rect.height] {
                            assert_eq!(v % 2, 0, "{rect:?} in {layout:?}");
                        }
                        assert!(rect.x + rect.width <= layout.width);
                        assert!(rect.y + rect.height <= layout.height);
                        assert!(rect.width > 0 && rect.height > 0);
                    }
                }
            }
        }
    }

    /// The budget the recording tuning gives the encoder.
    const BUDGET_PIXELS_PER_SECOND: f64 = 220e6;

    fn budget(frame_rate: u32) -> PixelBudget {
        PixelBudget {
            frame_rate,
            pixels_per_second: BUDGET_PIXELS_PER_SECOND,
        }
    }

    #[test]
    fn a_layout_inside_the_budget_keeps_its_width() {
        let layout =
            StreamLayout::within_budget(3584, 3561, 1920, Arrangement::SideBySide, budget(30))
                .unwrap();
        assert_eq!((layout.width, layout.height), (3840, 1908));
    }

    #[test_case(Arrangement::SideBySide, 1214 ; "side by side")]
    #[test_case(Arrangement::LeftWithHalfRight, 1402 ; "left with half right")]
    fn a_layout_over_the_budget_narrows_to_the_widest_width_that_fits(
        arrangement: Arrangement,
        expected_width: u32,
    ) {
        let layout =
            StreamLayout::within_budget(3584, 3561, 1920, arrangement, budget(75)).unwrap();
        assert_eq!(layout.eyes[0].width, expected_width);
        assert!(layout.pixel_rate(75) <= BUDGET_PIXELS_PER_SECOND);
        let wider = StreamLayout::new(3584, 3561, expected_width + 2, arrangement).unwrap();
        assert!(wider.pixel_rate(75) > BUDGET_PIXELS_PER_SECOND);
    }

    #[test]
    fn the_budget_never_narrows_an_eye_below_the_narrowest() {
        let starved = PixelBudget {
            frame_rate: 75,
            pixels_per_second: 1.0,
        };
        let layout =
            StreamLayout::within_budget(3584, 3561, 1920, Arrangement::SideBySide, starved)
                .unwrap();
        assert_eq!(layout.eyes[0].width, MIN_EYE_WIDTH);
    }

    #[test]
    fn the_eye_width_is_clamped_and_even() {
        assert_eq!(clamp_eye_width(0), MIN_EYE_WIDTH);
        assert_eq!(clamp_eye_width(1281), 1280);
        assert_eq!(clamp_eye_width(100_000), MAX_EYE_WIDTH);
    }

    #[test]
    fn eyes_at_the_layouts_size_fill_their_rectangles() {
        for target in [MIN_EYE_WIDTH, 777, 1920, MAX_EYE_WIDTH] {
            for (w, h) in [
                (2016, 2240),
                (3584, 3561),
                (1920, 1080),
                (1001, 999),
                (64, 4000),
            ] {
                for arrangement in [Arrangement::SideBySide, Arrangement::LeftWithHalfRight] {
                    let layout = StreamLayout::new(w, h, target, arrangement).expect("a layout");
                    assert_eq!(layout.fit_eyes([(w, h); 2]), layout.eyes, "{layout:?}");
                }
            }
        }
    }

    /// The take that fixed its format at the flatscreen size a moment before the headset's eyes
    /// arrived: the square eyes are pillarboxed, not squashed.
    #[test]
    fn headset_eyes_in_a_flatscreen_stream_are_pillarboxed() {
        let layout =
            StreamLayout::new(1920, 1080, 1920, Arrangement::SideBySide).expect("a layout");
        assert_eq!(
            layout.fit_eyes([(3584, 3561); 2]),
            [
                EyeRect {
                    eye: 0,
                    x: 416,
                    y: 0,
                    width: 1086,
                    height: 1080,
                },
                EyeRect {
                    eye: 1,
                    x: 1920 + 416,
                    y: 0,
                    width: 1086,
                    height: 1080,
                },
            ]
        );
    }

    /// A headset take whose session is lost renders flatscreen eyes into the headset's frame.
    #[test]
    fn flatscreen_eyes_in_a_headset_stream_are_letterboxed() {
        let layout =
            StreamLayout::new(3584, 3561, 1920, Arrangement::SideBySide).expect("a layout");
        assert_eq!(
            layout.fit_eyes([(1920, 1080), (3584, 3561)]),
            [
                EyeRect {
                    eye: 0,
                    x: 0,
                    y: 414,
                    width: 1920,
                    height: 1080,
                },
                layout.eyes[1],
            ]
        );
    }

    #[test_case(1920, 1080, 1920, 1080 ; "the slot's own aspect fills it")]
    #[test_case(3840, 1080, 1920, 540 ; "a wider eye fills the width")]
    #[test_case(1080, 1080, 1080, 1080 ; "a square eye fills the height")]
    #[test_case(100, 4000, 28, 1080 ; "a sliver keeps an even width")]
    fn an_eye_is_fitted_with_its_aspect(width: u32, height: u32, fit_width: u32, fit_height: u32) {
        let slot = EyeRect {
            eye: 1,
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let fitted = aspect_fit(slot, width, height);
        assert_eq!((fitted.width, fitted.height), (fit_width, fit_height));
        assert_eq!(fitted.eye, 1);
    }

    #[test]
    fn a_fitted_eye_is_even_centred_and_inside_its_slot() {
        let slots = [(1920, 1908), (1920, 1080), (960, 1068), (320, 2), (2, 320)];
        let sizes = [
            (3584, 3561),
            (1920, 1080),
            (2016, 2240),
            (1001, 999),
            (64, 4000),
            (4000, 64),
            (1, 1),
            (u32::MAX, 1),
            (1, u32::MAX),
        ];
        for (slot_width, slot_height) in slots {
            let slot = EyeRect {
                eye: 0,
                x: 1920,
                y: 2,
                width: slot_width,
                height: slot_height,
            };
            for (width, height) in sizes {
                let fitted = aspect_fit(slot, width, height);
                let context = format!("{width}x{height} in {slot:?}: {fitted:?}");
                for v in [fitted.x, fitted.y, fitted.width, fitted.height] {
                    assert_eq!(v % 2, 0, "{context}");
                }
                assert!(fitted.width > 0 && fitted.height > 0, "{context}");
                assert!(fitted.x >= slot.x && fitted.y >= slot.y, "{context}");
                assert!(fitted.x + fitted.width <= slot.x + slot.width, "{context}");
                assert!(
                    fitted.y + fitted.height <= slot.y + slot.height,
                    "{context}"
                );
                assert!(
                    fitted.width == slot.width || fitted.height == slot.height,
                    "{context}"
                );
                let (left, right) = (
                    fitted.x - slot.x,
                    slot.x + slot.width - fitted.x - fitted.width,
                );
                let (top, bottom) = (
                    fitted.y - slot.y,
                    slot.y + slot.height - fitted.y - fitted.height,
                );
                assert!(right - left <= 2 && bottom - top <= 2, "{context}");
                // Within the rounding of each side to even, the eye keeps its aspect.
                let aspect = f64::from(width) / f64::from(height);
                let fitted_aspect = f64::from(fitted.width) / f64::from(fitted.height);
                let tolerance = f64::from(fitted.width + 2) / f64::from(fitted.height.max(3) - 2)
                    - f64::from(fitted.width.max(3) - 2) / f64::from(fitted.height + 2);
                let clipped = fitted.width == 2 || fitted.height == 2;
                assert!(
                    clipped || (aspect - fitted_aspect).abs() <= tolerance,
                    "{context}: aspect {aspect} against {fitted_aspect}"
                );
            }
        }
    }

    #[test]
    fn an_empty_eye_fits_as_an_empty_rectangle() {
        let slot = EyeRect {
            eye: 0,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let fitted = aspect_fit(slot, 0, 1080);
        assert_eq!((fitted.width, fitted.height), (0, 0));
    }

    #[test]
    fn an_empty_eye_is_refused() {
        assert_eq!(
            StreamLayout::new(0, 100, 1920, Arrangement::SideBySide),
            Err(LayoutError::EmptyEye {
                width: 0,
                height: 100
            })
        );
    }
}
