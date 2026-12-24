//! The IK body at the solve gate: which state the character is in and why the IK stands down when
//! it does, the feet's contacts in the world, and the IK pose seeded into Rico's posture before the
//! torso is solved on it.
//!
//! The procedural body's gate ([`crate::controllers::body::procedural`]) calls [`prepare`] with the
//! clip's pose before it solves the torso, solves the torso on the pose [`prepare`] returns, writes
//! it, and then calls [`crate::controllers::body::ik_body::effectors::queue`] to hold the seeded
//! pelvis and place the feet through HumanIK's effectors for the solve that follows.

use std::{collections::VecDeque, sync::LazyLock, time::Duration};

use body_rig::{
    contact::{
        ContactEvent, ContactFrame, FootContacts, FootPose, FootTarget, Handover, Probe, Stance,
        StepRate, SupportFrame, SupportId, Surroundings, rise,
    },
    fk::PelvisSource,
    ik_weight::{IkBlend, IkState, IkWeights},
    math::{
        Side,
        angle::{line_yaw, wrap, yaw_of},
    },
};
use glam::{Mat4, Vec2, Vec3};
use jc3vr_core::{hash::StateSet, published::Stamp};
use jc3vr_view::headpose::{body_rotation, teleport};

use crate::controllers::{
    body::{
        firm_ragdoll::{
            self,
            target::{IkLegs, TargetBones},
        },
        ik_body::{
            climb::{ClimbFeet, ClimbLegs, ModelBrace},
            config::IkBodyConfig,
            fk::{self, FkPose},
            footfalls::{FootTick, Footfalls},
            gait::{FootMeasures, GaitDraw, GaitInput, GaitMode, LiveGait, Support, publish_turn},
            onset::{Motion, WalkOnset},
            probe,
            seed::{self, ChestHold, ModelBody, Proportions},
            solved::{Applied, PassStep, SolveCheck},
            support,
            tuning::IK_BODY,
        },
        procedural::{
            authority::Case,
            rig::{Rig, RigBone},
            solver::pose::RigPose,
            tuning::PROCEDURAL,
        },
        rig::{grounded, torso_turn, tuning::RIG},
    },
    locomotion::{LocomotionFrame, tuning::LOCOMOTION},
    scheme,
    telemetry::report,
};

/// Why the IK body leaves the body to the game.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum StandDown {
    /// The gamepad scheme: the estimator does not run.
    Gamepad,
    /// The firm ragdoll owns the legs.
    FirmRagdoll,
    /// No fresh estimate: the FK pelvis is the rig's waist, which cannot place the legs.
    NoEstimate,
    /// The stick moves Rico, or the game's walk does, and what moves him.
    Walking(Motion),
    /// The feet handed the legs to the game's walk, and Rico has not stood still long enough since.
    HandedOver(Handover),
    /// On foot in a state outside the standing idles: a landing, a turn, a weapon's act.
    NotIdle,
    /// The movement task is not running on foot.
    NoMovementTask,
    /// A case the table leaves to the game.
    Case(Case),
    /// The procedural body did not write a pose this tick.
    NotWritten,
}

impl StandDown {
    pub fn label(self) -> &'static str {
        match self {
            StandDown::Gamepad => "the gamepad scheme",
            StandDown::FirmRagdoll => "the firm ragdoll owns the legs",
            StandDown::NoEstimate => "no fresh estimate",
            StandDown::Walking(motion) => motion.label(),
            StandDown::HandedOver(_) => "handed to the walk",
            StandDown::NotIdle => "not a standing idle",
            StandDown::NoMovementTask => "the movement task is not running",
            StandDown::Case(case) => case.label(),
            StandDown::NotWritten => "no pose written",
        }
    }
}

/// What the debug UI shows of a foot.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub enum FootLabel {
    #[default]
    None,
    Planted,
    Swinging,
    Unsupported,
}

impl FootLabel {
    pub fn label(self) -> &'static str {
        match self {
            FootLabel::None => "-",
            FootLabel::Planted => "planted",
            FootLabel::Swinging => "swinging",
            FootLabel::Unsupported => "unsupported",
        }
    }

    fn of(target: &FootTarget) -> Self {
        match target {
            FootTarget::Planted(_) => FootLabel::Planted,
            FootTarget::Swinging { .. } => FootLabel::Swinging,
            FootTarget::Unsupported => FootLabel::Unsupported,
        }
    }
}

/// What the IK body did at its last gate, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct IkStatus {
    pub at: Option<Stamp>,
    pub state: IkState,
    pub stand_down: Option<StandDown>,
    pub case: Case,
    pub weights: IkWeights,
    pub source: PelvisSource,
    pub feet: [FootLabel; 2],
    pub planted: usize,
    pub steps: u64,
    pub steps_per_minute: f32,
    pub handovers: u64,
    pub missed: u64,
    /// The last step's foot and why it released.
    pub last_step: Option<(Side, body_rig::contact::Release)>,
    /// How far the pelvis was lowered for the feet at the last gate, and at most this episode,
    /// metres.
    pub pelvis_drop_m: f32,
    pub max_drop_m: f32,
    /// How many HumanIK targets the last gate queued.
    pub targets_queued: usize,
    /// How far the seeded hips stand from the clip's, metres.
    pub hips_moved_m: f32,
    /// How far the seeded hips were turned back toward the chest's heading, past which the torso
    /// could not twist the chest, degrees.
    pub hips_held_deg: f32,
    /// Whether each foot holds a brace on the face while climbing.
    pub braced: [bool; 2],
    /// How many times a climbing foot has braced or moved to a new brace.
    pub brace_moves: u64,
    /// Whether the planted feet stand on a moving body rather than the world.
    pub on_moving_support: bool,
    /// How many times the feet have come to stand on a moving body.
    pub moving_landings: u64,
    /// How many moving supports are tracked.
    pub moving_supports: usize,
    /// The step the last `MAIN` solve ran at, while the IK body queued targets on it.
    pub solve_step: Option<PassStep>,
    /// How far the solved hips and each solved ankle stood from the targets the IK body queued
    /// for them in the last solve, metres.
    pub hips_gap_m: Option<f32>,
    pub ankle_gap_m: [Option<f32>; 2],
    /// How far each planted foot stood over the floor under the root at the last gate, metres.
    pub rise_m: [Option<f32>; 2],
}

