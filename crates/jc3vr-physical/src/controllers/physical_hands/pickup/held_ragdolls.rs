//! The hands' holds of ragdolls across pickup ticks: holding the game's get-up off while a hand
//! holds a character ([`get_up`]), putting a held character found getting up back into its ragdoll,
//! and logging how each hold began, how hard the hands pulled it, and how it ended.

use jc3gi::character::character::Character;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;

use crate::controllers::physical_hands::{
    characters::{
        get_up,
        get_up::{BackToRagdoll, HoldEnding},
    },
    pickup::{
        state::PickupState,
        tick::{HoldLoss, TickOutcome},
    },
};

/// Follow each hand's hold of a ragdoll after a pickup tick of `dt` seconds of game time: write
/// back each held character's ragdolling timers, once per character however many hands hold it,
/// put a held character that is getting up back into its ragdoll, and log each hold that began or
/// ended.
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update, after the pickup tick.
pub(super) unsafe fn follow(state: &PickupState, outcome: &TickOutcome, dt: f32) {
    let mut holds = HOLDS.lock();
    let mut held: [Option<GamePtr<Character>>; 2] = [None; 2];
    for hand in Hand::BOTH {
        let i = hand.index();
        let now = state.held[i].and_then(|held| held.ragdoll.map(|c| (c, held.body)));
        if let Some(hold) = holds[i]
            && now.is_none_or(|(character, _)| character != hold.character)
        {
            holds[i] = None;
            // SAFETY: forwarded from the caller; the body's owner is checked first.
            unsafe { log_end(hand, hold, outcome) };
        }
        let Some((character, body)) = now else {
            continue;
        };
        let hold = holds[i].get_or_insert_with(|| {
            // SAFETY: forwarded from the caller; the body's owner is checked first.
            let taken = unsafe { get_up::held_state(character, body) };
            tracing::info!(
                target: "controllers",
                ?hand,
                body,
                getting_up = taken.map(|s| s.getting_up),
                ragdolling = taken.map(|s| s.ragdolling),
                "physical hands: characters: a hand took hold of a character's ragdoll"
            );
            Hold::new(character, body)
        });
        hold.body = body;
        // SAFETY: forwarded from the caller; the body's owner is checked first.
        let getting_up =
            unsafe { get_up::held_state(character, body) }.is_some_and(|s| s.getting_up);
        let rose = getting_up && !hold.getting_up;
        hold.getting_up = getting_up;
        if rose {
            hold.getting_up_since_s.get_or_insert(hold.held_s);
            // Each get-up is put back on its own.
            hold.back = None;
        }
        if dt.is_finite() && dt > 0.0 {
            hold.held_s += dt;
        }
        if let Some(pull) = outcome.ragdoll_pulls[i] {
            hold.pull.add(pull.load, pull.effort);
        }
        let first = !held.contains(&Some(character));
        if !first {
            continue;
        }
        held[i] = Some(character);
        // SAFETY: forwarded from the caller; the body's owner is checked first.
        let written = unsafe { get_up::hold_timers(character, body) };
        if written && !hold.timers_held {
            tracing::info!(
                target: "controllers",
                ?hand,
                body,
                "physical hands: characters: holding a held character's ragdolling timers off \
                 its get-up"
            );
        }
        hold.timers_held |= written;
        // A get-up already under way is not stopped by the timers; the ragdoll act ends it. A
        // state that refuses the act may take it a moment later, so it is asked again each tick
        // until it takes it, and logged when it began and when it was taken.
        if getting_up && hold.back != Some(BackToRagdoll::Queued) {
            // SAFETY: forwarded from the caller; the body's owner is checked first.
            let back = unsafe { get_up::back_to_ragdoll(character, body) };
            if rose || back == BackToRagdoll::Queued {
                tracing::warn!(
                    target: "controllers",
                    ?hand,
                    body,
                    held_s = hold.held_s,
                    timers_held = hold.timers_held,
                    back = back.label(),
                    "physical hands: characters: a held character was getting up out of its \
                     ragdoll"
                );
            }
            hold.back = Some(back);
        }
    }
}

