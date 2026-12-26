//! The snatch's state machine: the phase it is in, its readout, and the step that advances them
//! on each input tick.

use jc3gi::equipment::grappling_hook::GrapplingHookWire;
use jc3vr_body::controllers::{
    grab::{GrabVolume, latch::GripLatch},
    haptics,
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_input::{frame::Hand, haptics::cues::Event};
use jc3vr_physical::controllers::physical_hands;
use jc3vr_weapons::controllers::{loadout::slot_label, weapons::hold::source::SourceRefusal};
use parking_lot::Mutex;

use crate::controllers::{
    snatch::{
        FinishInput, Refusal, SNATCH, SnatchStatus, SwingReadout,
        arrival::ArrivalWatch,
        available_in,
        brace::Brace,
        config::snatch_yank,
        engine, juice,
        moment::Moment,
        prearm::Prearm,
        pull::{self, Arrival, Attached, Fired, Flight, Freeing, Grabbed, SlingInput, Step},
        sling, sling_hooks,
        target::{Offer, OfferKind},
    },
    yank::{ArmedLine, YankConfig, YankDetector},
};

pub(super) static STATE: Mutex<State> = Mutex::new(State {
    phase: Phase::Idle,
    moment: Moment::new(),
    prearm: Prearm::new(),
    other_catch: None,
    watch: None,
    status: SnatchStatus {
        live: false,
        phase: "Idle",
        target: None,
        unoffered: None,
        last_refusal: None,
        fired: 0,
        taken: 0,
        failed: 0,
        tosses: 0,
        aimed_mass_kg: None,
        swing: None,
    },
});

pub(super) struct State {
    pub(super) phase: Phase,
    /// What the step under way saw, for its recorded phase change.
    pub(super) moment: Moment,
    /// The recent aimed target retained across the grip edge.
    pub(super) prearm: Prearm<Offer>,
    /// The other hand's catch on the last tick, for the bindings to latch its grip on.
    pub(super) other_catch: Option<(Hand, GrabVolume)>,
    /// The watch over a caught gun's first ticks in the hand.
    pub(super) watch: Option<ArrivalWatch>,
    pub(super) status: SnatchStatus,
}

pub(super) enum Phase {
    Idle,
    /// The grip holds the target; a yank back along `line`, the hand's aim at the grip edge, fires.
    Armed {
        hand: Hand,
        offer: Offer,
        line: ArmedLine,
        yank: YankDetector,
    },
    /// A source gave its weapon up, or is making it; the hook fires once it lies in the world.
    Freeing {
        hand: Hand,
        target: Freeing,
        waited_s: f32,
    },
    /// The hook flies to the target.
    HookOut {
        hand: Hand,
        target: Grabbed,
        wire: GamePtr<GrapplingHookWire>,
        waited_s: f32,
    },
    /// The hook holds the target, and the line yanks it toward the hand, then goes slack for the
    /// catch.
    Pulling {
        hand: Hand,
        target: Grabbed,
        wire: GamePtr<GrapplingHookWire>,
        flight: Flight,
        rope: Option<sling::Sling>,
        brace: Brace,
    },
}

impl Phase {
    pub(super) const fn label(&self) -> &'static str {
        match self {
            Phase::Idle => "Idle",
            Phase::Armed { .. } => "Armed",
            Phase::Freeing { .. } => "Freeing",
            Phase::HookOut { .. } => "Hook out",
            Phase::Pulling { rope: Some(_), .. } => "Swinging",
            Phase::Pulling { flight, .. } if flight.slack() => "Inbound",
            Phase::Pulling { .. } => "Pulling",
        }
    }

    /// The grapple hand while the snatch's line is out: from the fire to the catch or the miss.
    pub(super) const fn in_flight(&self) -> Option<Hand> {
        match self {
            Phase::Freeing { hand, .. }
            | Phase::HookOut { hand, .. }
            | Phase::Pulling { hand, .. } => Some(*hand),
            Phase::Idle | Phase::Armed { .. } => None,
        }
    }

    pub(super) const fn hand(&self) -> Option<Hand> {
        match self {
            Phase::Idle => None,
            Phase::Armed { hand, .. }
            | Phase::Freeing { hand, .. }
            | Phase::HookOut { hand, .. }
            | Phase::Pulling { hand, .. } => Some(*hand),
        }
    }

    /// End the snatch's line, when it has one out, with the line's retract.
    pub(super) unsafe fn end_line(&self) {
        sling_hooks::clear();
        sling_hooks::exclude(None);
        unsafe { juice::set_reeling(false) };
        if let Phase::HookOut { wire, .. } | Phase::Pulling { wire, .. } = self {
            unsafe { pull::end_line(*wire) };
        }
    }

    /// Whether the line is reeling its target in, for the reel's loop.
    fn reeling(&self) -> bool {
        matches!(self, Phase::Pulling { rope: None, flight, .. } if !flight.slack())
    }
}

