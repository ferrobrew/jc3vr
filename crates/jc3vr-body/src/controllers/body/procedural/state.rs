//! What the character is doing, read for the hand-over table at the solve gate
//! ([`StateTracker::read`]) and by the steady view's anchor, which keeps a tracker of its own, and
//! whether the animation moves the body this tick ([`animation_moves_body`]), which the stick
//! locomotion asks before it replaces the movement task's velocity.
//!
//! The predicates read here walk the character's own rule system and interaction graph, which the
//! engine itself reads from the pose-finalization pass (`Character::IsInStuntPosition` and
//! `Character::IsGrappleHanging` among them).

use std::sync::{LazyLock, OnceLock};

use jc3gi::{character::character::Character, state::StateBitFlag};
use jc3vr_core::{
    hash::{StateSet, hashlittle},
    published::Stamp,
};
use jc3vr_view::headpose::{Source, source};

use crate::{
    controllers::{
        body::{
            live,
            procedural::{
                authority::{CharacterState, reeling_near_ground},
                signals::{in_hit_reaction, in_ledge_climb},
                tuning::PROCEDURAL,
            },
        },
        body_frame,
        facts::climb,
        hands::tiers::TierState,
        locomotion::{LocomotionFrame, tuning::LOCOMOTION},
        mode::{AirborneVariant, Mode, OnFootVariant, current as current_mode},
    },
    hooks::animation::{active_state_type_id, body_rule_system},
};

/// Whether the game's animation moves the body this tick, rather than the movement task's
/// locomotion: an authored motion (a one-off, a hard landing, a context action, a pickup, cover)
/// or a hit reaction's hold. The root motion of these is the motion: a stumble that the stick's
/// velocity replaced would go nowhere.
///
/// # Safety
///
/// `character` must be the live local character, on the thread running its update.
pub(crate) unsafe fn animation_moves_body(character: &Character, now: Stamp) -> bool {
    let bits = unsafe { StateBits::of(character) };
    bits.authored_motion() || in_hit_reaction(now)
}

/// The history the hand-over table's reads keep between gates.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct StateTracker {
    /// When Rico was last on the ground with the movement task running, for the jump's grace.
    grounded_at: Option<Stamp>,
    /// When the movement task had last run as of the previous gate, so this gate can tell whether
    /// it ran since.
    task_seen_at: Option<Stamp>,
    /// How long the proxy has been off its support without a pause, seconds.
    in_air_s: f32,
}

impl StateTracker {
    pub const fn new() -> Self {
        Self {
            grounded_at: None,
            task_seen_at: None,
            in_air_s: 0.0,
        }
    }

