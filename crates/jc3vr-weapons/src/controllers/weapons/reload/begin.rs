//! The first half of the reload's input tick: the hands' weapons read, and the pouches, the
//! action's handle, and the magazines in the world placed as the tick's grab volumes, with the
//! pouches the rest of the weapon handling reads back.

use glam::Vec3;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    body::rig::frames::Frames,
    grab::{Candidate, GrabVolume, models::ModelSet},
    hands::ActiveHands,
    telemetry,
};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::weapons::{
    config::WeaponSettings,
    docks,
    engine::HeldWeapon,
    hold::tuning::HOLSTERS,
    pouch_models,
    reload::{
        STATE, Tick, WeaponTick, engine, insert, loose, plan, pouch,
        tuning::{RELOAD, Reload},
    },
    volumes,
    volumes::BodyFrame,
};

/// What the first half of the weapon handling's input tick hands the reload.
pub(crate) struct BeginInputs<'a> {
    /// The weapons in the hands: the wielded weapon, then the one beside it. Each one's guns are
    /// reloaded in the hands its [`Wielded::hands`] marks.
    ///
    /// [`Wielded::hands`]: crate::controllers::weapons::engine::Wielded::hands
    pub weapons: [Option<&'a HeldWeapon>; 2],
    /// The hands holding anything but the reload's own round, by [`Hand::index`].
    pub occupied: [bool; 2],
    pub active: &'a ActiveHands,
    pub config: &'a WeaponSettings,
    /// The character's body the pouch rides, when its skeleton could be read.
    pub body: Option<&'a BodyFrame>,
    /// The hand the pouches are laid out around ([`volumes::gun_side`]).
    pub(crate) gun_side: Hand,
    /// Whether the tick's mode is one the weapon handling acts in.
    pub gameplay: bool,
}

/// The model of the magazine in the world whose grab point the begin half placed at `centre`.
///
/// # Safety
///
/// The game thread, after [`begin_tick`] on the same input tick.
pub(crate) unsafe fn loose_models(centre: Vec3) -> ModelSet {
    // SAFETY: forwarded from the caller.
    unsafe { loose::models_at(&STATE.lock().loose_seen, centre) }
}

