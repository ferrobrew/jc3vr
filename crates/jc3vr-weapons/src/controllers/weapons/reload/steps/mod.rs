//! The reload's input tick over the hands' guns, each with its own weapon: the tick's read
//! ([`read`]), and the step that runs the tick's stages in order. The shots folded in, the ejects,
//! the two-handed load, and the fire hold are here, and the belt pushes in [`belt_push`]; the
//! knocks, the extraction, the deferred drops, the cylinders, and the action's work are their
//! sibling modules'.

mod belt_push;
mod read;

use glam::Vec3;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    grab::{GrabVolume, resolve::nearest_within},
    haptics, mode,
    mode::Mode,
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_input::{
    frame::{Hand, Pose},
    haptics::cues::Event,
};

use crate::controllers::weapons::{
    config::WeaponSettings,
    foregrip::set_pump_slide,
    pouch_models,
    reload::{
        FinishInputs, GunTick, State, Tick, WeaponReadout, WeaponTick,
        action::locks_back,
        ammo,
        belt::BeltPush,
        chamber,
        chamber::{ActionKind, Chamber},
        eject, engine,
        extraction::DetachKind,
        fire_hold::{FireFacts, FireHold, fire_hold},
        frames, gate, guide, insert,
        insert::{InsertEvent, InsertInputs, InsertStage, InsertionSource},
        loose,
        plan::{LoadKind, ReloadPlan},
        retained,
        retained::SeatOutcome,
        travel::ActionTravel,
        tuning::{LooseTuning, Reload},
    },
    sounds::GunSound,
};

trait MagazineInsertion {
    fn held(&self) -> bool;
    fn take(&mut self, hand: Hand, sighting: loose::Sighting) -> bool;
    fn carry(
        &mut self,
        top: Vec3,
        axis: Vec3,
        dt: f32,
        config: &LooseTuning,
    ) -> loose::Operation<()>;
    fn seat(&mut self, weapon: GamePtr<WeaponBase>) -> SeatOutcome;
    fn release(&mut self);
    /// Play the magazine-in sound on gun `gun` of the weapon at `weapon`, where a round seated.
    fn seat_sound(&mut self, weapon: GamePtr<WeaponBase>, gun: usize);
    /// Play the refusal sound on gun `gun` of the weapon at `weapon`, whose well turned the round
    /// away.
    fn refuse_sound(&mut self, weapon: GamePtr<WeaponBase>, gun: usize);
}

struct NativeMagazine;

impl MagazineInsertion for NativeMagazine {
    fn held(&self) -> bool {
        loose::held().is_some()
    }
    fn take(&mut self, hand: Hand, sighting: loose::Sighting) -> bool {
        loose::take(hand, sighting)
    }
    fn carry(
        &mut self,
        top: Vec3,
        axis: Vec3,
        dt: f32,
        config: &LooseTuning,
    ) -> loose::Operation<()> {
        unsafe { loose::carry(top, axis, dt, config) }
    }
    fn seat(&mut self, address: GamePtr<WeaponBase>) -> SeatOutcome {
        let Some(magazine) = loose::held() else {
            return SeatOutcome::Gone;
        };
        let weapon = unsafe { &*address.as_ptr() };
        let capacity =
            unsafe { crate::controllers::weapons::dual_wield::single::magazine_size(weapon) };
        retained::seat(
            magazine.rounds,
            capacity,
            || unsafe { loose::seat() },
            |rounds| unsafe { engine::load_rounds(address, rounds) },
        )
    }
    fn release(&mut self) {
        loose::let_go();
    }
    fn seat_sound(&mut self, weapon: GamePtr<WeaponBase>, gun: usize) {
        // SAFETY: the insertion's seat runs on the game thread before the world update, with the
        // weapon read this tick.
        unsafe { seat_sound(weapon, gun) };
    }
    fn refuse_sound(&mut self, weapon: GamePtr<WeaponBase>, gun: usize) {
        // SAFETY: as `seat_sound`.
        unsafe { refuse_sound(weapon, gun) };
    }
}