/// The hands that may receive and catch the snatch's target this tick, by [`Hand::index`]: each
/// free, empty hand, with whether its grip is closed on nothing or, for the grapple hand `hand`, on
/// the snatch. Whether a grip is closed does not decide which hand the line steers to.
fn catch_hands(hand: Hand, input: &FinishInput) -> [Option<bool>; 2] {
    let free = physical_hands::free_hands();
    let props = physical_hands::held_props();
    Hand::BOTH.map(|h| {
        let i = h.index();
        let latched = match input.latches[i] {
            GripLatch::Fist { .. } => true,
            GripLatch::Grab(GrabVolume::Snatch(_)) => h == hand,
            GripLatch::Open | GripLatch::Grab(_) | GripLatch::Default => false,
        };
        (free[i] && props[i].is_none()).then(|| input.grips[i].held() && latched)
    })
}

fn armed_yank(reach: Option<f32>, config: &YankConfig) -> YankDetector {
    let mut yank = YankDetector::new();
    yank.step(0.0, reach, true, config);
    yank
}

/// Log the held line taking its target.
fn log_swing_start(swinging: &SwingReadout) {
    tracing::info!(
        target: "controllers",
        length_m = swinging.length_m,
        mass_kg = swinging.mass_kg,
        max_tension_n = swinging.max_tension_n,
        tethered = swinging.tethered,
        "snatch: swinging on the held line"
    );
}