/// The first half of the reload's input tick: read the hands' weapons and their plans, carry their
/// guns into the cockpit frame, and place the pouch and the action's handle. Returns the volumes to
/// place.
pub(crate) fn begin_tick(inputs: &BeginInputs) -> Vec<Candidate> {
    let BeginInputs {
        weapons,
        occupied,
        active,
        config,
        body,
        gun_side,
        gameplay,
    } = *inputs;
    let reload = &Reload::of(&config.weapons.reload);
    // SAFETY: bounded world-record maintenance runs on the input thread before eligibility exits.
    unsafe { loose::maintain(&reload.loose) };
    let mut state = STATE.lock();
    if !(reload.enabled && gameplay) {
        state.clear_tick();
        return Vec::new();
    }
    // SAFETY: the game stage runs on the game thread before the world update, and the weapons
    // were read this tick.
    let Some(tick) = (unsafe { state.read_tick(weapons, active, config) }) else {
        state.clear_tick();
        return Vec::new();
    };
    let mut candidates = Vec::new();
    let gun_hands = tick.gun_hands();
    let free = Hand::BOTH.into_iter().find(|h| {
        !gun_hands[h.index()] && !occupied[h.index()] && active.hands[h.index()].is_some()
    });
    let loading_hand = insert::loading_hand(gun_hands, free, tick.dominant);
    let pouch_side = loading_hand.map_or(gun_side.other(), Hand::other);
    // With one gun or none the pouch is at the middle of the belt, where both the free hand and the
    // gun's push reach it without crossing the body; with a gun in each hand, it is on the side
    // away from the gun being loaded.
    let pouch = body.map(|b| {
        let pouch = if gun_hands == [true; 2] {
            volumes::magazine_pouch(
                b,
                &HOLSTERS.get().volumes.pouches,
                pouch_side,
                Some(pouch_side),
            )
        } else {
            volumes::centre_magazine_pouch(b, &HOLSTERS.get().volumes.pouches, Some(pouch_side))
        };
        Candidate {
            hand: free,
            ..pouch
        }
    });
    // The displayed source stays on the loading gun's opposite side while its taker is occupied.
    let loaded = loading_hand
        .and_then(|hand| tick.gun(hand))
        .map(|(weapon, _)| weapon);
    // A pouch with nothing to give is not offered: no round comes out of it.
    let stocked = loaded.is_some_and(WeaponTick::has_ammo);
    // The pouch where its model is drawn, on `side` of the body.
    let displayed = |mut pouch: Candidate, side: Hand| {
        if let Some(body) = body {
            pouch.centre = pouch_models::display_centre(
                Pose {
                    position: pouch.centre,
                    orientation: body.pelvis,
                },
                &HOLSTERS.get().pouch_models.model,
                side,
                tick.world_scale,
            );
        }
        pouch
    };
    let target_pouch = pouch.map(|pouch| displayed(pouch, pouch_side));
    // With a gun in each hand, each is pushed onto a pouch on its own side of the belt, so neither
    // reaches across the body for the one pouch.
    let belt_pouches = if gun_hands == [true; 2] {
        Hand::BOTH.map(|hand| {
            body.map(|b| {
                displayed(
                    volumes::magazine_pouch(b, &HOLSTERS.get().volumes.pouches, hand, None),
                    hand,
                )
            })
            .map(|pouch| pouch.centre)
        })
    } else {
        [target_pouch.map(|pouch| pouch.centre); 2]
    };
    let pouch_refusal = pouch::refusal(pouch::PouchFacts {
        placed: target_pouch.is_some(),
        free: free.is_some(),
        gun: loaded.is_some(),
        stocked,
        takes: loaded.is_some_and(|weapon| state.can_take_from_pouch(weapon)),
        holding: state.status.insertion.holding(),
    });
    // The pouch going unplaced is a failure worth a note; its other refusals follow the hands.
    if pouch_refusal == Some(pouch::PouchRefusal::NoBody) && state.pouch_refusal != pouch_refusal {
        telemetry::report("pouch", None, pouch::PouchRefusal::NoBody.label(), || None);
    }
    state.pouch_refusal = pouch_refusal;
    if let Some(pouch) = target_pouch
        && state.pouch_refusal.is_none()
    {
        candidates.push(pouch);
    }
    if let Some(handle) = state.handle_candidate(&tick, free, reload) {
        candidates.push(handle);
    }
    // SAFETY: as above.
    let (seen, frames) = unsafe { loose_sightings(&tick, free, active, reload) };
    state.loose_seen = seen;
    state.frames = frames;
    if state.frames.is_some()
        && let Some(magazine) = state.extraction_candidate(&tick, free, reload)
    {
        candidates.push(magazine);
    }
    if let Some(hand) = free {
        candidates.extend(loose::candidates(
            &state.loose_seen,
            reload.loose.radius_m,
            hand,
        ));
    }
    // A revolver is pushed onto a speedloader standing on its belt pouch.
    state.speedloaders = Hand::BOTH.map(|hand| {
        let (weapon, _) = tick.gun(hand)?;
        let round = weapon
            .plan
            .round
            .filter(|_| weapon.plan.load == plan::LoadKind::Cylinder && weapon.has_ammo())?;
        let side = if gun_hands == [true; 2] {
            hand
        } else {
            pouch_side
        };
        Some(BeltSpeedloader {
            pouch: Pose {
                position: belt_pouches[hand.index()]?,
                orientation: body?.pelvis,
            },
            side,
            weapon: weapon.native,
            round,
        })
    });
    state.tick = Some(tick);
    state.pouches = belt_pouches;
    state.stocked_pouch = pouch
        .zip(loaded)
        .filter(|_| stocked)
        .map(|(p, weapon)| StockedPouch {
            centre: p.centre,
            side: pouch_side,
            weapon: weapon.native,
        });
    state.free = free;
    candidates
}