/// What the IK body keeps between gates.
pub(crate) struct GateState {
    pub blend: IkBlend,
    pub contacts: FootContacts,
    pub rate: StepRate,
    pub hold: Option<Hold>,
    /// How long the movement task has moved a standing Rico without the stick.
    pub(crate) onset: WalkOnset,
    /// The feet's last world targets, faded out with the feet's weight after the idle.
    pub(crate) last_feet: [Option<FootPose>; 2],
    pub targets: Option<Targets>,
    pub status: IkStatus,
    /// The state and reason last logged.
    pub logged: Option<(IkState, Option<StandDown>)>,
    pub(crate) in_idle: bool,
    pub episode: Episode,
    pub climb: ClimbFeet,
    pub epoch: u64,
    pub snaps: u64,
    /// The targets the effectors queued on the pass in progress, for the check after its solve.
    pub(crate) applied: Option<Applied>,
    pub(crate) check: SolveCheck,
    /// What this gate read of the seeded pose for the IK body's recording event.
    pub(crate) pending_tick: Option<GateTick>,
    /// The step the `MAIN` solve latched just before it ran, for the check after it.
    pub(crate) pending_step: Option<PassStep>,
    /// The body over the last [`STEP_CONTEXT`] of standing, oldest first, for the step lines.
    recent: VecDeque<Recent>,
    /// The stick gait.
    pub(crate) gait: LiveGait,
    /// The feet whose contacts landed at the last gate.
    landed: [bool; 2],
    pub(crate) footfalls: Footfalls,
}

/// Where the body stood at one gate, for what it did before a step.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Recent {
    at: Stamp,
    root: Vec3,
    pelvis: Vec3,
    pelvis_yaw: f32,
}

/// What the body did over the [`STEP_CONTEXT`] before a step, and where the feet stood: the step
/// line's context.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct StepContext {
    /// How far the pelvis turned, degrees.
    turned_deg: f32,
    /// How far the pelvis and the root moved across the floor, metres.
    pelvis_moved_m: f32,
    root_moved_m: f32,
    /// How far each foot stood over the root's floor before the step, metres.
    rise_m: [Option<f32>; 2],
}

/// The seeded pose's points as the gate read them, for the IK body's recording event: model space.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct GateTick {
    pub fk_pelvis: Option<Vec3>,
    pub seeded_hips: Option<Vec3>,
    pub feet: [Option<Vec3>; 2],
    /// The FK body's weight against its fallback at this gate.
    pub estimate_weight: f32,
}

/// One spell of the standing body, for its summary in the log.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Episode {
    pub began: Option<Stamp>,
    pub steps: u64,
    pub handovers: u64,
    /// When the spell's state was last logged.
    pub logged_at: Option<Stamp>,
    /// The furthest the solved hips and a solved planted ankle stood from their targets, metres.
    pub(crate) worst_hips_gap_m: f32,
    pub(crate) worst_ankle_gap_m: f32,
}

/// A hand-over to the walk, held until Rico stands still again.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Hold {
    why: Handover,
    /// How long Rico has stood still since, seconds.
    still_s: f32,
}

impl GateState {
    pub(crate) const fn new() -> Self {
        Self {
            blend: IkBlend::new(),
            contacts: FootContacts::new(),
            rate: StepRate::new(),
            hold: None,
            onset: WalkOnset::new(),
            last_feet: [None; 2],
            targets: None,
            status: IkStatus {
                at: None,
                state: IkState::Unchanged,
                stand_down: None,
                case: Case::NotInHeadset,
                weights: IkWeights::ZERO,
                source: PelvisSource::Fallback,
                feet: [FootLabel::None; 2],
                planted: 0,
                steps: 0,
                steps_per_minute: 0.0,
                handovers: 0,
                missed: 0,
                last_step: None,
                pelvis_drop_m: 0.0,
                max_drop_m: 0.0,
                targets_queued: 0,
                hips_moved_m: 0.0,
                hips_held_deg: 0.0,
                braced: [false; 2],
                brace_moves: 0,
                on_moving_support: false,
                moving_landings: 0,
                moving_supports: 0,
                solve_step: None,
                hips_gap_m: None,
                ankle_gap_m: [None; 2],
                rise_m: [None; 2],
            },
            logged: None,
            in_idle: false,
            climb: ClimbFeet::new(),
            episode: Episode {
                began: None,
                steps: 0,
                handovers: 0,
                logged_at: None,
                worst_hips_gap_m: 0.0,
                worst_ankle_gap_m: 0.0,
            },
            epoch: 0,
            snaps: 0,
            applied: None,
            check: SolveCheck::new(),
            pending_tick: None,
            pending_step: None,
            recent: VecDeque::new(),
            gait: LiveGait::new(),
            landed: [false; 2],
            footfalls: Footfalls::new(),
        }
    }

    /// What this gate did with each foot, given how the gait draws them.
    fn foot_ticks(&self, gait: Option<&GaitDraw>) -> [FootTick; 2] {
        let held_weight = IK_BODY.get().footfalls.held_weight;
        let standing =
            self.status.state == IkState::Idle && self.status.weights.feet >= held_weight;
        let stepped = self.gait.landed();
        Side::BOTH.map(|side| {
            let i = side.index();
            let gait_holds = gait
                .and_then(|draw| draw.feet[i])
                .is_some_and(|foot| foot.weight >= held_weight);
            FootTick {
                held: standing || gait_holds,
                landed: (standing && self.landed[i]) || stepped[i],
            }
        })
    }

    /// Latch the `MAIN` solve's step, read just before the solve, for the check after it.
    pub(crate) fn latch_step(&mut self, raw: i32) {
        self.pending_step = Some(PassStep::from_raw(raw));
    }

    /// Take the targets, tick, and solve step latched for the pass in progress after its solve.
    pub(crate) fn take_pass(&mut self) -> (Option<Applied>, Option<GateTick>, Option<PassStep>) {
        (
            self.applied.take(),
            self.pending_tick.take(),
            self.pending_step.take(),
        )
    }

    /// The IK body queued nothing on the pass in progress: its solve has nothing of the IK body's
    /// to check.
    pub(crate) fn forget_solve(&mut self) {
        self.applied = None;
        self.pending_step = None;
        self.status.solve_step = None;
        self.status.hips_gap_m = None;
        self.status.ankle_gap_m = [None; 2];
    }

