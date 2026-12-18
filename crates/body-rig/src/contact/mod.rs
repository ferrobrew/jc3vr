//! The foot contact model: each foot planted on a support, swinging to a planned landing, or
//! unsupported, and the rules that release a planted foot into a step (`docs/mod/body/ik-body.md`,
//! "Feet").
//!
//! A planted foot is a pose in its support's frame, with the support's identity, so it stays put
//! however the pelvis moves, and a support that moves carries it. A foot is released into a step
//! only by an explicit rule ([`rules`]): the hip carried out of the leg's reach, the pelvis twisted
//! over the feet past a threshold for a while, the centre of mass out of the support polygon by a
//! margin, the root carried past a tolerance by something other than the player, or a foot left off
//! its stance spot for a while once the body has come to rest. One foot swings at a time,
//! alternating, to where the pelvis puts its hip plus the stance's width and toe-out, probed for the
//! ground there ([`swing`]). A missed probe leaves the foot unsupported, never planted.
//!
//! When both feet would have to move at once, or a step would be longer than a step, or the body
//! outruns a swinging foot, the movement is a walk rather than a step: the model drops its contacts
//! and signals a hand-over ([`Handover`]) for the caller to give the legs to the game's walk.
//!
//! A foot raised more than a threshold over the floor the root stands on (a rock or a ledge the body
//! has moved off) steps too, and a step whose landing stands that high looks once more for lower
//! ground nearer the pelvis and lands on whichever stands nearer the root's floor ([`swing`]), so a
//! player standing upright on rough ground keeps nearly straight legs where the ground allows.
//!
//! The root counts as carried away only by its own travel away from the pelvis's floor point, net of
//! its travel back: the rig following the player brings it toward the pelvis, and a player leaning
//! moves the pelvis, not the root. Travel while no foot is planted does not count.
//!
//! A planted foot and a swing are held in their support's frame ([`support`]), so a moving deck
//! carries them, and the body standing on it is carried too: the pelvis's velocity and the root's
//! travel that the rules read are taken relative to the support carrying the body, so a deck's
//! speed is neither a walk nor the root carried away.
//!
//! The model works in any frame with +Y up in which the supports' frames are given: the body crate
//! uses the game world, in Rico's metres.

mod rate;
mod rules;
mod support;
mod swing;
#[cfg(test)]
mod tests;

use glam::{Vec2, Vec3};

pub use crate::contact::{
    rate::StepRate,
    rules::{outside_support, rise, support_points},
    support::{SupportFrame, SupportId, SupportMotion},
    swing::Swing,
};
use crate::{
    contact::{
        rules::{Need, RuleMemory, needs},
        swing::{Landing, Plan, plan},
    },
    math::{
        Side,
        angle::{right, wrap},
    },
};

/// A foot's pose: the ankle, and the heading the foot points along.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct FootPose {
    pub ankle: Vec3,
    pub yaw: f32,
}

impl FootPose {
    /// The ankle's floor point, `(x, z)`.
    pub fn flat(&self) -> Vec2 {
        Vec2::new(self.ankle.x, self.ankle.z)
    }

    fn is_finite(&self) -> bool {
        self.ankle.is_finite() && self.yaw.is_finite()
    }
}

/// The ground a probe found.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Ground {
    /// The ground's height under the probed point.
    pub height: f32,
    pub support: SupportId,
}

/// A ground probe's answer.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum Probe {
    Hit(Ground),
    /// No ground within reach under the point.
    Miss,
    /// Asked for; the answer comes on a later frame.
    Pending,
}

/// What the model asks of the world around the feet.
pub trait Surroundings {
    /// The frame of `support` now, or `None` once it is gone.
    fn frame(&self, support: SupportId) -> Option<SupportFrame>;

    /// The ground under `at` (`(x, z)`) for the foot `side`, near the height `near`.
    fn probe(&mut self, side: Side, at: Vec2, near: f32) -> Probe;
}

/// Why a foot stepped.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Release {
    /// The pelvis carried the hip out of the leg's reach.
    Reach,
    /// The pelvis twisted over the feet past the threshold for the hold.
    Twist,
    /// The centre of mass left the support polygon by the margin.
    CentreOfMass,
    /// Something other than the player carried the root past the tolerance.
    RootMoved,
    /// The foot stood raised over the root's floor for a while.
    Raised,
    /// The foot stood off its stance spot for a while.
    Tidy,
    /// The other foot just stepped and left this one off its stance spot.
    FollowUp,
}

