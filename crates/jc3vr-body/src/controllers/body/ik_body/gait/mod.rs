//! The stick gait in the game (`docs/mod/body/ik-body.md`, "The stick gait"): the legs turned
//! toward the stick's travel and stepped sideways and backward ([`body_rig::stick_gait`]), run at
//! the IK body's solve gate on the walk, through a stop's settle, and on a vehicle's roof.
//!
//! Each gate the gait reads the travel of Rico's root over what he stands on (the world, or the
//! vehicle whose roof he walks), his facing, the head's heading, and the clip's ankles from the
//! posture before it is turned, all in that support's frame, so that a moving roof carries the
//! planted feet. It hands back a turn of the posture about the vertical through the hips, which
//! carries the clip's legs and the game's own foot targets round with it, and HumanIK targets for
//! the feet the stepper holds. The procedural torso twists the chest back toward the player's
//! torso from the turned hips, held to the gait's `torso_limit_deg`, and the head makes up the
//! rest.
//!
//! On the ground each step's landing is probed through the feet's mailbox ([`probe`]) and lands on
//! the answer; on a roof it lands level with the root, on the stunt area.
//!
//! When Rico stops, the standing body plants the feet where the gait left them: the gait hands the
//! contact model its drawn feet as the clip's, and holds the stepper's until the standing body has
//! planted each at full weight. When the gait stops while Rico still moves (a jump, a vault), the
//! legs ease back to the game over `live.release_s`.

pub mod tuning;

use std::time::Duration;

use body_rig::{
    contact::{FootPose, Probe},
    math::{
        Side,
        angle::{direction, head_heading, wrap, yaw_of},
    },
    stick_gait::{Band, GaitFrame, GaitOutput, GaitTuning, Handover, Holder, StepCause, StickGait},
};
use glam::{Mat4, Quat, Vec2, Vec3};
use jc3vr_core::published::Stamp;
use jc3vr_view::headpose::body_relative_rotation;

use crate::{
    controllers::{
        body::{
            ik_body::{gait::tuning::STICK_GAIT, probe},
            procedural::{rig::RigBone, solver::pose::RigPose, tuning::PROCEDURAL},
        },
        telemetry::{record, report},
    },
    tuning::FRESHNESS,
};

/// What the gait does at a gate.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub enum GaitMode {
    /// Off, or holding nothing.
    #[default]
    Off,
    /// Stepping the legs with the travel.
    Runs,
    /// Rico stopped: the stepper's feet stand where they are until the standing body plants them.
    HandsToStanding,
    /// The gait stopped while Rico still moved: the legs ease back to the game.
    Releases,
}

impl GaitMode {
    pub fn label(self) -> &'static str {
        match self {
            GaitMode::Off => "off",
            GaitMode::Runs => "runs",
            GaitMode::HandsToStanding => "hands to the standing body",
            GaitMode::Releases => "releases",
        }
    }
}

/// What the gait did at its last gate, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct GaitStatus {
    pub at: Option<Stamp>,
    pub mode: GaitMode,
    /// Whether Rico stands on a vehicle, whose frame the gait runs in.
    pub on_roof: bool,
    /// The share of the gait's legs against the game's, `0..=1`.
    pub weight: f32,
    pub speed_mps: f32,
    /// The travel's turn from the facing, degrees.
    pub travel_deg: f32,
    pub band: Option<Band>,
    pub holder: Option<Holder>,
    /// The legs' turn from the facing, degrees.
    pub legs_turn_deg: f32,
    /// The turn from the legs to the head taken by the chest and by the neck, degrees.
    pub chest_deg: f32,
    pub neck_deg: f32,
    /// The stepper's steps by why they were taken, since the session began.
    pub steps: u64,
    pub leash_steps: u64,
    /// How many times the stepper took the feet.
    pub engagements: u64,
    /// Whether each foot's landing stands on probed ground.
    pub probed: [bool; 2],
}

impl GaitStatus {
    /// Whether the gait ran at a gate recently before `now`.
    pub fn fresh(&self, now: Stamp) -> bool {
        FRESHNESS.get().body.gate_ms.window().holds(self.at, now)
    }
}

