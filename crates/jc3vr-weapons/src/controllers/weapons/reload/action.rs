//! The action's work by hand, on the reload's input tick: each gun's part on its travel
//! ([`crate::controllers::weapons::reload::travel`]), the chamber a worked action loads, and the
//! parts published for drawing.

use glam::{Quat, Vec3};
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{grab::GrabVolume, haptics};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_input::{
    frame::{Hand, Pose},
    haptics::cues::Event,
};

use crate::controllers::weapons::{
    config::WeaponSettings,
    foregrip,
    foregrip::set_pump_slide,
    pouch_models,
    reload::{
        FinishInputs, GunTick, State, Tick, WeaponTick, chamber,
        chamber::{ActionKind, Chamber},
        engine,
        insert::{InsertStage, InsertionSource},
        plan::ReloadPlan,
        render, steps,
        steps::chambering,
        travel::{ActionTravel, TravelEvents, TravelInputs},
        tuning::Reload,
    },
    sounds::GunSound,
};

pub(super) trait ActionEngine {
    fn pump_hand(&self, weapon: GamePtr<WeaponBase>) -> Option<Hand>;
    fn ammo(&mut self, weapon: GamePtr<WeaponBase>) -> Option<(i32, bool)>;
    fn eject_round(&mut self, weapon: GamePtr<WeaponBase>) -> Option<(i32, bool)>;
    fn eject_gun(&mut self, weapon: GamePtr<WeaponBase>, _gun: usize) -> Option<(i32, bool)> {
        self.eject_round(weapon)
    }
    fn feed(&mut self, weapon: GamePtr<WeaponBase>, _gun: usize) -> Chamber {
        self.ammo(weapon)
            .map_or(Chamber::Empty, |(rounds, magazine_in)| {
                chamber::after_work(rounds, magazine_in)
            })
    }
    fn cycled(&mut self, weapon: GamePtr<WeaponBase>, kind: ActionKind, clip: bool);
    /// Whether the bolt rifle at `weapon` has fired since its bolt was last worked.
    fn bolt_fired(&self, weapon: GamePtr<WeaponBase>) -> bool;
    /// Play `sound` at gun `gun` of the weapon at `weapon`.
    fn sound(&mut self, weapon: GamePtr<WeaponBase>, gun: usize, sound: GunSound);
}

struct NativeAction;

impl ActionEngine for NativeAction {
    fn pump_hand(&self, weapon: GamePtr<WeaponBase>) -> Option<Hand> {
        foregrip::engaged_hold()
            .filter(|h| h.weapon == weapon)
            .map(|h| h.holder.other())
    }

    fn ammo(&mut self, weapon: GamePtr<WeaponBase>) -> Option<(i32, bool)> {
        // SAFETY: action work uses the current input tick's owned weapon.
        unsafe { engine::action_ammo(weapon) }
    }

    fn eject_round(&mut self, weapon: GamePtr<WeaponBase>) -> Option<(i32, bool)> {
        // SAFETY: action work uses the current input tick's owned weapon.
        unsafe { engine::eject_chamber_round(weapon, 0) }
    }

    fn eject_gun(&mut self, weapon: GamePtr<WeaponBase>, gun: usize) -> Option<(i32, bool)> {
        // SAFETY: action work uses the current input tick's owned weapon.
        unsafe { engine::eject_chamber_round(weapon, gun) }
    }

    fn feed(&mut self, weapon: GamePtr<WeaponBase>, gun: usize) -> Chamber {
        engine::feed_chamber(weapon, gun).unwrap_or_else(|| {
            self.ammo(weapon)
                .map_or(Chamber::Empty, |(rounds, magazine_in)| {
                    chamber::after_work(rounds, magazine_in)
                })
        })
    }

    fn cycled(&mut self, weapon: GamePtr<WeaponBase>, kind: ActionKind, clip: bool) {
        // SAFETY: action work uses the current input tick's owned weapon.
        unsafe { engine::cycled(weapon, kind, clip) };
    }

    fn bolt_fired(&self, weapon: GamePtr<WeaponBase>) -> bool {
        // SAFETY: action work uses the current input tick's owned weapon.
        unsafe { engine::bolt_fired(weapon) }
    }

    fn sound(&mut self, weapon: GamePtr<WeaponBase>, gun: usize, sound: GunSound) {
        // SAFETY: action work uses the current input tick's owned weapon.
        unsafe { steps::gun_sound(weapon, gun, sound) };
    }
}