    /// Drop the contacts on a teleport or a recenter.
    fn check_resets(&mut self, now: Stamp) {
        let epoch = teleport::epoch();
        let snaps = grounded::status().snaps;
        if epoch == self.epoch && snaps == self.snaps {
            return;
        }
        let teleported = epoch != self.epoch;
        self.epoch = epoch;
        self.snaps = snaps;
        if teleported {
            probe::forget();
        }
        if self.in_idle {
            report("ik body", None, "the feet's contacts are dropped", || {
                Some(if teleported { "teleport" } else { "recenter" }.to_owned())
            });
            self.end_episode(now);
        }
        self.drop_contacts();
    }

    pub(crate) fn drop_contacts(&mut self) {
        self.contacts.reset();
        self.last_feet = [None; 2];
        self.recent.clear();
    }

    /// Log a change of the state or the reason the IK stands down.
    fn log_state(&mut self, state: IkState, reason: Option<StandDown>, case: Case) {
        if self.logged == Some((state, reason)) {
            return;
        }
        let first = self.logged.is_none();
        self.logged = Some((state, reason));
        if first && state == IkState::Unchanged {
            return;
        }
        let what = match state {
            IkState::Idle => "takes the standing body",
            IkState::Airborne => "takes the airborne body",
            IkState::Climb => "takes the climbing legs",
            IkState::Walk => "blends onto the walk",
            IkState::Settle => "holds the pelvis over the clip's feet",
            IkState::Clip | IkState::Unchanged => "stands down",
        };
        report("ik body", None, what, || {
            Some(format!(
                "{} ({})",
                reason.map_or("the estimate is fresh", StandDown::label),
                case.label()
            ))
        });
    }

    fn begin_episode(&mut self, now: Stamp) {
        self.in_idle = true;
        self.episode = Episode {
            began: Some(now),
            steps: 0,
            handovers: 0,
            logged_at: Some(now),
            worst_hips_gap_m: 0.0,
            worst_ankle_gap_m: 0.0,
        };
        self.status.max_drop_m = 0.0;
    }

    /// Log the standing body's state every [`STANDING_LOG`], for judging the controlled stand
    /// from the session log.
    fn log_standing(&mut self, now: Stamp, estimate_weight: f32) {
        if self
            .episode
            .logged_at
            .is_some_and(|at| now.saturating_duration_since(at) < STANDING_LOG)
        {
            return;
        }
        self.episode.logged_at = Some(now);
        let s = &self.status;
        tracing::info!(
            target: "body",
            left = s.feet[0].label(),
            right = s.feet[1].label(),
            planted = s.planted,
            steps = self.episode.steps,
            steps_per_minute = s.steps_per_minute,
            feet_weight = s.weights.feet,
            pelvis_drop_m = s.pelvis_drop_m,
            hips_moved_m = s.hips_moved_m,
            hips_held_deg = s.hips_held_deg,
            targets = s.targets_queued,
            solve_step = s.solve_step.map_or("none", PassStep::label),
            hips_gap_m = s.hips_gap_m,
            left_ankle_gap_m = s.ankle_gap_m[0],
            right_ankle_gap_m = s.ankle_gap_m[1],
            left_rise_m = s.rise_m[0],
            right_rise_m = s.rise_m[1],
            estimate_weight,
            moving_support = s.on_moving_support,
            pelvis_speed_mps = self.contacts.pelvis_velocity().length(),
            "ik body: standing",
        );
    }

    fn end_episode(&mut self, now: Stamp) {
        self.in_idle = false;
        let Some(began) = self.episode.began.take() else {
            return;
        };
        let seconds = now.saturating_duration_since(began).as_secs_f32();
        tracing::info!(
            target: "body",
            seconds,
            steps = self.episode.steps,
            steps_per_minute = if seconds > 0.0 {
                self.episode.steps as f32 * 60.0 / seconds
            } else {
                0.0
            },
            handovers = self.episode.handovers,
            max_pelvis_drop_m = self.status.max_drop_m,
            worst_hips_gap_m = self.episode.worst_hips_gap_m,
            worst_ankle_gap_m = self.episode.worst_ankle_gap_m,
            "ik body: the standing body ends",
        );
    }

    /// Step the feet's contacts in the world, and return each foot's world target. A foot not yet
    /// planted is planted where `drawn` has it, while the stick gait still draws the feet, and
    /// otherwise where the clip has it.
    fn step_contacts(
        &mut self,
        input: &GateInput<'_>,
        geometry: &Geometry,
        fk: &FkPose,
        drawn: Option<[FootPose; 2]>,
    ) -> [Option<FootPose>; 2] {
        let to_world = |p: Vec3| input.world.transform_point3(p);
        let body = &geometry.body;
        let pelvis = to_world(body.pelvis);
        let dt = input.dt;
        let hips = body.hips.map(to_world);
        let pelvis_yaw = line_yaw(hips[0], hips[1]).unwrap_or(geometry.world_yaw);
        let animated = [RigBone::LeftFoot, RigBone::RightFoot]
            .into_iter()
            .zip([RigBone::LeftToeBase, RigBone::RightToeBase])
            .map(|(ankle, toe)| {
                let a = to_world(input.animated.position(ankle));
                let t = to_world(input.animated.position(toe));
                FootPose {
                    ankle: a,
                    yaw: yaw_of(t - a).unwrap_or(pelvis_yaw),
                }
            });
        let animated: Vec<FootPose> = animated.collect();
        let animated = drawn.unwrap_or([animated[0], animated[1]]);
        let frame = ContactFrame {
            pelvis,
            pelvis_yaw,
            neck: to_world(input.model_neck),
            hips,
            leg_m: geometry.rico.leg,
            ankle_height_m: geometry.rico.ankle_height,
            root: input.world.w_axis.truncate(),
            stance: Stance {
                width_m: PROCEDURAL.get().stance.width_m,
                toe_out_deg: PROCEDURAL.get().stance.toe_out_deg,
            },
            animated,
            dt,
        };
        let context = self.remember(&frame, input.now);
        let out = self.contacts.update(
            &frame,
            &mut GameWorld { now: input.now },
            &input.config.contact,
            &RIG.get().core.contact,
        );
        self.status.rise_m = out.feet.map(|foot| match foot {
            FootTarget::Planted(pose) => Some(rise(&frame, pose)),
            _ => None,
        });
        let mut stepped = 0;
        for event in &out.events {
            self.note(event, fk, &context, &mut stepped);
        }
        self.rate.update(dt, stepped);
        self.status.steps = self.contacts.steps();
        self.status.steps_per_minute = self.rate.per_minute();
        if let Some(why) = out.handover {
            self.status.handovers += 1;
            self.episode.handovers += 1;
            self.hold = Some(Hold { why, still_s: 0.0 });
            report("ik body", None, "hands the legs to the walk", || {
                Some(format!(
                    "{}; the pelvis at {:.2} m/s",
                    why.label(),
                    self.contacts.pelvis_velocity().length()
                ))
            });
        }
        self.status.feet = out.feet.map(|f| FootLabel::of(&f));
        self.status.planted = out.planted();
        self.note_carrier();
        let feet = out.feet.map(|f| f.pose());
        if out.handover.is_none() {
            self.last_feet = feet;
        }
        feet
    }

