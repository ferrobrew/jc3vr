//! The stick's backward speed held to a jog (`docs/mod/body/locomotion.md`, "The backward cap"):
//! as the stick is pushed backward, the speed the game asks for is eased down to the input tuning's
//! `backward_cap.speed_mps` ([`body_rig::stick_gait::BackwardCap`]), so that the stick gait's
//! stepper, not the run clip, holds the feet at every backward speed.
//!
//! The angle is the stick's own, from the forward of the frame it is turned by: the head's heading,
//! or the off hand's where the player moves by its pointing ([`note_stick_turn`]). Rico's facing
//! does not come into it, so a glance during a strafe, which turns the travel against his facing
//! until the body follows, does not slow it.
//!
//! The cap acts where the stick's speed reaches the game. On the ground that is the speed target
//! the on-foot input writes ([`crate::hooks::input::target_speeds`]): the stick locomotion's
//! velocity, the move states' playback rate, and the slide's floor on the movement speed all read
//! it. On a vehicle's roof the stunting task moves Rico by the evaluated speed itself, so the
//! roof's eased speed is capped as well ([`capped_on_roof`]).
//!
//! The cap acts under the controller scheme with the gait and the cap switched on, in combat as
//! anywhere: under that scheme the game never takes Rico into its aim strafe
//! ([`crate::controllers::aim_state`]).

use std::sync::atomic::{AtomicU32, Ordering};

use body_rig::math::angle::{head_heading, wrap, yaw_of, yaw_of_flat};
use glam::{Vec2, Vec3};
use jc3vr_core::published::Stamp;
use jc3vr_view::headpose;
use parking_lot::Mutex;

use crate::{
    controllers::{body::config::BODY_REMAP_CONFIG, scheme, telemetry::report},
    hooks::input::{locomotion::move_stick, tuning::INPUT_HOOKS},
};

/// What the backward cap did on its last tick, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct BackwardCapStatus {
    pub at: Option<Stamp>,
    /// The stick's angle from straight ahead in its own frame, degrees.
    pub travel_deg: f32,
    /// How much of the hold the travel takes, `0..=1`.
    pub share: f32,
    /// The speed the game asked for and the speed it was held to, metres per second.
    pub game_mps: f32,
    pub capped_mps: f32,
    /// Whether the speed was the roof's.
    pub on_roof: bool,
    /// How many spells of holding the cap has had.
    pub spells: u64,
}

/// The backward cap's last tick.
pub fn status() -> BackwardCapStatus {
    STATE.lock().status
}

/// Note how far the bindings turned the move stick into the head's frame this tick, radians, as
/// [`Controls::move_rotation`](crate::controllers::intent::controls::Controls::move_rotation): zero
/// where the player moves by the head's heading, and the off hand's heading from the head's where
/// they move by its pointing.
pub fn note_stick_turn(turn: f32) {
    let turn = if turn.is_finite() { turn } else { 0.0 };
    STICK_TURN.store(turn.to_bits(), Ordering::Relaxed);
}

/// The world heading of the frame the player's stick is turned by: straight ahead on the stick
/// moves Rico this way. `None` while the head's heading is not known.
pub(crate) fn stick_forward() -> Option<f32> {
    let head = headpose::query().orientation;
    let heading = yaw_of(head * Vec3::NEG_Z).or_else(|| head_heading(head))?;
    Some(wrap(heading + stick_turn()))
}

/// `speed`, the local player's speed target as the on-foot input wrote it, on a vehicle's roof or
/// not as `on_roof` says, held to the backward cap; `None` where the cap does not act.
pub(crate) fn capped_target(speed: f32, on_roof: bool) -> Option<f32> {
    cap(speed, on_roof)
}

/// `speed`, the local player's speed on a vehicle's roof before it is eased, held to the backward
/// cap.
pub(crate) fn capped_on_roof(speed: f32) -> f32 {
    cap(speed, true).unwrap_or(speed)
}