impl Release {
    pub fn label(self) -> &'static str {
        match self {
            Release::Reach => "out of reach",
            Release::Twist => "twist",
            Release::CentreOfMass => "centre of mass",
            Release::RootMoved => "root moved",
            Release::Raised => "too high",
            Release::Tidy => "off its stance",
            Release::FollowUp => "follow-up",
        }
    }
}

/// Why the model handed the legs to the game's walk.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Handover {
    /// Both feet had to move at once while the pelvis moved at a walk.
    BothFeet,
    /// The step needed was longer than the longest step.
    StepTooLong,
    /// The pelvis carried the planted foot's hip past its reach while the other foot swung.
    Outrun,
}

impl Handover {
    pub fn label(self) -> &'static str {
        match self {
            Handover::BothFeet => "both feet at once",
            Handover::StepTooLong => "step too long",
            Handover::Outrun => "outrun",
        }
    }
}

/// What happened to a foot this frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum ContactEvent {
    /// Planted where it stood, from unsupported.
    Acquired { side: Side },
    /// Released into a step.
    Released {
        side: Side,
        reason: Release,
        /// How far the step goes, metres.
        length_m: f32,
    },
    /// Planted at the end of a step.
    Landed { side: Side },
    /// A step's landing stood high over the root's floor, and lower ground nearer the pelvis took
    /// its place: the first landing's height over the root's floor, and the one taken, metres.
    Narrowed {
        side: Side,
        rise_m: f32,
        narrowed_rise_m: f32,
    },
    /// The step's landing has no ground: the foot is unsupported.
    Missed { side: Side },
    /// The foot's support is gone: the foot is unsupported.
    Lost { side: Side },
}

/// The stance a step lands in: the square stance's settings.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Stance {
    /// How far apart the ankles stand, metres.
    pub width_m: f32,
    /// How far each foot turns out from the pelvis's heading, degrees.
    pub toe_out_deg: f32,
}

/// The contact model's tuning.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ContactTuning {
    /// How long a step's swing takes, seconds.
    pub step_s: f32,
    /// How high the swing lifts the foot at its middle, metres.
    pub arc_m: f32,
    /// The share of the leg's straight length past which the hip is out of the leg's reach: a
    /// little over one, since a player standing tall has the hips at the legs' full length over
    /// the ankles, and the caller lowers the drawn pelvis to keep a reaching leg on its foot.
    pub reach_share: f32,
    /// How far the caller lowers the drawn pelvis to keep a reaching leg on its foot before the
    /// reach rule counts the hip out of reach, metres: the hip is measured that much lower. A
    /// player standing tall stands the hips a little over the legs' straight length, and the
    /// estimate's pelvis bobs a centimetre or two with the head.
    pub reach_drop_m: f32,
    /// How far the pelvis twists over the feet before the twist counts, degrees.
    pub twist_deg: f32,
    /// How long the twist must hold before a foot steps, seconds.
    pub twist_hold_s: f32,
    /// How far outside the support polygon the centre of mass goes before a foot steps, metres.
    pub com_margin_m: f32,
    /// The share of the way from the pelvis to the neck the centre of mass stands, horizontally.
    pub com_neck_share: f32,
    /// How far something other than the player may carry the root before a foot steps, metres.
    pub root_tolerance_m: f32,
    /// How far a foot may stand off its stance spot before it tidies, metres...
    pub tidy_m: f32,
    /// ...or how far it may turn off the stance's heading, degrees...
    pub tidy_deg: f32,
    /// ...for this long, seconds.
    pub tidy_s: f32,
    /// How far ahead of the stance spot a step lands, as a share of the pelvis's travel over the
    /// step's swing.
    pub lead: f32,
    /// The longest step; a longer one hands over to the walk, metres.
    pub max_step_m: f32,
    /// The pelvis's speed past which two feet moving at once are a walk, metres per second.
    pub walk_speed_mps: f32,
    /// How far past its reach a planted foot's hip may be carried while the other swings before
    /// the body has outrun the step, metres.
    pub outrun_m: f32,
    /// The foot's length from the ankle to the toe, for the support polygon, metres.
    pub foot_m: f32,
    /// How long a step waits at its landing for the probe's answer before the foot counts as
    /// unsupported, seconds.
    pub landing_wait_s: f32,
}