/// The gait's draw for one gate, in Rico's model space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct GaitDraw {
    /// The posture's turn about the vertical through `pivot`: the clip's legs, and the game's own
    /// foot targets, turn with it.
    pub turn: Quat,
    pub pivot: Vec3,
    /// The feet the stepper holds, with their weight against the game's.
    pub feet: [Option<GaitFoot>; 2],
    /// The furthest the chest twists from the turned hips, radians.
    pub chest_limit: f32,
}

/// A foot the stepper holds: its ankle, toe, and knee hint, model space.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct GaitFoot {
    pub ankle: Vec3,
    pub toe: Vec3,
    pub knee: Vec3,
    pub weight: f32,
}

/// The vehicle Rico stands on: the gait's frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Support {
    /// The vehicle's address, to tell one vehicle from the next.
    pub id: usize,
    /// Its world transform at the end of the simulation step.
    pub transform: Mat4,
}

/// What the gate gives the gait.
pub(crate) struct GaitInput<'a> {
    pub mode: GaitMode,
    /// The character's world transform.
    pub world: Mat4,
    pub support: Option<Support>,
    /// The stick locomotion's velocity, world `(x, z)`, on the ground while it drives the body:
    /// the gait's travel there. Otherwise the gait measures the root's travel over its support.
    pub commanded: Option<Vec2>,
    /// The posture before the gait turns it, model space.
    pub posture: &'a RigPose,
    /// Where the standing body draws the feet in the world while it still holds them.
    pub held: Option<[Vec3; 2]>,
    /// Whether the standing body has planted each foot at full weight.
    pub planted: [bool; 2],
    /// Whether the standing body will take the stepper's feet where they stand once Rico stops,
    /// so the stepper keeps them through the stop rather than handing them back to the clip.
    pub hold_at_stop: bool,
    pub foot: FootMeasures,
    pub dt: f32,
    pub now: Stamp,
}

/// Rico's feet, from his skeleton.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct FootMeasures {
    /// From the ankle to the toe's joint across the ground, the toe joint's height over the
    /// ground, the ankle's height over it, and the thigh's length, metres.
    pub toe_ahead_m: f32,
    pub toe_height_m: f32,
    pub ankle_height_m: f32,
    pub thigh_m: f32,
}

/// The gait between gates.
pub(crate) struct LiveGait {
    gait: StickGait,
    mode: GaitMode,
    /// The support the gait last ran on, and the root in its frame.
    support: Option<usize>,
    last_root: Option<Vec3>,
    /// The root's smoothed velocity over its support, `(x, z)`.
    velocity: Vec2,
    last: Option<GaitOutput>,
    /// Where each foot's landing was last probed (support frame), and the ground found there.
    asked: [Option<Vec2>; 2],
    ground: [Option<(Vec2, f32)>; 2],
    /// How long the stepper's feet have been held for the standing body, or eased out.
    held_s: f32,
    /// The share of the last turn and the stepper's feet still drawn while the gait lets go.
    fade: f32,
    band_held: Option<(Band, f32)>,
    logged_band: Option<Band>,
    summary: Summary,
    pub status: GaitStatus,
}

impl LiveGait {
    pub(crate) const fn new() -> Self {
        Self {
            gait: StickGait::new(),
            mode: GaitMode::Off,
            support: None,
            last_root: None,
            velocity: Vec2::ZERO,
            last: None,
            asked: [None; 2],
            ground: [None; 2],
            held_s: 0.0,
            fade: 0.0,
            band_held: None,
            logged_band: None,
            summary: Summary::new(),
            status: GaitStatus {
                at: None,
                mode: GaitMode::Off,
                on_roof: false,
                weight: 0.0,
                speed_mps: 0.0,
                travel_deg: 0.0,
                band: None,
                holder: None,
                legs_turn_deg: 0.0,
                chest_deg: 0.0,
                neck_deg: 0.0,
                steps: 0,
                leash_steps: 0,
                engagements: 0,
                probed: [false; 2],
            },
        }
    }