impl State {
    /// The action's work by the free hand.
    pub(super) fn work(
        &mut self,
        game: &GameTick<'_>,
        tick: &Tick,
        inputs: &FinishInputs,
        config: &WeaponSettings,
    ) {
        let reload = &Reload::of(&config.weapons.reload);
        self.work_travel(tick, inputs, reload, &mut NativeAction);
        self.publish_render(game, tick, reload);
    }

    /// The physical action's work: each gun's part on its travel, with its own weapon's plan, the
    /// worked gun's taken by the free hand, or by the hand on the foregrip for a pump.
    pub(super) fn work_travel(
        &mut self,
        tick: &Tick,
        inputs: &FinishInputs,
        reload: &Reload,
        engine: &mut impl ActionEngine,
    ) {
        let action = &reload.action;
        let worker = self.free.filter(|h| {
            self.status
                .insert_hands
                .is_none_or(|(holding, _)| holding != *h)
                && self.extraction_hand() != Some(*h)
        });
        let guns = Hand::BOTH.map(|hand| {
            tick.gun(hand)
                .filter(|(w, _)| workable(&w.plan))
                .map(|(w, g)| (*w, *g, *self.records.get(w.key)))
        });
        let with_gun = || Hand::BOTH.into_iter().filter(|h| guns[h.index()].is_some());
        let worked = with_gun()
            .find(|h| {
                guns[h.index()]
                    .is_some_and(|(_, g, record)| record.travels[g.entry()].grip.is_some())
            })
            .or_else(|| {
                with_gun().find(|h| {
                    guns[h.index()].is_some_and(|(_, g, record)| {
                        let e = g.entry();
                        record.chambers[e] == Chamber::Empty
                            || !record.travels[e].in_battery(action)
                    })
                })
            })
            .or_else(|| with_gun().next());
        let mut pump_slide = None;
        for gun_hand in Hand::BOTH {
            let Some((weapon, gun, record)) = guns[gun_hand.index()] else {
                continue;
            };
            let e = gun.entry();
            let kind = weapon.plan.action;
            let travel_m = weapon.plan.travel_m / tick.world_scale;
            let foregrip_hand = engine.pump_hand(weapon.native);
            let Some((rounds, magazine_in)) = engine.ammo(weapon.native) else {
                self.records.get(weapon.key).travels[e].release();
                continue;
            };
            let worker = worker.filter(|_| {
                worked == Some(gun_hand)
                    && self.pending_ejects[gun_hand.index()].is_none()
                    && !self.extraction_blocks_belt[gun_hand.index()]
            });
            let hand = worker.and_then(|w| Some(tick.hands[w.index()]?.grip.position));
            let mut travel = record.travels[e];
            let Some(geometry) = travel_geometry(&weapon.plan, &gun) else {
                travel.release();
                self.records.get(weapon.key).travels[e] = travel;
                continue;
            };
            let travel_inputs = TravelInputs {
                kind,
                handle: geometry.handle,
                rearward: geometry.rearward,
                side: geometry.side,
                up: geometry.up,
                travel_m,
                hand,
                grip_pressed: worker
                    .is_some_and(|w| inputs.grabs[w.index()] == Some(GrabVolume::WeaponAction)),
                grip_held: worker.is_some_and(|w| inputs.grips[w.index()].held()),
                on_foregrip: worker.is_some_and(|w| foregrip_hand == Some(w)),
                needed: record.chambers[e] == Chamber::Empty,
                magazine_in,
                feeds: magazine_in && rounds > 0,
                dt: inputs.dt,
            };
            let events = travel.step(&travel_inputs, action);
            self.records.get(weapon.key).travels[e] = travel;
            self.on_travel(
                &weapon,
                &gun,
                gun_hand,
                worker.filter(|_| travel.grip.is_some() || events.let_go),
                events,
                engine,
            );
            if kind == ActionKind::Pump && travel.position > 0.0 && pump_slide.is_none() {
                pump_slide = Some((weapon.native, travel.position * travel_m));
            }
        }
        set_pump_slide(pump_slide);
    }