    /// What the character is doing, for the hand-over table, read at the gate.
    ///
    /// # Safety
    ///
    /// `character` must be the live local character, inside its pose-finalization pass, on the
    /// thread running it.
    pub unsafe fn read(
        &mut self,
        character: &Character,
        locomotion: &LocomotionFrame,
        now: Stamp,
        dt: f32,
        jump_grace_s: f32,
    ) -> CharacterState {
        let detection = current_mode();
        let bits = unsafe { StateBits::of(character) };
        let has = |flag| bits.has(flag);
        let motion = character.m_CurrentMotionState;
        let rule_state = unsafe { active_state_type_id(character) };
        // The movement task runs in the state machines' pass, before this one, on every tick Rico
        // is on foot on the ground: it ran this tick when its stamp moved since the last gate.
        let movement_task = locomotion.at.is_some() && locomotion.at != self.task_seen_at;
        self.task_seen_at = locomotion.at;
        // The proxy's own support, read where the engine reads it in this pass, catches walking
        // off a ledge before the mode detection sees the fall.
        let off_support = unsafe { character.IsInAir() };
        self.in_air_s = if off_support { self.in_air_s + dt } else { 0.0 };
        let falling = detection.mode == Mode::Airborne(AirborneVariant::Falling);
        // While the movement task still runs, Rico is on foot to the game, and a lift off the
        // support is a stair, a bump, or the proxy settling as a walk stops; once it stops, the
        // body has left the ground.
        let in_air = &PROCEDURAL.get().in_air;
        let debounce_s = if movement_task {
            in_air.debounce_on_foot_s
        } else {
            in_air.debounce_s
        };
        let airborne = has(StateBitFlag::SB_IS_JUMPING)
            || falling
            || (off_support && self.in_air_s >= debounce_s);
        let on_ground = detection.mode == Mode::OnFoot(OnFootVariant::Ground);
        let stunt_position = unsafe { character.IsInStuntPosition() };
        let stunt_traversing = unsafe { character.IsStuntTraversing() };
        let stunt_hanging = !stunt_traversing && unsafe { character.IsStuntHanging() };
        // A roof, a deck, or a wing: not the helicopter's hang, nor a step up or down.
        let stunt_standing = stunt_position
            && !stunt_traversing
            && unsafe { character.IsInStuntArea() }
            && !stunt_hanging;
        if movement_task && on_ground && !airborne {
            self.grounded_at = Some(now);
        }
        let in_grace = self
            .grounded_at
            .is_some_and(|at| now.saturating_duration_since(at).as_secs_f32() <= jump_grace_s);
        CharacterState {
            in_headset: source() == Source::Vr,
            // The main menu over the loaded world counts: Rico stands there as in play.
            in_gameplay: live(),
            sequence: character.m_InSequence,
            dead: unsafe { character.GetHealth() } <= 0 || has(StateBitFlag::SB_IS_IN_DEAD_STATE),
            ragdoll: is_ragdoll(motion, has(StateBitFlag::SB_IN_RAGDOLL), rule_state),
            getting_up: has(StateBitFlag::SB_IS_GETTING_UP_FROM_RAGDOLL),
            vehicle: matches!(detection.mode, Mode::Vehicle(_))
                || has(StateBitFlag::SB_INSIDE_VEHICLE)
                || stunt_position
                || stunt_hanging,
            // The hand tiers' classification, from the input tick: seated and riding, which an
            // entry, an exit, a seat switch, and a mounted gun are not. It lags by up to a frame,
            // as the mode detection does.
            seated: body_frame::tiers().state == Some(TierState::VehicleSeated)
                && !stunt_position
                && !stunt_hanging,
            stunt_standing,
            stunt_hanging,
            traversal: detection.traversal.is_some()
                || stunt_traversing
                || unsafe { character.IsGrappleHanging() }
                || has(StateBitFlag::SB_IN_GRAPPLE_STRUGGLE),
            grapple_attach: grapple_attached(rule_state),
            ground_reel: reeling_in(rule_state)
                && reeling_near_ground(
                    // SAFETY: the live local character, inside its pose-finalization pass.
                    (unsafe { body_rule_system(character) }).map(|rules| rules.m_HeightOverGround),
                    LOCOMOTION.get().anchor.ground_reel_m,
                ),
            ledge_climb: in_ledge_climb(now),
            hit_reaction: in_hit_reaction(now),
            hand_climb: climb::climbing(),
            swimming: detection.mode == Mode::OnFoot(OnFootVariant::Swimming)
                || motion == Character::MOTION_STATE_SWIMMING
                || has(StateBitFlag::SB_IS_SWIMMING),
            // The skydive is presented as the wingsuit is: a prone body the animation poses, with
            // the view on its head. The game reaches it from a long, fast fall and straight from a
            // scripted drop, which can read as a fall past the jump's grace and present Rico
            // standing, with the view above his head.
            wingsuit: detection.mode == Mode::Airborne(AirborneVariant::Wingsuit)
                || has(StateBitFlag::SB_IS_WINGSUIT)
                || has(StateBitFlag::SB_IN_TRANSITION_TO_WINGSUIT)
                || has(StateBitFlag::SB_IS_FREE_FALLING),
            parachute: detection.mode == Mode::Airborne(AirborneVariant::Parachute),
            flight: airborne && !in_grace,
            // In the air wins over the movement task's stamp: the task can run on the tick a jump
            // or a step off a ledge leaves the ground.
            jump: airborne && in_grace,
            authored_motion: bits.authored_motion(),
            movement_task,
        }
    }
}

fn is_ragdoll(motion: u32, ragdoll_bit: bool, rule_state: Option<u32>) -> bool {
    static COVERING: OnceLock<u32> = OnceLock::new();
    // The covering state runs the ragdolling task without either of the character's ragdoll signals.
    motion == Character::MOTION_STATE_RAGDOLL
        || ragdoll_bit
        || rule_state.is_some_and(|state| {
            state == *COVERING.get_or_init(|| hashlittle(b"S_RAGDOLL_COVERING"))
        })
}

/// Whether the body rule system is in the grapple's wall attach. The clip holds Rico against the
/// wall the reel brought him to, which none of the grapple's own predicates report.
fn grapple_attached(rule_state: Option<u32>) -> bool {
    static ATTACH: OnceLock<u32> = OnceLock::new();
    rule_state
        .is_some_and(|state| state == *ATTACH.get_or_init(|| hashlittle(b"S_GRAPPLE_ATTACH_0")))
}