    /// Where the gait draws the feet in the world, as the standing body should plant them: the
    /// stepper's, and the turned clip's for the feet the clip holds. `None` while the gait holds
    /// nothing.
    pub(crate) fn drawn(&self, world: Mat4, support: Option<Support>) -> Option<[FootPose; 2]> {
        let last = self.last.filter(|_| self.fade > 0.0)?;
        if last.stepper_feet == [false; 2] {
            return None;
        }
        let to_world = support.map_or(Mat4::IDENTITY, |s| s.transform);
        let facing = facing_in(&to_world, world);
        let toe_out = PROCEDURAL.get().stance.toe_out_deg.to_radians();
        Some(Side::BOTH.map(|side| FootPose {
            ankle: to_world.transform_point3(last.ankles[side.index()]),
            yaw: wrap(last.legs - facing.local + facing.world - side.across() * toe_out),
        }))
    }

    /// Advance the gait by one gate and say how it draws the legs.
    pub(crate) fn step(&mut self, input: &GaitInput<'_>) -> Option<GaitDraw> {
        let file = STICK_GAIT.get();
        let support = input.support.map_or(Mat4::IDENTITY, |s| s.transform);
        let to_local = support.inverse();
        let model_to_local = to_local * input.world;
        let root = model_to_local.transform_point3(Vec3::ZERO);
        let dt = input.dt.max(0.0);
        let support_id = input.support.map(|s| s.id);
        self.status.on_roof = input.support.is_some();
        self.status.at = Some(input.now);

        // The travel over the support: a change of support or a jump of the root starts over.
        let travelled = self.last_root.replace(root).map(|last| flat(root - last));
        let changed = self.support != support_id;
        self.support = support_id;
        let jumped = travelled.is_some_and(|moved| {
            dt > 0.0 && moved.length() > file.live.max_travel_mps * dt.max(MIN_TRAVEL_DT_S)
        });
        if changed || jumped {
            self.restart(if changed {
                "the support changed"
            } else {
                "the root jumped"
            });
            self.velocity = Vec2::ZERO;
        } else if let Some(moved) = travelled.filter(|_| dt > 0.0) {
            let blend = (dt / (file.live.velocity_smoothing_s + dt)).clamp(0.0, 1.0);
            let velocity = moved / dt;
            if velocity.is_finite() {
                self.velocity += (velocity - self.velocity) * blend;
            }
        }

        let mode = self.settle_mode(input.mode);
        self.status.mode = mode;
        let pivot = input.posture.position(RigBone::Hips);
        let facing = facing_in(&support, input.world);
        let draw = match mode {
            GaitMode::Off => None,
            GaitMode::Runs => self.run(input, &file.gait, &model_to_local, facing, pivot),
            GaitMode::HandsToStanding | GaitMode::Releases => {
                self.let_go(input, file, &model_to_local, pivot)
            }
        };
        self.status.weight = draw.map_or(0.0, |draw| {
            draw.feet.iter().flatten().map(|foot| foot.weight).fold(
                if draw.turn == Quat::IDENTITY {
                    0.0
                } else {
                    1.0
                },
                f32::max,
            )
        });
        draw
    }

    /// The mode the gate asks for, given what the gait still holds: a gait asked to let go that
    /// holds nothing is off.
    fn settle_mode(&mut self, asked: GaitMode) -> GaitMode {
        let holds = self.last.is_some() && self.fade > 0.0;
        let mode = match asked {
            GaitMode::Runs => GaitMode::Runs,
            GaitMode::HandsToStanding | GaitMode::Releases if holds => asked,
            _ => GaitMode::Off,
        };
        if mode != self.mode {
            if self.mode == GaitMode::Runs {
                self.held_s = 0.0;
                self.summary.end();
            }
            // Running again, the gait takes the legs afresh where they are drawn: its stepper's
            // feet may have been planted elsewhere by the standing body since, and its turn eased
            // out.
            if matches!(mode, GaitMode::Off | GaitMode::Runs) {
                self.restart_quietly();
            }
            self.mode = mode;
        }
        mode
    }

