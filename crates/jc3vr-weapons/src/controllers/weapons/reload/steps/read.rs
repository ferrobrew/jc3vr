//! The tick's read: the hands' weapons, their plans, and their guns' frames, and the action handle
//! the free hand is offered.

use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    grab::Candidate,
    hands::{ActiveHands, ik},
};
use jc3vr_input::frame::{self, Hand};

use crate::controllers::{
    loadout::live::item_of,
    weapons,
    weapons::{
        config::WeaponSettings,
        engine::{HeldWeapon, reserve},
        inventory::engine::strong_to,
        regions::{action_back, action_volume},
        reload::{
            GunTick, State, Tick, WeaponTick, ammo,
            ammo::{NativeAmmo, Observation},
            chamber::{ActionKind, Chamber},
            cylinders, engine,
            extraction::MagazineId,
            frames,
            frames::GunFrame,
            infinite,
            insert::Well,
            plan,
            plan::WeaponFacts,
            records::RecordKey,
            serial,
            steps::chambering,
            tuning::Reload,
            wells,
        },
    },
};

impl State {
    /// Read the hands' weapons, their plans, and their guns' frames.
    ///
    /// # Safety
    ///
    /// The game thread, before the world update, with `weapons` read this tick.
    pub(crate) unsafe fn read_tick(
        &mut self,
        weapons: [Option<&HeldWeapon>; 2],
        active: &ActiveHands,
        config: &WeaponSettings,
    ) -> Option<Tick> {
        // The guns as they are shown: turned onto the line between the hands by the two-handed pose
        // and by their weight, so the wells and the handles are where the player sees them.
        let posed = weapons::weighted_hands(active);
        let targets = ik::tick_records().current;
        let mut read = [None; 2];
        let mut guns = [None; 2];
        let mut marked = [false; 2];
        for (slot, weapon) in weapons.into_iter().enumerate() {
            let Some(weapon) = weapon else {
                continue;
            };
            let Some(base) = (unsafe { (weapon.address as *const WeaponBase).as_ref() }) else {
                continue;
            };
            let Some(mut weapon_tick) = (unsafe { weapon_tick(weapon, base, config) }) else {
                continue;
            };
            // SAFETY: tick construction runs on the input thread with this weapon read this tick.
            unsafe { engine::borrow_spare(weapon.address, weapon_tick.reading.name_hash) };
            // Before the partition adopts the native total, so a gun first seen short, such as one
            // taken from a character, is adopted full with its chamber loaded.
            // A revolver's swung-out cylinder stays as dumped until a speedloader fills it.
            if !self.cylinder_out(weapon.address) {
                // SAFETY: tick construction runs on the input thread with this weapon read this
                // tick.
                weapon_tick.reading =
                    unsafe { infinite::top_up(weapon.address, weapon_tick.reading) };
            }
            let mut cylinder_tick = None;
            for hand in Hand::BOTH {
                let i = hand.index();
                // A hand holds one gun; the wielded weapon's comes first.
                if !weapon.wielded.hands[i] || marked[i] {
                    continue;
                }
                marked[i] = true;
                let Some(cockpit) = posed[i] else {
                    continue;
                };
                let Some(index) = (unsafe { engine::gun_index(base, hand) }) else {
                    continue;
                };
                let fresh = targets[i].and_then(|target| unsafe {
                    engine::measure_gun(base, index, target, active.world_scale)
                });
                if let Some(fresh) = fresh {
                    self.measured[i] = Some((weapon.address, fresh));
                }
                let in_wrist = self.measured[i]
                    .filter(|(address, _)| *address == weapon.address)
                    .map(|(_, pose)| pose);
                let plan = &weapon_tick.plan;
                // SAFETY: tick construction runs on the input thread with this weapon read this
                // tick.
                let cylinder = unsafe { self.cylinder_for(hand, plan, weapon.address, index) };
                cylinder_tick = cylinder.as_ref().map(cylinders::reading).or(cylinder_tick);
                let frame = in_wrist.map(|p| GunFrame::of(cockpit.wrist, p, active.world_scale));
                let well = frames::well(
                    cylinders::well(plan.well, cylinder.as_ref()),
                    frame.as_ref(),
                    cockpit.wrist,
                    hand,
                )
                .map(|(mouth, axis)| Well { mouth, axis });
                let handle = frame
                    .zip(plan.handle)
                    .map(|(f, h)| (f.point(h), f.rearward()));
                guns[i] = Some(GunTick {
                    weapon: slot,
                    index,
                    // SAFETY: tick construction reads the live inventory on the input thread.
                    magazine: unsafe {
                        serial::capture(MagazineId {
                            weapon: weapon.address,
                            gun: index,
                            holder: hand,
                        })
                    },
                    // SAFETY: as above.
                    bursting: unsafe { engine::bursting(base, index) },
                    wrist: cockpit.wrist,
                    frame,
                    well,
                    handle,
                });
            }
            weapon_tick.cylinder = cylinder_tick;
            if let Some(owner) = unsafe { strong_to(base) } {
                let record = self.records.get(weapon_tick.key);
                let topology = unsafe { engine::gun_topology(base) };
                let gun_map = Hand::BOTH.map(|hand| {
                    let gun = guns[hand.index()].filter(|gun| gun.weapon == slot)?;
                    Some((gun.entry(), weapon_tick.plan.action.manual()))
                });
                let partition = ammo::observe(
                    weapon.address,
                    owner,
                    base.m_User[1] as usize,
                    Observation {
                        native: NativeAmmo {
                            total: weapon_tick.reading.magazine,
                            out: weapon_tick.reading.out,
                        },
                        chambers: record.chambers,
                        topology,
                        guns: gun_map,
                        active: chambering(&weapon_tick.plan),
                    },
                );
                weapon_tick.ammo_owned = partition.is_some();
                if let Some(partition) = partition {
                    record.chambers = partition.chambers;
                }
                weapon_tick.reading.chambers = ammo::protected_rounds(weapon.address);
            }
            read[slot] = Some(weapon_tick);
        }
        for hand in Hand::BOTH {
            if !marked[hand.index()] {
                self.measured[hand.index()] = None;
            }
        }
        if read.iter().all(Option::is_none) {
            return None;
        }
        Some(Tick {
            sequence: frame::with_latest(|frame| frame.sequence),
            weapons: read,
            dominant: config.dominant,
            guns,
            hands: active.hands,
            world_scale: active.world_scale,
        })
    }