impl State {
    /// The tick's steps; returns why each hand's gun may not fire, by [`Hand::index`].
    pub(super) fn step(
        &mut self,
        game: &GameTick<'_>,
        tick: &Tick,
        inputs: &FinishInputs,
        config: &WeaponSettings,
    ) -> [Option<FireHold>; 2] {
        let reload = &Reload::of(&config.weapons.reload);
        let dt = if inputs.dt.is_finite() {
            inputs.dt.max(0.0)
        } else {
            0.0
        };
        let drawn = Hand::BOTH.map(|hand| tick.gun(hand).map(|(weapon, _)| weapon.native));
        if self.drawn != Some(drawn) {
            self.drawn = Some(drawn);
            self.since_draw_s = 0.0;
            loose::let_go();
            self.cancel_extraction();
            self.cancel_ejects();
            self.status.insertion.reset();
            self.status.insert_hands = None;
            self.release_actions();
        } else {
            self.since_draw_s += dt;
        }
        for weapon in tick.weapons.iter().flatten() {
            self.records.touch(weapon.key);
        }
        self.fold_shots(tick);
        self.sync(tick);
        self.cylinders(tick, dt);

        self.extraction_blocks_belt = [false; 2];
        self.finish_ejects(tick, config);
        self.push_knocked(tick);
        self.ejects(tick, inputs, config);
        self.insert(tick, inputs, config);
        self.knock(tick, inputs, config);
        self.extract(tick, inputs, reload);
        self.belt(tick, config);
        self.work(game, tick, inputs, config);
        self.sync_owned(tick);

        self.insertion_guide(tick, reload);
        self.last_grips = tick.hands.map(|h| h.map(|h| h.grip.position));
        let readouts = Hand::BOTH.map(|hand| self.readout(tick, hand));
        for hand in Hand::BOTH {
            log_magazine_change(
                hand,
                self.status.weapons[hand.index()],
                readouts[hand.index()],
            );
        }
        self.status.weapons = readouts;
        self.status.belt = self.belts.map(|b| b.stage);
        Hand::BOTH.map(|hand| self.fire_hold(tick, hand, reload))
    }

    /// `hand`'s gun and its weapon, for the readout.
    fn readout(&mut self, tick: &Tick, hand: Hand) -> Option<WeaponReadout> {
        let (weapon, gun) = tick.gun(hand)?;
        let record = *self.records.get(weapon.key);
        let e = gun.entry();
        Some(WeaponReadout {
            native: weapon.native,
            name_hash: weapon.reading.name_hash,
            plan: weapon.plan,
            from_table: weapon.from_table,
            magazine: weapon.reading.magazine,
            capacity: weapon.reading.capacity,
            reserve: weapon.reserve,
            unlimited: weapon.reading.unlimited,
            out: weapon.reading.out,
            occupied: weapon.occupied(),
            chamber: record.chambers[e],
            action: chambering(&weapon.plan).then_some(record.travels[e]),
        })
    }

    /// Why `hand`'s gun may not fire ([`fire_hold`]), or `None` when it may.
    fn fire_hold(&mut self, tick: &Tick, hand: Hand, reload: &Reload) -> Option<FireHold> {
        let (weapon, gun) = tick.gun(hand)?;
        let record = *self.records.get(weapon.key);
        let e = gun.entry();
        fire_hold(&FireFacts {
            belt: self.belts[hand.index()].holds_fire(),
            ejecting: self.pending_ejects[hand.index()].is_some(),
            extracting: self.extraction_hand() == Some(hand.other()),
            inserting: self
                .status
                .insert_hands
                .is_some_and(|(_, target)| target == hand)
                && matches!(self.status.insertion.stage, InsertStage::Captured { .. }),
            chambering: chambering(&weapon.plan),
            chamber_empty: record.chambers[e] == Chamber::Empty,
            out_of_battery: !record.travels[e].in_battery(&reload.action),
            magazine_out: weapon.reading.out,
            bursting: gun.bursting,
            magazine_empty: weapon.reading.magazine <= 0,
            cylinder_open: weapon.cylinder.is_some_and(|c| !c.shut),
        })
    }