    fn run(
        &mut self,
        input: &GaitInput<'_>,
        tuning: &GaitTuning,
        model_to_local: &Mat4,
        facing: Facing,
        pivot: Vec3,
    ) -> Option<GaitDraw> {
        let local_to_model = model_to_local.inverse();
        let ankle = |bone| model_to_local.transform_point3(input.posture.position(bone));
        let floor = model_to_local.transform_point3(Vec3::new(pivot.x, 0.0, pivot.z));
        let targets = self
            .last
            .and_then(|last| last.stepper)
            .map(|step| step.targets);
        let ground = Side::BOTH.map(|side| {
            let i = side.index();
            let (at, height) = self.ground[i]?;
            let target = targets?[i];
            (at.distance(flat(target)) <= STICK_GAIT.get().live.probe_within_m).then_some(height)
        });
        self.status.probed = ground.map(|g| g.is_some());
        let head = body_relative_rotation();
        let to_local = *model_to_local * input.world.inverse();
        let held = input
            .held
            .map(|feet| feet.map(|at| to_local.transform_point3(at)));
        let frame = GaitFrame {
            dt_s: input.dt.max(0.0),
            root: floor,
            velocity: input
                .commanded
                .filter(|v| v.is_finite() && input.support.is_none())
                .unwrap_or(self.velocity),
            facing: facing.local,
            head: wrap(facing.local + head_heading(head).unwrap_or(0.0)),
            clip_ankles: [ankle(RigBone::LeftFoot), ankle(RigBone::RightFoot)],
            held: held.filter(|_| !self.gait.stepping()),
            ground,
            hold_at_stop: input.hold_at_stop,
        };
        let out = self.gait.advance(&frame, tuning);
        self.fade = 1.0;
        self.last = Some(out);
        self.note(&out, input.now, tuning);
        if input.support.is_none() {
            self.probe(&out, input);
        }
        self.record(&out);

        let turn = Quat::from_rotation_y(out.clip_turn);
        let turned = Turned { pivot, turn };
        let feet = Side::BOTH.map(|side| {
            let i = side.index();
            out.stepper_feet[i].then(|| {
                let placed = Placed {
                    side,
                    ankle: local_to_model.transform_point3(out.ankles[i]),
                    legs_turn: out.clip_turn,
                    knee_way: local_to_model.transform_vector3(out.knees[i]),
                };
                foot(input, placed, turned, 1.0)
            })
        });
        let idle = out.clip_turn.abs() < IDLE_TURN_RAD && out.stepper_feet == [false; 2];
        (!idle).then_some(GaitDraw {
            turn,
            pivot,
            feet,
            chest_limit: tuning.torso_limit_deg.to_radians(),
        })
    }

    /// Stand the stepper's feet where they are, while the standing body plants them or while the
    /// legs ease back to the game, and ease the turn out.
    fn let_go(
        &mut self,
        input: &GaitInput<'_>,
        file: &tuning::StickGaitTuning,
        model_to_local: &Mat4,
        pivot: Vec3,
    ) -> Option<GaitDraw> {
        let last = self.last?;
        let dt = input.dt.max(0.0);
        self.held_s += dt;
        self.fade = (self.fade - dt / file.live.release_s).max(0.0);
        let local_to_model = model_to_local.inverse();
        let standing = self.mode == GaitMode::HandsToStanding;
        let turn_share = self.fade;
        let turn_angle = last.clip_turn * turn_share;
        let turn = Quat::from_rotation_y(turn_angle);
        let feet = Side::BOTH.map(|side| {
            let i = side.index();
            if !last.stepper_feet[i] {
                return None;
            }
            let weight = if standing {
                let handed = input.planted[i] || self.held_s >= file.live.seed_hold_s;
                if handed { 0.0 } else { 1.0 }
            } else {
                self.fade
            };
            (weight > 0.0).then(|| {
                let placed = Placed {
                    side,
                    ankle: local_to_model.transform_point3(last.ankles[i]),
                    legs_turn: last.clip_turn,
                    knee_way: local_to_model.transform_vector3(last.knees[i]),
                };
                foot(input, placed, Turned { pivot, turn }, weight)
            })
        });
        if feet.iter().all(Option::is_none) && turn_share <= 0.0 {
            self.fade = 0.0;
            return None;
        }
        // The stepper's feet stay drawn while the standing body takes them, whatever the fade.
        if standing && feet.iter().any(Option::is_some) {
            self.fade = self.fade.max(f32::EPSILON);
        }
        Some(GaitDraw {
            turn,
            pivot,
            feet,
            chest_limit: file.gait.torso_limit_deg.to_radians(),
        })
    }

