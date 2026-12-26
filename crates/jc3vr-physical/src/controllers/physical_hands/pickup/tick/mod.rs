//! The pickups' simulation tick: take hold and let go as the input tick asked, keep the grips on
//! latched doors, characters, and doors being torn off, and drive what the hands carry.

use glam::Vec3;
use jc3gi::{
    character::character::Character, physics::PhysicsGameObject, vehicle::vehicle::DoorSlot,
};
use jc3vr_body::controllers::{
    grab::world_reach::TargetKind,
    physics::{
        bodies,
        error::PhysicsError,
        release,
        release::{Load, ReleaseMotion},
        rigid::Velocities,
    },
    telemetry::{Released, Thrown, note_release, note_throw},
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::physical_hands::{
    carry_collision,
    carry_collision::{Assembly, Landing},
    characters,
    characters::{
        Regrip, Seize, leaving,
        pull::{Grab, HandPull},
    },
    doors,
    doors::Latch,
    grasp::{PalmMotion, StrainSample, Tear},
    hold,
    hold::{HandHold, PlayerKeepOut},
    physics,
    physics::{HoldTarget, drawn_body},
    pickup::{
        HandStrength, HeldReport, PickupTuning, damping, diagnostics,
        diagnostics::{ConsumerResult, DriveRecord},
        grips::{keep_latch, keep_regrip, keep_seize, shove_on_release},
        held_ragdolls,
        state::{GripSubject, Held, HeldKind, PickupState, Request},
        tearing,
        tearing::{Frame as TearFrame, Observation},
        tick::{
            carry::{
                assembly_hands, assembly_mass_share, carrier_change, lifts_count, record_drive,
            },
            grab::topple,
            letting_go::{lose, throw},
        },
        transport::Transport,
    },
    stale_after,
    tuning::PHYSICAL_HANDS,
};

mod carry;
mod grab;
mod letting_go;

#[cfg(test)]
mod tests;

pub(super) use carry::{carry_tuning, held_mass, joined_mass_kg};
pub(super) use grab::{BodyGrab, take_body};

/// What the hand bodies tell a pickup tick about the joints.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct JointInputs {
    /// Which hands take what they grab through a joint: those their bodies drive.
    pub join: [bool; 2],
    /// Which hands lost the joint their grip held.
    pub lost: [bool; 2],
    /// The share of each hand body's strongest pull and twist the last step used.
    pub loads: [(f32, f32); 2],
}

/// What a pickup tick works from.
pub(crate) struct TickInputs {
    /// The acting hands' palms; a hand without one lets go.
    pub palms: [Option<PalmMotion>; 2],
    /// The player's body, which a carried object is kept out of.
    pub space: Option<PlayerKeepOut>,
    pub joints: JointInputs,
    /// Each hand's strength on what it holds.
    pub strength: HandStrength,
    /// The tick's length, seconds of game time.
    pub dt: f32,
    /// The game's time scale, game seconds per real second: below one in slow motion.
    pub time_scale: f32,
    /// How far a hand gripping a latched door pulls it before the latch gives, world metres.
    pub unlatch_pull_m: f32,
    /// How far a hand gripping a latched door may stray from where it took hold before it slips
    /// off, world metres.
    pub latch_slip_m: f32,
    pub tearing: doors::tuning::TearTuning,
    /// The VR world scale.
    pub world_scale: f32,
    /// The player character's world velocity, metres per second, whose change a carried object
    /// takes on ([`PickupTuning::carrier_motion_share`]); none when it is not known.
    pub(crate) carrier_velocity: Option<Vec3>,
    pub(crate) carrier_pose: Option<Pose>,
}