/// The magazine pouch on a tick it has a round to give: its centre in the cockpit frame, the side
/// of the body it is on, and the weapon of the gun a round from it is for.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct StockedPouch {
    pub centre: Vec3,
    pub side: Hand,
    pub weapon: GamePtr<WeaponBase>,
}

/// The belt pouches a gun is being brought down onto for the belt reload, as of the last tick: the
/// gun's push is eligible and the point it pushes is near. Each is a volume for the gun's hand, to
/// mark the pouch; the push reloads, not a squeeze.
pub(crate) fn belt_marks() -> Vec<Candidate> {
    let state = STATE.lock();
    if state.tick.is_none() {
        return Vec::new();
    }
    let radius = RELOAD.get().belt.radius_m;
    Hand::BOTH
        .into_iter()
        .filter_map(|hand| {
            let centre = state.belt_rings[hand.index()]?;
            Some(Candidate {
                volume: GrabVolume::MagazinePouch,
                centre,
                radius,
                hand: Some(hand),
            })
        })
        .collect()
}

/// The magazine pouch on this tick, while it has a round to give.
pub(crate) fn stocked_pouch() -> Option<StockedPouch> {
    STATE.lock().stocked_pouch
}

/// A speedloader on the belt pouch a revolver is pushed onto: the pouch's centre and the
/// orientation of the girdle it rides, in the cockpit frame, the side of the body it is on, the
/// revolver's weapon, and the stand-in round it is drawn with.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct BeltSpeedloader {
    pub pouch: Pose,
    pub side: Hand,
    pub weapon: GamePtr<WeaponBase>,
    pub round: plan::RoundModel,
}

/// Each gun hand's speedloader on its belt pouch this tick, by [`Hand::index`]: a revolver
/// reloaded by hand with rounds to load, whose pouch is placed.
pub(crate) fn belt_speedloaders() -> [Option<BeltSpeedloader>; 2] {
    let state = STATE.lock();
    if state.tick.is_none() {
        return [None; 2];
    }
    state.speedloaders
}

/// Why the magazine pouch is not a grab target this tick, for the grip press's log; `None` while
/// it is, or while the reload is not acting.
pub fn pouch_note() -> Option<&'static str> {
    let state = STATE.lock();
    state
        .tick
        .and(state.pouch_refusal)
        .map(pouch::PouchRefusal::label)
}

/// The magazines in the world that fit the gun the free hand would load (the gun in the other
/// hand), while its magazine is out.
///
/// # Safety
///
/// The game thread, before the world update, with the tick's weapons read this tick.
unsafe fn loose_sightings(
    tick: &Tick,
    free: Option<Hand>,
    active: &ActiveHands,
    reload: &Reload,
) -> (Vec<loose::Sighting>, Option<Frames>) {
    let Some((weapon, gun)) = free.and_then(|free| tick.gun(free.other())) else {
        return (Vec::new(), None);
    };
    let wants = weapon.plan.load == plan::LoadKind::Magazine;
    if !wants {
        return (Vec::new(), None);
    }
    let Some(tag) = (unsafe { engine::magazine_tag(weapon.native, gun.index) }) else {
        return (Vec::new(), None);
    };
    let Some(player) = (unsafe { engine::local_player_matrix() }) else {
        return (Vec::new(), None);
    };
    let Some(frames) = docks::cockpit_frames(active, player) else {
        return (Vec::new(), None);
    };
    let seen = if weapon.reading.out {
        unsafe { loose::sightings(player.w_axis.truncate(), tag, &frames, &reload.loose) }
    } else {
        Vec::new()
    };
    (seen, Some(frames))
}
