//! Taking a weapon off a rack, or out of a locker. The design is in
//! `docs/mod/input/physical-weapons.md`, the engine side in
//! `docs/engine/gameplay/weapon-equip-and-drop.md`.
//!
//! A rack's weapon is placed by its weapon placement rule in the rack state, which keeps no body in
//! the physics world, so the hands' reach cannot find it. The game offers it to the player through
//! the interaction system instead: among the player's valid interaction entries
//! ([`InteractionUserProxy::m_ValidEntries`]), either the weapon's own pickup interaction (a rack
//! that uses the ordinary pickup), or a node standing for the rack's placement rule
//! ([`WeaponPlacementRule`](jc3gi::weapon_placement_rule::WeaponPlacementRule)), whose spawned
//! weapon it is. [`targets`] walks those entries as a swimming character's pickup does
//! ([`entries`]), and the weapon handling offers each weapon to a free hand
//! ([`crate::controllers::weapons::hold::world`]). A weapon an entry offers is taken in the rack
//! state or lying in the world (a locker's weapon is offered the same way out of the rack state,
//! presumably set down at a spot by its placement rule); one a character holds, one already being
//! picked up, and a mounted gun, which a placement rule also spawns, are left out.
//!
//! A grab of one takes it through the hands' take from a source
//! ([`crate::controllers::weapons::hold::source`]), found again among the entries ([`find`]) so
//! that it is known alive, and then ([`take`](fn@take)):
//!
//! - a weapon the rack hands over goes straight into the grabbing hand, as a weapon off the ground
//!   does, after the call that starts the game's own pickup of it ([`WeaponBase::PickupStart`]);
//! - an entry also offers a weapon lying in the world through its own pickup interaction, such as a
//!   gun the player just let go of and the other hand catches, which the same take carries out and
//!   names as taken off the ground ([`offered_source`]);
//! - a rack with unlimited stock hands out a copy instead ([`copy`]): the take asks the rack for
//!   one, which spawns a few frames later where the rack's weapon hangs, and then goes into the
//!   hand as the rack's own weapon would, while the rack's weapon is hidden until it has left.
//!
//! While the single pistols are made, a rack's pistol pair is taken one pistol at a time
//! ([`paired`]), and the game's offer of a second weapon of a kind the player already carries is
//! let pass for the dual-wield slot ([`offer`]). The weapons a placement rule set out beyond the
//! hands' reach are noted for the grapple's snatch ([`remote`]).
//!
//! [`InteractionUserProxy::m_ValidEntries`]: jc3gi::interaction::InteractionUserProxy::m_ValidEntries

pub mod copy;
pub(crate) mod entries;
pub(crate) mod offer;
pub(crate) mod paired;
pub mod remote;

use glam::Vec3;
use jc3gi::{
    character::{character::Character, inventory::WeaponSlot},
    equipment::weapon::{WeaponBase, WeaponState},
};
use jc3vr_body::controllers::{
    grab::models::ModelSet,
    held::{native::weapon_at, pickup::Refusal},
    physics::{characters::character_object, local_player::LocalPlayer, refs::Strong},
};
use jc3vr_core::game_tick::GameTick;
use jc3vr_input::frame::Hand;

use crate::controllers::{
    loadout::{TakeSource, live},
    weapons::{
        engine::{grip_points, slot_of, takeable_gun_slot},
        hold::{
            pickup,
            pickup::TakeOptions,
            source::SourceRefusal,
            take,
            world::{TargetKind, WorldTarget},
        },
        inventory::engine as inventory_engine,
    },
};

/// The rack weapons the player's interaction entries offer now, with their points carried into the
/// cockpit frame by `to_cockpit`.
///
/// # Safety
///
/// `owner` must be the live local player character, on the game thread before the world update.
pub(crate) unsafe fn targets(
    owner: &Character,
    to_cockpit: impl Fn(Vec3) -> Vec3,
) -> Vec<WorldTarget> {
    let mut out: Vec<WorldTarget> = Vec::new();
    unsafe {
        walk(owner, |weapon, alive| {
            if paired::targets(owner, weapon, alive, &to_cockpit, &mut out) {
                return false;
            }
            let address = weapon as *const WeaponBase as usize;
            if out.iter().any(|t| t.weapon == address) {
                return false;
            }
            let Some(slot) = rack_slot(weapon) else {
                return false;
            };
            let Some((points, gun)) = grip_points(weapon) else {
                return false;
            };
            out.push(WorldTarget {
                kind: TargetKind::Rack { weapon: address },
                weapon: address,
                slot,
                points: points.map(&to_cockpit),
                gun,
                models: ModelSet::of_weapon(weapon),
            });
            false
        })
    };
    out
}