/// `speed` held to the backward cap for the stick's angle, or `None` where the cap does not act;
/// and the cap's spell noted.
fn cap(speed: f32, on_roof: bool) -> Option<f32> {
    let now = Stamp::now();
    let gait = BODY_REMAP_CONFIG.query(|c| c.ik.stick_gait);
    let travel = (gait.enabled && gait.backward_cap && scheme::is_controllers())
        .then(|| travel(move_stick()?, stick_turn()))
        .flatten();
    let mut state = STATE.lock();
    let Some(travel) = travel else {
        state.end(now);
        return None;
    };
    let tuning = &INPUT_HOOKS.get().backward_cap;
    let capped = tuning.capped(speed, travel);
    state.note(
        Tick {
            travel,
            share: tuning.share(travel),
            game_mps: speed,
            capped_mps: capped,
            on_roof,
        },
        now,
    );
    Some(capped)
}

/// The angle of `stick`, `(right, forward)` as the game reads it, from straight ahead in the frame
/// the player pushes it in, radians to the left, while it is pushed: the game's stick is the
/// player's turned `turn` into the head's frame.
fn travel(stick: Vec2, turn: f32) -> Option<f32> {
    if !stick.is_finite() || stick.length() < INPUT_HOOKS.get().locomotion.input_deadzone {
        return None;
    }
    // A heading's flat vector is `(right, back)`.
    Some(wrap(yaw_of_flat(Vec2::new(stick.x, -stick.y))? - turn))
}

fn stick_turn() -> f32 {
    f32::from_bits(STICK_TURN.load(Ordering::Relaxed))
}

/// One tick of the cap.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Tick {
    travel: f32,
    share: f32,
    game_mps: f32,
    capped_mps: f32,
    on_roof: bool,
}

/// The cap's status and its current spell of holding the speed, for the log.
struct State {
    status: BackwardCapStatus,
    spell: Option<Spell>,
}

/// A spell of the cap holding the speed back.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Spell {
    began: Stamp,
    /// When the cap last held the speed back.
    last_held: Stamp,
    least_mps: f32,
    most_travel_deg: f32,
}

impl State {
    /// Note `tick` at `now`: a spell begins when the cap first holds the speed back, and ends
    /// once it has held nothing back for [`SPELL_GAP_S`].
    fn note(&mut self, tick: Tick, now: Stamp) {
        self.status = BackwardCapStatus {
            at: Some(now),
            travel_deg: tick.travel.to_degrees(),
            share: tick.share,
            game_mps: tick.game_mps,
            capped_mps: tick.capped_mps,
            on_roof: tick.on_roof,
            spells: self.status.spells,
        };
        let holds = tick.capped_mps < tick.game_mps - HOLD_EPSILON_MPS;
        match &mut self.spell {
            Some(spell) if holds => {
                spell.last_held = now;
                spell.least_mps = spell.least_mps.min(tick.capped_mps);
                spell.most_travel_deg = spell.most_travel_deg.max(tick.travel.abs().to_degrees());
            }
            Some(spell) => {
                if now.saturating_duration_since(spell.last_held).as_secs_f32() >= SPELL_GAP_S {
                    self.end(now);
                }
            }
            None if holds => {
                self.status.spells += 1;
                self.spell = Some(Spell {
                    began: now,
                    last_held: now,
                    least_mps: tick.capped_mps,
                    most_travel_deg: tick.travel.abs().to_degrees(),
                });
                report(
                    "locomotion",
                    None,
                    "the backward cap holds the stick's speed",
                    || {
                        Some(format!(
                            "the stick {:.0} deg from straight ahead, the game's {:.2} m/s held to \
                             {:.2} m/s{}",
                            tick.travel.to_degrees(),
                            tick.game_mps,
                            tick.capped_mps,
                            if tick.on_roof { ", on a roof" } else { "" }
                        ))
                    },
                );
            }
            None => {}
        }
    }

    /// End the spell, if there is one.
    fn end(&mut self, now: Stamp) {
        let Some(spell) = self.spell.take() else {
            return;
        };
        report("locomotion", None, "the backward cap lets go", || {
            Some(format!(
                "held for {:.2} s, down to {:.2} m/s with the stick at most {:.0} deg from \
                 straight ahead",
                spell
                    .last_held
                    .saturating_duration_since(spell.began)
                    .as_secs_f32(),
                spell.least_mps,
                spell.most_travel_deg
            ))
        });
        self.status.at = Some(now);
        self.status.share = 0.0;
        self.status.capped_mps = self.status.game_mps;
    }
}

