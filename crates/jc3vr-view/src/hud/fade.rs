//! The fade a floating panel hides a jump behind: dark out, the change while it is dark, then back
//! in. The panel's follow uses it to snap across a camera cut, and the room-locked panel
//! ([`crate::vr::room_panel`]) uses it to move to a new place after a long look away. The state is
//! pure, so its timing is unit-tested without a headset.

/// A fade out, a swap, and a fade in. Steady at full opacity until [`begin`](FadeSwap::begin).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FadeSwap {
    phase: Phase,
    opacity: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Phase {
    Steady,
    Out,
    In,
}

impl FadeSwap {
    /// Steady at full opacity.
    pub const fn new() -> Self {
        Self {
            phase: Phase::Steady,
            opacity: 1.0,
        }
    }

    /// Start dark and fade in: for a panel that has just appeared.
    pub const fn dark() -> Self {
        Self {
            phase: Phase::In,
            opacity: 0.0,
        }
    }

    /// Start fading out toward the swap. A fade already going out continues, and one coming back
    /// in turns round from its current opacity.
    pub fn begin(&mut self) {
        self.phase = Phase::Out;
    }

    /// Whether the panel is at full opacity with no fade pending.
    pub fn is_steady(&self) -> bool {
        self.phase == Phase::Steady
    }

    /// Whether the fade is going out, so the panel is still waiting to change.
    pub fn is_fading_out(&self) -> bool {
        self.phase == Phase::Out
    }

    /// The opacity now, `0` (dark) to `1` (clear).
    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    /// Advance by `dt` seconds with each leg taking `fade_s` seconds from clear to dark or back.
    /// Returns whether the swap is due this step: the panel reached dark, and the caller makes the
    /// change now, while nothing shows it.
    pub fn advance(&mut self, dt: f32, fade_s: f32) -> bool {
        let step = if fade_s > 0.0 {
            dt.max(0.0) / fade_s
        } else {
            f32::INFINITY
        };
        match self.phase {
            Phase::Steady => false,
            Phase::Out => {
                self.opacity = (self.opacity - step).max(0.0);
                if self.opacity > 0.0 {
                    return false;
                }
                self.phase = Phase::In;
                true
            }
            Phase::In => {
                self.opacity = (self.opacity + step).min(1.0);
                if self.opacity >= 1.0 {
                    self.phase = Phase::Steady;
                }
                false
            }
        }
    }
}

impl Default for FadeSwap {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steady_fade_stays_clear_and_never_swaps() {
        let mut fade = FadeSwap::new();
        assert!(!fade.advance(1.0, 0.25));
        assert!(fade.is_steady());
        assert_eq!(fade.opacity(), 1.0);
    }

    #[test]
    fn the_swap_is_due_once_the_fade_out_reaches_dark() {
        let mut fade = FadeSwap::new();
        fade.begin();
        assert!(!fade.advance(0.1, 0.4));
        assert!((fade.opacity() - 0.75).abs() < 1e-6);
        assert!(!fade.advance(0.2, 0.4));
        assert!(fade.advance(0.2, 0.4));
        assert_eq!(fade.opacity(), 0.0);
        assert!(!fade.is_fading_out());
    }

    #[test]
    fn the_fade_returns_to_steady_after_the_swap() {
        let mut fade = FadeSwap::new();
        fade.begin();
        assert!(fade.advance(1.0, 0.5));
        assert!(!fade.advance(0.25, 0.5));
        assert!((fade.opacity() - 0.5).abs() < 1e-6);
        assert!(!fade.advance(0.25, 0.5));
        assert!(fade.is_steady());
        assert_eq!(fade.opacity(), 1.0);
    }

    #[test]
    fn a_dark_start_fades_in_without_a_swap() {
        let mut fade = FadeSwap::dark();
        assert_eq!(fade.opacity(), 0.0);
        assert!(!fade.advance(0.1, 0.2));
        assert!((fade.opacity() - 0.5).abs() < 1e-6);
        assert!(!fade.advance(0.1, 0.2));
        assert!(fade.is_steady());
    }

    #[test]
    fn a_fade_in_turns_round_from_its_current_opacity() {
        let mut fade = FadeSwap::dark();
        fade.advance(0.1, 0.2);
        fade.begin();
        assert!(fade.is_fading_out());
        assert!(fade.advance(0.1, 0.2));
    }

    #[test]
    fn a_zero_length_fade_swaps_at_once() {
        let mut fade = FadeSwap::new();
        fade.begin();
        assert!(fade.advance(0.016, 0.0));
        assert!(!fade.advance(0.016, 0.0));
        assert!(fade.is_steady());
        assert_eq!(fade.opacity(), 1.0);
    }
}