    /// Note the support carrying the feet, and log a change between the world and a moving body.
    fn note_carrier(&mut self) {
        let moving = self
            .contacts
            .carrier()
            .is_some_and(|support| support != SupportId::WORLD);
        self.status.moving_supports = support::tracked();
        if moving != self.status.on_moving_support {
            self.status.on_moving_support = moving;
            if moving {
                self.status.moving_landings += 1;
            }
            report("ik body", None, "the feet's support changes", || {
                Some(if moving { "a moving body" } else { "the world" }.to_owned())
            });
        }
    }

    /// Note where the body stands in `frame` at `now`, and what it did over the last
    /// [`STEP_CONTEXT`], with where the feet stood at the last gate.
    fn remember(&mut self, frame: &ContactFrame, now: Stamp) -> StepContext {
        while self
            .recent
            .front()
            .is_some_and(|recent| now.saturating_duration_since(recent.at) > STEP_CONTEXT)
        {
            self.recent.pop_front();
        }
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let context = self
            .recent
            .front()
            .map_or_else(StepContext::default, |then| StepContext {
                turned_deg: wrap(frame.pelvis_yaw - then.pelvis_yaw).to_degrees(),
                pelvis_moved_m: flat(frame.pelvis - then.pelvis).length(),
                root_moved_m: flat(frame.root - then.root).length(),
                rise_m: [None; 2],
            });
        self.recent.push_back(Recent {
            at: now,
            root: frame.root,
            pelvis: frame.pelvis,
            pelvis_yaw: frame.pelvis_yaw,
        });
        StepContext {
            rise_m: self.status.rise_m,
            ..context
        }
    }

    /// Log a contact event, with what the body did before it in `context`, and count a step in
    /// `stepped`.
    fn note(
        &mut self,
        event: &ContactEvent,
        fk: &FkPose,
        context: &StepContext,
        stepped: &mut usize,
    ) {
        match *event {
            ContactEvent::Released {
                side,
                reason,
                length_m,
            } => {
                *stepped += 1;
                self.episode.steps += 1;
                self.status.last_step = Some((side, reason));
                report("ik body", None, "a foot steps", || {
                    Some(format!(
                        "{} foot, {}, {length_m:.2} m; {} over the root's floor; over the last \
                         second the pelvis turned {:.0} deg and moved {:.2} m, and the root moved \
                         {:.2} m; estimate weight {:.2}",
                        side.label(),
                        reason.label(),
                        context.rise_m[side.index()].map_or_else(
                            || "not planted".to_owned(),
                            |rise| format!("{rise:.2} m")
                        ),
                        context.turned_deg,
                        context.pelvis_moved_m,
                        context.root_moved_m,
                        fk.estimate_weight
                    ))
                });
            }
            ContactEvent::Narrowed {
                side,
                rise_m,
                narrowed_rise_m,
            } => {
                report(
                    "ik body",
                    None,
                    "a step's landing stood high, so it lands nearer the body",
                    || {
                        Some(format!(
                            "{} foot, {rise_m:.2} m over the root's floor, now \
                             {narrowed_rise_m:.2} m",
                            side.label()
                        ))
                    },
                );
            }
            ContactEvent::Missed { side } => {
                self.status.missed += 1;
                report("ik body", None, "a step's landing has no ground", || {
                    Some(format!("{} foot: unsupported", side.label()))
                });
            }
            ContactEvent::Lost { side } => {
                report("ik body", None, "a foot's support is gone", || {
                    Some(format!("{} foot: unsupported", side.label()))
                });
            }
            ContactEvent::Landed { side } => {
                self.landed[side.index()] = true;
                tracing::debug!(target: "body", foot = side.label(), "ik body: a foot lands");
            }
            ContactEvent::Acquired { side } => {
                tracing::debug!(target: "body", foot = side.label(), "ik body: a foot is planted");
            }
        }
    }
}

/// What the gate passes in.
pub(crate) struct GateInput<'a> {
    /// The clip's pose this tick, with the hips squared.
    pub animated: &'a RigPose,
    pub rig: &'a Rig,
    pub case: Case,
    /// Whether the active state is one of the standing idles.
    pub(crate) idle_state: bool,
    /// Whether the active state is a stop or a landing's settle ([`is_settle_state`]).
    pub(crate) settle_state: bool,
    /// Whether the active state is the aim strafe ([`is_strafe_state`]), whose clips step in the
    /// travel's direction themselves.
    pub(crate) strafe_state: bool,
    pub locomotion: LocomotionFrame,
    /// The player's neck pivot in Rico's model space: where the head bone goes.
    pub(crate) model_neck: Vec3,
    /// The character's world transform.
    pub world: Mat4,
    /// The weight the procedural torso is headed for: the seeded pose is written only while the
    /// torso is procedural, so the IK hands back with it.
    pub(crate) torso_target: f32,
    pub config: IkBodyConfig,
    /// The vehicle whose roof Rico stands on, if he does: the stick gait runs in its frame.
    pub(crate) roof: Option<Support>,
    pub dt: f32,
    pub now: Stamp,
}