    /// Apply queued shot effects, deriving readiness only for weapons without an active partition.
    fn fold_shots(&mut self, tick: &Tick) {
        self.apply_shots(tick, gate::take_shots());
    }

    fn apply_shots(&mut self, tick: &Tick, shots: Vec<gate::Shot>) {
        let mut locked = false;
        for shot in shots {
            let Some(weapon) = tick.weapon(shot.weapon) else {
                continue;
            };
            let entry = tick
                .gun(shot.hand)
                .filter(|(w, _)| w.native == shot.weapon)
                .map(|(_, gun)| gun.entry());
            let record = self.records.get(weapon.key);
            if chambering(&weapon.plan)
                && let Some(entry) = entry
            {
                let left = shot.magazine;
                if !weapon.ammo_owned {
                    record.chambers[entry] = chamber::after_shot(left, weapon.plan.action);
                }
                if locks_back(&weapon.plan) && left <= 0 {
                    record.travels[entry].lock_back();
                    locked = true;
                }
            }
        }
        if locked {
            self.status.counts.lock_backs += 1;
            self.event("the last shot locked the slide back".to_owned());
            tracing::info!(target: "controllers", "reload: the last shot locked the slide back");
        }
    }

    /// Bring each weapon's record in line with the game: empty the chambers of a weapon first seen
    /// with an empty magazine.
    fn sync(&mut self, tick: &Tick) {
        for weapon in tick.weapons.iter().flatten() {
            let magazine = weapon.reading.magazine;
            let record = self.records.get(weapon.key);
            let previous = record.last_magazine.replace(magazine);
            if previous.is_none() && magazine <= 0 {
                if !weapon.ammo_owned {
                    record.chambers = [Chamber::Empty; 2];
                }
                if locks_back(&weapon.plan) {
                    record.travels.iter_mut().for_each(ActionTravel::lock_back);
                }
            }
        }
        self.sync_owned(tick);
    }

    fn sync_owned(&mut self, tick: &Tick) {
        for weapon in tick.weapons.iter().flatten() {
            if weapon.ammo_owned
                && let Some(ammo) = ammo::active_snapshot(weapon.native)
            {
                self.records.get(weapon.key).chambers = ammo.chambers;
            }
        }
    }

    /// The eject triggers.
    fn ejects(&mut self, tick: &Tick, inputs: &FinishInputs, config: &WeaponSettings) {
        let reload = &Reload::of(&config.weapons.reload);
        let tapped = self.tap.step(inputs.reload_button, inputs.dt, reload.tap_s);
        let mut targets = [false; 2];
        if tapped {
            let rounds = Hand::BOTH.map(|hand| self.ejectable_rounds(tick, hand));
            if let Some(hand) = eject::tap_target(rounds, tick.dominant) {
                targets[hand.index()] = true;
            } else {
                self.event("the reload button found no magazine to eject".to_owned());
            }
        }
        // In a vehicle seat the hands are on the controls and the reload button is not bound, so
        // a double tap of the gun's fire press drops a dry gun's magazine. A loaded gun's double
        // tap is two shots, which no detector can tell from a release in time.
        let seated = matches!(mode::current().mode, Mode::Vehicle(_));
        for hand in Hand::BOTH {
            let i = hand.index();
            let double = self.fire_taps[i].step(
                inputs.fire_presses[i],
                inputs.dt,
                reload.tap_s,
                reload.double_tap_gap_s,
            );
            if seated && double && self.ejectable_rounds(tick, hand) == Some(0) {
                self.event(format!(
                    "the {hand:?} gun's double tap drops its dry magazine"
                ));
                targets[i] = true;
            }
        }
        for hand in Hand::BOTH.into_iter().filter(|h| targets[h.index()]) {
            if let Some((weapon, gun)) = tick.gun(hand)
                && weapon.plan.load.ejects()
            {
                self.eject(weapon, gun, hand);
            }
        }
    }