    /// Probe the ground under each swinging foot's landing, once it has moved `probe_every_m` from
    /// where it was last probed, and keep the answers.
    fn probe(&mut self, out: &GaitOutput, input: &GaitInput<'_>) {
        let live = &STICK_GAIT.get().live;
        let Some(step) = out.stepper else {
            self.asked = [None; 2];
            return;
        };
        let near = input.world.w_axis.y;
        for side in Side::BOTH {
            let i = side.index();
            if step.planted[i] {
                continue;
            }
            let target = flat(step.targets[i]);
            let ask = match self.asked[i] {
                Some(at) if at.distance(target) <= live.probe_every_m => at,
                _ => target,
            };
            self.asked[i] = Some(ask);
            match probe::ask(side, ask, near) {
                Probe::Hit(ground) => self.ground[i] = Some((ask, ground.height)),
                Probe::Miss => self.ground[i] = None,
                Probe::Pending => {}
            }
        }
    }

    /// Note the gait's state changes in the log and its summary.
    fn note(&mut self, out: &GaitOutput, now: Stamp, tuning: &GaitTuning) {
        let dt = self.summary.tick(now);
        self.status.speed_mps = out.speed;
        self.status.travel_deg = out.travel.to_degrees();
        self.status.band = Some(out.band);
        self.status.holder = Some(out.holder());
        self.status.legs_turn_deg = out.clip_turn.to_degrees();
        self.status.chest_deg = out.twist.chest.to_degrees();
        self.status.neck_deg = out.twist.neck.to_degrees();
        let moving = out.speed > tuning.stand_mps;
        self.summary.add(out, moving, dt, tuning);
        for landing in out.stepper.iter().flat_map(|step| step.landed).flatten() {
            self.status.steps += 1;
            if landing.cause == StepCause::Leash {
                self.status.leash_steps += 1;
            }
        }
        match out.handover {
            Some(Handover::Engaged) => {
                self.status.engagements += 1;
                report(
                    "ik body",
                    None,
                    "stick gait: the stepper takes the feet",
                    || {
                        Some(format!(
                            "{} band, {:.1} m/s, travel {:.0} deg from the facing, legs turned {:.0} \
                         deg",
                            out.band.label(),
                            out.speed,
                            out.travel.to_degrees(),
                            out.clip_turn.to_degrees()
                        ))
                    },
                );
            }
            Some(Handover::Released) => {
                let why = if !moving {
                    "Rico stands"
                } else if out.speed >= tuning.stepper_max_mps {
                    "running"
                } else {
                    "the travel is near the legs' forward"
                };
                report(
                    "ik body",
                    None,
                    "stick gait: the stepper hands the feet back",
                    || {
                        Some(format!(
                            "{why}; {} band, {:.1} m/s, legs turned {:.0} deg",
                            out.band.label(),
                            out.speed,
                            out.clip_turn.to_degrees()
                        ))
                    },
                );
            }
            None => {}
        }
        // A band is logged once it has held a moment, so a stick wavering at a band's edge does
        // not fill the log.
        if moving {
            let held = match self.band_held {
                Some((band, s)) if band == out.band => s + dt,
                _ => 0.0,
            };
            self.band_held = Some((out.band, held));
            if held >= BAND_HOLD_S && self.logged_band != Some(out.band) {
                self.logged_band = Some(out.band);
                report(
                    "ik body",
                    None,
                    "stick gait: the travel's band changes",
                    || {
                        Some(format!(
                            "{} band, {:.1} m/s, travel {:.0} deg, legs turned {:.0} deg, held by \
                         the {}",
                            out.band.label(),
                            out.speed,
                            out.travel.to_degrees(),
                            out.clip_turn.to_degrees(),
                            out.holder().label()
                        ))
                    },
                );
            }
        }
        self.summary.log(now);
    }

