//! The sound and the dust of the feet the mod places.
//!
//! The game plays a footstep when the playing clip says that its foot comes down. While the IK or the
//! stick gait's stepper holds a foot, the clip's foot is not the one the player sees: a standing
//! clip never steps, so a turn on the spot or a step for balance is silent, and a sideways walk
//! sounds at the hidden clip's pace. So at the solve gate, before the game starts the effects the clip
//! queued, the footfalls of a held foot are taken out of the queue ([`play`]), and a foot the mod
//! lands queues the game's own footstep. The game then picks the sound and the dust by the ground's
//! material as it does for its own.
//!
//! A foot that changes hands can come down for both within a moment of each other. The second of the
//! two is left out
//! ([`FootfallTuning::repeat_s`](crate::controllers::body::ik_body::tuning::FootfallTuning::repeat_s)).

use body_rig::math::Side;
use jc3gi::{
    character::character::Character, equipment::attached_effects::AttachedEffectContainer,
};

use crate::controllers::{
    body::ik_body::{STATE, tuning::IK_BODY},
    telemetry::record,
};

/// What the gate did with a foot this tick.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(crate) struct FootTick {
    /// The mod places the foot, so the clip's is not the one drawn.
    pub held: bool,
    /// A foot the mod places came down.
    pub landed: bool,
}

/// What the footfalls came to since the session began.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct FootfallStatus {
    /// How often each foot the mod places has landed, by [`Side::index`].
    pub landed: [u64; 2],
    /// How many footsteps of each foot the gate left the game to play, the clip's and the mod's.
    pub heard: [u64; 2],
    /// The clip's footsteps and scuffs taken out, for a foot the mod places or one just heard.
    pub muted: u64,
}

/// The footfalls between gates.
#[derive(Debug)]
pub(crate) struct Footfalls {
    /// Each foot's last footstep: whose it was, and how long ago, seconds.
    last: [Option<(Source, f32)>; 2],
    pub(crate) status: FootfallStatus,
}

/// Mute the clip's footfalls for the feet the mod holds in `character`'s effect queue, and queue a
/// footstep for each that landed. While not `enabled`, leave the queue alone and only count.
///
/// # Safety
///
/// `character` must be the live local character at its solve gate, on the thread running the pass: the
/// pass starts the queued effects after the solve.
pub(crate) unsafe fn play(character: &mut Character, feet: [FootTick; 2], enabled: bool, dt: f32) {
    let mut state = STATE.lock();
    let footfalls = &mut state.footfalls;
    if enabled {
        let repeat_s = IK_BODY.get().footfalls.repeat_s;
        footfalls.advance(dt);
        let count = queued(character).len();
        let mut kept = 0;
        for index in 0..count {
            let usage = character.m_PendingEffectTriggers[index];
            if footfalls.keeps(usage, &feet, repeat_s) {
                character.m_PendingEffectTriggers[kept] = usage;
                kept += 1;
            }
        }
        if kept < count {
            // At most the queue's length.
            character.m_NumPendingEffectTriggers = kept as i32;
        }
        for side in Side::BOTH {
            if feet[side.index()].landed && footfalls.lands(side, repeat_s) {
                // SAFETY: the live character, per this function's contract.
                unsafe { character.QueueEffect(footstep(side)) };
            }
        }
    } else {
        footfalls.last = [None; 2];
    }
    for side in Side::BOTH {
        let heard = queued(character)
            .iter()
            .filter(|usage| **usage == footstep(side))
            .count();
        footfalls.status.heard[side.index()] += heard as u64;
        footfalls.status.landed[side.index()] += u64::from(feet[side.index()].landed);
    }
}

/// The effects `character` has waiting to start.
fn queued(character: &Character) -> &[u32] {
    let count = usize::try_from(character.m_NumPendingEffectTriggers).unwrap_or(0);
    let queue = &character.m_PendingEffectTriggers;
    &queue[..count.min(queue.len())]
}

impl Footfalls {
    pub(crate) const fn new() -> Self {
        Self {
            last: [None; 2],
            status: FootfallStatus {
                landed: [0; 2],
                heard: [0; 2],
                muted: 0,
            },
        }
    }

    fn advance(&mut self, dt: f32) {
        for (_, since) in self.last.iter_mut().flatten() {
            *since += dt.max(0.0);
        }
    }

    /// Whether the queued `usage` still plays: anything but a footfall of a foot in `feet` that the mod
    /// holds, or one that has just been heard to land.
    fn keeps(&mut self, usage: u32, feet: &[FootTick; 2], repeat_s: f32) -> bool {
        let Some((side, kind)) = footfall(usage) else {
            return true;
        };
        let repeats = kind == Kind::Step && self.heard(side, Source::Landing, repeat_s);
        if feet[side.index()].held || repeats {
            self.status.muted += 1;
            note(side, "the clip's is muted");
            return false;
        }
        if kind == Kind::Step {
            self.last[side.index()] = Some((Source::Clip, 0.0));
        }
        true
    }

    /// Whether the landing of the foot `side` sounds, which it does unless the clip's just has.
    fn lands(&mut self, side: Side, repeat_s: f32) -> bool {
        if self.heard(side, Source::Clip, repeat_s) {
            return false;
        }
        self.last[side.index()] = Some((Source::Landing, 0.0));
        note(side, "the mod's lands");
        true
    }

