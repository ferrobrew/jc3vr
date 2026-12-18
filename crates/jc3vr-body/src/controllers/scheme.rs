//! Controller versus gamepad scheme selection from the settings and the published controller
//! frame. The scheme type and its rule live in [`jc3vr_input::scheme`].

use jc3vr_input::{
    frame::{self, ControllerFrame, Hand},
    scheme::{Scheme, resolve},
};
use jc3vr_view::vr::input::config::{CONTROLLERS_ENABLED, DOMINANT_HAND};

/// Whether the controllers' master switch is on, whatever the scheme in effect. One config read,
/// released before this returns, so it composes with other reads in one expression.
#[inline]
pub fn enabled() -> bool {
    *CONTROLLERS_ENABLED.lock()
}

/// The scheme in effect now. Cheap: one config read and a peek at the published controller frame.
///
/// A controller is present when the last published frame had one active, however old that frame
/// is. The frame loop clears the frame when the controllers go (disabled, the session stopped, or
/// sampling failed), so an old frame means only that the loop is blocked in a long frame: the
/// first switch between the stereo modes held the frame for 1.8 s, which outlasts the age past
/// which [`frame::latest`] counts a frame as gone, and for one input tick the scheme read as the
/// gamepad's, which released every weapon, stood the body down, and removed the held-object
/// capsules. A frame that stale still releases the buttons it holds, which is the bindings' own
/// rule and not the scheme's.
pub fn current() -> Scheme {
    let enabled = *CONTROLLERS_ENABLED.lock();
    let present =
        enabled && frame::with_last_published(ControllerFrame::any_active).unwrap_or(false);
    resolve(enabled, present)
}

/// Whether the controller scheme is in effect: the gate every controller subsystem checks.
pub fn is_controllers() -> bool {
    current() == Scheme::Controllers
}

/// The dominant hand the mod's hand roles follow: the gun hand, the grapple's ray, the readouts on
/// the wrists, the mirrored sticks and levers, and the bindings' reading of the buttons. While
/// controller bindings are attached it is the hand they were suggested for, since OpenXR keeps
/// those until the game restarts and the buttons stay laid out for it; a change of
/// [`DOMINANT_HAND`] takes effect for the roles at the same restart as for the buttons, so the two
/// never disagree.
#[inline]
pub fn acting_hand() -> Hand {
    let dominant = *DOMINANT_HAND.lock();
    acting_hand_for(dominant)
}

/// [`acting_hand`] for a configured `dominant` hand already read from the settings.
#[inline]
pub fn acting_hand_for(dominant: Hand) -> Hand {
    resolve_acting_hand(dominant, jc3vr_view::vr::input::bound_hand())
}

/// The hand the roles follow for a configured `dominant` hand and the hand the attached bindings
/// were suggested for, `bound`, if any.
#[inline]
fn resolve_acting_hand(dominant: Hand, bound: Option<Hand>) -> Hand {
    bound.unwrap_or(dominant)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roles_follow_the_bound_hand_until_a_restart() {
        assert_eq!(resolve_acting_hand(Hand::Left, None), Hand::Left);
        assert_eq!(
            resolve_acting_hand(Hand::Left, Some(Hand::Right)),
            Hand::Right
        );
        assert_eq!(
            resolve_acting_hand(Hand::Right, Some(Hand::Right)),
            Hand::Right
        );
    }
}
