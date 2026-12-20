//! The stick's backward speed held to a jog (`docs/mod/body/locomotion.md`, "The backward cap"):
//! as the stick's travel turns backward from Rico's facing, the speed the game asks for is eased
//! down to the input tuning's `backward_cap.speed_mps` ([`body_rig::stick_gait::BackwardCap`]), so
//! that the stick gait's stepper, not the run clip, holds the feet at every backward speed.
//!
//! The cap acts where the stick's speed reaches the game. On the ground that is the speed target
//! the on-foot input writes ([`crate::hooks::input::target_speeds`]): the stick locomotion's
//! velocity, the move states' playback rate, and the slide's floor on the movement speed all read
//! it. On a vehicle's roof the stunting task moves Rico by the evaluated speed itself, so the
//! roof's eased speed is capped as well ([`capped_on_roof`]).
//!
//! The cap acts only where the gait runs: under the controller scheme, with the gait and the cap
//! switched on, and while the slide carries Rico along the stick (not while he really aims, where
//! the game's own aim strafe plays its directional clips).

use body_rig::math::angle::{wrap, yaw_of};
use glam::{Mat4, Vec2, Vec3};
use jc3gi::{
    camera::game_camera_manager::GameCameraManager,
    character::character::{AimState, Character},
    types::math::Matrix4,
};
use jc3vr_core::published::Stamp;
use parking_lot::Mutex;

use crate::{
    controllers::{body::config::BODY_REMAP_CONFIG, scheme, telemetry::report},
    hooks::input::{locomotion::move_stick, tuning::INPUT_HOOKS},
};

/// What the backward cap did on its last tick, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct BackwardCapStatus {
    pub at: Option<Stamp>,
    /// The stick's travel from Rico's facing, degrees.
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

/// `speed`, the local player's speed target as the on-foot input wrote it, on a vehicle's roof or
/// not as `on_roof` says, held to the backward cap; `None` where the cap does not act.
///
/// # Safety
///
/// As [`capped_on_roof`].
pub(crate) unsafe fn capped_target(
    character: &Character,
    speed: f32,
    on_roof: bool,
) -> Option<f32> {
    unsafe { cap(character, speed, on_roof) }
}

/// `speed`, the local player's speed on a vehicle's roof before it is eased, held to the backward
/// cap.
///
/// # Safety
///
/// `character` must be the live local character, on the thread running its state machines.
pub(crate) unsafe fn capped_on_roof(character: &Character, speed: f32) -> f32 {
    unsafe { cap(character, speed, true) }.unwrap_or(speed)
}

/// `speed` held to the backward cap for the stick's travel against `character`'s facing, or `None`
/// where the cap does not act; and the cap's spell noted.
///
/// # Safety
///
/// As [`capped_on_roof`].
unsafe fn cap(character: &Character, speed: f32, on_roof: bool) -> Option<f32> {
    let now = Stamp::now();
    let gait = BODY_REMAP_CONFIG.query(|c| c.ik.stick_gait);
    let travel = (gait.enabled
        && gait.backward_cap
        && scheme::is_controllers()
        && !character
            .m_AimFlags
            .intersects(AimState::m_AimingWeapon | AimState::m_AimingGrapple))
    .then(|| unsafe { travel(character) })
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

/// The stick's travel from `character`'s facing, radians, while the stick is pushed: the stick
/// turned into the world by the camera's input frame, which the game turns it by, against Rico's
/// forward.
///
/// # Safety
///
/// As [`capped_on_roof`].
unsafe fn travel(character: &Character) -> Option<f32> {
    let stick = move_stick()?;
    if !stick.is_finite() || stick.length() < INPUT_HOOKS.get().locomotion.input_deadzone {
        return None;
    }
    let camera = unsafe { GameCameraManager::get() }?;
    let mut matrix = Matrix4::default();
    unsafe { camera.GetInputMatrix(&mut matrix) };
    let view = -Mat4::from(matrix).z_axis.truncate();
    let forward = Vec2::new(view.x, view.z).try_normalize()?;
    // The engine's world is right-handed with +Y up: the right of `forward` is `(-z, x)`.
    let right = Vec2::new(-forward.y, forward.x);
    let world = right * stick.x + forward * stick.y;
    let facing = Mat4::from(character.m_WorldMatrixT1).transform_vector3(Vec3::NEG_Z);
    let travel = yaw_of(Vec3::new(world.x, 0.0, world.y))?;
    Some(wrap(travel - yaw_of(facing)?))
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
                            "travel {:.0} deg from the facing, the game's {:.2} m/s held to {:.2} \
                             m/s{}",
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
                "held for {:.2} s, down to {:.2} m/s at most {:.0} deg from the facing",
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