/// One hand's hold of a character's ragdoll.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Hold {
    character: GamePtr<Character>,
    /// The body the hand holds, which proves the character alive.
    body: u32,
    /// The game time the hold has lasted, seconds.
    held_s: f32,
    /// Whether the hold wrote the character's ragdolling timers back.
    timers_held: bool,
    /// Whether the character was getting up at the last tick.
    getting_up: bool,
    /// How long the hold had lasted when the character was first seen getting up, game seconds;
    /// zero for one getting up when the hand took it.
    getting_up_since_s: Option<f32>,
    /// What the last try to put the character back into its ragdoll came to.
    back: Option<BackToRagdoll>,
    /// How hard the hand pulled the body over the hold.
    pull: PullSummary,
}

impl Hold {
    const fn new(character: GamePtr<Character>, body: u32) -> Self {
        Self {
            character,
            body,
            held_s: 0.0,
            timers_held: false,
            getting_up: false,
            getting_up_since_s: None,
            back: None,
            pull: PullSummary::EMPTY,
        }
    }
}

/// How hard a hand pulled a held ragdoll over a hold, across its ticks.
#[derive(Debug, Copy, Clone, PartialEq)]
struct PullSummary {
    ticks: u32,
    load_sum: f32,
    peak_load: f32,
    /// The ticks the hand pulled as hard as it could.
    spent_ticks: u32,
}

impl PullSummary {
    const EMPTY: Self = Self {
        ticks: 0,
        load_sum: 0.0,
        peak_load: 0.0,
        spent_ticks: 0,
    };

    fn add(&mut self, load: f32, effort: f32) {
        if !(load.is_finite() && effort.is_finite()) {
            return;
        }
        self.ticks += 1;
        self.load_sum += load;
        self.peak_load = self.peak_load.max(load);
        self.spent_ticks += u32::from(effort >= 1.0);
    }

    fn mean_load(&self) -> Option<f32> {
        (self.ticks > 0).then(|| self.load_sum / self.ticks as f32)
    }
}

/// Log how `hand`'s hold `hold` ended: what ended it, what the character does now, how long it was
/// held, and how hard the hand pulled it. A get-up is blamed only when it took the body from the
/// hand ([`HoldEnding`]).
///
/// # Safety
///
/// As [`follow`].
unsafe fn log_end(hand: Hand, hold: Hold, outcome: &TickOutcome) {
    let end = unsafe { get_up::hold_end(hold.character, hold.body) };
    let loss = outcome.losses[hand.index()];
    let ended_by = loss.map_or("the hand let go or took something else", HoldLoss::label);
    let body_left = matches!(loss, Some(HoldLoss::BodyGone | HoldLoss::JointEnded));
    let pull = hold.pull;
    macro_rules! ended {
        ($level:ident, $message:literal) => {
            tracing::$level!(
                target: "controllers",
                ?hand,
                body = hold.body,
                held_s = hold.held_s,
                ended_by,
                end = end.label(),
                timers_held = hold.timers_held,
                getting_up_since_s = hold.getting_up_since_s,
                back = hold.back.map(BackToRagdoll::label),
                pull_mean = pull.mean_load(),
                pull_peak = pull.peak_load,
                pull_spent_ticks = pull.spent_ticks,
                $message
            )
        };
    }
    match HoldEnding::of(end, body_left) {
        HoldEnding::TakenByGetUp => ended!(
            warn,
            "physical hands: characters: the game's get-up took a held ragdoll out of the hand"
        ),
        HoldEnding::GetUpUnderHand => ended!(
            warn,
            "physical hands: characters: a hand's hold of a ragdoll ended while the character was \
             getting up"
        ),
        HoldEnding::Ended => ended!(
            info,
            "physical hands: characters: a hand's hold of a ragdoll ended"
        ),
    }
}

/// Each hand's hold of a ragdoll at the last pickup tick.
static HOLDS: Mutex<[Option<Hold>; 2]> = Mutex::new([None; 2]);