    /// The rounds in the magazine of `hand`'s gun, while it holds one that a tap can eject: one that
    /// ejects, with its magazine in and no eject of it already queued.
    fn ejectable_rounds(&self, tick: &Tick, hand: Hand) -> Option<i32> {
        let (weapon, gun) = tick.gun(hand)?;
        (weapon.plan.load.ejects()
            && !weapon.reading.out
            && gun.magazine.is_some()
            && self.pending_ejects[hand.index()].is_none())
        .then(|| weapon.reading.magazine_rounds())
    }

    /// Eject the magazine of `gun` of `weapon`, in `hand`, when it is in.
    fn eject(&mut self, weapon: &WeaponTick, gun: &GunTick, hand: Hand) {
        if !self.queue_eject(weapon, gun, hand, DetachKind::Eject) {
            self.event(format!(
                "the {hand:?} gun's magazine release could not drop it"
            ));
            haptics::play(hand, Event::PouchRefused);
            // SAFETY: the game stage, on the game thread; the weapon was read this tick.
            unsafe { refuse_sound(weapon.native, gun.index) };
        }
    }

    /// The two-handed load: take from the pouch, carry to the well of the gun in the other hand,
    /// seat.
    fn insert(&mut self, tick: &Tick, inputs: &FinishInputs, config: &WeaponSettings) {
        self.insert_with(tick, inputs, config, &mut NativeMagazine);
    }

