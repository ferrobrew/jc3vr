//! The detonate act a press of the detonator asks for. Pure.
//!
//! A press asks the weapon to detonate the placed charges ([`Act::asked_by`]), and the game answers
//! by playing its upper-body detonate act some ticks later, which shows the weapon's own model of
//! the detonator and puts it at the act's attach bone. The act's model is hidden and the detonator
//! the mod owns is drawn at the pressing hand in its place
//! ([`detonator`](crate::controllers::weapons::c4::detonator)), as it is for a detonator already
//! in a hand, so there is one detonator at a time and it sits in the fist as the owned one does.

use std::time::Instant;

use jc3vr_input::frame::Hand;

/// A detonate act asked for, and whether the game is playing it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Act {
    /// The hand whose press asked for the detonation.
    pub hand: Hand,
    /// When the game's act began playing, while it does.
    playing_since: Option<Instant>,
}

/// What a step changed about the act.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) enum Change {
    /// The game began playing the act.
    Began,
    /// The game stopped playing the act, which had played for `played_s` seconds.
    Ended { played_s: f32 },
}

impl Act {
    /// An act asked for by `hand`'s press, not yet playing.
    pub(super) const fn asked_by(hand: Hand) -> Self {
        Self {
            hand,
            playing_since: None,
        }
    }

    /// Whether the game is playing the act.
    pub(super) const fn playing(self) -> bool {
        self.playing_since.is_some()
    }
}

/// The act after a weapon update at `now`, with what changed. `playing` is whether the character is
/// playing the detonate act, and `pending` whether a detonation request still waits on the game: an
/// act that is not playing and has nothing waiting is over, whether it played or the game never
/// took the request.
pub(super) fn step(
    act: Option<Act>,
    playing: bool,
    pending: bool,
    now: Instant,
) -> (Option<Act>, Option<Change>) {
    let Some(act) = act else {
        return (None, None);
    };
    match (act.playing_since, playing) {
        (None, true) => (
            Some(Act {
                playing_since: Some(now),
                ..act
            }),
            Some(Change::Began),
        ),
        (Some(_), true) => (Some(act), None),
        (Some(since), false) => (
            pending.then_some(Act {
                playing_since: None,
                ..act
            }),
            Some(Change::Ended {
                played_s: now.saturating_duration_since(since).as_secs_f32(),
            }),
        ),
        (None, false) => (pending.then_some(act), None),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn an_act_is_asked_for_then_plays_then_ends() {
        let start = Instant::now();
        let request = Act::asked_by(Hand::Left);
        assert!(!request.playing());
        let asked = Some(request);
        // Waiting on the game: the request stands while it is pending.
        assert_eq!(step(asked, false, true, start), (asked, None));
        let (playing, change) = step(asked, true, true, start);
        assert_eq!(change, Some(Change::Began));
        assert!(playing.unwrap().playing());
        assert_eq!(playing.unwrap().hand, Hand::Left);
        // Playing on changes nothing.
        let later = start + Duration::from_millis(400);
        assert_eq!(step(playing, true, false, later), (playing, None));
        let (over, change) = step(playing, false, false, start + Duration::from_millis(900));
        assert_eq!(over, None);
        let Some(Change::Ended { played_s }) = change else {
            panic!("the act did not end: {change:?}");
        };
        assert!((played_s - 0.9).abs() < 1e-3);
    }

    #[test]
    fn a_request_the_game_never_took_is_dropped_once_nothing_waits() {
        let now = Instant::now();
        let asked = Some(Act::asked_by(Hand::Right));
        assert_eq!(step(asked, false, false, now), (None, None));
        assert_eq!(step(None, true, true, now), (None, None));
    }

    #[test]
    fn an_act_that_ends_with_a_detonation_still_pending_keeps_the_request() {
        let start = Instant::now();
        let (playing, _) = step(Some(Act::asked_by(Hand::Right)), true, true, start);
        let (kept, change) = step(playing, false, true, start + Duration::from_millis(100));
        assert!(matches!(change, Some(Change::Ended { .. })));
        let kept = kept.unwrap();
        assert!(!kept.playing());
        assert_eq!(kept.hand, Hand::Right);
        // Played again, it is a new act.
        let (again, change) = step(Some(kept), true, true, start + Duration::from_millis(200));
        assert_eq!(change, Some(Change::Began));
        assert!(again.unwrap().playing());
    }
}
