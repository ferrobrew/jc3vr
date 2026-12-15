//! The weapon handling's side of the held-item seam ([`jc3vr_body::controllers::held`]), which
//! [`crate::controllers::weapons::register_body`] puts in the body's contributions: the query
//! functions behind each hand's armed weapon, owned holder, contents, wielded gun, C4 detonator,
//! and long gun's muzzle, the steal offer, the single pistols, the rack's stacked pistol, the
//! weapon parts the hands move, the reload's zones, and the rigid grip's placement reads.

use glam::Vec3;
use jc3vr_body::controllers::held::{
    HeldContents, HeldItem, HeldSource, PlacementSource,
    zones::{GunZones, KnockZone, ReloadViews, ZoneAxis},
};
use jc3vr_core::published::Stamp;
use jc3vr_input::frame::Hand;

use crate::controllers::{
    loadout::ItemKind,
    weapons::{
        collide, contents,
        dual_wield::single,
        hold,
        hold::{act, armed, rack::paired::stack_offset, take},
        regions, reload,
        reload::{knock, zones},
        state::last_wielded,
    },
};

/// The weapon handling's held-item source.
pub(crate) fn source() -> HeldSource {
    HeldSource {
        armed_hand_of: armed::hand_of,
        armed_weapon: armed::weapon_of,
        owned_holder: hold::owned_holder,
        contents: hand_contents,
        wielded_gun_hands,
        detonator_hand: act_detonator_hand,
        long_gun_muzzle,
        steal_offer: take::steal_offer,
        reload_views,
        is_single_pistol: single::is,
        rack_stack_offset: stack_offset,
        adjust_part: reload::adjust_part,
        placement: PlacementSource {
            begin: take::begin_handle_placement,
            record: take::record_handle_placement,
            snap: act::snap_view,
            slide: regions::slide_for,
            body_deviation: jc3vr_body::controllers::held::guns::deviation,
            carried_for: armed::carried_for,
        },
    }
}

/// The hand the C4 detonate act draws a weapon's detonator in as a gun: none. The act's own model
/// is hidden and the detonator the mod owns is drawn at the pressing hand in its place
/// ([`detonator`](crate::controllers::weapons::c4::detonator)), at the hand as drawn, so the late
/// weapon render has nothing to correct.
fn act_detonator_hand(_weapon: usize) -> Option<Hand> {
    None
}

/// What each hand holds, sampled now ([`contents::now`]): the readers below the weapon handling
/// read between ticks, after the simulation's C4 update has moved the throw, and keep the gun hands
/// through a stand-down, which the record published at the end of the input tick does neither of.
fn hand_contents() -> [HeldContents; 2] {
    contents::now().map(|hand| HeldContents {
        item: hand.item.map(held_item),
        wielded: hand.wielded,
        armed: hand.armed,
        grenade: hand.grenade.is_some(),
        charge: hand.charge.is_some(),
        detonator: hand.detonator,
        braces: hand.braces,
    })
}

fn held_item(kind: ItemKind) -> HeldItem {
    match kind {
        ItemKind::Weapon(_) => HeldItem::Weapon,
        ItemKind::Prop => HeldItem::Prop,
        ItemKind::Grenade => HeldItem::Grenade,
        ItemKind::Charge => HeldItem::Charge,
    }
}

/// The hands holding a gun of the wielded weapon, from the weapon handling's last tick.
fn wielded_gun_hands() -> [bool; 2] {
    let (wielded, active) = last_wielded();
    wielded
        .filter(|_| active)
        .map_or([false; 2], |w| w.wielded.hands)
}

/// The muzzle of the long gun the input tick measured in `hand`.
fn long_gun_muzzle(hand: Hand) -> Option<Vec3> {
    collide::measured(hand).map(|gun| gun.muzzle)
}

/// The reload's zones and knock zone from the last input tick, the knock's flash judged at `now`.
fn reload_views(now: Stamp) -> ReloadViews {
    ReloadViews {
        zones: zones::views().map(|view| {
            view.map(|view| GunZones {
                holder: view.holder,
                magazine: view.magazine.map(|zone| {
                    let (top, bottom) = zone.ends();
                    ZoneAxis {
                        top,
                        bottom,
                        radius: zone.radius,
                    }
                }),
                handover: view.handover,
                at_magazine: view.at_magazine,
            })
        }),
        knock: knock::view().map(|view| {
            let (top, bottom) = view.zone.ends();
            KnockZone {
                holder: view.holder,
                zone: ZoneAxis {
                    top,
                    bottom,
                    radius: view.zone.radius,
                },
                tip: view.tip,
                fast: view.fast,
                flashing: view.flashing(now),
            }
        }),
    }
}