/// What [`prepare`] hands back.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Prepared {
    /// The posture to solve the torso on, while the IK has any weight.
    pub pose: Option<RigPose>,
    /// The planted feet's weight against the clip's: the square stance yields by it.
    pub(crate) feet_weight: f32,
    /// The furthest the torso's solve twists the chest from the hips, radians, while the stick
    /// gait turns them.
    pub(crate) chest_limit: Option<f32>,
    /// What became of each foot, for its footfalls.
    pub(crate) feet: [FootTick; 2],
}

/// The targets [`prepare`] leaves for the effectors, in model space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Targets {
    pub weights: IkWeights,
    /// Each foot's ankle target and heading, while it has one.
    pub feet: [Option<FootPose>; 2],
    /// Whether each foot's target is planted in the standing body, rather than swinging or
    /// fading out of it.
    pub(crate) planted: [bool; 2],
    /// The knees' hints.
    pub knees: [Vec3; 2],
    /// The airborne legs' ankles, while in the air, and the hanging legs' while climbing.
    pub(crate) air_ankles: Option<[Vec3; 2]>,
    /// The braced feet's targets while climbing, with each brace's share against the hanging leg.
    pub braces: [Option<ModelBrace>; 2],
    /// The toe's height over the ankle's ground, and its reach ahead of the ankle, metres.
    pub toe_height_m: f32,
    pub(crate) toe_ahead_m: f32,
    /// The ankle's height over the ground, metres.
    pub ankle_height_m: f32,
    /// The clip's own ankle and toe of each foot, held on the ground where a foot has no target of
    /// its own while Rico stands or settles, and the game queued none.
    pub(crate) clip_feet: Option<[ClipFoot; 2]>,
    /// The stick gait's turn of the legs and the feet its stepper holds.
    pub(crate) gait: Option<GaitDraw>,
}

/// A foot of the clip's pose, model space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ClipFoot {
    pub ankle: Vec3,
    pub toe: Vec3,
}

/// Whether the body's rule state `state` (its name hash) is a stop or a landing's settle: the
/// states between the walk or the air and the standing idle, which Rico stands through on the
/// clip's feet.
pub(crate) fn is_settle_state(state: u32) -> bool {
    SETTLE_STATES.contains(state)
}

/// Whether the body's rule state `state` (its name hash) is the aim strafe, which blends the
/// game's directional walk and run clips by the travel's angle from the facing.
pub(crate) fn is_strafe_state(state: u32) -> bool {
    STRAFE_STATES.contains(state)
}