    /// The gait's frame, recorded while it runs: the stream the analysis replays against.
    fn record(&self, out: &GaitOutput) {
        record("ik body", None, "stick gait", || {
            let step = out.stepper;
            Some(format!(
                "band={} holder={} speed_mps={:.2} travel_deg={:.1} legs_deg={:.1} chest_deg={:.1} \
                 neck_deg={:.1} stepper=[{},{}] phase={:.2} stride_m={:.2} probed=[{},{}] \
                 ankles=[{:.3},{:.3},{:.3};{:.3},{:.3},{:.3}] roof={}",
                out.band.label(),
                out.holder().label(),
                out.speed,
                out.travel.to_degrees(),
                out.clip_turn.to_degrees(),
                out.twist.chest.to_degrees(),
                out.twist.neck.to_degrees(),
                out.stepper_feet[0],
                out.stepper_feet[1],
                step.map_or(0.0, |s| s.phase),
                step.map_or(0.0, |s| s.stride_m),
                self.status.probed[0],
                self.status.probed[1],
                out.ankles[0].x,
                out.ankles[0].y,
                out.ankles[0].z,
                out.ankles[1].x,
                out.ankles[1].y,
                out.ankles[1].z,
                self.status.on_roof,
            ))
        });
    }

    /// Start over: the core forgets its turn and its stepper, and the feet go back to the game.
    fn restart(&mut self, why: &'static str) {
        if self.gait.stepping() || self.last.is_some_and(|last| last.clip_turn.abs() > 0.1) {
            report("ik body", None, "stick gait: starts over", || {
                Some(why.to_owned())
            });
        }
        self.restart_quietly();
    }

    fn restart_quietly(&mut self) {
        self.gait = StickGait::new();
        self.last = None;
        self.fade = 0.0;
        self.asked = [None; 2];
        self.ground = [None; 2];
        self.band_held = None;
        self.logged_band = None;
    }
}

/// A foot the stepper holds, as drawn: where, on legs turned how far from the facing, and the way
/// its knee points, model space.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Placed {
    side: Side,
    ankle: Vec3,
    legs_turn: f32,
    knee_way: Vec3,
}

/// The posture's turn about the vertical through `pivot`.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Turned {
    pivot: Vec3,
    turn: Quat,
}

/// The targets of the foot `placed`, under the posture turned by `turned`, at `weight`: the toe
/// ahead of the ankle along the legs, turned out as the stance turns it, and the knee hinted ahead
/// of the turned hip the way the stepper points it.
fn foot(input: &GaitInput<'_>, placed: Placed, turned: Turned, weight: f32) -> GaitFoot {
    let measures = input.foot;
    let toe_out = PROCEDURAL.get().stance.toe_out_deg.to_radians();
    let yaw = placed.legs_turn - placed.side.across() * toe_out;
    let ground = placed.ankle.y - measures.ankle_height_m;
    let ahead = direction(yaw) * measures.toe_ahead_m;
    let toe = Vec3::new(
        placed.ankle.x + ahead.x,
        ground + measures.toe_height_m,
        placed.ankle.z + ahead.z,
    );
    let up_leg = match placed.side {
        Side::Left => RigBone::LeftUpLeg,
        Side::Right => RigBone::RightUpLeg,
    };
    let hip = turned.pivot + turned.turn * (input.posture.position(up_leg) - turned.pivot);
    let way = Vec3::new(placed.knee_way.x, 0.0, placed.knee_way.z)
        .normalize_or(direction(placed.legs_turn));
    let knee =
        hip + way * STICK_GAIT.get().gait.stepper.knee_hint_m + Vec3::NEG_Y * measures.thigh_m;
    GaitFoot {
        ankle: placed.ankle,
        toe,
        knee,
        weight,
    }
}

/// Rico's facing in the world and in the support's frame.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Facing {
    world: f32,
    local: f32,
}

/// Rico's facing, from the character's world transform `world`, in the world and in the frame of
/// the support at `support`.
fn facing_in(support: &Mat4, world: Mat4) -> Facing {
    let forward = world.transform_vector3(Vec3::NEG_Z);
    let local = support.inverse().transform_vector3(forward);
    Facing {
        world: yaw_of(forward).unwrap_or(0.0),
        local: yaw_of(local).unwrap_or(0.0),
    }
}

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// A turn this small with the clip holding both feet changes nothing, radians.
const IDLE_TURN_RAD: f32 = 1.0e-3;

