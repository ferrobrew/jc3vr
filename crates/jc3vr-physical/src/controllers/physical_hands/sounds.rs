//! Impact sounds: a hand that meets something hard enough makes the sound the game's own melee hit
//! makes there (`docs/mod/input/impacts.md`, "Impact sounds").
//!
//! The player character's melee impact usage ([`AttachedEffectContainer::MELEE_IMPACT_USAGE`])
//! resolves, for the struck surface's material, to the effect and sound the game plays where a
//! punch or a kick lands ([`AttachedEffectContainer::GetDynamicAttachedEffects`]); the mod plays
//! only its sound ([`EffectAndSoundPair::PlayOneOffs`] with the effect culled), at the contact,
//! facing back along the hand's travel. A palm's touch plays against the material its cast read; a
//! hand body's contact, or a held object's ([`crate::controllers::physical_hands::impacts`]), plays
//! against flesh when it struck a character and against the default material otherwise.
//!
//! The game's sound events take no loudness, so a meeting's strength only gates whether it sounds:
//! a palm must meet the surface at [`SoundsTuning::min_touch_speed_mps`] or faster, and a
//! hand body's contact must carry [`SoundsTuning::min_strike_share`] of the strongest hit
//! pulse. A hand sounds at most once per [`SoundsTuning::hand_cooldown_s`], and both hands
//! together at most once per [`SoundsTuning::min_interval_s`], so that one slap, which the
//! palm's cast and the hand body may both report, and a hand resting against a wall make one
//! sound.
//!
//! Every caller runs on the game thread outside the physics step: the palms' tick, the hand bodies'
//! frame tick, and the held objects' impact delivery.
//!
//! [`EffectAndSoundPair::PlayOneOffs`]: jc3gi::equipment::attached_effects::EffectAndSoundPair::PlayOneOffs

use std::ptr;

use glam::Vec3;
use jc3gi::{
    character::character::Character,
    equipment::attached_effects::{AttachedEffectContainer, CreateCollisionMatrix, EffectCull},
    physics::GameMaterialId,
    types::math::{Matrix4, Vector3},
};
use jc3vr_core::published::Stamp;
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;
use serde::Deserialize;

use crate::controllers::physical_hands::tuning::PHYSICAL_HANDS;

/// When a hand meeting a surface makes a sound, and how often.
///
/// The impact sounds' tuning. The shipped values are the tuning file's `sounds`
/// ([`PHYSICAL_HANDS`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SoundsTuning {
    /// The slowest a palm may meet a surface and still sound, metres per second.
    pub(crate) min_touch_speed_mps: f32,
    /// The least share of the strongest hit pulse a hand body's contact must carry to sound.
    pub(crate) min_strike_share: f32,
    /// How long a hand stays silent after it sounds, seconds.
    pub(crate) hand_cooldown_s: f32,
    /// The least time between two sounds of either hand, seconds.
    pub(crate) min_interval_s: f32,
}

/// What a sound is for.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum ImpactKind {
    /// A palm's cast met a surface.
    Touch,
    /// A hand body's contact.
    Strike,
}

impl ImpactKind {
    pub const fn label(self) -> &'static str {
        match self {
            ImpactKind::Touch => "touch",
            ImpactKind::Strike => "strike",
        }
    }
}

/// One impact that may sound.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Impact {
    pub hand: Hand,
    pub kind: ImpactKind,
    /// Where the hand met it, world space.
    pub at: Vec3,
    /// The hand's velocity, world space.
    pub velocity: Vec3,
    /// The struck surface's game material.
    pub material: u32,
    /// How hard the hand met it, in the units its kind's threshold is in: metres per second for a
    /// touch, the share of the strongest pulse for a strike.
    pub strength: f32,
}

/// The impact sounds' readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct SoundsStatus {
    /// The sounds played.
    pub played: u64,
    /// Impacts the cooldowns held back.
    pub limited: u64,
    /// Impacts whose material has no melee impact sound.
    pub silent: u64,
    /// The last sound's material and kind.
    pub last: Option<(u32, ImpactKind)>,
}