impl ContactTuning {
    pub const fn new() -> Self {
        Self {
            step_s: 0.3,
            arc_m: 0.07,
            reach_share: 1.02,
            reach_drop_m: 0.1,
            twist_deg: 65.0,
            twist_hold_s: 0.8,
            com_margin_m: 0.15,
            com_neck_share: 0.3,
            root_tolerance_m: 0.2,
            tidy_m: 0.3,
            tidy_deg: 25.0,
            tidy_s: 4.0,
            lead: 0.5,
            max_step_m: 0.6,
            walk_speed_mps: 0.8,
            outrun_m: 0.1,
            foot_m: 0.18,
            landing_wait_s: 0.2,
        }
    }
}

impl Default for ContactTuning {
    fn default() -> Self {
        Self::new()
    }
}

/// How the feet keep contact with the ground and when the second foot follows the first.
///
/// The contact model's tuning from the file, beside the settings' [`ContactTuning`].
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ContactFileTuning {
    /// The smoothing time of the pelvis's velocity, seconds.
    pub velocity_smoothing_s: f32,
    /// How far behind the ankle the heel reaches, for the support polygon, metres: a generic
    /// anthropometric figure.
    pub heel_m: f32,
    /// How far out of place the other foot must be, as a share of the tidy-up step's distance or
    /// angle, to step at once after one foot lands.
    pub follow_up_share: f32,
    /// How far above the floor Rico stands on a planted foot may stand before it steps back down,
    /// metres: past it, a player standing straight sees one knee bent deep.
    ///
    /// Over the root's floor, and over where the foot landed if it found no lower ground there.
    /// Also the height past which a step's landing looks once more nearer the pelvis.
    pub rise_m: f32,
    /// How long a foot must stand that high before it steps, seconds.
    pub rise_s: f32,
    /// How far toward the pelvis a step whose landing stands that high looks again for lower
    /// ground, as a share of the way from its stance spot.
    pub narrow_share: f32,
}

/// The settings' and the file's tuning together, as the rules read them.
#[derive(Debug, Copy, Clone)]
pub(crate) struct Rules<'a> {
    pub tuning: &'a ContactTuning,
    pub file: &'a ContactFileTuning,
}

/// One frame's inputs, in the model's frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ContactFrame {
    /// The pelvis.
    pub pelvis: Vec3,
    /// The pelvis's heading.
    pub pelvis_yaw: f32,
    /// The neck pivot, for the centre of mass.
    pub neck: Vec3,
    /// The hip joints, left then right.
    pub hips: [Vec3; 2],
    /// How far from the hip the ankle reaches with the knee straight, metres.
    pub leg_m: f32,
    /// How far the ankle stands over the ground, metres.
    pub ankle_height_m: f32,
    /// The character's root. Its travel that neither the pelvis made nor the feet's support
    /// carried is something other than the player moving the body: the stick, a shove.
    pub root: Vec3,
    pub stance: Stance,
    /// Where the animation has each foot now, left then right: an unsupported foot is planted
    /// where it stands.
    pub animated: [FootPose; 2],
    pub dt: f32,
}

/// Where a foot goes this frame, in the model's frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum FootTarget {
    Planted(FootPose),
    /// On its arc, `progress` of the way, `0..=1`.
    Swinging {
        pose: FootPose,
        progress: f32,
    },
    Unsupported,
}

impl FootTarget {
    pub fn pose(&self) -> Option<FootPose> {
        match *self {
            FootTarget::Planted(pose) | FootTarget::Swinging { pose, .. } => Some(pose),
            FootTarget::Unsupported => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            FootTarget::Planted(_) => "planted",
            FootTarget::Swinging { .. } => "swinging",
            FootTarget::Unsupported => "unsupported",
        }
    }
}

/// One frame's result.
#[derive(Debug, Clone, PartialEq)]
pub struct ContactOutput {
    pub feet: [FootTarget; 2],
    /// The walk took over this frame: the contacts are dropped.
    pub handover: Option<Handover>,
    pub events: Vec<ContactEvent>,
}