/// The shortest tick the root's travel is judged over, so that a tiny step does not make a small
/// move look like a jump, seconds.
const MIN_TRAVEL_DT_S: f32 = 1.0 / 30.0;

/// How long a band must hold before its change is logged, seconds.
const BAND_HOLD_S: f32 = 0.3;

/// How often the gait's summary is logged while it runs.
const SUMMARY_LOG: Duration = Duration::from_secs(10);

/// The gait's spell, for the ten-second summary in the log.
struct Summary {
    began: Option<Stamp>,
    logged_at: Option<Stamp>,
    last: Option<Stamp>,
    /// Seconds moving in each band, and held by the clip, the stepper, and a hand-over.
    bands_s: [f32; 3],
    holders_s: [f32; 3],
    steps: u64,
    leash_steps: u64,
    most_twist_deg: f32,
    strained_s: f32,
}

impl Summary {
    const fn new() -> Self {
        Self {
            began: None,
            logged_at: None,
            last: None,
            bands_s: [0.0; 3],
            holders_s: [0.0; 3],
            steps: 0,
            leash_steps: 0,
            most_twist_deg: 0.0,
            strained_s: 0.0,
        }
    }

    /// The time since the last tick, starting a spell on the first.
    fn tick(&mut self, now: Stamp) -> f32 {
        if self.began.is_none() {
            *self = Self::new();
            self.began = Some(now);
            self.logged_at = Some(now);
        }
        let dt = self.last.replace(now).map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        dt.min(MAX_SUMMARY_DT_S)
    }

    fn add(&mut self, out: &GaitOutput, moving: bool, dt: f32, tuning: &GaitTuning) {
        if !moving {
            return;
        }
        let band = Band::ALL.iter().position(|b| *b == out.band).unwrap_or(0);
        self.bands_s[band] += dt;
        let holder = match out.holder() {
            Holder::Clip => 0,
            Holder::Stepper => 1,
            Holder::Handover => 2,
        };
        self.holders_s[holder] += dt;
        for landing in out.stepper.iter().flat_map(|step| step.landed).flatten() {
            self.steps += 1;
            if landing.cause == StepCause::Leash {
                self.leash_steps += 1;
            }
        }
        self.most_twist_deg = self.most_twist_deg.max(out.twist.total.abs().to_degrees());
        if out.twist.neck_strained(tuning) {
            self.strained_s += dt;
        }
    }

    /// Log the summary every [`SUMMARY_LOG`] of a spell.
    fn log(&mut self, now: Stamp) {
        if self
            .logged_at
            .is_some_and(|at| now.saturating_duration_since(at) < SUMMARY_LOG)
        {
            return;
        }
        self.logged_at = Some(now);
        self.write("ik body: stick gait");
    }

    /// End the spell, logging what is left of it.
    fn end(&mut self) {
        if self.began.take().is_some() && self.bands_s.iter().sum::<f32>() > 0.0 {
            self.write("ik body: stick gait's spell ends");
        }
        self.last = None;
    }

    fn write(&mut self, message: &'static str) {
        tracing::info!(
            target: "body",
            forward_s = self.bands_s[0],
            side_s = self.bands_s[1],
            back_s = self.bands_s[2],
            clip_s = self.holders_s[0],
            stepper_s = self.holders_s[1],
            handover_s = self.holders_s[2],
            steps = self.steps,
            leash_steps = self.leash_steps,
            most_twist_deg = self.most_twist_deg,
            neck_strained_s = self.strained_s,
            "{message}",
        );
        self.bands_s = [0.0; 3];
        self.holders_s = [0.0; 3];
        self.steps = 0;
        self.leash_steps = 0;
        self.most_twist_deg = 0.0;
        self.strained_s = 0.0;
    }
}

/// The longest gap between ticks the summary counts, seconds: a pause is not time spent walking.
const MAX_SUMMARY_DT_S: f32 = 0.25;