    fn insert_with(
        &mut self,
        tick: &Tick,
        inputs: &FinishInputs,
        config: &WeaponSettings,
        adapter: &mut impl MagazineInsertion,
    ) {
        let reload = &Reload::of(&config.weapons.reload);
        if let Some(hand) = self.ready_cue.step(inputs.dt) {
            haptics::play(hand, Event::ReadyToFire);
        }
        let gun_hands = tick.gun_hands();
        let loading = |taker: Hand| insert::loading_hand(gun_hands, Some(taker), tick.dominant);
        let taker = Hand::BOTH
            .into_iter()
            .find(|h| inputs.grabs[h.index()] == Some(GrabVolume::MagazinePouch));
        let from_world = Hand::BOTH
            .into_iter()
            .find(|h| inputs.grabs[h.index()] == Some(GrabVolume::WorldMagazine))
            .filter(|_| !self.status.insertion.holding())
            .and_then(|hand| {
                let gun_hand = loading(hand)?;
                let grip = tick.hands[hand.index()]?.grip.position;
                nearest_within(&self.loose_seen, |s| s.cockpit, grip, reload.loose.radius_m)
                    .map(|s| (hand, gun_hand, s))
            });
        let mut taken = false;
        if let Some((hand, gun_hand, sighting)) = from_world {
            if !adapter.take(hand, sighting) {
                return;
            }
            self.status.insert_hands = Some((hand, gun_hand));
            self.insertion_source = InsertionSource::RetainedMagazine;
            taken = true;
            self.event(format!(
                "{hand:?} took a magazine of {} from the world",
                sighting.magazine.rounds
            ));
            haptics::play(hand, Event::PouchTake);
        } else if let Some(hand) = taker.filter(|_| !self.status.insertion.holding())
            && let Some(gun_hand) = loading(hand)
        {
            if tick
                .gun(gun_hand)
                .is_some_and(|(weapon, _)| self.can_take_from_pouch(weapon))
            {
                self.status.insert_hands = Some((hand, gun_hand));
                self.insertion_source = InsertionSource::Pouch;
                taken = true;
                if let Some((weapon, _)) = tick.gun(gun_hand) {
                    self.event(format!(
                        "{hand:?} took a {} from the pouch for the {gun_hand:?} gun ({} in the gun, {} in reserve)",
                        weapon.plan.load.label(),
                        weapon.reading.magazine,
                        weapon.reserve
                    ));
                }
                haptics::play(hand, Event::PouchTake);
            } else {
                self.status.counts.empty_pouch += 1;
                self.event(format!("{hand:?} found the pouch empty"));
                haptics::play(hand, Event::PouchEmpty);
            }
        }
        let Some((hand, gun_hand)) = self.status.insert_hands else {
            return;
        };
        let target = tick.gun(gun_hand);
        let can_take = target.is_some_and(|(weapon, _)| self.can_take(weapon));
        let grip = self.grip_motion(tick, hand, inputs.dt);
        let well = target.and_then(|(_, gun)| gun.well).filter(|_| can_take);
        let occupied = target.is_some_and(|(weapon, _)| weapon.occupied());
        let prior = self.status.insertion;
        let before_hands = self.status.insert_hands;
        let capture = target.map_or(*reload, |(weapon, _)| reload.for_plan(&weapon.plan));
        let held = grip.and_then(|(pose, velocity)| {
            insert::held_round(
                frames::held_line(pose, hand, capture.held_palm_gap_m),
                frames::pointing(pose),
                reload.held_top_m,
                velocity,
            )
        });
        self.status.round_top = held.map(|held| held.top);
        let event = self.status.insertion.step_with_source(
            InsertInputs {
                taken,
                grip_held: inputs.grips[hand.index()].held(),
                held,
                well,
                occupied,
                dt: inputs.dt,
            },
            self.insertion_source,
            &capture,
        );
        // Taking commits ownership, so deferred work must retain its Holding state and count.
        let before = if event == Some(InsertEvent::Taken) {
            self.status.insertion
        } else {
            prior
        };
        if self.status.insertion.stage == InsertStage::Idle {
            self.status.insert_hands = None;
        }
        let world_magazine = adapter.held();
        if world_magazine && event == Some(InsertEvent::Dropped) {
            adapter.release();
            self.event("round dropped".to_owned());
            return;
        }
        if world_magazine
            && let Some((pose, velocity)) = grip
            && let Some(round) = insert::held_round(
                frames::held_line(pose, hand, capture.held_palm_gap_m),
                frames::pointing(pose),
                reload.held_top_m,
                velocity,
            )
            && let Some(world) = self.frames
        {
            let round = self.status.insertion.carried(round, well);
            let top = world.cockpit.point_to_world(round.top);
            let axis = world.cockpit.direction_to_world(round.axis);
            match adapter.carry(top, axis, inputs.game_dt, &reload.loose) {
                loose::Operation::Ready(()) => {}
                loose::Operation::Deferred => {
                    if inputs.grips[hand.index()].held() {
                        self.status.insertion = before;
                        self.status.insert_hands = before_hands;
                    } else {
                        adapter.release();
                        self.status.insertion.reset();
                        self.status.insert_hands = None;
                    }
                    return;
                }
                loose::Operation::Gone => {
                    adapter.release();
                    self.status.insertion.reset();
                    self.status.insert_hands = None;
                    return;
                }
            }
        }
        // A magazine part rides the hand while it is held, and hides again when it is dropped
        // with the gun's magazine still out. A magazine from the world is its own object in the
        // hand, so the part stays hidden until it seats, and so does the part of a gun whose spare
        // magazine model draws the magazine in the hand.
        if let Some((weapon, _)) = target
            && weapon.plan.part_top_m.is_some()
            && !world_magazine
            // SAFETY: game thread before the world update; the weapon was read this tick.
            && !(weapon.plan.spare_top_m.is_some()
                && unsafe { pouch_models::hand_draws(weapon.native) })
        {
            match event {
                // SAFETY (both): game thread before the world update; the weapon was read this
                // tick.
                Some(InsertEvent::Taken) => unsafe {
                    engine::show_magazine_part(weapon.native, true)
                },
                Some(InsertEvent::Dropped) => unsafe {
                    engine::show_magazine_part(weapon.native, weapon.part_shown())
                },
                _ => {}
            }
        }
        match event {
            Some(InsertEvent::Captured) => {
                self.event(format!("the {gun_hand:?} gun's well caught the round"));
                haptics::play_hands(Hand::BOTH, Event::WellCatch);
            }
            Some(InsertEvent::Seated) => {
                let loaded = match target {
                    // SAFETY (both): game thread before the world update; the weapon was read
                    // this tick.
                    Some((weapon, gun)) if world_magazine => match adapter.seat(weapon.native) {
                        SeatOutcome::Loaded => {
                            if weapon.plan.action == ActionKind::None {
                                self.records.get(weapon.key).chambers[gun.entry()] =
                                    Chamber::Chambered;
                            }
                            true
                        }
                        SeatOutcome::Rejected { rounds, capacity } => {
                            tracing::info!(target: "controllers", rounds, capacity, "reload: retained magazine does not fit the weapon");
                            if inputs.grips[hand.index()].held() {
                                self.status.insertion = before;
                                self.status.insert_hands = before_hands;
                            } else {
                                adapter.release();
                                self.status.insertion = before;
                                self.status.insertion.reset();
                                self.status.insert_hands = None;
                            }
                            return;
                        }
                        SeatOutcome::Deferred => {
                            if inputs.grips[hand.index()].held() {
                                self.status.insertion = before;
                                self.status.insert_hands = before_hands;
                            } else {
                                adapter.release();
                                self.status.insertion.reset();
                                self.status.insert_hands = None;
                            }
                            return;
                        }
                        SeatOutcome::Gone => {
                            adapter.release();
                            self.status.insertion.reset();
                            self.status.insert_hands = None;
                            return;
                        }
                    },
                    Some((weapon, gun)) => self.load(weapon, gun),
                    // The gun left the hand, so a magazine from the world goes back to it.
                    None => {
                        adapter.release();
                        false
                    }
                };
                if loaded {
                    self.status.counts.seats += 1;
                    self.event(format!("{gun_hand:?} seated"));
                    if let Some((weapon, gun)) = target {
                        adapter.seat_sound(weapon.native, gun.index);
                        self.seated(weapon, gun, gun_hand, Event::MagazineSeat, reload);
                    }
                } else if !world_magazine && let Some((weapon, _)) = target {
                    self.event(format!(
                        "the {gun_hand:?} gun's round went home but loaded nothing ({} in the gun, out {})",
                        weapon.reading.magazine, weapon.reading.out
                    ));
                    // SAFETY: the weapon is this tick's verified target; failed seating transfers no round.
                    unsafe { engine::show_magazine_part(weapon.native, weapon.part_shown()) };
                }
            }
            Some(InsertEvent::Pushed { speed_mps })
                if self.push_knock(tick, gun_hand, speed_mps) => {}
            Some(InsertEvent::Refused | InsertEvent::Pushed { .. }) => {
                self.event(format!(
                    "the {gun_hand:?} gun's well refused the round: it still holds one ({} m from the mouth)",
                    self.status.insertion.distance_m.map_or(f32::NAN, |d| (d * 1000.0).round() / 1000.0)
                ));
                haptics::play(hand, Event::PouchRefused);
                if let Some((weapon, gun)) = target {
                    adapter.refuse_sound(weapon.native, gun.index);
                }
            }
            Some(InsertEvent::Dropped) => {
                adapter.release();
                self.event("round dropped".to_owned());
            }
            _ => {}
        }
    }

