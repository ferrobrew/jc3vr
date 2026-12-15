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

/// A detonate act asked for, whether the game accepted it, and whether it is playing.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Act {
    /// The hand whose press asked for the detonation.
    pub hand: Hand,
    /// When the game accepted the request (queued the act), while it has not yet begun playing.
    accepted_since: Option<Instant>,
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
            accepted_since: None,
            playing_since: None,
        }
    }

    /// Whether the game is playing the act.
    pub(super) const fn playing(self) -> bool {
        self.playing_since.is_some()
    }
}

/// The act after a weapon update at `now`, with what changed. `playing` is whether the character is
/// playing the detonate act, `pending` whether a detonation request still waits on the game, and
/// `accepted` whether the game took the request on this update by queueing the act. An act that is
/// not playing and is neither pending, accepted, nor still waiting within `start_timeout_s` of its
/// acceptance is over, whether it played or the game never took the request.
pub(super) fn step(
    act: Option<Act>,
    playing: bool,
    pending: bool,
    accepted: bool,
    now: Instant,
    start_timeout_s: f32,
) -> (Option<Act>, Option<Change>) {
    let Some(act) = act else {
        return (None, None);
    };
    match (act.playing_since, playing) {
        (None, true) => (
            Some(Act {
                accepted_since: None,
                playing_since: Some(now),
                ..act
            }),
            Some(Change::Began),
        ),
        (Some(_), true) => (Some(act), None),
        (Some(since), false) => (
            pending.then_some(Act {
                accepted_since: None,
                playing_since: None,
                ..act
            }),
            Some(Change::Ended {
                played_s: now.saturating_duration_since(since).as_secs_f32(),
            }),
        ),
        (None, false) => {
            let accepted_since = act.accepted_since.or_else(|| accepted.then_some(now));
            let waiting = pending
                || accepted_since.is_some_and(|since| {
                    now.saturating_duration_since(since).as_secs_f32() < start_timeout_s
                });
            (
                waiting.then_some(Act {
                    accepted_since,
                    ..act
                }),
                None,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const START_TIMEOUT_S: f32 = 0.5;

    #[test]
    fn an_act_is_asked_for_then_plays_then_ends() {
        let start = Instant::now();
        let request = Act::asked_by(Hand::Left);
        assert!(!request.playing());
        let asked = Some(request);
        // Waiting on the game: the request stands while it is pending.
        assert_eq!(
            step(asked, false, true, false, start, START_TIMEOUT_S),
            (asked, None)
        );
        let (playing, change) = step(asked, true, true, false, start, START_TIMEOUT_S);
        assert_eq!(change, Some(Change::Began));
        assert!(playing.unwrap().playing());
        assert_eq!(playing.unwrap().hand, Hand::Left);
        // Playing on changes nothing.
        let later = start + Duration::from_millis(400);
        assert_eq!(
            step(playing, true, false, false, later, START_TIMEOUT_S),
            (playing, None)
        );
        let (over, change) = step(
            playing,
            false,
            false,
            false,
            start + Duration::from_millis(900),
            START_TIMEOUT_S,
        );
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
        assert_eq!(
            step(asked, false, false, false, now, START_TIMEOUT_S),
            (None, None)
        );
        assert_eq!(
            step(None, true, true, false, now, START_TIMEOUT_S),
            (None, None)
        );
    }

    #[test]
    fn an_act_that_ends_with_a_detonation_still_pending_keeps_the_request() {
        let start = Instant::now();
        let (playing, _) = step(
            Some(Act::asked_by(Hand::Right)),
            true,
            true,
            false,
            start,
            START_TIMEOUT_S,
        );
        let (kept, change) = step(
            playing,
            false,
            true,
            false,
            start + Duration::from_millis(100),
            START_TIMEOUT_S,
        );
        assert!(matches!(change, Some(Change::Ended { .. })));
        let kept = kept.unwrap();
        assert!(!kept.playing());
        assert_eq!(kept.hand, Hand::Right);
        // Played again, it is a new act.
        let (again, change) = step(
            Some(kept),
            true,
            true,
            false,
            start + Duration::from_millis(200),
            START_TIMEOUT_S,
        );
        assert_eq!(change, Some(Change::Began));
        assert!(again.unwrap().playing());
    }

    #[test]
    fn an_accepted_act_waits_for_playback_with_its_pressing_hand() {
        let start = Instant::now();
        // The weapon accepted the request (pending is consumed), but playback has not begun.
        let (accepted, change) = step(
            Some(Act::asked_by(Hand::Left)),
            false,
            false,
            true,
            start,
            START_TIMEOUT_S,
        );
        assert_eq!(change, None);
        let accepted = accepted.expect("the accepted act was dropped");
        assert_eq!(accepted.hand, Hand::Left);
        assert!(!accepted.playing());
        // Still waiting before playback and before the start deadline.
        let later = start + Duration::from_millis(200);
        assert_eq!(
            step(Some(accepted), false, false, false, later, START_TIMEOUT_S),
            (Some(accepted), None)
        );
        // Playback begins: still the pressing hand.
        let (playing, change) = step(Some(accepted), true, false, false, later, START_TIMEOUT_S);
        assert_eq!(change, Some(Change::Began));
        let playing = playing.unwrap();
        assert!(playing.playing());
        assert_eq!(playing.hand, Hand::Left);
    }

    #[test]
    fn an_accepted_act_that_never_plays_expires_at_its_start_deadline() {
        let start = Instant::now();
        let (accepted, _) = step(
            Some(Act::asked_by(Hand::Right)),
            false,
            false,
            true,
            start,
            START_TIMEOUT_S,
        );
        let accepted = accepted.expect("the accepted act was dropped");
        let before = start + Duration::from_millis(499);
        assert_eq!(
            step(Some(accepted), false, false, false, before, START_TIMEOUT_S),
            (Some(accepted), None)
        );
        let at = start + Duration::from_millis(500);
        assert_eq!(
            step(Some(accepted), false, false, false, at, START_TIMEOUT_S),
            (None, None)
        );
        // Playback after the deadline is not attached to the dropped hand.
        assert_eq!(
            step(None, true, false, false, at, START_TIMEOUT_S),
            (None, None)
        );
    }
}