impl State {
    /// One input tick of the snatch.
    pub(super) unsafe fn step(&mut self, game: &GameTick<'_>, input: &FinishInput) {
        self.status.swing = None;
        if let Phase::HookOut { target, .. } | Phase::Pulling { target, .. } = &self.phase
            && physical_hands::held_props().contains(&Some(target.object))
        {
            self.cancel("another hand took the target");
            return;
        }
        let available = available_in(game, input.detection);
        if let Some(hand) = self.phase.hand() {
            let continuation = sling::Continuation {
                available,
                tracked: input.line.is_some(),
                same_hand: hand == input.hand,
                empty_hand: physical_hands::free_hands()[hand.index()]
                    && physical_hands::held_props()[hand.index()].is_none(),
                grip_held: input.grips[hand.index()].held(),
            };
            if let Some(why) = continuation.cancellation() {
                self.cancel(why);
                return;
            }
        }
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        self.phase = match phase {
            Phase::Idle => self.arm(input),
            Phase::Armed {
                hand,
                offer,
                mut line,
                mut yank,
            } => match yank.step(input.real_dt, line.reach(input.line), true, &snatch_yank()) {
                Some(pulled) => {
                    tracing::info!(
                        target: "controllers",
                        hand = hand.label(),
                        target_kind = offer.kind.label(),
                        distance_m = offer.distance,
                        yank_m = pulled.distance_m,
                        yank_mps = pulled.speed_mps,
                        "snatch: yanked; firing"
                    );
                    self.moment.target(offer.kind.label(), offer.distance);
                    self.moment.yank(pulled.distance_m, pulled.speed_mps);
                    haptics::play(hand, Event::SnatchFire);
                    self.status.fired += 1;
                    match pull::fire_at(game, hand, offer) {
                        Ok(Fired::Freeing(target)) => Phase::Freeing {
                            hand,
                            target,
                            waited_s: 0.0,
                        },
                        Ok(Fired::HookOut(target, wire)) => {
                            haptics::play(hand, Event::GrappleFire);
                            unsafe { juice::fire() };
                            Phase::HookOut {
                                hand,
                                target,
                                wire,
                                waited_s: 0.0,
                            }
                        }
                        Err(refusal) => self.failed(hand, refusal),
                    }
                }
                None => Phase::Armed {
                    hand,
                    offer,
                    line,
                    yank,
                },
            },
            Phase::Freeing {
                hand,
                target,
                waited_s,
            } => {
                let timeout_s = target.timeout_s();
                let waited_s = waited_s + input.dt;
                match pull::collect(game, hand, target) {
                    Ok(Freeing::Freed(grabbed)) => match unsafe { pull::fire_hook(&grabbed) } {
                        Ok(wire) => {
                            haptics::play(hand, Event::GrappleFire);
                            unsafe { juice::fire() };
                            Phase::HookOut {
                                hand,
                                target: grabbed,
                                wire,
                                waited_s: 0.0,
                            }
                        }
                        // The weapon's body may take a tick to lie in the world.
                        Err(Refusal::NoBody | Refusal::Body(_) | Refusal::NotDropped)
                            if waited_s < timeout_s =>
                        {
                            Phase::Freeing {
                                hand,
                                target: Freeing::Freed(grabbed),
                                waited_s,
                            }
                        }
                        Err(refusal) => self.failed(hand, refusal),
                    },
                    // A rack's copy or a pair's pistol spawns a few frames later.
                    Ok(making @ Freeing::Making(..)) if waited_s < timeout_s => Phase::Freeing {
                        hand,
                        target: making,
                        waited_s,
                    },
                    Ok(Freeing::Making(..)) => {
                        self.failed(hand, Refusal::Source(SourceRefusal::Gone))
                    }
                    Err(refusal) => self.failed(hand, refusal),
                }
            }
            Phase::HookOut {
                hand,
                target,
                wire,
                waited_s,
            } => match unsafe { engine::read_wire(wire) }.0 {
                engine::WireReading::Attached => {
                    match unsafe { pull::attached(&target, SNATCH.get().door_swing_mps) } {
                        Ok(Attached::Pull) => {
                            haptics::play(hand, Event::SnatchHit);
                            let mut rope = None;
                            let mut brace = Brace::default();
                            let tethered = target.kind.tethered();
                            let result = unsafe { pull::bite(hand, &target, wire) }.and_then(
                                |mut flight| {
                                    if input.modifier_held || tethered {
                                        let swinging = unsafe {
                                            pull::sling(
                                                hand,
                                                &target,
                                                wire,
                                                SlingInput {
                                                    flight: &mut flight,
                                                    rope: &mut rope,
                                                    brace: &mut brace,
                                                },
                                                input,
                                            )
                                        }?;
                                        self.status.swing = Some(swinging);
                                        log_swing_start(&swinging);
                                    }
                                    Ok(flight)
                                },
                            );
                            match result {
                                Ok(flight) => Phase::Pulling {
                                    hand,
                                    target,
                                    wire,
                                    flight,
                                    rope,
                                    brace,
                                },
                                Err(refusal) => {
                                    unsafe { pull::end_line(wire) };
                                    self.failed(hand, refusal)
                                }
                            }
                        }
                        Ok(Attached::Opened) => {
                            haptics::play(hand, Event::GrappleAttach);
                            unsafe { pull::end_line(wire) };
                            self.status.taken += 1;
                            tracing::info!(target: "controllers", hand = hand.label(), "snatch: the line pulled a car door open");
                            self.moment
                                .ended("taken", "the line pulled a car door open".to_owned());
                            Phase::Idle
                        }
                        Err(refusal) => {
                            unsafe { pull::end_line(wire) };
                            self.failed(hand, refusal)
                        }
                    }
                }
                engine::WireReading::Flying
                    if waited_s + input.dt < SNATCH.get().attach_timeout_s =>
                {
                    Phase::HookOut {
                        hand,
                        target,
                        wire,
                        waited_s: waited_s + input.dt,
                    }
                }
                engine::WireReading::Flying => {
                    unsafe { engine::cancel(wire) };
                    self.failed(hand, Refusal::TimedOut)
                }
                engine::WireReading::Gone => self.failed(hand, Refusal::Missed),
            },
            Phase::Pulling {
                hand,
                target,
                wire,
                mut flight,
                mut rope,
                mut brace,
            } => {
                let tethered = target.kind.tethered();
                let mode = sling::attached_mode(input.modifier_held, rope.is_some(), tethered);
                let result = match mode {
                    sling::AttachedMode::Swing => {
                        let starting = rope.is_none();
                        let was_braced = brace.braced();
                        unsafe {
                            pull::sling(
                                hand,
                                &target,
                                wire,
                                SlingInput {
                                    flight: &mut flight,
                                    rope: &mut rope,
                                    brace: &mut brace,
                                },
                                input,
                            )
                        }
                        .map(|swinging| {
                            if starting {
                                log_swing_start(&swinging);
                            }
                            if swinging.braced != was_braced {
                                tracing::info!(
                                    target: "controllers",
                                    braced = swinging.braced,
                                    max_tension_n = swinging.max_tension_n,
                                    "snatch: the other hand {} the line",
                                    if swinging.braced { "braced" } else { "let go of" }
                                );
                            }
                            self.status.swing = Some(swinging);
                            Step::Flying
                        })
                    }
                    sling::AttachedMode::Resume | sling::AttachedMode::Pull => {
                        if mode == sling::AttachedMode::Resume {
                            rope = None;
                            brace = Brace::default();
                            sling_hooks::clear();
                            flight.resume();
                            tracing::info!(target: "controllers", "snatch: released B; pulling to the hand");
                        }
                        let hands = catch_hands(hand, input);
                        pull::pull(game, hand, &target, wire, &mut flight, hands, input)
                    }
                };
                match result {
                    Ok(step @ (Step::Flying | Step::WentSlack)) => {
                        if matches!(step, Step::WentSlack) {
                            tracing::debug!(target: "controllers", hand = hand.label(), "snatch: the line went slack; the target flies to the hand");
                        }
                        Phase::Pulling {
                            hand,
                            target,
                            wire,
                            flight,
                            rope,
                            brace,
                        }
                    }
                    Ok(Step::Caught(catcher, arrival)) => {
                        self.status.taken += 1;
                        self.moment.ended(
                            "taken",
                            match &arrival {
                                Arrival::Weapon { slot, .. } => {
                                    format!(
                                        "a weapon came into the {} hand's {} slot",
                                        catcher.label(),
                                        slot_label(*slot)
                                    )
                                }
                                Arrival::Prop => {
                                    format!(
                                        "an object came into the {} hand's hold",
                                        catcher.label()
                                    )
                                }
                                Arrival::Grenade => {
                                    format!("a grenade came to the {} hand", catcher.label())
                                }
                                Arrival::Charge => {
                                    format!(
                                        "a placed C4 charge was caught by the {} hand",
                                        catcher.label()
                                    )
                                }
                            },
                        );
                        if catcher != hand
                            && let GripLatch::Grab(volume) = input.latches[hand.index()]
                        {
                            self.other_catch = Some((catcher, volume));
                        }
                        haptics::play(catcher, Event::SnatchCatch);
                        if let Arrival::Weapon { weapon, .. } = arrival {
                            self.watch = Some(ArrivalWatch::new(weapon, catcher));
                        }
                        match arrival {
                            Arrival::Weapon { slot, .. } => tracing::info!(
                                target: "controllers",
                                hand = catcher.label(),
                                line_hand = hand.label(),
                                slot = slot_label(slot),
                                "snatch: the weapon came into the {} hand",
                                catcher.label()
                            ),
                            Arrival::Prop => tracing::info!(
                                target: "controllers",
                                hand = catcher.label(),
                                line_hand = hand.label(),
                                "snatch: the object came into the {} hand's hold",
                                catcher.label()
                            ),
                            Arrival::Charge => tracing::info!(
                                target: "controllers",
                                hand = catcher.label(),
                                line_hand = hand.label(),
                                "snatch: the placed C4 charge was caught; the hand's take is pending"
                            ),
                            Arrival::Grenade => tracing::info!(
                                target: "controllers",
                                hand = catcher.label(),
                                line_hand = hand.label(),
                                "snatch: the grenade came to the {} hand",
                                catcher.label()
                            ),
                        }
                        Phase::Idle
                    }
                    Err(refusal) => {
                        unsafe { pull::end_line(wire) };
                        sling_hooks::clear();
                        self.failed(hand, refusal)
                    }
                }
            }
        };
        if matches!(self.phase, Phase::Idle) {
            sling_hooks::clear();
            sling_hooks::exclude(None);
        }
        unsafe { juice::set_reeling(self.phase.reeling()) };
        let keeps_sling = match &self.phase {
            Phase::HookOut { target, .. } | Phase::Pulling { target, .. } => {
                input.modifier_held || target.kind.tethered()
            }
            _ => input.modifier_held,
        };
        if keeps_sling {
            if let Phase::HookOut {
                hand,
                wire,
                ref target,
                ..
            } = self.phase
                && !matches!(target.kind, pull::Pulled::Door { .. })
                && let Err(refusal) = unsafe { pull::prepare_sling(hand, wire) }
            {
                unsafe { engine::cancel(wire) };
                sling_hooks::clear();
                self.phase = self.failed(hand, refusal);
            }
        } else {
            sling_hooks::clear();
        }
    }