    /// Whether `weapon`'s gun in `gun_hand` can take a round from the hand now: a magazine at any
    /// time, held until the one still in leaves ([`State::knock`]), and a shell, a rocket, a
    /// revolver's cylinder of rounds, or a one-round launcher's round while it has space or its
    /// round is out.
    pub(super) fn can_take(&self, weapon: &WeaponTick) -> bool {
        match weapon.plan.load {
            LoadKind::Magazine if !weapon.plan.spent_round_replaced => true,
            _ => weapon.reading.out || weapon.reading.has_space(),
        }
    }

    pub(super) fn can_take_from_pouch(&self, weapon: &WeaponTick) -> bool {
        weapon.has_ammo()
            && self.can_take(weapon)
            && (!weapon.reading.unlimited || weapon.reading.out || weapon.reading.has_space())
    }

    /// A round seated in `gun` of `weapon`, in `gun_hand`: the seat's thud (`cue`) on the gun hand,
    /// and the ready cue to follow once the gun can fire.
    pub(super) fn seated(
        &mut self,
        weapon: &WeaponTick,
        gun: &GunTick,
        gun_hand: Hand,
        cue: Event,
        reload: &Reload,
    ) {
        haptics::play(gun_hand, cue);
        self.cylinder_loaded(gun_hand);
        if ready_after_seat(
            &weapon.plan,
            self.records.get(weapon.key).chambers[gun.entry()],
        ) {
            self.ready_cue
                .arm(gun_hand, reload.ready_cue_delay_s, reload.ready_cue_pulses);
        }
    }