impl ContactOutput {
    /// How many feet are planted.
    pub fn planted(&self) -> usize {
        self.feet
            .iter()
            .filter(|f| matches!(f, FootTarget::Planted(_)))
            .count()
    }
}

/// A foot's state.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum FootState {
    Planted {
        /// The pose in the support's frame.
        local: FootPose,
        support: SupportId,
    },
    Swinging(Swing),
    Unsupported,
}

/// The two feet and the timers of the rules that release them.
#[derive(Debug, Clone, PartialEq)]
pub struct FootContacts {
    feet: [FootState; 2],
    /// The rules' timers, the feet's landings, and the root's drift.
    memory: RuleMemory,
    /// The foot that stepped last.
    last_stepped: Option<Side>,
    /// The foot to step at once after the other landed, if it is off its stance spot.
    follow_up: Option<Side>,
    steps: u64,
    /// The root and the pelvis last frame, for their travel.
    last: Option<Travel>,
    /// The support carrying the body last frame, and its frame then.
    carrier: Option<(SupportId, SupportFrame)>,
    /// The pelvis's horizontal velocity relative to its carrier, smoothed, `(x, z)`.
    velocity: Vec2,
}

/// Where the root and the pelvis were.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Travel {
    root: Vec3,
    pelvis: Vec3,
}

impl FootContacts {
    pub const fn new() -> Self {
        Self {
            feet: [FootState::Unsupported, FootState::Unsupported],
            memory: RuleMemory::new(),
            last_stepped: None,
            follow_up: None,
            steps: 0,
            last: None,
            carrier: None,
            velocity: Vec2::ZERO,
        }
    }

    /// Drop every contact: a teleport, a recenter, a change of mode, or a hand-over. The feet
    /// are acquired afresh where they stand on the next frame the model runs.
    pub fn reset(&mut self) {
        *self = Self {
            steps: self.steps,
            ..Self::new()
        };
    }