/// Classify the tick, step the contacts, and seed the IK pose into `input.animated`.
pub(crate) fn prepare(input: &GateInput<'_>) -> Prepared {
    let fk = fk::latest();
    let mut state = crate::controllers::body::ik_body::STATE.lock();
    let state = &mut *state;
    state.landed = [false; 2];
    state.check_resets(input.now);
    state.pending_tick = Some(GateTick {
        estimate_weight: fk.as_ref().map_or(0.0, |fk| fk.estimate_weight),
        ..GateTick::default()
    });
    let standing = matches!(state.status.state, IkState::Idle | IkState::Settle);
    let mut walk = WalkInput {
        hold: &mut state.hold,
        onset: &mut state.onset,
        standing,
    };
    let (target, reason) = classify(input, fk.as_ref(), &mut walk);
    state.log_state(target, reason, input.case);
    if reason == Some(StandDown::FirmRagdoll) && input.config.ragdoll_target {
        firm_ragdoll::publish_source(
            TargetBones::of(input.rig),
            fk.as_ref().and_then(|fk| ragdoll_legs(input, fk)),
            input.now,
        );
    }
    let tuning = &IK_BODY.get().gate;
    let weights = state
        .blend
        .step(target.weights(tuning.walk_weight), input.dt, tuning.blend_s);
    state.status.state = target;
    state.status.stand_down = reason;
    state.status.weights = weights;
    state.status.case = input.case;
    state.status.at = Some(input.now);
    let leaving = target != IkState::Idle;
    if leaving && state.in_idle {
        state.end_episode(input.now);
    }
    let gait_mode = gait_mode(input, target, reason);
    let support = state.gait.support(input.roof, input.now);
    let rico = RicoMeasures::of(input.rig);
    let Some(fk) = fk.filter(|_| weights.max() > 0.0) else {
        state.climb.stop(input.now);
        state.status.braced = [false; 2];
        state.drop_contacts();
        state.status.planted = 0;
        state.status.feet = [FootLabel::None; 2];
        // The gait needs neither the estimate nor the IK's weight: it turns the clip's own posture.
        let gait = state.gait.step(&GaitInput {
            mode: gait_mode,
            world: input.world,
            support,
            commanded: commanded(input),
            capped: input.config.stick_gait.backward_cap,
            posture: input.animated,
            held: None,
            planted: [false; 2],
            hold_at_stop: false,
            foot: rico.foot(),
            dt: input.dt,
            now: input.now,
        });
        publish_turn(gait.as_ref(), input.now);
        state.targets = gait.map(|draw| Targets {
            weights,
            feet: [None; 2],
            planted: [false; 2],
            knees: [Vec3::ZERO; 2],
            air_ankles: None,
            braces: [None; 2],
            toe_height_m: rico.toe_height,
            toe_ahead_m: rico.foot,
            ankle_height_m: rico.ankle_height,
            clip_feet: None,
            gait: Some(draw),
        });
        return Prepared {
            pose: gait.map(|draw| turned(input.animated, &draw)),
            feet_weight: 0.0,
            chest_limit: gait.map(|draw| draw.chest_limit),
            feet: state.foot_ticks(gait.as_ref()),
        };
    };
    let geometry = Geometry::of(input, &fk);
    // The braces last through the blend out of the climb, so the feet fade off the face.
    let climbing = target == IkState::Climb
        || (state.climb.active() && weights.feet > 0.0 && target != IkState::Idle);
    if !climbing {
        state.climb.stop(input.now);
    }
    let mut feet = state.last_feet;
    if target == IkState::Idle {
        if !state.in_idle {
            state.begin_episode(input.now);
        }
        let drawn = state.gait.drawn(input.world, support);
        feet = state.step_contacts(input, &geometry, &fk, drawn);
        let carrier = state.contacts.carrier();
        state.gait.note_carrier(carrier);
    } else if climbing || weights.feet <= 0.0 || target == IkState::Settle {
        // A settle stands on the clip's own feet, and the idle after it plants afresh.
        state.drop_contacts();
        feet = [None; 2];
    }
    let clip_feet = matches!(target, IkState::Idle | IkState::Settle).then(|| {
        [
            (RigBone::LeftFoot, RigBone::LeftToeBase),
            (RigBone::RightFoot, RigBone::RightToeBase),
        ]
        .map(|(ankle, toe)| ClipFoot {
            ankle: input.animated.position(ankle),
            toe: input.animated.position(toe),
        })
    });
    let to_model = input.world.inverse();
    let model_feet = feet.map(|foot| {
        foot.map(|pose| FootPose {
            ankle: to_model.transform_point3(pose.ankle),
            yaw: wrap(pose.yaw - geometry.world_yaw),
        })
    });
    let chest = chest_hold(input);
    state.status.hips_held_deg = chest
        .zip(seed::ik_frame(&geometry.body))
        .map_or(0.0, |(chest, frame)| chest.excess(frame).to_degrees())
        * weights.pelvis_orientation;
    let unseeded = seed::seed(input.animated, &geometry.body, &weights, chest, 0.0);
    // The pelvis comes down for the feet the IK holds: the planted ones, or the clip's own where a
    // foot has no target of its own.
    let held_ankles = [0, 1].map(|i| {
        model_feet[i]
            .map(|pose| pose.ankle)
            .or_else(|| clip_feet.map(|feet| feet[i].ankle))
    });
    let drop = seed::pelvis_drop(
        [
            unseeded.position(RigBone::LeftUpLeg),
            unseeded.position(RigBone::RightUpLeg),
        ],
        held_ankles,
        geometry.rico.leg,
        tuning.max_pelvis_drop_m,
    );
    let pose = seed::seed(input.animated, &geometry.body, &weights, chest, drop);
    // The standing body's feet, while it still draws them, for the gait to take them from.
    let held = match feet {
        [Some(left), Some(right)] if weights.feet > 0.0 && target != IkState::Idle => {
            Some([left.ankle, right.ankle])
        }
        _ => None,
    };
    let planted_full = Side::BOTH.map(|side| {
        target == IkState::Idle
            && weights.feet >= 1.0
            && state.status.feet[side.index()] == FootLabel::Planted
    });
    let gait = state.gait.step(&GaitInput {
        mode: gait_mode,
        world: input.world,
        support,
        commanded: commanded(input),
        capped: input.config.stick_gait.backward_cap,
        posture: &pose,
        held,
        planted: planted_full,
        hold_at_stop: input.case == Case::OnFoot && fk.source == PelvisSource::Estimate,
        foot: rico.foot(),
        dt: input.dt,
        now: input.now,
    });
    publish_turn(gait.as_ref(), input.now);
    let pose = gait.map_or(pose, |draw| turned(&pose, &draw));
    state.status.pelvis_drop_m = drop * weights.feet;
    state.status.max_drop_m = state.status.max_drop_m.max(state.status.pelvis_drop_m);
    state.status.source = fk.source;
    state.status.hips_moved_m = pose
        .position(RigBone::Hips)
        .distance(input.animated.position(RigBone::Hips));
    if state.in_idle {
        state.log_standing(input.now, fk.estimate_weight);
    }
    state.pending_tick = Some(GateTick {
        fk_pelvis: Some(geometry.body.pelvis),
        seeded_hips: Some(pose.position(RigBone::Hips)),
        feet: model_feet.map(|foot| foot.map(|pose| pose.ankle)),
        estimate_weight: fk.estimate_weight,
    });
    let seeded_hips = [
        pose.position(RigBone::LeftUpLeg),
        pose.position(RigBone::RightUpLeg),
    ];
    let air = (weights.air_legs > 0.0)
        .then(|| seed::ik_frame(&geometry.body))
        .flatten()
        .map(|frame| seed::air_legs(&geometry.body, frame, geometry.rico.leg, tuning.air_relax));
    // The knees hint along the estimate's thighs, or the air pose's in the air, from the seeded
    // hips at Rico's thigh length.
    let thigh_knees = air.map_or(geometry.body.knees, |[_, knees]| knees);
    let knees = [0, 1].map(|i| {
        let thigh = thigh_knees[i] - geometry.body.hips[i];
        seeded_hips[i] + thigh.normalize_or(Vec3::NEG_Y) * geometry.rico.thigh
    });
    // The air pose hangs from the seeded hips, which are the clip's where the IK does not move the
    // pelvis.
    let air_ankles =
        air.map(|[ankles, _]| [0, 1].map(|i| seeded_hips[i] + (ankles[i] - geometry.body.hips[i])));
    let braces = if climbing {
        let legs = ClimbLegs {
            world: &input.world,
            world_yaw: geometry.world_yaw,
            hips: seeded_hips,
            ankles: [
                pose.position(RigBone::LeftFoot),
                pose.position(RigBone::RightFoot),
            ],
            leg_m: geometry.rico.leg,
            thigh_m: geometry.rico.thigh,
            foot_m: geometry.rico.foot,
            ankle_height_m: geometry.rico.ankle_height,
            toe_height_m: geometry.rico.toe_height,
        };
        state
            .climb
            .step(&legs, &IK_BODY.get().brace, input.dt, input.now)
    } else {
        [None; 2]
    };
    state.status.braced = state.climb.braced();
    state.status.brace_moves = state.climb.moves;
    let planted = Side::BOTH.map(|side| {
        target == IkState::Idle && state.status.feet[side.index()] == FootLabel::Planted
    });
    state.targets = Some(Targets {
        weights,
        feet: model_feet,
        planted,
        knees,
        air_ankles,
        braces,
        toe_height_m: geometry.rico.toe_height,
        toe_ahead_m: geometry.rico.foot,
        ankle_height_m: geometry.rico.ankle_height,
        clip_feet,
        gait,
    });
    Prepared {
        pose: Some(pose),
        feet_weight: weights.feet,
        chest_limit: gait.map(|draw| draw.chest_limit),
        feet: state.foot_ticks(gait.as_ref()),
    }
}