    /// Load `gun` of `weapon`: a whole magazine or one shell. Returns whether anything loaded.
    pub(super) fn load(&mut self, weapon: &WeaponTick, gun: &GunTick) -> bool {
        let record = self.records.get(weapon.key);
        // SAFETY (each engine call): game thread before the world update; the weapon was read
        // this tick.
        let loaded = match weapon.plan.load {
            LoadKind::Shell => unsafe { engine::load_one(weapon.native) },
            _ => unsafe { engine::load_full(weapon.native, weapon.replaces_spent()) },
        };
        if loaded && weapon.plan.action == ActionKind::None {
            record.chambers[gun.entry()] = Chamber::Chambered;
        }
        loaded
    }

    /// The grip pose of `hand` this tick and its velocity since the last.
    pub(super) fn grip_motion(&self, tick: &Tick, hand: Hand, dt: f32) -> Option<(Pose, Vec3)> {
        let pose = tick.hands[hand.index()]?.grip;
        let velocity = match self.last_grips[hand.index()] {
            Some(last) if dt > 1e-4 => (pose.position - last) / dt,
            _ => Vec3::ZERO,
        };
        Some((pose, velocity))
    }

    pub(super) fn event(&mut self, event: String) {
        tracing::info!(target: "controllers", "reload: {event}");
        self.status.events.push(event);
    }

    pub(super) fn clear_tick(&mut self) {
        guide::clear();
        self.tick = None;
        self.pouches = [None; 2];
        self.speedloaders = [None; 2];
        self.belt_rings = [None; 2];
        self.stocked_pouch = None;
        self.pouch_refusal = None;
        self.free = None;
        loose::let_go();
        self.status.insertion.reset();
        self.status.insert_hands = None;
        self.ready_cue.cancel();
        self.cancel_extraction();
        self.cancel_ejects();
    }

    pub(super) fn stand_down(&mut self) {
        ammo::suspend();
        loose::let_go();
        self.clear_tick();
        self.status.active = false;
        self.status.weapons = [None; 2];
        self.status.insertion.reset();
        self.ready_cue.cancel();
        self.status.insert_hands = None;
        self.release_actions();
        set_pump_slide(None);
        self.status.fire_held = [None; 2];
        self.cylinders = [None; 2];
        self.belts = [BeltPush::new(); 2];
        self.last_grips = [None; 2];
        self.drawn = None;
        // A knocked magazine's part kept drawn in the well is hidden now, since no tick follows to
        // hide it, and its magazine is still out.
        if let Some(linger) = self.knocks.linger.take() {
            // SAFETY: the weapon handling stands down in the game stage, on the game thread before
            // the world update, and the part's lookup resolves the address only through the
            // inventory's slots and the carry set.
            unsafe { engine::show_magazine_part(linger.weapon, false) };
        }
    }
}