    /// Whether the last footstep of the foot `side` was `source`'s, a moment ago.
    fn heard(&self, side: Side, source: Source, repeat_s: f32) -> bool {
        self.last[side.index()].is_some_and(|(last, since)| last == source && since < repeat_s)
    }
}

/// Whose foot a footstep was: the playing clip's, or one the mod places.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Source {
    Clip,
    Landing,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Kind {
    Step,
    Scuff,
}

/// The foot and the kind of the footfall that `usage` plays, if it plays one.
fn footfall(usage: u32) -> Option<(Side, Kind)> {
    match usage {
        AttachedEffectContainer::LEFT_FOOTSTEP_USAGE => Some((Side::Left, Kind::Step)),
        AttachedEffectContainer::RIGHT_FOOTSTEP_USAGE => Some((Side::Right, Kind::Step)),
        AttachedEffectContainer::LEFT_FOOT_SCUFF_USAGE => Some((Side::Left, Kind::Scuff)),
        AttachedEffectContainer::RIGHT_FOOT_SCUFF_USAGE => Some((Side::Right, Kind::Scuff)),
        _ => None,
    }
}

/// The usage of a footstep of the foot `side`: what the game's own turns on the spot play for each
/// foot they put down.
fn footstep(side: Side) -> u32 {
    match side {
        Side::Left => AttachedEffectContainer::LEFT_FOOTSTEP_USAGE,
        Side::Right => AttachedEffectContainer::RIGHT_FOOTSTEP_USAGE,
    }
}

/// Record a footfall for a take's review, against the feet recorded beside it.
fn note(side: Side, what: &'static str) {
    record("ik body", None, "a footfall", || {
        Some(format!("{} foot, {what}", side.label()))
    });
}

#[cfg(test)]
mod tests {
    use jc3vr_core::hash::hashlittle;

    use super::*;

    const REPEAT_S: f32 = 0.2;
    const FREE: FootTick = FootTick {
        held: false,
        landed: false,
    };
    const HELD: FootTick = FootTick {
        held: true,
        landed: false,
    };

    #[test]
    fn the_usages_are_the_hashes_of_the_clips_names() {
        for (name, usage) in [
            ("LeftFootstep", AttachedEffectContainer::LEFT_FOOTSTEP_USAGE),
            (
                "RightFootstep",
                AttachedEffectContainer::RIGHT_FOOTSTEP_USAGE,
            ),
            (
                "LeftFootScuff",
                AttachedEffectContainer::LEFT_FOOT_SCUFF_USAGE,
            ),
            (
                "RightFootScuff",
                AttachedEffectContainer::RIGHT_FOOT_SCUFF_USAGE,
            ),
        ] {
            assert_eq!(hashlittle(name.as_bytes()), usage, "{name}");
        }
    }

    #[test]
    fn only_the_held_foots_footfalls_are_muted() {
        let mut footfalls = Footfalls::new();
        let feet = [HELD, FREE];
        let mut keeps = |usage| footfalls.keeps(usage, &feet, REPEAT_S);
        assert!(!keeps(AttachedEffectContainer::LEFT_FOOTSTEP_USAGE));
        assert!(!keeps(AttachedEffectContainer::LEFT_FOOT_SCUFF_USAGE));
        assert!(keeps(AttachedEffectContainer::RIGHT_FOOTSTEP_USAGE));
        assert!(keeps(AttachedEffectContainer::RIGHT_FOOT_SCUFF_USAGE));
        assert!(keeps(AttachedEffectContainer::MELEE_IMPACT_USAGE));
        assert_eq!(footfalls.status.muted, 2);
    }

    /// The clip's own steps are never too close together, however fast it plays.
    #[test]
    fn the_clips_steps_all_play_while_it_has_the_feet() {
        let mut footfalls = Footfalls::new();
        for _ in 0..5 {
            footfalls.advance(0.05);
            assert!(footfalls.keeps(footstep(Side::Left), &[FREE; 2], REPEAT_S));
        }
    }

    #[test]
    fn a_foot_that_changes_hands_is_heard_once() {
        let mut footfalls = Footfalls::new();
        // Handed to the clip: the landing sounds, and the clip's step a moment later does not.
        assert!(footfalls.lands(Side::Left, REPEAT_S));
        footfalls.advance(0.1);
        assert!(!footfalls.keeps(footstep(Side::Left), &[FREE; 2], REPEAT_S));
        assert!(footfalls.keeps(footstep(Side::Right), &[FREE; 2], REPEAT_S));
        footfalls.advance(0.15);
        assert!(footfalls.keeps(footstep(Side::Left), &[FREE; 2], REPEAT_S));
        // Taken from the clip: its step sounds, and the landing a moment later does not.
        footfalls.advance(0.1);
        assert!(!footfalls.lands(Side::Left, REPEAT_S));
        footfalls.advance(0.15);
        assert!(footfalls.lands(Side::Left, REPEAT_S));
    }

    #[test]
    fn a_foots_own_landings_all_sound() {
        let mut footfalls = Footfalls::new();
        for _ in 0..3 {
            footfalls.advance(0.1);
            assert!(footfalls.lands(Side::Right, REPEAT_S));
        }
    }
}