/// What a pickup tick did, for the readout, the haptics, and the overlay.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct TickOutcome {
    /// Each hand's hold after the tick.
    pub reports: [Option<HeldReport>; 2],
    /// The hands that took hold this tick.
    pub taken: [bool; 2],
    /// The hands that let go this tick.
    pub released: [bool; 2],
    /// The speed of an object thrown this tick.
    pub throw: Option<f32>,
    /// The velocities each hand's release gave what it threw this tick.
    pub thrown: [Option<Velocities>; 2],
    /// Holds lost this tick.
    pub lost: u64,
    /// Why each hand's hold of a body was lost this tick, when it was.
    pub(crate) losses: [Option<HoldLoss>; 2],
    pub error: Option<String>,
    /// Each hand's grab that was refused this tick: where it reached (world space), and why.
    pub refused: [Option<(Vec3, String)>; 2],
    /// What each hand holds through a joint, for the hand bodies to join.
    pub joints: [Option<HoldTarget>; 2],
    /// Where each hand gripping a latched door is held, world space.
    pub pins: [Option<Vec3>; 2],
    /// How far each hand that carries what it holds is drawn from where its controller has it, to
    /// rest on the object's surface ([`Grip::rest_shift`]), world space.
    pub(crate) rests: [Option<Vec3>; 2],
    /// The latches the hands undid this tick.
    pub(crate) unlatched: [bool; 2],
    /// Grips taken on a latched door this tick.
    pub door_grips: u64,
    pub tears: u64,
    pub tear_refusals: u64,
    /// The slot of a door a hand took this tick.
    pub door: Option<DoorSlot>,
    /// Grips taken on characters this tick.
    pub character_grips: u64,
    /// Seated characters the hands pulled out this tick.
    pub hijacks: u64,
    /// Articulated objects the hands took hold of this tick.
    pub articulated_grips: u64,
    /// Characters on foot the hands threw off their feet this tick: by the grip's topple, or by
    /// a yank.
    pub yanks: u64,
    /// Fallen characters' ragdolls the hands took hold of this tick.
    pub regrips: u64,
    /// The characters a hand's grip toppled this tick, so a second hand seizing the same one on
    /// the same tick does not topple it again.
    pub(crate) toppled: Vec<GamePtr<Character>>,
    /// Why each hand's hold was torn away this tick by its strain, when it was, with what the
    /// strain measured.
    pub(crate) torn: [Option<Tear>; 2],
    /// Each hand's hold of a ragdoll through its joint this tick, which the hands pull as a whole
    /// after the tick ([`characters::pull`]).
    pub(crate) ragdoll_holds: [Option<RagdollHold>; 2],
    /// Each hand's pull on the ragdoll it holds this tick.
    pub(crate) ragdoll_pulls: [Option<HandPull>; 2],
}

/// A hand's hold of a ragdoll through its joint on a tick.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RagdollHold {
    /// The character whose ragdoll it is.
    pub(crate) character: GamePtr<Character>,
    /// Where the hand holds it and would have it.
    pub(crate) grab: Grab,
}

/// Why a hand's hold of a body ended other than by the grip opening.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum HoldLoss {
    /// The hand stopped being tracked or acting.
    Untracked,
    /// The joint between the hand's body and the object ended.
    JointEnded,
    /// The grab point fell past the break distance behind the hand.
    TornAway,
    /// The held body could not be read: it went away or changed owner.
    BodyGone,
    /// The carry's velocities were refused.
    DriveRefused,
    /// A held door's body went away: it latched shut or broke off.
    DoorGone,
    /// A held door's vehicle is gone, or the door is no longer the one gripped.
    DoorIdentity,
    /// The player came down on the held body, which can no longer be held under their feet.
    UnderFoot,
    /// A latched door's hand strayed too far from where it took hold and let it go.
    Slipped,
}

impl HoldLoss {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            HoldLoss::Untracked => "the hand stopped acting",
            HoldLoss::JointEnded => "the hand's joint to it ended",
            HoldLoss::TornAway => "it was torn from the hand",
            HoldLoss::BodyGone => "its body went away",
            HoldLoss::DriveRefused => "its carry was refused",
            HoldLoss::DoorGone => "the door latched shut or broke off",
            HoldLoss::DoorIdentity => "the door or its vehicle is no longer the one gripped",
            HoldLoss::UnderFoot => "the player came down on it",
            HoldLoss::Slipped => "the hand slipped off it",
        }
    }
}

impl TickOutcome {
    /// Note that each hand in `holders` lost its hold, `loss`.
    pub(super) fn lose_hold(&mut self, holders: [bool; 2], loss: HoldLoss) {
        for (k, holds) in holders.into_iter().enumerate() {
            if holds {
                self.losses[k] = Some(loss);
            }
        }
    }

    /// Note that `hand`'s grab of what it reached at `at` (world space) was refused, `why`.
    fn refuse(&mut self, hand: Hand, at: Vec3, why: String) {
        self.refused[hand.index()] = Some((at, why.clone()));
        self.error = Some(why);
    }
}

