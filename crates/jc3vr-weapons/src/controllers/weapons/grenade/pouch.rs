//! The pouch: drawing a grenade from the game's stock into a hand, and putting a held grenade
//! back.

use jc3vr_body::controllers::haptics;
use jc3vr_core::game_tick::GameTick;
use jc3vr_input::{frame::Hand, haptics::cues::Event};

use crate::controllers::{
    loadout::{Place, live},
    weapons::{
        grenade::{STATE, returnable, safe, stock, tuning::GrenadeTuning},
        reload,
    },
};

/// Draw a grenade from the pouch: one from the game's stock, as an item in `hand`. The stock is
/// read before the item is made and taken after, so a refused allocation takes nothing and an empty
/// stock makes nothing.
///
/// In the input tick's game stage.
pub(super) fn draw_from_pouch(game: &GameTick<'_>, hand: Hand, tuning: &GrenadeTuning) -> bool {
    match stock::refresh(game) {
        Ok(stock) if stock.may_draw() => {}
        Ok(_) => {
            tracing::info!(target: "controllers", hand = hand.label(), "grenade: the pouch is empty");
            return false;
        }
        Err(error) => {
            tracing::info!(target: "controllers", hand = hand.label(), %error, "grenade: the pouch gave nothing");
            return false;
        }
    }
    if !safe::draw(game, hand, tuning) {
        return false;
    }
    if let Err(error) = stock::take(game) {
        // The stock changed between the read and the take: the item goes back as it came.
        tracing::warn!(target: "controllers", hand = hand.label(), %error, "grenade: the stock changed during the draw; the grenade goes back");
        safe::return_held(hand);
        return false;
    }
    true
}

/// Put the grenade `hand` holds back into the pouch: its item and actor retire, and the stock goes
/// up by one. A full stock refuses with the pouch's buzz and leaves the grenade in the hand; a
/// grenade whose pin is out never goes back.
///
/// In the input tick's game stage.
pub(super) fn return_to_pouch(game: &GameTick<'_>, hand: Hand) {
    if returnable(hand).is_none() {
        return;
    }
    if let Err(error) = stock::may_give_back(game) {
        tracing::info!(target: "controllers", hand = hand.label(), %error, "grenade: the pouch refused the grenade");
        STATE.lock().status.returns_refused += 1;
        // A brief buzz alone goes unnoticed.
        haptics::play(hand, Event::PouchFull);
        // A click as well, the dry fire of the gun the other hand holds, or else of a gun carried
        // on the body, so the refusal is heard.
        let carried = live::bound()
            .into_iter()
            .filter(|(_, place)| !matches!(place, Place::World(_)))
            .map(|(object, _)| object.get());
        let clicked = live::in_hand(hand.other())
            .into_iter()
            .chain(carried)
            .any(|gun| unsafe { reload::refusal_click(gun) });
        tracing::debug!(target: "controllers", clicked, "grenade: the full pouch's click");
        return;
    }
    if !safe::return_held(hand) {
        tracing::debug!(target: "controllers", hand = hand.label(), "grenade: the held grenade could not be put away");
        return;
    }
    if let Err(error) = stock::give_back(game) {
        // Read a moment ago as having room, on the same thread: only a change from elsewhere in the
        // game between the two reads lands here.
        tracing::warn!(target: "controllers", hand = hand.label(), %error, "grenade: the stock filled while the grenade was put away");
    }
    STATE.lock().status.returned += 1;
    haptics::play(hand, Event::PouchReturn);
    tracing::info!(target: "controllers", hand = hand.label(), "grenade: put the grenade back into the pouch");
}