    /// Arm the snatch on the offered target, when the grapple hand's grip took it this tick.
    fn arm(&mut self, input: &FinishInput) -> Phase {
        let hand = input.hand;
        if !matches!(input.grabs[hand.index()], Some(GrabVolume::Snatch(_))) {
            return Phase::Idle;
        }
        // An untracked hand has no aim to yank back along; the continuation cancels it next tick.
        if input.line.is_none() {
            return Phase::Idle;
        }
        let Some(offer) = self.prearm.take() else {
            return Phase::Idle;
        };
        tracing::info!(
            target: "controllers",
            hand = hand.label(),
            target_kind = offer.kind.label(),
            distance_m = offer.distance,
            mass_kg = match offer.kind {
                OfferKind::Prop { mass_kg, .. } => Some(mass_kg),
                _ => None,
            },
            "snatch: armed; a yank fires"
        );
        self.moment.target(offer.kind.label(), offer.distance);
        haptics::play(hand, Event::SnatchArm);
        let mut line = ArmedLine::new();
        let reach = line.reach(input.line);
        Phase::Armed {
            hand,
            offer,
            line,
            yank: armed_yank(reach, &snatch_yank()),
        }
    }

    /// Cancel the snatch under way: the line comes away, and the target keeps its motion.
    fn cancel(&mut self, why: &str) {
        let phase = std::mem::replace(&mut self.phase, Phase::Idle);
        // SAFETY: the game stage runs on the game thread before the world update.
        unsafe { phase.end_line() };
        tracing::info!(target: "controllers", phase = phase.label(), why, "snatch: cancelled");
        self.moment.ended("cancelled", why.to_owned());
    }

    /// Record a failed snatch of `hand`, and go idle.
    fn failed(&mut self, hand: Hand, refusal: Refusal) -> Phase {
        tracing::info!(target: "controllers", hand = hand.label(), %refusal, "snatch: failed");
        self.moment.ended("failed", refusal.to_string());
        haptics::play(hand, Event::SnatchRefused);
        self.status.failed += 1;
        self.status.last_refusal = Some(refusal.to_string());
        Phase::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_held_tick_measures_the_pull_from_the_grip_edge() {
        let mut yank = armed_yank(Some(0.6), &snatch_yank());
        assert!(yank.step(0.05, Some(0.42), true, &snatch_yank()).is_some());
        assert!(yank.step(0.05, Some(0.3), true, &snatch_yank()).is_none());
    }
}