/// The pickups' simulation tick: take hold and let go as the input tick asked, keep the grips on
/// latched doors, characters, and doors being torn off, and drive what the hands carry.
///
/// # Safety
///
/// The main thread, outside the physics step.
pub(crate) unsafe fn tick(
    state: &mut PickupState,
    inputs: TickInputs,
    config: &PickupTuning,
) -> TickOutcome {
    let subjects = Hand::BOTH.map(|hand| state.grip_subject(hand));
    let opened = state
        .requests
        .map(|request| matches!(request, Some(Request::Release)));
    let time_scale = inputs.time_scale;
    let dt = inputs.dt;
    let mut outcome = unsafe { tick_with(state, inputs, config, &mut NativeBodies) };
    // SAFETY: forwarded from the caller.
    unsafe { damping::move_held(state, &mut outcome, dt, time_scale) };
    // SAFETY: forwarded from the caller.
    unsafe { held_ragdolls::follow(state, &outcome, dt) };
    log_losses(subjects, &outcome);
    note_releases(subjects, opened, time_scale, &outcome);
    outcome
}

/// Log each hold lost this tick, with what the hand held and why it was lost.
fn log_losses(subjects: [Option<GripSubject>; 2], outcome: &TickOutcome) {
    for hand in Hand::BOTH {
        let i = hand.index();
        let Some(loss) = outcome.losses[i] else {
            continue;
        };
        let held = subjects[i].map_or("an object", |subject| subject.held);
        let body = subjects[i].and_then(|subject| subject.body);
        if let Some(tear) = outcome.torn[i] {
            tracing::info!(
                target: "controllers",
                ?hand,
                held,
                body,
                rule = tear.rule.label(),
                lag_m = tear.lag_m,
                approach_mps = tear.approach_mps,
                yield_mps = tear.yield_mps,
                stuck_s = tear.stuck_s,
                pull_share = tear.pull_share,
                liftable = tear.liftable,
                "physical hands: pickup: a hold was lost: {}",
                loss.label()
            );
            continue;
        }
        tracing::info!(
            target: "controllers",
            ?hand,
            held,
            body,
            detail = outcome.error.as_deref(),
            "physical hands: pickup: a hold was lost: {}",
            loss.label()
        );
    }
}

/// Record each hand that let go this tick: what it held, as the tick found it, why, and the motion
/// of what it threw.
fn note_releases(
    subjects: [Option<GripSubject>; 2],
    opened: [bool; 2],
    time_scale: f32,
    outcome: &TickOutcome,
) {
    for hand in Hand::BOTH {
        let i = hand.index();
        if !outcome.released[i] {
            continue;
        }
        let thrown = outcome.thrown[i];
        if let Some(velocities) = thrown {
            note_throw(Thrown {
                hand,
                item: subjects[i].map_or("an object", |subject| subject.held),
                linear: velocities.linear,
                angular: velocities.angular,
                time_scale,
                source: None,
                armed: None,
            });
        }
        let Some(subject) = subjects[i] else {
            continue;
        };
        note_release(Released {
            hand,
            held: subject.held,
            object: subject.object,
            body: subject.body,
            cause: if opened[i] {
                "the grip opened"
            } else if let Some(loss) = outcome.losses[i] {
                loss.label()
            } else if outcome.lost > 0 {
                "the hold was lost"
            } else {
                "the hold ended"
            },
            thrown: thrown.is_some(),
        });
    }
}