    /// The other hand's action handle, including a ready slide or bolt with physical actions on.
    pub(crate) fn handle_candidate(
        &mut self,
        tick: &Tick,
        free: Option<Hand>,
        reload: &Reload,
    ) -> Option<Candidate> {
        let free = free?;
        let action = &reload.action;
        if self.status.insertion.holding()
            || self.extraction_hand().is_some()
            || self.pending_ejects[free.other().index()].is_some()
            || self.extraction_blocks_belt[free.other().index()]
        {
            return None;
        }
        let (weapon, gun) = tick.gun(free.other())?;
        if !chambering(&weapon.plan) || weapon.plan.action == ActionKind::Pump {
            return None;
        }
        let record = *self.records.get(weapon.key);
        let e = gun.entry();
        let wanted = record.chambers[e] == Chamber::Empty
            || weapon.plan.action.ready_rack()
            || !record.travels[e].in_battery(action);
        if !wanted {
            return None;
        }
        let (handle, rearward) = gun.handle?;
        // The handle rides the part, so a slide held back is taken where it is.
        let travel = &record.travels[gun.entry()];
        let back = action_back(travel.position, weapon.plan.travel_m, tick.world_scale);
        Some(action_volume(
            handle,
            rearward,
            back,
            action.grab_radius_m,
            free,
        ))
    }
}

/// The tick's view of `weapon`, which `base` is, and its plan. `None` for a weapon the reload
/// leaves to the game, or one with no gun in a hand.
///
/// # Safety
///
/// As [`State::read_tick`].
unsafe fn weapon_tick(
    weapon: &HeldWeapon,
    base: &WeaponBase,
    config: &WeaponSettings,
) -> Option<WeaponTick> {
    let reload = &Reload::of(&config.weapons.reload);
    weapon.holder?;
    let reading = unsafe { engine::read(base) };
    let entry = wells::lookup(reading.name_hash);
    let plan = plan::plan(
        WeaponFacts {
            class: reading.class,
            capacity: reading.capacity,
            exempt: reading.exempt,
        },
        entry,
        reload.well_offset_m,
        reload.action.default_travel_m,
    )?
    .with_action_switch(config.weapons.reload.hand_worked_action);
    Some(WeaponTick {
        address: weapon.address,
        ammo_owned: false,
        key: RecordKey::new(item_of(weapon.address), weapon.address),
        plan,
        cylinder: None,
        from_table: entry.is_some(),
        reading,
        reserve: unsafe { reserve(base) },
    })
}