/// The weapon at `weapon` while the local player's interaction entries still offer it, held alive.
pub(crate) fn find(game: &GameTick<'_>, weapon: usize) -> Option<Strong> {
    let mut local_player = LocalPlayer::get(game)?;
    let owner = local_player.character_mut();
    let mut found = None;
    unsafe {
        walk(owner, |offered, strong| {
            if offered as *const WeaponBase as usize == weapon {
                found = Some(strong);
                return true;
            }
            false
        })
    };
    found
}

/// Whether the weapon `alive` holds is in the rack state.
pub(crate) fn racked(alive: &Strong) -> bool {
    // SAFETY: the strong reference keeps the weapon alive.
    unsafe { (*inventory_engine::weapon_of(alive)).m_State == WeaponState::E_WS_WEAPON_RACK }
}

/// Take the offered weapon `alive` holds off its rack, or out of its locker, into `hand`.
pub(crate) fn take(
    game: &GameTick<'_>,
    hand: Hand,
    alive: &Strong,
    options: TakeOptions,
) -> Result<WeaponSlot, SourceRefusal> {
    let mut local_player =
        LocalPlayer::get(game).ok_or(SourceRefusal::Take(Refusal::NoCharacter))?;
    let owner = local_player.character_mut();
    // SAFETY: the strong reference keeps the weapon alive.
    let weapon = unsafe { &mut *inventory_engine::weapon_of(alive) };
    if !offered_state(weapon) {
        return Err(SourceRefusal::Gone);
    }
    // A copy is asked of a rack or locker with unlimited stock, whose pickup gives one whatever its
    // state; anything else hands its own weapon over.
    let racked = weapon.m_State == WeaponState::E_WS_WEAPON_RACK;
    let restocks = weapon.m_InfinitePickup;
    let admitted =
        unsafe { pickup::preflight(owner, weapon, hand, restocks) }.map_err(SourceRefusal::Take)?;
    if !restocks {
        // A rack's weapon is offered in the rack state, and a locker's lying in the world where its
        // placement rule set it down.
        if !racked && weapon.m_State != WeaponState::E_WS_DROPPED {
            let state = unsafe { (&raw const weapon.m_State).cast::<i32>().read() };
            return Err(SourceRefusal::Take(Refusal::NotOffered { state }));
        }
        let source = offered_source(weapon);
        if racked {
            // Takes it out of the rack's state and tells the rack it was picked up.
            unsafe { weapon.PickupStart(character_object(owner)) };
        }
        let options = TakeOptions { source, ..options };
        let slot = unsafe { pickup::deliver(owner, hand, weapon, admitted, options) }
            .map_err(SourceRefusal::Take)?;
        if source != TakeSource::World {
            take::COUNTS.rack_takes.bump();
        }
        return Ok(slot);
    }
    unsafe { copy::request(owner, hand, options.delivery, weapon) }?;
    Ok(admitted.0)
}

/// Where `weapon`, which an interaction entry offers or the snatch frees, is taken from, read before
/// its source gives it up ([`source_of`]).
pub(crate) fn offered_source(weapon: &WeaponBase) -> TakeSource {
    source_of(Offered {
        racked: weapon.m_State == WeaponState::E_WS_WEAPON_RACK,
        from_rule: !weapon.m_SpawnedFromRule.pn.is_null(),
        let_go: live::lies_in_world(weapon as *const WeaponBase as usize),
    })
}

/// What tells apart the sources of a weapon an interaction entry offers.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct Offered {
    /// The weapon is in the rack state.
    racked: bool,
    /// A placement rule spawned the weapon. The rule stays on the weapon after it leaves the rule's
    /// spot, so a weapon taken from a rule and let go of still has one.
    from_rule: bool,
    /// The loadout table has the weapon lying in the world, where the player let go of it.
    let_go: bool,
}