pub fn status() -> SoundsStatus {
    STATE.lock().status
}

/// Whether `impact` is strong enough to sound under `config`.
pub(crate) fn strong_enough(impact: &Impact, config: &SoundsTuning) -> bool {
    let min = match impact.kind {
        ImpactKind::Touch => config.min_touch_speed_mps,
        ImpactKind::Strike => config.min_strike_share,
    };
    impact.strength.is_finite() && impact.strength >= min
}

/// The cooldowns that keep one slap from sounding twice.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct Limiter {
    last_hand: [Option<f64>; 2],
    last_any: Option<f64>,
}

impl Limiter {
    pub const fn new() -> Self {
        Self {
            last_hand: [None; 2],
            last_any: None,
        }
    }

    /// Whether `hand` may sound at `now_s`, and if so, note that it does.
    pub fn admit(&mut self, hand: Hand, now_s: f64, config: &SoundsTuning) -> bool {
        let since = |last: Option<f64>| last.map_or(f64::INFINITY, |t| now_s - t);
        if since(self.last_hand[hand.index()]) < f64::from(config.hand_cooldown_s.max(0.0))
            || since(self.last_any) < f64::from(config.min_interval_s.max(0.0))
        {
            return false;
        }
        self.last_hand[hand.index()] = Some(now_s);
        self.last_any = Some(now_s);
        true
    }
}

/// The material a hand body's contact plays against: flesh for a character, the default for
/// anything else, since the contact does not carry the struck shape.
pub(crate) const fn strike_material(character: bool) -> u32 {
    if character {
        GameMaterialId::EGameMaterialId_Flesh as u32
    } else {
        GameMaterialId::EGameMaterialId_Default as u32
    }
}

/// Play `impact`'s sound when it is strong enough and the cooldowns allow.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub(super) unsafe fn play(impact: Impact) {
    let tuning = &PHYSICAL_HANDS.get().sounds;
    if !strong_enough(&impact, tuning) {
        return;
    }
    let mut state = STATE.lock();
    let now_s = state
        .epoch
        .get_or_insert_with(Stamp::now)
        .elapsed()
        .as_secs_f64();
    if !state.limiter.admit(impact.hand, now_s, tuning) {
        state.status.limited += 1;
        return;
    }
    // SAFETY: forwarded from the caller.
    match unsafe { melee_impact(impact.at, impact.velocity, impact.material, false) } {
        MeleeImpact::Played => {
            state.status.played += 1;
            state.status.last = Some((impact.material, impact.kind));
            tracing::info!(
                hand = impact.hand.label(),
                kind = impact.kind.label(),
                material = impact.material,
                strength = impact.strength,
                "impact sounds: a hand made the melee impact sound"
            );
        }
        MeleeImpact::Silent => {
            state.status.silent += 1;
            if !state.warned_silent {
                state.warned_silent = true;
                tracing::info!(
                    material = impact.material,
                    "impact sounds: the player's melee impact has no sound for a struck material"
                );
            }
        }
        MeleeImpact::NoPlayer => {}
    }
}

struct State {
    limiter: Limiter,
    status: SoundsStatus,
    epoch: Option<Stamp>,
    warned_silent: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    limiter: Limiter::new(),
    status: SoundsStatus {
        played: 0,
        limited: 0,
        silent: 0,
        last: None,
    },
    epoch: None,
    warned_silent: false,
});

/// What [`melee_impact`] did.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum MeleeImpact {
    Played,
    /// The player's melee impact has no sound for the material.
    Silent,
    /// There is no local player character.
    NoPlayer,
}

/// The cull that plays a pair's sound and not its effect.
const SOUND_ONLY: EffectCull = EffectCull {
    m_PlayEffect: false,
    m_PlaySound: true,
};

/// The cull that plays a pair's effect and its sound.
const EFFECT_AND_SOUND: EffectCull = EffectCull {
    m_PlayEffect: true,
    m_PlaySound: true,
};