unsafe fn tick_with(
    state: &mut PickupState,
    inputs: TickInputs,
    config: &PickupTuning,
    engine: &mut impl BodyEngine,
) -> TickOutcome {
    let TickInputs {
        palms,
        space,
        joints,
        strength,
        dt,
        time_scale,
        unlatch_pull_m,
        latch_slip_m,
        tearing,
        world_scale,
        carrier_velocity,
        carrier_pose,
    } = inputs;
    let mut outcome = TickOutcome::default();
    for landing in carry_collision::take_landings() {
        release_landed(state, landing, &mut outcome);
    }
    let previous_holds = state.held;
    let carried = carrier_change(state.carrier_velocity, carrier_velocity, config);
    let transport = Transport::between(
        state
            .carrier_pose
            .zip(state.carrier_velocity)
            .map(|(pose, linear)| {
                (
                    pose,
                    Velocities {
                        linear,
                        angular: state.carrier_angular,
                    },
                )
            }),
        carrier_pose.zip(carrier_velocity),
        dt,
        config.carrier_motion_share,
        &config.transport,
    );
    state.carrier_velocity = if carrier_pose.is_some() {
        carrier_velocity.map(|_| transport.linear())
    } else {
        carrier_velocity
    };
    state.carrier_pose = carrier_pose;
    state.carrier_angular = transport.angular();
    for hand in Hand::BOTH {
        let i = hand.index();
        if joints.lost[i] && state.held[i].is_some_and(|h| h.joined) {
            state.set_held(i, None);
            outcome.released[i] = true;
            outcome.lost += 1;
            outcome.losses[i] = Some(HoldLoss::JointEnded);
            outcome.error =
                Some("physical hands: pickup: the hand's joint to the object ended".to_owned());
        }
    }
    let now = Stamp::now();
    let input_fresh = stale_after().holds(state.input_at, now);
    if !input_fresh {
        // The bindings stopped reading the grips: no release will come.
        state.drop_all();
    }

    for hand in Hand::BOTH {
        let i = hand.index();
        match state.requests[i].take() {
            Some(Request::Release) => {
                state.doors[i] = None;
                state.evidence_holds[i] = None;
                if state.latches[i].take().is_some() {
                    outcome.released[i] = true;
                }
                if let Some(seize) = state.seizes[i].take() {
                    outcome.released[i] = true;
                    if let Some(palm) = palms[i] {
                        shove_on_release(hand, &seize, &palm);
                    }
                }
                if state.regrips[i].take().is_some() {
                    outcome.released[i] = true;
                }
                if let Some(held) = state.take_held(i) {
                    let shared = state.held[hand.other().index()]
                        .is_some_and(|other| other.same_assembly(&held));
                    // A joined object leaves with the velocity the hand gave it, except a
                    // ragdoll, which the last hand throws as a carried one is thrown.
                    if held.throws_on_release(shared) {
                        let since_s = state.held_since[i];
                        match throw(engine, hand, &held, since_s, strength) {
                            Ok(Some((speed, velocities))) => {
                                outcome.throw = Some(speed);
                                outcome.thrown[i] = Some(velocities);
                            }
                            Ok(None) => outcome.throw = Some(0.0),
                            Err(e) => outcome.error = Some(e.to_string()),
                        }
                    }
                    outcome.released[i] = true;
                }
            }
            Some(request @ (Request::Grab(_) | Request::ObservedGrab(_))) => 'grab: {
                let (reach, evidence) = request.grab().expect("grab request");
                state.doors[i] = None;
                state.evidence_holds[i] = None;
                let record = |result| {
                    if let Some(key) = evidence {
                        diagnostics::consumed(hand, key, result);
                    }
                };
                let Some(palm) = palms[i] else {
                    record(ConsumerResult::NoPalm);
                    break 'grab;
                };
                if let TargetKind::Door(door) = reach.kind {
                    outcome.door = Some(door.slot);
                    if door.latched {
                        // SAFETY: forwarded from the caller; the door's vehicle was reached by
                        // this tick's casts.
                        match unsafe { Latch::take(door, reach.point, palm.pose) } {
                            Some(latch) => {
                                tracing::info!(
                                    hand = hand.label(),
                                    slot = doors::slot_label(door.slot),
                                    part = door.part_index,
                                    "physical hands: doors: a hand gripped a latched door"
                                );
                                record(ConsumerResult::LatchAccepted);
                                state.evidence_holds[i] = evidence;
                                state.latches[i] = Some(latch);
                                outcome.taken[i] = true;
                                outcome.door_grips += 1;
                            }
                            None => {
                                record(ConsumerResult::LatchRefused);
                                outcome.refuse(
                                    hand,
                                    reach.point,
                                    "physical hands: doors: the door's grip could not be placed"
                                        .to_owned(),
                                );
                            }
                        }
                        break 'grab;
                    }
                }
                if let TargetKind::Character(target) = reach.kind {
                    // SAFETY: the queued target is checked before any character access.
                    match unsafe { Seize::take(target, reach.point, palm.pose, world_scale) } {
                        Some(seize) => {
                            tracing::info!(
                                hand = hand.label(),
                                seated = target.seated.is_some(),
                                "physical hands: characters: a hand took hold of a character"
                            );
                            record(ConsumerResult::CharacterAccepted);
                            state.evidence_holds[i] = evidence;
                            // SAFETY: forwarded from the caller; the body's owner is checked
                            // before the character is read.
                            let direction = unsafe { characters::topples(target) }
                                .then(|| characters::topple_direction(palm.velocity, reach.normal))
                                .flatten();
                            match direction {
                                Some(direction) => {
                                    topple(hand, seize, reach.point, direction, &mut outcome);
                                    state.regrips[i] = Some(Regrip::new(seize));
                                }
                                None => state.seizes[i] = Some(seize),
                            }
                            outcome.taken[i] = true;
                            outcome.character_grips += 1;
                        }
                        None => {
                            // The character may have ragdolled between the reach and this tick:
                            // take the body of its ragdoll nearest the contact instead of
                            // dropping the grip. A ragdoll the character path could not take, its
                            // bone's owner not naming the character, is taken directly by the
                            // body the reach hit, as any loose body is.
                            // SAFETY: forwarded from the caller; the owner check inside proves
                            // the character live.
                            let fallen = unsafe {
                                characters::fallen_reach(target, reach.point, palm.pose.position)
                            };
                            let take = fallen.or_else(|| target.ragdoll.then_some(reach));
                            if let Some(reach) = take {
                                let body = engine.read(reach.body, reach.object);
                                let result = take_body(
                                    state,
                                    BodyGrab {
                                        hand,
                                        reach,
                                        palm,
                                        joined: joints.join[i],
                                    },
                                    body,
                                    config,
                                    strength,
                                    &mut outcome,
                                );
                                record(result);
                                if matches!(result, ConsumerResult::BodyAccepted { .. }) {
                                    state.evidence_holds[i] = evidence;
                                    if matches!(reach.kind, TargetKind::Character(_)) {
                                        outcome.character_grips += 1;
                                    }
                                }
                                break 'grab;
                            }
                            // SAFETY: forwarded from the caller; only the body's owner is read.
                            let owned = unsafe { bodies::owner_of(target.body) }
                                == Some(target.character.physics_object());
                            tracing::info!(
                                hand = hand.label(),
                                seated = target.seated.is_some(),
                                owned,
                                "physical hands: characters: a hand's grip on a character could not be placed"
                            );
                            record(ConsumerResult::CharacterRefused);
                            outcome.refuse(
                                hand,
                                reach.point,
                                "physical hands: characters: the grip could not be placed"
                                    .to_owned(),
                            );
                        }
                    }
                    break 'grab;
                }
                // A placed object at rest turns loose as the hand takes it.
                if matches!(reach.kind, TargetKind::Prop { .. })
                    && let Err(error) = engine.loosen(reach.body, reach.object)
                {
                    record(ConsumerResult::BodyRefused(error));
                    outcome.refuse(hand, reach.point, error.to_string());
                    break 'grab;
                }
                // SAFETY: forwarded from the caller.
                let body = engine.read(reach.body, reach.object);
                let mut result = take_body(
                    state,
                    BodyGrab {
                        hand,
                        reach,
                        palm,
                        joined: joints.join[i],
                    },
                    body,
                    config,
                    strength,
                    &mut outcome,
                );
                if matches!(result, ConsumerResult::BodyAccepted { .. })
                    && let TargetKind::Door(door) = reach.kind
                {
                    let acquired =
                        unsafe { doors::tearing::TearGrip::take(door, reach.object, reach.body) }
                            .inspect_err(|refusal| {
                                tracing::info!(
                                    hand = hand.label(),
                                    slot = doors::slot_label(door.slot),
                                    part = door.part_index,
                                    body = reach.body,
                                    %refusal,
                                    "physical hands: doors: the reached door's identity changed"
                                );
                            })
                            .ok();
                    if !crate::controllers::physical_hands::pickup::tearing::acquired(
                        state, i, acquired,
                    ) {
                        outcome.taken[i] = false;
                        result = ConsumerResult::BodyRefused(PhysicsError::Reowned);
                        outcome.refuse(
                            hand,
                            reach.point,
                            "physical hands: doors: the reached door's identity changed".to_owned(),
                        );
                    } else {
                        result = ConsumerResult::BodyAccepted {
                            joined: state.held[i].is_some_and(|h| h.joined),
                        };
                    }
                }
                record(result);
                if matches!(result, ConsumerResult::BodyAccepted { .. }) {
                    state.evidence_holds[i] = evidence;
                }
            }
            None => {}
        }
        if state.held[i].is_some() && palms[i].is_none() {
            state.set_held(i, None);
            outcome.lost += 1;
            outcome.losses[i] = Some(HoldLoss::Untracked);
        }
        if state.latches[i].is_some() && palms[i].is_none() {
            state.latches[i] = None;
            outcome.lost += 1;
        }
        if state.seizes[i].is_some() && palms[i].is_none() {
            state.seizes[i] = None;
            outcome.lost += 1;
        }
        if state.regrips[i].is_some() && palms[i].is_none() {
            state.regrips[i] = None;
            outcome.lost += 1;
        }
        // The fallen character's wait runs on the game's clock, as the fall does.
        if let Some(regrip) = state.regrips[i].as_mut() {
            regrip.run_down(dt);
        }
        // SAFETY: forwarded from the caller.
        unsafe { keep_regrip(state, hand, palms[i], &joints, config, &mut outcome) };
        // SAFETY: forwarded from the caller.
        unsafe { keep_seize(state, hand, palms[i], world_scale, &mut outcome) };
        // SAFETY: forwarded from the caller.
        // SAFETY: forwarded from the caller.
        unsafe {
            keep_latch(
                state,
                hand,
                palms[i],
                unlatch_pull_m,
                latch_slip_m,
                config,
                &mut outcome,
            )
        };
        if state.held[i].is_none()
            && state.latches[i].is_none()
            && state.seizes[i].is_none()
            && state.regrips[i].is_none()
        {
            state.evidence_holds[i] = None;
        }
    }

    // Drive each carried body once, from every hand that carries it; a joined hold is only
    // reported.
    let mut driven = [false; 2];
    let mut observed = [None; 2];
    for hand in Hand::BOTH {
        let i = hand.index();
        let Some(held) = state.held[i].filter(|_| !driven[i]) else {
            continue;
        };
        let joined = state
            .held
            .iter()
            .flatten()
            .filter(|h| h.same(&held))
            .all(|h| h.joined);
        for holder in state.held.iter_mut().flatten().filter(|h| h.same(&held)) {
            holder.joined = joined;
        }
        let holders = [0, 1].map(|k| state.held[k].filter(|h| h.same(&held)));
        for (k, holder) in holders.iter().enumerate() {
            driven[k] |= holder.is_some();
        }
        // SAFETY: forwarded from the caller.
        let body = match engine.read(held.body, held.object) {
            Ok(body) => body,
            Err(e) => {
                let loss = if held.kind == HeldKind::Door {
                    HoldLoss::DoorGone
                } else {
                    HoldLoss::BodyGone
                };
                lose(state, &held, &mut outcome, loss, e.to_string());
                continue;
            }
        };
        for (k, holder) in holders.iter().enumerate() {
            if holder.is_some() {
                observed[k] = Some(Observation::of(&held, body));
            }
        }
        // Where each hand holds the body and would have it, the target moved out of the
        // player's body: a carried object's centre is kept out of it, and a joined one's through
        // the hand's goal.
        let mut keep_outs = [Vec3::ZERO; 2];
        let mut holds = [None; 2];
        for k in 0..2 {
            let (Some(holder), Some(palm)) = (holders[k], palms[k]) else {
                continue;
            };
            let mut target = holder.grip.target(palm.pose);
            keep_outs[k] = space.as_ref().map_or(Vec3::ZERO, |space| {
                space.offset(holder.grip.centre_at(target))
            });
            target.point += keep_outs[k];
            holds[k] = Some(HandHold {
                anchor: holder.grip.anchor(body.pose),
                target,
                velocity: palm.point_velocity(target.point),
                angular_velocity: palm.angular_velocity,
            });
        }
        // Every hold, carried or joined, is torn away by the same strain, against the same lift.
        // A tear leaves the hand judged after it with only its own strength.
        // A body held back by the player's own torso is not caught on anything.
        let own_body = engine.rests_against_player(held.body);
        let hands = assembly_hands(&state.held, &held, holds.iter().flatten().count());
        let mut liftable = lifts_count(
            &held,
            hands,
            &carry_tuning(&held, &holds, config, strength).in_real_time(time_scale),
        );
        let mut moving = body.rigid();
        let transported = held.kind.carrier_transport(joined, liftable);
        if transported && previous_holds.iter().flatten().any(|h| h.same(&held)) {
            if carrier_pose.is_some() {
                moving.velocities = transport.carry(body.pose.centre, moving.velocities);
            } else {
                moving.velocities.linear += carried;
            }
        }
        for (k, hand) in Hand::BOTH.into_iter().enumerate() {
            let Some(hold) = holds[k] else {
                continue;
            };
            let mut strain = state.strain(hand, &held);
            // How hard the hands pulled it, for the tear's log: a ragdoll is pulled as a whole
            // after the tick and a carried hold by its solve, both noted on the tick before.
            let pull_share = match (joined, held.kind) {
                (true, HeldKind::Ragdoll) | (false, _) => state.pull_share(hand, &held),
                (true, _) => joints.loads[k].0,
            };
            let sample = StrainSample {
                anchor: hold.anchor,
                target: hold.target.point,
                velocity: moving.point_velocity(hold.anchor),
                hand_velocity: hold.velocity,
                liftable,
                own_body,
                // Without the player's velocity, moving toward the hand is judged as coming toward
                // it.
                carrier_velocity: carrier_velocity.unwrap_or(hold.velocity),
                pull_share,
            };
            if let Some(tear) = strain.tear(&sample, dt, time_scale, config) {
                outcome.torn[k] = Some(tear);
                holds[k] = None;
                state.set_held(k, None);
                let hands = assembly_hands(&state.held, &held, holds.iter().flatten().count());
                liftable = lifts_count(
                    &held,
                    hands,
                    &carry_tuning(&held, &holds, config, strength).in_real_time(time_scale),
                );
                outcome.released[k] = true;
                outcome.lost += 1;
                outcome.losses[k] = Some(HoldLoss::TornAway);
                outcome.error = Some("physical hands: pickup: the object was torn away".to_owned());
                continue;
            }
            state.set_strain(hand, &held, strain);
        }
        // The holds the strain left, solved in real time; a joint takes the game-time strength.
        let game_tuning = carry_tuning(&held, &holds, config, strength);
        let tuning = game_tuning.in_real_time(time_scale);
        let hands = holds.iter().flatten().count();
        let assembly = assembly_hands(&state.held, &held, hands);
        if joined {
            let shared = assembly > 1;
            for (k, hold) in holds.iter().enumerate() {
                let (Some(hold), Some(holder)) = (hold, holders[k]) else {
                    continue;
                };
                // The hand's body carries the object through the joint, so the keep-out moves the
                // hand's goal, and the hand pulls with the strength a carry of it would have.
                outcome.joints[k] = Some(HoldTarget {
                    object: held.object,
                    body: held.body,
                    palm: holder.grip.palm(body.pose),
                    mass_kg: joined_mass_kg(&held, body.mass_kg, hands, assembly),
                    keep_out: keep_outs[k],
                    shared,
                    hand_force_n: game_tuning.hand_force_n,
                    constrained: held.kind.hangs_on_constraints(),
                });
                let (load, twist) = joints.loads[k];
                if let Some(character) = held.ragdoll.filter(|_| held.kind == HeldKind::Ragdoll) {
                    outcome.ragdoll_holds[k] = Some(RagdollHold {
                        character,
                        grab: Grab {
                            hand: Hand::BOTH[k],
                            anchor: hold.anchor,
                            target: hold.target.point,
                            hand_velocity: hold.velocity,
                        },
                    });
                }
                outcome.reports[k] = Some(HeldReport {
                    mass_kg: held.mass_kg,
                    liftable,
                    shared,
                    centre: body.pose.centre,
                    anchor: hold.anchor,
                    target: hold.target.point,
                    lag_m: hold.anchor.distance(hold.target.point),
                    load,
                    twist,
                    joined: true,
                });
                record_drive(
                    state,
                    k,
                    &held,
                    DriveRecord {
                        object: held.object.address(),
                        body: held.body,
                        before: body,
                        commanded: None,
                        result: None,
                        report: outcome.reports[k],
                    },
                );
            }
            continue;
        }
        if hands == 0 {
            continue;
        }
        if transported && !liftable {
            moving.velocities = body.velocities;
        }
        let frame = if transported && liftable {
            transport.frame(body.pose.centre)
        } else {
            Velocities::default()
        };
        if held.kind == HeldKind::Ragdoll {
            let share = assembly_mass_share(&state.held, &held, hands);
            moving.inverse_mass = moving.inverse_mass.min(1.0 / share);
        }
        let solution = hold::solve_in_frame(&moving, holds, dt, &tuning, frame);
        // SAFETY: forwarded from the caller.
        engine.release_joints(&held);
        let result = engine.drive(&held, solution.velocities);
        if let Err(e) = result {
            for (k, hold) in holds.iter().enumerate() {
                if hold.is_some() {
                    record_drive(
                        state,
                        k,
                        &held,
                        DriveRecord {
                            object: held.object.address(),
                            body: held.body,
                            before: body,
                            commanded: Some(solution.velocities),
                            result: Some(result),
                            report: None,
                        },
                    );
                }
            }
            lose(
                state,
                &held,
                &mut outcome,
                HoldLoss::DriveRefused,
                e.to_string(),
            );
            continue;
        }
        for (k, hold) in holds.iter().enumerate() {
            let Some(hold) = hold else {
                continue;
            };
            if let Some(holder) = holders[k] {
                state.set_pull_share(Hand::BOTH[k], &holder, solution.loads[k]);
            }
            if let Some(palm) = palms[k] {
                outcome.pins[k] = Some(palm.pose.position + hold.anchor - hold.target.point);
                if let Some(holder) = holders[k] {
                    outcome.rests[k] = Some(holder.grip.rest_shift(
                        body.pose,
                        palm.pose,
                        PHYSICAL_HANDS.get().palms.palm_half_extents_m.abs() * world_scale,
                        hold.anchor.distance(hold.target.point),
                        &config.rest,
                    ));
                }
            }
            outcome.reports[k] = Some(HeldReport {
                mass_kg: held.mass_kg,
                liftable,
                shared: assembly > 1,
                centre: body.pose.centre,
                anchor: hold.anchor,
                target: hold.target.point,
                lag_m: hold.anchor.distance(hold.target.point),
                load: solution.loads[k],
                twist: solution.torque_loads[k],
                joined: false,
            });
            record_drive(
                state,
                k,
                &held,
                DriveRecord {
                    object: held.object.address(),
                    body: held.body,
                    before: body,
                    commanded: Some(solution.velocities),
                    result: Some(result),
                    report: outcome.reports[k],
                },
            );
        }
    }
    unsafe {
        tearing::step(
            state,
            TearFrame {
                palms,
                observed,
                dt,
                world_scale,
            },
            &tearing,
            &mut outcome,
        )
    };
    let subjects = state.collision_subjects();
    for subject in subjects.into_iter().flatten() {
        if subject.assembly == Assembly::Character {
            leaving::hold(subject.owner);
        }
    }
    carry_collision::publish(subjects);
    crate::controllers::physical_hands::impacts::publish(state.held.map(|h| {
        h.filter(|h| h.kind != HeldKind::Ragdoll)
            .map(|h| (h.body, h.object))
    }));
    outcome
}

