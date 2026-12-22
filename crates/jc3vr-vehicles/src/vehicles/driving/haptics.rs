//! The haptic cues the physical controls give the hands holding them: the wheel's and the
//! handlebars' stop and centre, the sticks' and levers' stops, the levers' neutral, the throttle's
//! afterburner gate, and the cockpit buttons.

use jc3vr_body::controllers::{grab::cockpit::ControlKind, haptics};
use jc3vr_input::{frame::Hand, haptics::cues::Event};

use crate::vehicles::driving::{
    physical::{ControlCue, Outputs, buttons::ButtonEvent},
    steering::WheelCue,
};

/// Play the cues of the controls whose cues fired this tick on the hands holding them, and the
/// cues of the hands that pressed or let go of a cockpit button or a twist grip. `holds` is the
/// control each hand holds, indexed by [`Hand::index`].
pub(crate) fn pulse(outputs: &Outputs, holds: [Option<ControlKind>; 2], buttons: &[ButtonEvent]) {
    for event in buttons {
        let cue = if event.engages() {
            Event::ButtonPress
        } else {
            Event::ButtonRelease
        };
        haptics::play(event.hand(), cue);
    }
    for hand in Hand::BOTH {
        if let Some(cue) = holds[hand.index()].and_then(|kind| held_cue(outputs, kind)) {
            haptics::play(hand, cue);
        }
    }
}

/// The cue a hand holding `kind` feels this tick, if that control's cue fired.
fn held_cue(outputs: &Outputs, kind: ControlKind) -> Option<Event> {
    match kind {
        ControlKind::Wheel | ControlKind::Handlebars => outputs.wheel_cue.map(steering_cue),
        ControlKind::Cyclic | ControlKind::FlightStick | ControlKind::Yoke => {
            outputs.stick_cue.map(control_cue)
        }
        ControlKind::Collective | ControlKind::Throttle => outputs.lever_cue.map(control_cue),
    }
}

/// The cue the wheel's or the handlebars' cue plays.
const fn steering_cue(cue: WheelCue) -> Event {
    match cue {
        WheelCue::Stop => Event::SteeringStop,
        WheelCue::Centre => Event::SteeringCentre,
    }
}

/// The cue a stick's or a lever's cue plays: a bump at a stop, a tick at neutral and at a stick's
/// centre, a firm bump at the afterburner gate, which the hand has to find without looking, light
/// ticks along the throttle's forward section, a thud at its zero stop, and a buzz through its zero
/// gate.
const fn control_cue(cue: ControlCue) -> Event {
    match cue {
        ControlCue::Stop => Event::ControlStop,
        ControlCue::Neutral | ControlCue::Centre => Event::ControlNeutral,
        ControlCue::Gate => Event::ThrottleGate,
        ControlCue::Step => Event::ThrottleStep,
        ControlCue::ZeroStop => Event::ThrottleZero,
        ControlCue::ReverseGate => Event::ThrottleReverse,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEERS: [ControlKind; 2] = [ControlKind::Wheel, ControlKind::Handlebars];
    const STICKS: [ControlKind; 3] = [
        ControlKind::Cyclic,
        ControlKind::FlightStick,
        ControlKind::Yoke,
    ];
    const LEVERS: [ControlKind; 2] = [ControlKind::Collective, ControlKind::Throttle];

    #[test]
    fn the_wheel_and_the_handlebars_both_give_the_steering_cues() {
        for (cue, event) in [
            (WheelCue::Stop, Event::SteeringStop),
            (WheelCue::Centre, Event::SteeringCentre),
        ] {
            let outputs = Outputs {
                wheel_cue: Some(cue),
                ..Outputs::NONE
            };
            for kind in STEERS {
                assert_eq!(held_cue(&outputs, kind), Some(event), "{kind:?}");
            }
            for kind in STICKS.into_iter().chain(LEVERS) {
                assert_eq!(held_cue(&outputs, kind), None, "{kind:?}");
            }
        }
    }

    #[test]
    fn a_stick_and_a_lever_each_give_only_their_own_cue() {
        let outputs = Outputs {
            stick_cue: Some(ControlCue::Stop),
            lever_cue: Some(ControlCue::Gate),
            ..Outputs::NONE
        };
        for kind in STEERS {
            assert_eq!(held_cue(&outputs, kind), None, "{kind:?}");
        }
        for kind in STICKS {
            assert_eq!(
                held_cue(&outputs, kind),
                Some(Event::ControlStop),
                "{kind:?}"
            );
        }
        for kind in LEVERS {
            assert_eq!(
                held_cue(&outputs, kind),
                Some(Event::ThrottleGate),
                "{kind:?}"
            );
        }
    }
}