/// Play the player's melee impact for `material` at `at`, facing back along `velocity`: its sound,
/// and with `effect` its effect too.
///
/// # Safety
///
/// The game thread, outside the physics step.
pub(crate) unsafe fn melee_impact(
    at: Vec3,
    velocity: Vec3,
    material: u32,
    effect: bool,
) -> MeleeImpact {
    // SAFETY: the game thread, where the local player character is live.
    let Some(player) = (unsafe { Character::GetLocalPlayerCharacter().as_mut() }) else {
        return MeleeImpact::NoPlayer;
    };
    // SAFETY: the player's own container; the lookup only reads its loaded usages.
    let pair = unsafe {
        player.m_AttachedEffects.GetDynamicAttachedEffects(
            AttachedEffectContainer::MELEE_IMPACT_USAGE,
            GameMaterialId::EGameMaterialId_Default,
            material,
            ptr::null_mut(),
        )
    };
    // SAFETY: the lookup returns a pair it owns, or its shared empty pair, never null.
    let Some(pair) = (unsafe { pair.as_ref() }).filter(|p| !p.m_Sound.px.is_null()) else {
        return MeleeImpact::Silent;
    };
    let facing = (-velocity).try_normalize().unwrap_or(Vec3::Y);
    let cull = if effect {
        &EFFECT_AND_SOUND
    } else {
        &SOUND_ONLY
    };
    let mut transform = Matrix4::ZERO;
    // SAFETY: plain values on the stack; the pair stays loaded while the player lives, and the
    // sound holds its own reference once started.
    unsafe {
        CreateCollisionMatrix(&mut transform, &vector(at), &vector(facing));
        pair.PlayOneOffs(
            &transform,
            &vector(Vec3::ZERO),
            cull,
            ptr::null(),
            ptr::null(),
        );
    }
    MeleeImpact::Played
}

fn vector(v: Vec3) -> Vector3 {
    Vector3 { data: v.to_array() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> &'static SoundsTuning {
        &PHYSICAL_HANDS.get().sounds
    }

    fn impact(kind: ImpactKind, strength: f32) -> Impact {
        Impact {
            hand: Hand::Left,
            kind,
            at: Vec3::ZERO,
            velocity: Vec3::X,
            material: strike_material(false),
            strength,
        }
    }

    #[test]
    fn a_gentle_meeting_makes_no_sound() {
        assert!(!strong_enough(&impact(ImpactKind::Touch, 0.5), config()));
        assert!(strong_enough(&impact(ImpactKind::Touch, 3.0), config()));
        assert!(!strong_enough(&impact(ImpactKind::Strike, 0.1), config()));
        assert!(strong_enough(&impact(ImpactKind::Strike, 0.8), config()));
        assert!(!strong_enough(
            &impact(ImpactKind::Touch, f32::NAN),
            config()
        ));
    }

    #[test]
    fn a_hand_sounds_once_per_cooldown() {
        let mut limiter = Limiter::new();
        assert!(limiter.admit(Hand::Left, 0.0, config()));
        assert!(!limiter.admit(Hand::Left, 0.1, config()));
        assert!(limiter.admit(Hand::Left, 0.3, config()));
    }

    #[test]
    fn the_other_hand_waits_only_the_shared_interval() {
        let mut limiter = Limiter::new();
        assert!(limiter.admit(Hand::Left, 0.0, config()));
        assert!(!limiter.admit(Hand::Right, 0.02, config()));
        assert!(limiter.admit(Hand::Right, 0.1, config()));
    }

    #[test]
    fn a_held_back_impact_does_not_restart_the_cooldown() {
        let mut limiter = Limiter::new();
        assert!(limiter.admit(Hand::Left, 0.0, config()));
        assert!(!limiter.admit(Hand::Left, 0.2, config()));
        assert!(limiter.admit(Hand::Left, 0.26, config()));
    }

    #[test]
    fn a_strike_on_a_character_is_flesh() {
        assert_ne!(strike_material(true), strike_material(false));
        assert_eq!(
            strike_material(true),
            GameMaterialId::EGameMaterialId_Flesh as u32
        );
    }
}