/// Whether the plan's chamber is the mod's to gate: the action is worked by hand after the gun runs
/// dry (a tactical reload skips it, and the belt reload works the action itself), and a bolt or a
/// pump after every shot, so the gate needs an action that can be worked, by a handle the table
/// places or on the foregrip.
pub(super) fn chambering(plan: &ReloadPlan) -> bool {
    match plan.action {
        ActionKind::None => false,
        ActionKind::Pump => true,
        _ => plan.handle.is_some(),
    }
}

/// Whether a gun whose plan is `plan` fires once its round seats, its chamber then being
/// `chamber`: one with no action worked by hand (a launcher, a revolver, or a gun whose handle the
/// table does not place), or one whose chamber kept its round through a tactical reload. A dry gun
/// with an action waits on it.
pub(super) fn ready_after_seat(plan: &ReloadPlan, chamber: Chamber) -> bool {
    !chambering(plan) || chamber != Chamber::Empty
}

/// Log a hand's gun's magazine going out or in, or its count or reserve changing outside a shot,
/// between the last tick's readout and this one's: a change no reload step logged is the game's.
fn log_magazine_change(hand: Hand, before: Option<WeaponReadout>, after: Option<WeaponReadout>) {
    let (Some(before), Some(after)) = (before, after) else {
        return;
    };
    if before.native != after.native
        || (before.out == after.out
            && before.reserve == after.reserve
            && after.magazine <= before.magazine)
    {
        return;
    }
    tracing::info!(
        target: "controllers",
        hand = ?hand,
        weapon = format_args!("{:#010x}", after.name_hash),
        magazine = after.magazine,
        was = before.magazine,
        out = after.out,
        was_out = before.out,
        reserve = after.reserve,
        was_reserve = before.reserve,
        "reload: the gun's magazine changed"
    );
}

/// Play the magazine-in sound where a round seated in gun `gun` of the weapon at `weapon`.
///
/// # Safety
///
/// As [`engine::play_seat_sound`].
pub(super) unsafe fn seat_sound(weapon: GamePtr<WeaponBase>, gun: usize) {
    let usage = unsafe { engine::play_seat_sound(weapon, gun) };
    tracing::info!(
        target: "controllers",
        weapon = format_args!("{:#x}", weapon.address()),
        gun,
        ?usage,
        "reload: seat sound request"
    );
}

/// Play the dry-fire click where a well refused the round pushed at it, on gun `gun` of the weapon
/// at `weapon`.
///
/// # Safety
///
/// As [`engine::play_refuse_sound`].
pub(super) unsafe fn refuse_sound(weapon: GamePtr<WeaponBase>, gun: usize) {
    let usage = unsafe { engine::play_refuse_sound(weapon, gun) };
    tracing::info!(
        target: "controllers",
        weapon = format_args!("{:#x}", weapon.address()),
        gun,
        ?usage,
        "reload: refusal sound request"
    );
}

/// Play `sound` at gun `gun` of the weapon at `weapon`, for a move of the hands the game's clips
/// would have voiced.
///
/// # Safety
///
/// As [`engine::play_sound`].
pub(super) unsafe fn gun_sound(weapon: GamePtr<WeaponBase>, gun: usize, sound: GunSound) {
    let usage = unsafe { engine::play_sound(weapon, gun, sound) };
    tracing::info!(
        target: "controllers",
        weapon = format_args!("{:#x}", weapon.address()),
        gun,
        ?sound,
        ?usage,
        "reload: gun action sound request"
    );
}

#[cfg(test)]
mod action_tests;
#[cfg(test)]
mod authority_tests;
#[cfg(test)]
mod belt_tests;
#[cfg(test)]
mod insertion_tests;
#[cfg(test)]
mod test_support;