    /// Steps taken since the model was made.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    pub fn state(&self, side: Side) -> &FootState {
        &self.feet[side.index()]
    }

    /// The pelvis's horizontal velocity relative to the support carrying the body, `(x, z)`,
    /// metres per second: what the walk's speed and a step's lead read.
    pub fn pelvis_velocity(&self) -> Vec2 {
        self.velocity
    }

    /// The support carrying the body: the planted feet's, or a swinging foot's.
    pub fn carrier(&self) -> Option<SupportId> {
        self.carrier.map(|(support, _)| support)
    }

    /// Advance one frame with the settings' `tuning` and the file's `file`.
    pub fn update(
        &mut self,
        frame: &ContactFrame,
        world: &mut impl Surroundings,
        tuning: &ContactTuning,
        file: &ContactFileTuning,
    ) -> ContactOutput {
        let dt = if frame.dt.is_finite() {
            frame.dt.max(0.0)
        } else {
            0.0
        };
        let mut events = Vec::new();
        self.travel(frame, world, dt, file.velocity_smoothing_s);
        let mut poses = self.resolve(world, &mut events);
        let rules = Rules { tuning, file };
        self.advance_swings(frame, world, rules, dt, &mut poses, &mut events);
        self.acquire(frame, world, &mut poses, &mut events);
        if let Some(handover) = self.release(frame, world, rules, dt, &mut poses, &mut events) {
            self.reset();
            return ContactOutput {
                feet: [FootTarget::Unsupported; 2],
                handover: Some(handover),
                events,
            };
        }
        self.carrier = self.carrying_support(world);
        let feet = Side::BOTH.map(
            |side| match (&self.feet[side.index()], poses[side.index()]) {
                (FootState::Planted { .. }, Some(pose)) => FootTarget::Planted(pose),
                (FootState::Swinging(swing), Some(pose)) => FootTarget::Swinging {
                    pose,
                    progress: swing.progress(),
                },
                _ => FootTarget::Unsupported,
            },
        );
        ContactOutput {
            feet,
            handover: None,
            events,
        }
    }

    /// Take the root's and the pelvis's travel since the last frame, less what the carrier's
    /// motion carried them: the pelvis's own velocity, smoothed over `smoothing_s` seconds, and how
    /// far the root's own travel has carried it away from the pelvis ([`carried_away`]), taken only
    /// while a foot stands: a root that catches up with the pelvis while the feet are still being
    /// planted has carried nothing away.
    fn travel(
        &mut self,
        frame: &ContactFrame,
        world: &impl Surroundings,
        dt: f32,
        smoothing_s: f32,
    ) {
        let now = Travel {
            root: frame.root,
            pelvis: frame.pelvis,
        };
        if !(now.root.is_finite() && now.pelvis.is_finite()) {
            self.last = None;
            return;
        }
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let carried = |point: Vec3| match self.carrier {
            Some((support, before)) => world
                .frame(support)
                .filter(SupportFrame::is_finite)
                .map_or(Vec3::ZERO, |frame| frame.carry(&before, point)),
            None => Vec3::ZERO,
        };
        let root = now.root - last.root - carried(now.root);
        let pelvis = now.pelvis - last.pelvis - carried(now.pelvis);
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let standing = self
            .feet
            .iter()
            .any(|foot| !matches!(foot, FootState::Unsupported));
        let away = carried_away(flat(last.root - last.pelvis), flat(root), flat(pelvis));
        if standing && away.is_finite() {
            self.memory.drift = (self.memory.drift + away).max(0.0);
        }
        if dt > 0.0 {
            let blend = (dt / (smoothing_s + dt)).clamp(0.0, 1.0);
            let velocity = flat(pelvis) / dt;
            if velocity.is_finite() {
                self.velocity += (velocity - self.velocity) * blend;
            }
        }
    }

    /// The support the body stands on: the first planted foot's, or a swinging foot's, with its
    /// frame now.
    fn carrying_support(&self, world: &impl Surroundings) -> Option<(SupportId, SupportFrame)> {
        let planted = self.feet.iter().find_map(|foot| match foot {
            FootState::Planted { support, .. } => Some(*support),
            _ => None,
        });
        let swinging = || {
            self.feet.iter().find_map(|foot| match foot {
                FootState::Swinging(swing) => Some(swing.support),
                _ => None,
            })
        };
        let support = planted.or_else(swinging)?;
        let frame = world.frame(support).filter(SupportFrame::is_finite)?;
        Some((support, frame))
    }

    /// Each planted foot in the model's frame, through its support's frame; a foot whose support
    /// is gone is unsupported.
    fn resolve(
        &mut self,
        world: &impl Surroundings,
        events: &mut Vec<ContactEvent>,
    ) -> [Option<FootPose>; 2] {
        Side::BOTH.map(|side| {
            let foot = &mut self.feet[side.index()];
            match *foot {
                FootState::Planted { local, support } => {
                    match world.frame(support).filter(SupportFrame::is_finite) {
                        Some(frame) => Some(frame.to_model(local)),
                        None => {
                            *foot = FootState::Unsupported;
                            events.push(ContactEvent::Lost { side });
                            None
                        }
                    }
                }
                FootState::Swinging(_) | FootState::Unsupported => None,
            }
        })
    }

    /// Carry each swing along its arc, and plant it at its landing, or leave it unsupported where
    /// the landing has no ground.
    fn advance_swings(
        &mut self,
        frame: &ContactFrame,
        world: &mut impl Surroundings,
        rules: Rules,
        dt: f32,
        poses: &mut [Option<FootPose>; 2],
        events: &mut Vec<ContactEvent>,
    ) {
        for side in Side::BOTH {
            let FootState::Swinging(mut swing) = self.feet[side.index()] else {
                continue;
            };
            let Some(support) = world.frame(swing.support).filter(SupportFrame::is_finite) else {
                self.feet[side.index()] = FootState::Unsupported;
                events.push(ContactEvent::Lost { side });
                continue;
            };
            if swing.landing == Landing::Pending {
                let to = support.to_model(swing.to);
                let probe = world.probe(side, to.flat(), to.ankle.y);
                swing.answer(probe, &support, frame, rules.file);
            }
            if let Some(nearer) = swing.narrowing_at() {
                let nearer = support.to_model(nearer);
                let probe = world.probe(side, nearer.flat(), nearer.ankle.y);
                if let Some((rise_m, narrowed_rise_m)) =
                    swing.answer_narrowed(probe, &support, frame)
                {
                    events.push(ContactEvent::Narrowed {
                        side,
                        rise_m,
                        narrowed_rise_m,
                    });
                }
            }
            swing.advance(dt);
            if !swing.arrived() {
                poses[side.index()] = Some(support.to_model(swing.pose()));
                self.feet[side.index()] = FootState::Swinging(swing);
                continue;
            }
            match swing.landing {
                Landing::Known(ground) => {
                    match world.frame(ground.support).filter(SupportFrame::is_finite) {
                        Some(landing) => {
                            let pose = support.to_model(swing.to);
                            self.feet[side.index()] = FootState::Planted {
                                local: landing.to_local(pose),
                                support: ground.support,
                            };
                            poses[side.index()] = Some(pose);
                            self.memory.drift = 0.0;
                            self.memory.twist_held = 0.0;
                            self.memory.tidy_held = [0.0; 2];
                            self.memory.rise_held = [0.0; 2];
                            // A landing that stands high found no lower ground: it steps again
                            // only once the root has dropped the threshold further below it.
                            let landed = rise(frame, pose);
                            self.memory.landed_rise[side.index()] = if landed > rules.file.rise_m {
                                landed
                            } else {
                                0.0
                            };
                            events.push(ContactEvent::Landed { side });
                            if !matches!(
                                swing.reason,
                                Release::Tidy | Release::FollowUp | Release::Raised
                            ) {
                                self.follow_up = Some(side.other());
                            }
                        }
                        None => {
                            self.feet[side.index()] = FootState::Unsupported;
                            events.push(ContactEvent::Lost { side });
                        }
                    }
                }
                Landing::Pending if swing.waited < rules.tuning.landing_wait_s => {
                    poses[side.index()] = Some(support.to_model(swing.pose()));
                    self.feet[side.index()] = FootState::Swinging(swing);
                }
                Landing::Pending | Landing::Missed => {
                    self.feet[side.index()] = FootState::Unsupported;
                    events.push(ContactEvent::Missed { side });
                }
            }
        }
    }

    /// Plant each unsupported foot where the animation has it, on the ground under it.
    fn acquire(
        &mut self,
        frame: &ContactFrame,
        world: &mut impl Surroundings,
        poses: &mut [Option<FootPose>; 2],
        events: &mut Vec<ContactEvent>,
    ) {
        for side in Side::BOTH {
            if self.feet[side.index()] != FootState::Unsupported {
                continue;
            }
            let animated = frame.animated[side.index()];
            if !animated.is_finite() {
                continue;
            }
            let Probe::Hit(ground) = world.probe(side, animated.flat(), animated.ankle.y) else {
                continue;
            };
            let Some(support) = world.frame(ground.support).filter(SupportFrame::is_finite) else {
                continue;
            };
            let pose = FootPose {
                ankle: Vec3::new(
                    animated.ankle.x,
                    ground.height + frame.ankle_height_m,
                    animated.ankle.z,
                ),
                yaw: wrap(animated.yaw),
            };
            self.feet[side.index()] = FootState::Planted {
                local: support.to_local(pose),
                support: ground.support,
            };
            poses[side.index()] = Some(pose);
            // A planting starts the root's drift afresh, as a landing does.
            self.memory.drift = 0.0;
            self.memory.forget(side);
            events.push(ContactEvent::Acquired { side });
        }
    }

    /// Release at most one planted foot into a step, by the rules, or name the hand-over when the
    /// movement is a walk.
    fn release(
        &mut self,
        frame: &ContactFrame,
        world: &mut impl Surroundings,
        rules: Rules,
        dt: f32,
        poses: &mut [Option<FootPose>; 2],
        events: &mut Vec<ContactEvent>,
    ) -> Option<Handover> {
        let tuning = rules.tuning;
        let planted = Side::BOTH.map(|side| match self.feet[side.index()] {
            FootState::Planted { .. } => poses[side.index()],
            _ => None,
        });
        let need = needs(frame, planted, &mut self.memory, dt, rules);
        let swinging = Side::BOTH
            .into_iter()
            .find(|side| matches!(self.feet[side.index()], FootState::Swinging(_)));
        if let Some(swinging) = swinging {
            let other = swinging.other();
            return (need.reach_excess[other.index()] > tuning.outrun_m)
                .then_some(Handover::Outrun);
        }
        let speed = self.velocity.length();
        if need.urgent[0] && need.urgent[1] && speed > tuning.walk_speed_mps {
            return Some(Handover::BothFeet);
        }
        let follow_up = self.follow_up.take().filter(|side| {
            planted[side.index()].is_some()
                && off_stance(
                    frame,
                    *side,
                    planted[side.index()],
                    tuning,
                    rules.file.follow_up_share,
                )
        });
        let (side, reason) = match follow_up {
            Some(side) => (side, Release::FollowUp),
            None => self.choose(&need, planted)?,
        };
        let from = planted[side.index()]?;
        let FootState::Planted { support, .. } = self.feet[side.index()] else {
            return None;
        };
        let support_frame = world.frame(support).filter(SupportFrame::is_finite)?;
        let swing = plan(
            &Plan {
                frame,
                side,
                from,
                support,
                support_frame,
                velocity: self.velocity,
                reason,
            },
            world,
            tuning,
            rules.file,
        );
        let length_m = (support_frame.to_model(swing.to).flat() - from.flat()).length();
        if length_m > tuning.max_step_m {
            return Some(Handover::StepTooLong);
        }
        self.feet[side.index()] = FootState::Swinging(swing);
        poses[side.index()] = Some(from);
        self.steps += 1;
        self.last_stepped = Some(side);
        self.memory.twist_held = 0.0;
        self.memory.forget(side);
        events.push(ContactEvent::Released {
            side,
            reason,
            length_m,
        });
        None
    }

    /// The foot to release and why, from what the rules found, alternating with the foot that
    /// stepped last when both want to.
    fn choose(&self, need: &Need, planted: [Option<FootPose>; 2]) -> Option<(Side, Release)> {
        let wanted = Side::BOTH
            .map(|side| need.reasons[side.index()].filter(|_| planted[side.index()].is_some()));
        let both = wanted[0].is_some() && wanted[1].is_some();
        let pick = match (need.first, self.last_stepped) {
            (Some(first), Some(last)) if both && first == last => first.other(),
            (Some(first), _) if wanted[first.index()].is_some() => first,
            _ => Side::BOTH
                .into_iter()
                .find(|side| wanted[side.index()].is_some())?,
        };
        wanted[pick.index()].map(|reason| (pick, reason))
    }
}