    /// Act on what a gun's action did this tick: the haptic stops, the slide's catch, and the
    /// chamber loaded by a cycle. `worker` is the hand on the handle, when one is.
    fn on_travel(
        &mut self,
        weapon: &WeaponTick,
        gun: &GunTick,
        gun_hand: Hand,
        worker: Option<Hand>,
        events: TravelEvents,
        engine: &mut impl ActionEngine,
    ) {
        let kind = weapon.plan.action;
        let felt = worker.unwrap_or(gun_hand);
        if events.grabbed {
            self.event(format!("{} taken", kind.label()));
            tracing::debug!(
                target: "controllers",
                action = kind.label(),
                hand = gun_hand.label(),
                "reload: took the action's handle"
            );
        }
        if events.unlocked {
            self.event("the slide came off its catch".to_owned());
            tracing::info!(
                target: "controllers",
                hand = gun_hand.label(),
                "reload: took the slide off its catch"
            );
        }
        if events.lifted {
            haptics::play(felt, Event::ActionDetent);
        }
        if events.rear {
            let record = self.records.get(weapon.key);
            if record.chambers[gun.entry()] == Chamber::Chambered
                && engine.eject_gun(weapon.native, gun.entry()).is_none()
            {
                record.travels[gun.entry()].pulled = false;
                return;
            }
            record.chambers[gun.entry()] = Chamber::Empty;
            haptics::play(felt, Event::Rack);
            self.event(format!("{} at the rear", kind.label()));
            // The game's clips voice the pump and the bolt going back, and its bolt act throws a
            // fired rifle's casing; with the hand moving the part, neither runs.
            engine.sound(weapon.native, gun.index, GunSound::ActionBack);
            if kind == ActionKind::Bolt && engine.bolt_fired(weapon.native) {
                engine.sound(weapon.native, gun.index, GunSound::BoltOpened);
            }
        }
        if events.locked_back {
            self.status.counts.lock_backs += 1;
            haptics::play(gun_hand, Event::ActionDetent);
            self.event("the slide caught on the empty magazine".to_owned());
            tracing::info!(
                target: "controllers",
                hand = gun_hand.label(),
                "reload: the slide caught at the rear on an empty magazine"
            );
        }
        if events.home {
            haptics::play(felt, Event::ActionDetent);
            engine.sound(weapon.native, gun.index, GunSound::ActionHome);
        }
        if events.let_go {
            self.event(format!("{} let go", kind.label()));
        }
        if events.cycled {
            let chamber = engine.feed(weapon.native, gun.entry());
            self.records.get(weapon.key).chambers[gun.entry()] = chamber;
            self.event(format!("{} worked", kind.label()));
            // The hand moved the part already, so the gun's own clip is not played over it.
            engine.cycled(weapon.native, kind, false);
            if chamber == Chamber::Chambered {
                haptics::play(gun_hand, Event::Chambered);
            }
            tracing::info!(
                target: "controllers",
                action = kind.label(),
                hand = gun_hand.label(),
                chambered = chamber == Chamber::Chambered,
                "reload: the action cycled"
            );
        }
    }

    /// Let go of every remembered weapon's actions, leaving the parts where they are.
    pub(super) fn release_actions(&mut self) {
        for record in self.records.iter_mut() {
            record.travels.iter_mut().for_each(ActionTravel::release);
        }
    }