/// A speed held back by less than this is not held back, metres per second: the eased share's
/// first rounding, not a hold.
const HOLD_EPSILON_MPS: f32 = 1.0e-3;

/// How long the cap must hold nothing back before its spell ends, seconds, so a stick wavering
/// at the ease's edge is one spell in the log.
const SPELL_GAP_S: f32 = 0.5;

/// [`note_stick_turn`]'s last turn, as its bits.
static STICK_TURN: AtomicU32 = AtomicU32::new(0);

static STATE: Mutex<State> = Mutex::new(State {
    status: BackwardCapStatus {
        at: None,
        travel_deg: 0.0,
        share: 0.0,
        game_mps: 0.0,
        capped_mps: 0.0,
        on_roof: false,
        spells: 0,
    },
    spell: None,
});

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use body_rig::stick_gait::BackwardCap;

    use super::*;
    use crate::controllers::intent::controls::rotate_stick;

    fn tick(travel_deg: f32, game_mps: f32) -> Tick {
        let cap = BackwardCap::new();
        let travel = travel_deg.to_radians();
        Tick {
            travel,
            share: cap.share(travel),
            game_mps,
            capped_mps: cap.capped(game_mps, travel),
            on_roof: false,
        }
    }

    fn state() -> State {
        State {
            status: BackwardCapStatus::default(),
            spell: None,
        }
    }

    #[test]
    fn a_backward_run_begins_one_spell_and_a_forward_run_none() {
        let mut state = state();
        let start = Stamp::now();
        state.note(tick(0.0, 5.5), start);
        assert!(state.spell.is_none());
        state.note(tick(170.0, 5.5), start);
        assert!(state.spell.is_some());
        assert_eq!(state.status.spells, 1);
        assert!((state.status.capped_mps - BackwardCap::new().speed_mps).abs() < 1.0e-5);
        // A walk backward is already under the cap: nothing is held back, and the spell lasts
        // until the gap has passed.
        state.note(tick(170.0, 1.3), start);
        assert!(state.spell.is_some());
        let later = start + Duration::from_secs_f32(SPELL_GAP_S + 0.01);
        state.note(tick(170.0, 1.3), later);
        assert!(state.spell.is_none());
        assert_eq!(state.status.spells, 1);
    }

    #[test]
    fn the_angle_is_the_player_s_own_push_however_the_head_or_the_hand_turns() {
        // The player pushes 90 degrees left, square to the side.
        let push = Vec2::new(-1.0, 0.0);
        // Moving by the head, a glance turns the frame with the stick in it: nothing to take out.
        let by_head = travel(push, 0.0).unwrap();
        assert!((by_head.to_degrees() - 90.0).abs() < 1.0e-3);
        // Moving by the off hand, a glance changes how far the bindings turn the stick into the
        // head's frame, and the game's stick with it.
        for glance_deg in [-60.0f32, 0.0, 30.0, 75.0] {
            let turn = glance_deg.to_radians();
            let by_hand = travel(rotate_stick(push, turn), turn).unwrap();
            assert!(
                (by_hand.to_degrees() - 90.0).abs() < 1.0e-3,
                "{glance_deg}: {by_hand}"
            );
        }
        assert_eq!(travel(Vec2::ZERO, 0.0), None);
        assert_eq!(travel(Vec2::NAN, 0.0), None);
    }

    #[test]
    fn a_stick_wavering_at_the_ease_s_edge_is_one_spell() {
        let mut state = state();
        let start = Stamp::now();
        let cap = BackwardCap::new();
        for i in 0..60 {
            let at = start + Duration::from_millis(33 * i);
            let wobble = if i % 2 == 0 { 2.0 } else { -2.0 };
            state.note(tick(cap.from_deg + wobble, 5.5), at);
        }
        assert_eq!(state.status.spells, 1);
    }
}