impl Default for FootContacts {
    fn default() -> Self {
        Self::new()
    }
}

/// The spot `side`'s ankle stands on in the stance under the pelvis, `(x, z)`, and the foot's
/// heading there.
pub fn stance_spot(frame: &ContactFrame, side: Side) -> (Vec2, f32) {
    let flat = Vec2::new(frame.pelvis.x, frame.pelvis.z);
    let half = frame.stance.width_m.max(0.0) * 0.5;
    let toe_out = frame.stance.toe_out_deg.to_radians();
    let spot = flat + right(frame.pelvis_yaw) * half * side.across();
    let yaw = wrap(frame.pelvis_yaw - toe_out * side.across());
    (spot, yaw)
}

/// Whether the foot at `pose` stands further from its stance spot than `share` of the tidy's
/// distance or angle.
fn off_stance(
    frame: &ContactFrame,
    side: Side,
    pose: Option<FootPose>,
    tuning: &ContactTuning,
    share: f32,
) -> bool {
    let Some(pose) = pose else {
        return false;
    };
    let (spot, yaw) = stance_spot(frame, side);
    let off = (pose.flat() - spot).length();
    let turned = wrap(pose.yaw - yaw).abs();
    off > tuning.tidy_m * share || turned > tuning.tidy_deg.to_radians() * share
}

/// How much further from the pelvis's floor point the root's own travel `root` took it this frame,
/// metres, with the root `separation` from the pelvis before and the pelvis's own travel `pelvis`,
/// all `(x, z)`: negative where the root came back toward the pelvis, as the rig following the
/// player brings it, and zero where only the pelvis moved.
fn carried_away(separation: Vec2, root: Vec2, pelvis: Vec2) -> f32 {
    (separation + root - pelvis).length() - (separation - pelvis).length()
}