    /// Publish each hand's action part with its own weapon, and the held magazine part with the
    /// weapon its round is for, for the render thread.
    fn publish_render(&mut self, game: &GameTick<'_>, tick: &Tick, reload: &Reload) {
        let records = Hand::BOTH.map(|hand| {
            tick.gun(hand)
                .map(|(weapon, gun)| (*self.records.get(weapon.key), gun.entry()))
        });
        let actions = Hand::BOTH.map(|hand| {
            let i = hand.index();
            let (weapon, gun) = tick.gun(hand)?;
            let (record, e) = records[i]?;
            if !chambering(&weapon.plan) {
                return None;
            }
            let kind = weapon.plan.action;
            let (share, lift) = (record.travels[e].position, record.travels[e].lift);
            Some(render::ActionPart {
                weapon: weapon.native,
                gun: gun.index as u32,
                // SAFETY: game thread before the world update; the weapon was read this tick.
                native_gun: unsafe { engine::gun_of(weapon.native, gun.index) },
                kind,
                share,
                lift,
                travel_m: weapon.plan.travel_m,
                lift_rad: side_sign(&weapon.plan) * reload.action.bolt_lift_deg.to_radians(),
                magazine_empty: weapon.reading.magazine <= 0,
            })
        });
        // A pouch round in the hand is drawn with the gun's spare magazine model, or for a shell
        // or a cylinder, the stand-in round model, where the gun has one; a magazine from the world
        // is its own object in the hand.
        let request = self
            .status
            .insert_hands
            .filter(|_| self.insertion_source == InsertionSource::Pouch)
            .and_then(|(_, gun_hand)| tick.gun(gun_hand))
            .and_then(|(weapon, _)| {
                Some(pouch_models::HandRequest {
                    weapon: weapon.native,
                    model: weapon.plan.hand_round()?.model,
                })
            });
        // SAFETY: game thread before the world update; the weapon was read this tick.
        let modelled = unsafe { pouch_models::hand_tick(game, request) };
        let held = self.status.insert_hands.and_then(|(hand, gun_hand)| {
            let (weapon, gun) = tick.gun(gun_hand)?;
            let (drawn, part_top, part_axis, in_gun) = if modelled {
                let round = weapon.plan.hand_round()?;
                (
                    render::HeldDraw::Instance,
                    round.top,
                    round.axis,
                    round.in_gun,
                )
            } else if weapon.occupied() {
                // The gun's round part is the magazine still in it until that one is knocked
                // out, ejected, or pulled, so the hand shows no part meanwhile.
                return None;
            } else {
                (
                    render::HeldDraw::Part,
                    weapon.plan.part_axis * weapon.plan.part_top_m?,
                    weapon.plan.part_axis,
                    Quat::IDENTITY,
                )
            };
            let captured = match self.status.insertion.stage {
                InsertStage::Captured { .. } => gun.well.and_then(|well| {
                    let top = self.status.insertion.captured_top(well)?;
                    let inverse = gun.wrist.orientation.inverse();
                    // The round keeps its turn in the gun as it slides along the well, as it
                    // lies seated; without a measured gun frame, it lines up with the well.
                    let orientation = gun.frame.map_or_else(
                        || Quat::from_rotation_arc(part_axis, inverse * well.axis),
                        |frame| (inverse * frame.pose.orientation * in_gun).normalize(),
                    );
                    Some((
                        gun_hand,
                        Pose {
                            position: inverse * (top - gun.wrist.position) * tick.world_scale,
                            orientation,
                        },
                    ))
                }),
                _ => None,
            };
            Some(render::HeldPart {
                weapon: weapon.native,
                hand,
                top_world_m: reload.held_top_m * tick.world_scale,
                palm_gap_world_m: reload.for_plan(&weapon.plan).held_palm_gap_m * tick.world_scale,
                part_top,
                part_axis,
                drawn,
                captured,
            })
        });
        let cylinders = Hand::BOTH.map(|hand| self.cylinder_part(tick, hand));
        render::publish(render::Published {
            weapons: tick.weapons.map(|w| w.map(|w| w.native)),
            actions,
            held,
            pulled: self.pulled_part(tick, reload),
            cylinders,
        });
    }
}

/// Whether the plan's slide catches at the rear on an empty magazine.
pub(super) fn locks_back(plan: &ReloadPlan) -> bool {
    plan.action == ActionKind::Slide
}

/// Whether the plan's action is the mod's to work.
fn workable(plan: &ReloadPlan) -> bool {
    chambering(plan) && plan.action != ActionKind::None
}

/// Where a gun's action lies in the cockpit frame.
struct TravelGeometry {
    /// The handle at rest: the table's handle, or for a pump without one, the gun's origin.
    handle: Vec3,
    rearward: Vec3,
    /// From a bolt's axis toward its handle, across the gun.
    side: Vec3,
    up: Vec3,
}

/// The action geometry of `gun`, whose weapon's plan is `plan`, or `None` while the gun's frame or
/// handle is unknown.
fn travel_geometry(plan: &ReloadPlan, gun: &GunTick) -> Option<TravelGeometry> {
    let frame = gun.frame?;
    let (handle, rearward) = match (plan.action, gun.handle) {
        (_, Some(handle)) => handle,
        (ActionKind::Pump, None) => (frame.pose.position, frame.rearward()),
        _ => return None,
    };
    Some(TravelGeometry {
        handle,
        rearward: rearward.try_normalize()?,
        side: frame.direction(Vec3::X * side_sign(plan)).try_normalize()?,
        up: frame.direction(Vec3::Y).try_normalize()?,
    })
}

/// Which side of the gun the action's handle is on: `1` for the right (the model's +X), `-1`
/// for the left.
fn side_sign(plan: &ReloadPlan) -> f32 {
    match plan.handle {
        Some(handle) if handle.x < 0.0 => -1.0,
        _ => 1.0,
    }
}