/// What the stick gait does this tick: it runs on the walk, through a stop's settle, without an
/// estimate on foot, and on a vehicle's roof; it hands its feet to the standing body when the IK
/// takes it; and it lets the legs go back to the game everywhere else, and while it is switched off.
fn gait_mode(input: &GateInput<'_>, target: IkState, reason: Option<StandDown>) -> GaitMode {
    if !input.config.stick_gait.enabled
        || !scheme::is_controllers()
        || firm_ragdoll::owns_legs()
        || input.strafe_state
    {
        return GaitMode::Releases;
    }
    match input.case {
        Case::StuntStanding => GaitMode::Runs,
        Case::OnFoot => match (target, reason) {
            (IkState::Walk | IkState::Settle, _) => GaitMode::Runs,
            (IkState::Unchanged, Some(StandDown::NoEstimate)) => GaitMode::Runs,
            (IkState::Idle, _) => GaitMode::HandsToStanding,
            _ => GaitMode::Releases,
        },
        _ => GaitMode::Releases,
    }
}

/// The stick locomotion's velocity while it drives the body this tick.
fn commanded(input: &GateInput<'_>) -> Option<Vec2> {
    input
        .locomotion
        .velocity
        .filter(|_| input.locomotion.fresh(input.now))
}

/// `pose` turned by the gait's `draw` about the vertical through its hips, and lowered for the feet
/// its stepper holds.
fn turned(pose: &RigPose, draw: &GaitDraw) -> RigPose {
    let mut turned = *pose;
    turned.rotate_about(RigBone::Hips, draw.turn, draw.pivot);
    turned.translate(RigBone::Hips, Vec3::NEG_Y * draw.drop_m);
    if turned.is_finite() { turned } else { *pose }
}

/// The chest heading the torso's solve twists toward this tick, model space, and the yaw's clamp of
/// the chest from the legs, which the seeded hips are held within.
fn chest_hold(input: &GateInput<'_>) -> Option<ChestHold> {
    let (_, rotation, _) = input.world.to_scale_rotation_translation();
    torso_turn(rotation).map(|heading| ChestHold {
        heading,
        clamp: RIG.get().yaw.chest_clamp_deg.to_radians(),
    })
}

/// The IK body's legs for the firm ragdoll's muscle target: the air pose the airborne body would
/// give them, in model space, while the estimate is fresh.
fn ragdoll_legs(input: &GateInput<'_>, fk: &FkPose) -> Option<IkLegs> {
    if fk.source != PelvisSource::Estimate {
        return None;
    }
    let geometry = Geometry::of(input, fk);
    let frame = seed::ik_frame(&geometry.body)?;
    let [ankles, knees] = seed::air_legs(
        &geometry.body,
        frame,
        geometry.rico.leg,
        IK_BODY.get().gate.air_relax,
    );
    Some(IkLegs {
        hips: geometry.body.hips,
        knees,
        ankles,
    })
}

/// What the gate keeps of the walk between ticks, for [`classify`].
struct WalkInput<'a> {
    /// The hand-over to the walk the feet made, held until Rico stands still again.
    hold: &'a mut Option<Hold>,
    onset: &'a mut WalkOnset,
    /// Whether the IK held the standing body or a settle on the last tick.
    standing: bool,
}

/// The state the tick asks for, and why the IK stands down from the standing body if it does.
fn classify(
    input: &GateInput<'_>,
    fk: Option<&FkPose>,
    walk: &mut WalkInput<'_>,
) -> (IkState, Option<StandDown>) {
    let hold = &mut *walk.hold;
    let unchanged = |reason| (IkState::Unchanged, Some(reason));
    if !scheme::is_controllers() {
        return unchanged(StandDown::Gamepad);
    }
    if firm_ragdoll::owns_legs() {
        return unchanged(StandDown::FirmRagdoll);
    }
    // The braces need no estimate: without one the hanging legs hang straight from the fallback.
    if input.case == Case::HandClimb {
        *hold = None;
        return (IkState::Climb, None);
    }
    if !fk.is_some_and(|fk| fk.source == PelvisSource::Estimate) {
        return unchanged(StandDown::NoEstimate);
    }
    if input.case != Case::OnFoot {
        *walk.onset = WalkOnset::new();
    }
    match input.case {
        Case::OnFoot => {
            let still = input.locomotion.standing_still();
            let motion = motion(&input.locomotion);
            if let Some(held) = hold {
                if still && !grounded_stepping() {
                    held.still_s += input.dt;
                } else {
                    held.still_s = 0.0;
                }
                if held.still_s < IK_BODY.get().gate.resume_s {
                    return (IkState::Walk, Some(StandDown::HandedOver(held.why)));
                }
                *hold = None;
            }
            let tuning = &IK_BODY.get().gate;
            let walks = walk
                .onset
                .walks(motion, walk.standing, input.dt, tuning.walk_onset_s);
            if !input.locomotion.fresh(input.now) {
                (IkState::Clip, Some(StandDown::NoMovementTask))
            } else if let Some(motion) = motion.filter(|_| walks) {
                (IkState::Walk, Some(StandDown::Walking(motion)))
            } else if input.settle_state {
                (IkState::Settle, None)
            } else if !input.idle_state {
                (IkState::Clip, Some(StandDown::NotIdle))
            } else {
                (IkState::Idle, None)
            }
        }
        Case::Jump | Case::Flight if input.torso_target > 0.0 => {
            *hold = None;
            (IkState::Airborne, None)
        }
        Case::Jump | Case::Flight => (IkState::Clip, Some(StandDown::Case(input.case))),
        Case::AuthoredMotion | Case::HitReaction => {
            (IkState::Clip, Some(StandDown::Case(input.case)))
        }
        case => {
            *hold = None;
            unchanged(StandDown::Case(case))
        }
    }
}

/// What moves Rico on foot this tick, `None` while he stands still: the player's stick first, then
/// the body rig's committed step, then the movement task's own velocity.
fn motion(locomotion: &LocomotionFrame) -> Option<Motion> {
    if locomotion.standing_still() {
        None
    } else if locomotion.stick.length() >= LOCOMOTION.get().stick.still_stick {
        Some(Motion::Stick)
    } else if grounded_stepping() {
        Some(Motion::RigStep)
    } else {
        Some(Motion::Task)
    }
}

/// Whether the grounded rig's step drive walks Rico after the neck: a physical walk.
fn grounded_stepping() -> bool {
    grounded::status()
        .latest
        .is_some_and(|(frame, _)| frame.output.phase.steps())
}

/// The tick's geometry: the FK body in model space and the measurements of Rico's skeleton.
struct Geometry {
    body: ModelBody,
    rico: RicoMeasures,
    /// The character's heading in the world.
    world_yaw: f32,
}

