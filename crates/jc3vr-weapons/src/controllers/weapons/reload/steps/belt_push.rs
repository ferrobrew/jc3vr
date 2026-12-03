//! The belt pushes: each hand's gun pushed down onto its belt pouch and reloaded there, the
//! pouches marked as ready for a push, and the gate the push and its offer share.

use glam::Vec3;
use jc3vr_body::controllers::haptics;
use jc3vr_input::{frame::Hand, haptics::cues::Event};

use crate::controllers::weapons::{
    config::WeaponSettings,
    reload::{
        State, Tick, WeaponTick, belt,
        belt::{BeltPush, PushInputs},
        chamber::Chamber,
        engine,
        extraction::DetachKind,
        finish::{BeltFinish, BeltGate, HandBelt},
        insert::Well,
        knock,
        steps::{refuse_sound, seat_sound},
        tuning::Reload,
        wells,
    },
};

impl State {
    /// The belt pushes of each hand's gun, and the pouches shown as ready for one.
    pub(crate) fn belt(&mut self, tick: &Tick, config: &WeaponSettings) {
        let reload = &Reload::of(&config.weapons.reload);
        let belt = &reload.belt;
        self.belt_rings = [None; 2];
        for hand in Hand::BOTH {
            let i = hand.index();
            let target = tick.gun(hand);
            let pushed = target.and_then(|(weapon, gun)| {
                let well = gun.well?;
                Some((belt_point(weapon, well, tick.world_scale), well.axis))
            });
            if self.extraction_hand() == Some(hand.other())
                || self.pending_ejects[i].is_some()
                || self.extraction_blocks_belt[i]
            {
                self.belts[i] = BeltPush::new();
                continue;
            }
            let eligible = self.belt_gate(tick, hand).allows(reload);
            let pouch = self.pouches[i];
            if eligible
                && let (Some((point, axis)), Some(centre)) = (pushed, pouch)
                && belt::approaching(point, axis, centre, belt.radius_m, belt.approach_m, belt)
            {
                self.belt_rings[i] = Some(centre);
            }
            let inputs = pushed.zip(pouch).map(|((point, axis), centre)| PushInputs {
                point,
                axis,
                pouch_centre: centre,
                pouch_radius: belt.radius_m,
                eligible,
            });
            if !self.belts[i].step(inputs, belt) {
                continue;
            }
            let Some((weapon, gun)) = target else {
                continue;
            };
            // A magazine still in drops as the fresh one goes in, and the game's reload returns
            // its rounds.
            if weapon.occupied() && weapon.plan.load.ejects() {
                if !self.queue_eject(weapon, gun, hand, DetachKind::Belt) {
                    // A refused drop must not leave the gun held as reloaded, which reads as a
                    // dead trigger until the gun leaves the pouch.
                    self.belts[i].refuse();
                    self.event(format!(
                        "the {hand:?} gun's belt push could not drop its magazine"
                    ));
                    haptics::play(hand, Event::PouchRefused);
                    // SAFETY: the game stage, on the game thread; the weapon was read this tick.
                    unsafe { refuse_sound(weapon.address, gun.index) };
                }
                continue;
            }
            if !self.load(weapon, gun) {
                self.event(format!("the {hand:?} gun's belt push loaded nothing"));
            } else {
                self.status.counts.belt_reloads += 1;
                self.event(format!("{hand:?} belt reload"));
                let record = self.records.get(weapon.key);
                record.chambers[gun.entry()] =
                    engine::feed_chamber(weapon.address, gun.entry()).unwrap_or(Chamber::Chambered);
                record.travels[gun.entry()].close();
                // SAFETY: game thread before the world update; the weapon was read this tick.
                unsafe { seat_sound(weapon.address, gun.index) };
                self.seated(weapon, gun, hand, Event::BeltSeat, reload);
            }
        }
    }

    pub(crate) fn belt_finish(&self, tick: &Tick) -> BeltFinish {
        BeltFinish {
            sequence: tick.sequence,
            dominant: tick.dominant,
            dual: tick.gun_hands() == [true; 2],
            hands: Hand::BOTH.map(|hand| HandBelt {
                weapon: tick.gun(hand).map(|(weapon, _)| weapon.address),
                gate: self.belt_gate(tick, hand),
                well: tick.gun(hand).is_some_and(|(_, gun)| gun.well.is_some()),
                pouch: self.pouches[hand.index()].is_some(),
            }),
        }
    }

    pub(super) fn belt_gate(&self, tick: &Tick, hand: Hand) -> BeltGate {
        BeltGate {
            holding: self.status.insert_hands.is_some_and(|(_, gun)| gun == hand),
            extracting: self.extraction_hand() == Some(hand.other())
                || self.pending_ejects[hand.index()].is_some(),
            blocked: self.extraction_blocks_belt[hand.index()],
            since_draw_s: self.since_draw_s,
            has_ammo: tick.gun(hand).is_some_and(|(weapon, _)| weapon.has_ammo()),
            can_belt: tick
                .gun(hand)
                .is_some_and(|(weapon, _)| self.can_belt(weapon)),
        }
    }

    /// Whether `weapon`'s gun can be reloaded from the belt now: anything short of a full, seated
    /// magazine.
    pub(super) fn can_belt(&self, weapon: &WeaponTick) -> bool {
        let reading = &weapon.reading;
        (reading.out || reading.has_space()) && weapon.cylinder.is_none_or(|c| c.shut)
    }
}

/// The point of `weapon`'s gun pushed onto the belt pouch, its well at `well`: the base of a
/// magazine still in, its visible length below the mouth from the wells table, or the mouth.
fn belt_point(weapon: &WeaponTick, well: Well, world_scale: f32) -> Vec3 {
    let below = if weapon.occupied() && world_scale.is_finite() && world_scale > 0.0 {
        knock::below_m(wells::lookup(weapon.reading.name_hash)) / world_scale
    } else {
        0.0
    };
    belt::push_point(well.mouth, well.axis, below)
}