/// Whether the body rule system is in the grapple's reel-in, or in its wind-up on the ground before
/// the reel launches. Its height over the ground, read alongside, says whether the line pulls Rico
/// along the ground or through the air. The wind-up crouches the clip's head as low as the reel's,
/// and between Rico standing and the reel along the ground it would take the view down to it.
fn reeling_in(rule_state: Option<u32>) -> bool {
    static REEL: LazyLock<StateSet> = LazyLock::new(|| {
        StateSet::new([
            "S_GRAPPLE_REEL_IN",
            "S_ON_GROUND_PRE_REEL",
            "S_ON_GROUND_PRE_REEL_120L",
            "S_ON_GROUND_PRE_REEL_120R",
        ])
    });
    rule_state.is_some_and(|state| REEL.contains(state))
}

/// The state bits of an authored motion: the animation carries the body through it.
const AUTHORED_MOTION: [StateBitFlag; 7] = [
    StateBitFlag::SB_IS_LOCO_ONE_OFF,
    StateBitFlag::SB_IS_LANDING_HARD,
    StateBitFlag::SB_IN_LOOP_CONTEXT_ACTION,
    StateBitFlag::SB_IN_FULLBODY_PICKUP,
    StateBitFlag::SB_IN_COVER_ENTRY,
    StateBitFlag::SB_IN_COVER,
    StateBitFlag::SB_IN_COVER_EXIT,
];

/// The character's state-bit words, read once.
#[derive(Debug, Copy, Clone, PartialEq)]
struct StateBits {
    words: Option<[u64; 3]>,
}

impl StateBits {
    /// # Safety
    ///
    /// `character` must be live.
    unsafe fn of(character: &Character) -> Self {
        let words = unsafe { character.m_ControlParameters.as_ref() }.map(|control| {
            let vm = &control.m_UserVM;
            [
                vm.m_CurrentStateBitFlags0,
                vm.m_CurrentStateBitFlags1,
                vm.m_CurrentStateBitFlags2,
            ]
        });
        Self { words }
    }

    fn has(&self, flag: StateBitFlag) -> bool {
        let bit = flag as u32 as usize;
        self.words
            .and_then(|words| words.get(bit / 64).copied())
            .is_some_and(|word| (word >> (bit % 64)) & 1 != 0)
    }

    fn authored_motion(&self) -> bool {
        AUTHORED_MOTION.into_iter().any(|flag| self.has(flag))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::body::procedural::authority::{Case, classify};

    #[test]
    fn ragdoll_covering_takes_precedence_over_the_jump_grace() {
        let motion = Character::MOTION_STATE_TASK_DEFINED;
        let mut state = CharacterState {
            in_headset: true,
            in_gameplay: true,
            jump: true,
            ragdoll: is_ragdoll(motion, false, Some(hashlittle(b"S_RAGDOLL_COVERING"))),
            ..Default::default()
        };
        assert_eq!(classify(&state), Case::Ragdoll);

        state.ragdoll = is_ragdoll(motion, false, Some(hashlittle(b"S_JUMP")));
        assert_eq!(classify(&state), Case::Jump);
    }

    #[test]
    fn the_reel_and_its_wind_up_on_the_ground_read_as_reeling() {
        for name in [
            "S_GRAPPLE_REEL_IN",
            "S_ON_GROUND_PRE_REEL",
            "S_ON_GROUND_PRE_REEL_120L",
            "S_ON_GROUND_PRE_REEL_120R",
        ] {
            assert!(reeling_in(Some(hashlittle(name.as_bytes()))), "{name}");
        }
        // The wind-ups in the air or out of a ragdoll are not on the ground.
        for name in [
            "S_IN_AIR_PRE_REEL",
            "S_RAGDOLL_PRE_REEL",
            "S_JC_REEL_IN_TO_FALLING_HIGH",
        ] {
            assert!(!reeling_in(Some(hashlittle(name.as_bytes()))), "{name}");
        }
        assert!(!reeling_in(None));
    }

    #[test]
    fn either_character_ragdoll_signal_suffices_without_a_rule_state() {
        assert!(is_ragdoll(Character::MOTION_STATE_RAGDOLL, false, None));
        assert!(is_ragdoll(Character::MOTION_STATE_TASK_DEFINED, true, None));
        assert!(!is_ragdoll(
            Character::MOTION_STATE_TASK_DEFINED,
            false,
            None
        ));
    }
}