impl Geometry {
    fn of(input: &GateInput<'_>, fk: &FkPose) -> Self {
        let (_, rotation, _) = input.world.to_scale_rotation_translation();
        let model_from_room = (rotation.inverse() * body_rotation()).normalize();
        let rico = RicoMeasures::of(input.rig);
        let ratio = |rico: f32, player: f32| {
            let r = rico / player;
            if r.is_finite() && r > 0.0 { r } else { 1.0 }
        };
        let proportions = Proportions {
            spine: ratio(rico.spine, fk.skeleton.spine_length()),
            legs: ratio(rico.leg, fk.skeleton.leg_length()),
        };
        Self {
            body: seed::to_model(&fk.body, input.model_neck, model_from_room, proportions),
            rico,
            world_yaw: yaw_of(rotation * Vec3::NEG_Z).unwrap_or(0.0),
        }
    }
}

/// Rico's skeleton's measurements, from its reference pose.
#[derive(Debug, Copy, Clone, PartialEq)]
struct RicoMeasures {
    /// From the hips to the head bone, metres.
    spine: f32,
    /// From the hip joint to the ankle with the knee straight, metres.
    leg: f32,
    /// From the hip joint to the knee, metres.
    thigh: f32,
    /// From the ankle to the toe's joint across the ground, metres.
    foot: f32,
    /// The ankle's height over the ground, metres.
    ankle_height: f32,
    /// The toe joint's height over the ground, metres.
    toe_height: f32,
}

impl RicoMeasures {
    /// The feet's measures the stick gait places its feet by.
    fn foot(&self) -> FootMeasures {
        FootMeasures {
            toe_ahead_m: self.foot,
            toe_height_m: self.toe_height,
            ankle_height_m: self.ankle_height,
            thigh_m: self.thigh,
            leg_m: self.leg,
        }
    }

    fn of(rig: &Rig) -> Self {
        let at = |bone: RigBone| rig.reference[bone.index()].translation;
        let thigh = at(RigBone::LeftUpLeg).distance(at(RigBone::LeftLeg));
        let shin = at(RigBone::LeftLeg).distance(at(RigBone::LeftFoot));
        let ankle = at(RigBone::LeftFoot);
        let toe = at(RigBone::LeftToeBase);
        let foot = Vec2::new(toe.x - ankle.x, toe.z - ankle.z).length();
        let toe_height = IK_BODY.get().gate.toe_height_m;
        let valid = |v: f32, fallback: f32, min: f32, max: f32| {
            if v.is_finite() && (min..=max).contains(&v) {
                v
            } else {
                fallback
            }
        };
        Self {
            spine: valid(
                at(RigBone::Head).distance(at(RigBone::Hips)),
                0.62,
                0.3,
                1.2,
            ),
            leg: valid(thigh + shin, 0.85, 0.4, 1.4),
            thigh: valid(thigh, 0.42, 0.2, 0.7),
            foot: valid(foot, 0.14, 0.05, 0.3),
            ankle_height: valid(ankle.y - toe.y + toe_height, 0.09, 0.04, 0.16),
            toe_height,
        }
    }
}

/// The stops and the landings' settles of Rico's base graph: the move states' stops and stop turns
/// (`docs/engine/character/animation-graph.md`, "Reaching the idle"), and the landings' idles. The
/// fast fall's kneel and the hard landing are not settles, since they do not stand.
static SETTLE_STATES: LazyLock<StateSet> = LazyLock::new(|| {
    StateSet::new([
        "S_WALK_STOP",
        "S_RUN_STOP",
        "S_WALK_TO_STOP_TURN_0",
        "S_RUN_TO_STOP_TURN_0",
        "S_LAND_IDLE_0",
        "S_LAND_IDLE_90L",
        "S_LAND_IDLE_90R",
        "S_LAND_IDLE_180L",
        "S_LAND_IDLE_180R",
    ])
});

/// The aim strafe of Rico's base graph (`docs/engine/character/animation-graph.md`), whose
/// directional clips the stick gait leaves alone.
static STRAFE_STATES: LazyLock<StateSet> = LazyLock::new(|| StateSet::new(["S_MOVE_AIM_STRAFE"]));

/// How often the standing body's state is logged while it lasts.
const STANDING_LOG: Duration = Duration::from_secs(10);

/// How far back a step line looks at what the body did before the step.
const STEP_CONTEXT: Duration = Duration::from_secs(1);

/// The world as the contact model asks of it at `now`: each support's frame from its last snapshot
/// ([`support`]), and the ground probed through the mailbox ([`probe`]).
struct GameWorld {
    now: Stamp,
}

impl Surroundings for GameWorld {
    fn frame(&self, support: SupportId) -> Option<SupportFrame> {
        support::frame(support, self.now)
    }

    fn probe(&mut self, side: Side, at: Vec2, near: f32) -> Probe {
        probe::ask(side, at, near)
    }
}

#[cfg(test)]
mod tests {
    use jc3vr_core::hash::hashlittle;

    use super::*;

    #[test]
    fn the_stops_and_the_soft_landings_settle_and_the_kneel_does_not() {
        let settles = |name: &str| is_settle_state(hashlittle(name.as_bytes()));
        for name in [
            "S_RUN_STOP",
            "S_RUN_TO_STOP_TURN_0",
            "S_LAND_IDLE_0",
            "S_LAND_IDLE_180R",
        ] {
            assert!(settles(name), "{name}");
        }
        for name in [
            "S_IDLE",
            "S_LAND_FAST_FALL",
            "S_LAND_HARD",
            "S_MOVE_NON_COMBAT",
        ] {
            assert!(!settles(name), "{name}");
        }
    }

    #[test]
    fn every_stand_down_has_a_label() {
        for reason in [
            StandDown::Gamepad,
            StandDown::FirmRagdoll,
            StandDown::NoEstimate,
            StandDown::Walking(Motion::Stick),
            StandDown::Walking(Motion::RigStep),
            StandDown::Walking(Motion::Task),
            StandDown::HandedOver(Handover::BothFeet),
            StandDown::NotIdle,
            StandDown::NoMovementTask,
            StandDown::Case(Case::Swimming),
            StandDown::NotWritten,
        ] {
            assert!(!reason.label().is_empty());
        }
    }
}