/// Let go of the object the player came down on, in every hand that holds it, and have it collide
/// with the player from the next step: the player stands on it as on any loose object.
fn release_landed(state: &mut PickupState, landing: Landing, outcome: &mut TickOutcome) {
    let subject = landing.subject;
    let why = || "physical hands: pickup: the player came down on the held object".to_owned();
    let exact = state
        .held
        .iter()
        .flatten()
        .find(|held| held.object == subject.owner && held.body == subject.body)
        .copied();
    if let Some(held) = exact {
        lose(state, &held, outcome, HoldLoss::UnderFoot, why());
    } else if subject.assembly == Assembly::Component {
        // The landing was on another body of a held component: end every hold of the object.
        let mut lost = false;
        for hand in Hand::BOTH {
            let i = hand.index();
            if state.held[i].is_some_and(|held| held.object == subject.owner) {
                state.set_held(i, None);
                outcome.released[i] = true;
                outcome.losses[i] = Some(HoldLoss::UnderFoot);
                lost = true;
            }
        }
        if lost {
            outcome.lost += 1;
            outcome.error = Some(why());
        }
    }
    carry_collision::release_now(subject);
}

/// The body reads and writes a pickup tick makes, which the tests stand in for.
trait BodyEngine {
    fn read(
        &mut self,
        body: u32,
        object: GamePtr<PhysicsGameObject>,
    ) -> Result<bodies::BodyState, PhysicsError>;
    fn release_joints(&mut self, held: &Held);
    fn drive(&mut self, held: &Held, velocity: Velocities) -> Result<(), PhysicsError>;
    /// The motion of the point `at` that `hand` lets go of, held since `since_s` (display time)
    /// ([`release::at`]).
    fn release(&mut self, hand: Hand, load: Load, at: Vec3, since_s: f64) -> ReleaseMotion;
    /// Whether the held body rests against the player's own drawn torso
    /// ([`drawn_body::rests_against`]).
    fn rests_against_player(&mut self, _body: u32) -> bool {
        false
    }
    /// Turn a placed object at rest loose ([`bodies::loosen`]); a dynamic body is left as it is.
    fn loosen(
        &mut self,
        _body: u32,
        _object: GamePtr<PhysicsGameObject>,
    ) -> Result<(), PhysicsError> {
        Ok(())
    }
}

struct NativeBodies;

impl BodyEngine for NativeBodies {
    fn read(
        &mut self,
        body: u32,
        object: GamePtr<PhysicsGameObject>,
    ) -> Result<bodies::BodyState, PhysicsError> {
        unsafe { bodies::read(body, object) }
    }
    fn release_joints(&mut self, held: &Held) {
        unsafe { physics::release_body_joints(held.object, held.body) };
    }
    fn drive(&mut self, held: &Held, velocity: Velocities) -> Result<(), PhysicsError> {
        unsafe { bodies::drive(held.body, held.object, velocity) }
    }
    fn release(&mut self, hand: Hand, load: Load, at: Vec3, since_s: f64) -> ReleaseMotion {
        release::at(hand, load, at, since_s)
    }
    fn rests_against_player(&mut self, body: u32) -> bool {
        unsafe { drawn_body::rests_against(body) }
    }
    fn loosen(
        &mut self,
        body: u32,
        object: GamePtr<PhysicsGameObject>,
    ) -> Result<(), PhysicsError> {
        let changed = unsafe { bodies::loosen(object, body) }?;
        if changed {
            tracing::info!(
                body,
                "physical hands: pickup: a hand turned a placed object loose"
            );
        }
        Ok(())
    }
}