/// Where a weapon an interaction entry offers is taken from: a racked one off its rack, one lying
/// in the world that the player let go of or that no rule spawned off the ground (an entry offers a
/// weapon lying in the world through its own pickup interaction), and one a rule set down and the
/// player never had out of its locker.
fn source_of(offered: Offered) -> TakeSource {
    if offered.racked {
        TakeSource::Rack
    } else if offered.let_go || !offered.from_rule {
        TakeSource::World
    } else {
        TakeSource::Locker
    }
}

/// Retire the pairs no longer offered, and show a rack's weapon again once its copy has left.
/// Called every input tick.
pub(crate) fn tick() {
    paired::tick();
    copy::tick();
}

/// Show the racks' weapons again, forget the copies and the pairs, and forget the weapons noted for
/// the snatch. Called when the weapon handling stands down.
pub(crate) fn stand_down() {
    paired::clear();
    copy::clear();
    remote::clear();
}

/// Walk the weapons `owner`'s valid interaction entries offer in a state a hand may take them in
/// ([`offered_state`]), with a strong reference holding each alive, until `visit` returns true.
unsafe fn walk(owner: &Character, mut visit: impl FnMut(&WeaponBase, Strong) -> bool) {
    unsafe {
        entries::walk(&owner.m_InteractionUserProxy.m_ValidEntries, |strong| {
            let weapon = weapon_at(strong.object()).as_ref();
            weapon
                .filter(|w| offered_state(w))
                .is_some_and(|w| visit(w, strong))
        })
    };
}

/// The slot of the first weapon `owner`'s valid interaction entries offer, as a swimming
/// character's pickup takes it, with whether the table would take that weapon.
///
/// # Safety
///
/// `owner` must be the live local player character.
pub(crate) unsafe fn first_offered(
    owner: &Character,
    takes: impl Fn(&WeaponBase) -> bool,
) -> Option<WeaponSlot> {
    let mut found = None;
    unsafe {
        walk(owner, |weapon, _| {
            found = takes(weapon).then(|| slot_of(weapon)).flatten();
            true
        })
    };
    found
}

/// Whether an offered weapon in `weapon`'s state may be taken: any but one a character holds,
/// wields, or carries, and one already being picked up.
fn offered_state(weapon: &WeaponBase) -> bool {
    // Read as the raw value, so that a state the enum does not name is not misread.
    let state = unsafe { (&raw const weapon.m_State).cast::<i32>().read() };
    ![
        WeaponState::E_WS_WIELDING,
        WeaponState::E_WS_DUAL_WIELDING,
        WeaponState::E_WS_HOLSTERED,
        WeaponState::E_WS_HOLSTERED_INVISIBLE,
        WeaponState::E_WS_PICKING_UP,
        WeaponState::E_WS_WINGSUIT_WEAPON,
        WeaponState::E_WS_MOUNTED,
        WeaponState::E_WS_TURRET,
        WeaponState::E_WS_VEHICLE,
    ]
    .into_iter()
    .any(|s| s as i32 == state)
}

/// The slot a rack weapon goes into, for the slots a hand holds.
fn rack_slot(weapon: &WeaponBase) -> Option<WeaponSlot> {
    unsafe { slot_of(weapon) }.filter(|&slot| takeable_gun_slot(slot))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RACKED: Offered = Offered {
        racked: true,
        from_rule: true,
        let_go: false,
    };

    #[test]
    fn a_racked_weapon_is_taken_off_its_rack() {
        assert_eq!(source_of(RACKED), TakeSource::Rack);
    }

    #[test]
    fn a_weapon_its_rule_set_down_is_taken_out_of_its_locker() {
        let set_down = Offered {
            racked: false,
            ..RACKED
        };
        assert_eq!(source_of(set_down), TakeSource::Locker);
    }

    #[test]
    fn a_weapon_the_player_let_go_of_is_taken_off_the_ground() {
        // A gun dropped and caught by the other hand: the rule that once spawned it stays on it.
        let dropped = Offered {
            racked: false,
            from_rule: true,
            let_go: true,
        };
        assert_eq!(source_of(dropped), TakeSource::World);
        let unruled = Offered {
            from_rule: false,
            let_go: false,
            ..dropped
        };
        assert_eq!(
            source_of(unruled),
            TakeSource::World,
            "a weapon no rule spawned lies on the ground"
        );
    }
}
