//! The stepper: ankle targets that step the legs in any direction against their forward, sideways
//! above all, phased by the distance the body travels rather than by a clip.
//!
//! The cycle is two steps. The foot on the travel's side leads: it lifts as the phase passes zero,
//! and the other trails, lifting `side_lag` of a cycle later sideways and half a cycle later
//! forward or back. Each foot lands ahead of where it belongs by half the distance the body covers
//! while it stands, so it passes under where it belongs at mid-stance and the body never outruns
//! it. Sideways the stance widens with the stride, so that the trailing foot lands at least
//! `min_gap_m` from the leading one, and every landing is held that far across from the other
//! foot regardless, so the feet never cross. A planted foot stays where it landed; one that strays
//! further than `leash_m` from where it belongs steps at once, and once the body stands each foot
//! steps back under it in turn.
//!
//! The stepper takes the feet where the clip left them, a foot in the air finishing its swing, and
//! gives them back on a swing too: handing back, it lifts each foot in turn, first one whose clip
//! ankle does not cross the other foot and then the one further from the clip's ankle, and lands
//! it on the clip's ankle, so that the clip takes over a foot
//! where the stepper put it rather than blending a planted foot across the ground. From
//! `handback_together_mps` the feet go one close behind the other, as a run's feet do: each lifts
//! as its clip foot lifts, so that its swing runs into the clip's, and the second no later than
//! `handback_stagger_s` after the first. One whole step apart, the foot left standing falls behind
//! a body speeding up into a run and crosses under legs turning toward it; both at once, they hop.
//!
//! Through every swing a foot is held `min_gap_m` across from the other foot, most firmly at the
//! swing's middle and not at all at its ends, so that two feet swinging at once, or a foot swinging
//! while the legs turn under it, do not cross in the air.
//!
//! A foot lands on the ground under its landing where the caller knows it
//! ([`StepContext::ground`]), and level with the root where it does not.

use glam::{Vec2, Vec3};

use crate::{
    math::{
        Side,
        angle::{forward, right},
        smooth::smoothstep,
    },
    stick_gait::tuning::StepperTuning,
};

/// What the stepper is given each frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct StepContext {
    /// The frame's step, seconds.
    pub dt_s: f32,
    /// The root: the point on the ground under the pelvis.
    pub root: Vec3,
    /// The root's horizontal velocity, `(x, z)` metres per second.
    pub velocity: Vec2,
    /// The legs' heading.
    pub legs: f32,
    /// Whether the body moves, rather than stands.
    pub moving: bool,
    /// While the stepper hands the feet back, the clip's ankles to land them on, by
    /// [`Side::index`].
    pub handback: Option<[Vec3; 2]>,
    /// The ground's height under each foot's landing, by [`Side::index`], where the caller knows
    /// it; a foot whose ground is unknown lands level with the root.
    pub ground: [Option<f32>; 2],
}

/// Why a foot stepped.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum StepCause {
    /// The phase reached the foot's turn.
    Phase,
    /// The foot strayed too far from where it belongs.
    Leash,
    /// The body stood with the foot out of place.
    Settle,
    /// The stepper hands the foot back to the clip.
    Handback,
}

impl StepCause {
    /// The cause's lowercase name.
    pub const fn label(self) -> &'static str {
        match self {
            StepCause::Phase => "phase",
            StepCause::Leash => "leash",
            StepCause::Settle => "settle",
            StepCause::Handback => "handback",
        }
    }
}

/// A foot that came down this frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Landing {
    pub side: Side,
    pub cause: StepCause,
    /// How far the foot moved over the ground, metres.
    pub length_m: f32,
}

/// The stepper's feet after a frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct StepOutput {
    /// The ankles' targets, by [`Side::index`].
    pub ankles: [Vec3; 2],
    /// Whether each foot stands on the ground.
    pub planted: [bool; 2],
    /// The feet that landed this frame.
    pub landed: [Option<Landing>; 2],
    /// The phase of the cycle after the frame, `0..1`.
    pub phase: f32,
    /// The cycle's length over the ground at the frame's speed, metres.
    pub stride_m: f32,
    /// The foot leading the cycle.
    pub lead: Side,
    /// Which feet the stepper has handed back to the clip.
    pub handed: [bool; 2],
    /// Where each foot is headed: where it stands, or where its swing lands, by [`Side::index`].
    pub targets: [Vec3; 2],
}

/// The stepper's state.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Stepper {
    feet: [Foot; 2],
    phase: f32,
    lead: Side,
    /// The travel's last horizontal direction, kept through a stop.
    travel: Vec2,
    /// Whether each foot has stepped in its current window of the cycle.
    window_used: [bool; 2],
    /// Which feet the stepper has handed back to the clip.
    handed: [bool; 2],
    /// How long since the first foot of a hand-back at speed lifted, seconds.
    handback_s: Option<f32>,
}

impl Stepper {
    /// A stepper whose feet are at `ankles` (by [`Side::index`]), with the phase set so that the
    /// foot furthest from where it would land steps first. A foot within `airborne_m` of standing
    /// height stands there; one higher finishes a swing from where it is.
    pub fn new(ankles: [Vec3; 2], context: &StepContext, tuning: &StepperTuning) -> Stepper {
        let travel = context
            .velocity
            .try_normalize()
            .unwrap_or(forward(context.legs));
        let mut stepper = Stepper {
            feet: Side::BOTH.map(|side| {
                let at = ankles[side.index()];
                let ground = standing_height(context, side.index(), tuning);
                if at.y - ground > tuning.airborne_m {
                    Foot::Swinging(Swing {
                        from: at,
                        at,
                        target: at,
                        progress: 0.0,
                        per_cycle: 1.0 / tuning.swing_share,
                        cause: StepCause::Phase,
                    })
                } else {
                    Foot::Planted {
                        at: Vec3::new(at.x, ground, at.z),
                    }
                }
            }),
            phase: 0.0,
            lead: Side::Left,
            travel,
            window_used: [false; 2],
            handed: [false; 2],
            handback_s: None,
        };
        let gait = Gait::at(context.velocity.length(), travel, context, tuning);
        let reach = Vec3::new(travel.x, 0.0, travel.y) * gait.reach_m;
        let off = |side: Side| {
            flat(stepper.position(side)).distance(flat(stepper.home(side, &gait, context) + reach))
        };
        let first = if off(Side::Left) >= off(Side::Right) {
            Side::Left
        } else {
            Side::Right
        };
        stepper.lead = if gait.across.abs() >= tuning.lead_across {
            if gait.across > 0.0 {
                Side::Right
            } else {
                Side::Left
            }
        } else {
            first
        };
        stepper.phase = if first == stepper.lead { 0.0 } else { gait.lag };
        stepper
    }

    /// Advance the feet by one frame.
    pub fn advance(&mut self, context: &StepContext, tuning: &StepperTuning) -> StepOutput {
        let speed = context.velocity.length();
        if context.moving
            && let Some(travel) = context.velocity.try_normalize()
        {
            self.travel = travel;
        }
        let gait = Gait::at(speed, self.travel, context, tuning);
        if gait.across.abs() >= tuning.lead_across {
            self.lead = if gait.across > 0.0 {
                Side::Right
            } else {
                Side::Left
            };
        }

        let step = if context.moving {
            (gait.cycle_hz * context.dt_s.max(0.0)).min(MAX_PHASE_STEP)
        } else {
            0.0
        };
        self.phase = (self.phase + step).rem_euclid(1.0);

        match context.handback {
            Some(clip) => self.lift_to_hand_back(clip, speed, context, tuning),
            None => {
                self.handback_s = None;
                self.lift(&gait, context, tuning);
            }
        }

        let mut landed = [None; 2];
        for side in Side::BOTH {
            landed[side.index()] = self.swing(side, step, &gait, context, tuning);
        }

        StepOutput {
            ankles: self.ankles(),
            planted: Side::BOTH.map(|side| self.planted(side)),
            landed,
            phase: self.phase,
            stride_m: gait.stride_m,
            lead: self.lead,
            handed: self.handed,
            targets: Side::BOTH.map(|side| self.destination(side)),
        }
    }

    /// Where the ankles are, by [`Side::index`].
    pub fn ankles(&self) -> [Vec3; 2] {
        Side::BOTH.map(|side| self.position(side))
    }

    /// Which feet the stepper has handed back to the clip.
    pub fn handed(&self) -> [bool; 2] {
        self.handed
    }

    /// Whether both feet stand where they belong for a standing body, within `settle_m`.
    pub fn settled(&self, context: &StepContext, tuning: &StepperTuning) -> bool {
        let gait = Gait::at(0.0, self.travel, context, tuning);
        Side::BOTH.into_iter().all(|side| {
            self.planted(side)
                && flat(self.position(side)).distance(flat(self.home(side, &gait, context)))
                    <= tuning.settle_m
        })
    }

    /// Lift the feet whose turn it is: by the phase, by the leash, or to settle a standing body.
    fn lift(&mut self, gait: &Gait, context: &StepContext, tuning: &StepperTuning) {
        for side in [self.lead, self.lead.other()] {
            let start = if side == self.lead { 0.0 } else { gait.lag };
            let into = (self.phase - start).rem_euclid(1.0);
            let in_window = into < tuning.swing_share;
            if !in_window {
                self.window_used[side.index()] = false;
                continue;
            }
            if context.moving
                && !self.window_used[side.index()]
                && self.planted(side)
                && self.planted(side.other())
            {
                self.window_used[side.index()] = true;
                let left_of_window = (tuning.swing_share - into)
                    .max(tuning.late_swing_min_share * tuning.swing_share);
                self.lift_foot(side, StepCause::Phase, 1.0 / left_of_window);
            }
        }

        for side in Side::BOTH {
            if let Foot::Planted { at } = self.feet[side.index()]
                && self.planted(side.other())
                && flat(at).distance(flat(self.home(side, gait, context))) > tuning.leash_m
            {
                self.lift_foot(side, StepCause::Leash, 1.0 / tuning.swing_share);
            }
        }

        if !context.moving && self.planted(Side::Left) && self.planted(Side::Right) {
            let stray = |side: Side| {
                flat(self.position(side)).distance(flat(self.home(side, gait, context)))
            };
            let worst = if stray(Side::Left) >= stray(Side::Right) {
                Side::Left
            } else {
                Side::Right
            };
            if stray(worst) > tuning.settle_m {
                self.lift_foot(worst, StepCause::Settle, 1.0 / tuning.swing_share);
            }
        }
    }

    /// Lift the feet to hand back to the clip's ankles `clip`, and turn any step under way into a
    /// hand-back: below `handback_together_mps`, one at a time, the one still the stepper's that
    /// stands furthest from its clip ankle first; from it, each foot as its clip foot lifts, the
    /// second no later than `handback_stagger_s` after the first.
    fn lift_to_hand_back(
        &mut self,
        clip: [Vec3; 2],
        speed: f32,
        context: &StepContext,
        tuning: &StepperTuning,
    ) {
        // A step under way when the hand-back begins lands on the clip's ankle too, rather than
        // where the stepper meant it to, the legs perhaps already turning to the clip's: it starts
        // a hand-back swing from where the foot is, so the change of landing does not move it. A
        // step whose clip ankle would cross the other foot lands where the stepper meant it to
        // instead, and is handed back once the other foot has gone.
        for side in Side::BOTH {
            let clear = self.lands_clear(side, clip, context);
            if let Foot::Swinging(swing) = &mut self.feet[side.index()]
                && swing.cause != StepCause::Handback
                && clear
            {
                *swing = Swing {
                    from: swing.at,
                    progress: 0.0,
                    cause: StepCause::Handback,
                    ..*swing
                };
            }
        }
        if speed >= tuning.handback_together_mps {
            self.lift_to_hand_back_at_speed(clip, context, tuning);
            return;
        }
        let swinging = Side::BOTH.into_iter().any(|side| !self.planted(side));
        if swinging {
            return;
        }
        let waiting: Vec<Side> = Side::BOTH
            .into_iter()
            .filter(|side| !self.handed[side.index()])
            .collect();
        if let Some(side) = self.first_to_hand_back(&waiting, clip, context) {
            self.lift_foot(side, StepCause::Handback, 1.0 / tuning.swing_share);
        }
    }

    /// The hand-back at speed: a foot still the stepper's lifts as its clip foot lifts, so that its
    /// swing runs into the clip's; the first lifts at once if neither clip foot is in the air, the
    /// one further from its clip ankle, and the second no later than `handback_stagger_s` after
    /// it. Never both on one frame, which reads as a hop.
    fn lift_to_hand_back_at_speed(
        &mut self,
        clip: [Vec3; 2],
        context: &StepContext,
        tuning: &StepperTuning,
    ) {
        let dt = context.dt_s.max(0.0);
        if let Some(since) = &mut self.handback_s {
            *since += dt;
        }
        let waiting: Vec<Side> = Side::BOTH
            .into_iter()
            .filter(|side| self.planted(*side) && !self.handed[side.index()])
            .collect();
        let lifted = |side: Side| {
            clip[side.index()].y - standing_height(context, side.index(), tuning)
                > tuning.airborne_m
        };
        let next = match self.handback_s {
            // The first foot: one whose clip foot is in the air, or else any.
            None => {
                let lifting: Vec<Side> = waiting
                    .iter()
                    .copied()
                    .filter(|side| lifted(*side))
                    .collect();
                self.first_to_hand_back(&lifting, clip, context)
                    .or_else(|| self.first_to_hand_back(&waiting, clip, context))
            }
            Some(since) => waiting
                .iter()
                .copied()
                .find(|side| lifted(*side) || since >= tuning.handback_stagger_s),
        };
        if let Some(side) = next {
            self.lift_foot(side, StepCause::Handback, 1.0 / tuning.swing_share);
            self.handback_s.get_or_insert(0.0);
        }
    }

    /// Which of `candidates` hands back first: one whose clip ankle stands on its own side of the
    /// other foot across the legs, so that its landing does not cross the feet, and among those
    /// (or, if none does, among all) the one further from its clip ankle.
    fn first_to_hand_back(
        &self,
        candidates: &[Side],
        clip: [Vec3; 2],
        context: &StepContext,
    ) -> Option<Side> {
        let clear = |side: Side| self.lands_clear(side, clip, context);
        let off = |side: Side| self.position(side).distance(clip[side.index()]);
        let furthest = |sides: &mut dyn Iterator<Item = Side>| {
            sides.max_by(|a, b| off(*a).total_cmp(&off(*b)))
        };
        furthest(&mut candidates.iter().copied().filter(|side| clear(*side)))
            .or_else(|| furthest(&mut candidates.iter().copied()))
    }

    /// Whether the clip ankle in `clip` of the foot `side` stands on its own side of the other
    /// foot across the legs: where the other foot is headed while the stepper holds it, or its
    /// clip ankle once handed back.
    fn lands_clear(&self, side: Side, clip: [Vec3; 2], context: &StepContext) -> bool {
        let other = side.other();
        let at = if self.handed[other.index()] {
            clip[other.index()]
        } else {
            self.destination(other)
        };
        (flat(clip[side.index()]) - flat(at)).dot(right(context.legs)) * side.across() > 0.0
    }

    fn planted(&self, side: Side) -> bool {
        matches!(self.feet[side.index()], Foot::Planted { .. })
    }

    fn position(&self, side: Side) -> Vec3 {
        match self.feet[side.index()] {
            Foot::Planted { at } => at,
            Foot::Swinging(swing) => swing.at,
        }
    }

    /// Where the foot is headed: where it stands, or where its swing lands.
    fn destination(&self, side: Side) -> Vec3 {
        match self.feet[side.index()] {
            Foot::Planted { at } => at,
            Foot::Swinging(swing) => swing.target,
        }
    }

    /// Where the foot belongs under a root at `root`: across the legs from it by half the stance.
    fn home_under(&self, side: Side, root: Vec3, gait: &Gait, legs: f32) -> Vec3 {
        let across = right(legs) * (side.across() * gait.width_m * 0.5);
        Vec3::new(root.x + across.x, root.y, root.z + across.y)
    }

    fn home(&self, side: Side, gait: &Gait, context: &StepContext) -> Vec3 {
        self.home_under(side, context.root, gait, context.legs)
    }

    fn lift_foot(&mut self, side: Side, cause: StepCause, per_cycle: f32) {
        let from = self.position(side);
        self.feet[side.index()] = Foot::Swinging(Swing {
            from,
            at: from,
            target: from,
            progress: 0.0,
            per_cycle,
            cause,
        });
    }

    /// Where a foot swinging now lands: ahead of where it belongs under the root as it will be at
    /// the landing, `ahead_m` along the travel, and held `min_gap_m` across from the other foot.
    fn landing(
        &self,
        side: Side,
        ahead_m: f32,
        gait: &Gait,
        context: &StepContext,
        tuning: &StepperTuning,
    ) -> Vec3 {
        let travel = Vec3::new(self.travel.x, 0.0, self.travel.y);
        let landing_root = context.root + travel * ahead_m;
        let mut target =
            self.home_under(side, landing_root, gait, context.legs) + travel * gait.reach_m;
        let across = right(context.legs);
        let other = (flat(self.destination(side.other())) - flat(landing_root)).dot(across);
        let mine = (flat(target) - flat(landing_root)).dot(across);
        let held = match side {
            Side::Left => mine.min(other - tuning.min_gap_m),
            Side::Right => mine.max(other + tuning.min_gap_m),
        };
        target += Vec3::new(across.x, 0.0, across.y) * (held - mine);
        target.y = standing_height(context, side.index(), tuning);
        target
    }

    /// Carry a swinging foot along its path, landing it at the end. `step` is the phase the frame
    /// advanced.
    fn swing(
        &mut self,
        side: Side,
        step: f32,
        gait: &Gait,
        context: &StepContext,
        tuning: &StepperTuning,
    ) -> Option<Landing> {
        let Foot::Swinging(mut swing) = self.feet[side.index()] else {
            return None;
        };
        let dt = context.dt_s.max(0.0);
        swing.progress = if swing.cause == StepCause::Handback {
            swing.progress + dt / tuning.handback_step_s.max(f32::EPSILON)
        } else if context.moving {
            swing.progress + step * swing.per_cycle
        } else {
            swing.progress + dt / tuning.settle_step_s.max(f32::EPSILON)
        }
        .min(1.0);

        let ahead_m = if context.moving && swing.cause != StepCause::Handback {
            (1.0 - swing.progress) / swing.per_cycle * gait.stride_m
        } else {
            0.0
        };
        swing.target = match (swing.cause, context.handback) {
            (StepCause::Handback, Some(clip)) => clip[side.index()],
            _ => self.landing(side, ahead_m, gait, context, tuning),
        };
        let target = swing.target;

        let ease = smoothstep(swing.progress);
        let length = flat(target).distance(flat(swing.from));
        let lift = tuning.lift_m * (length / tuning.lift_full_step_m.max(f32::EPSILON)).min(1.0);
        let arc = (std::f32::consts::PI * swing.progress).sin();
        let path = swing.from.lerp(target, ease);
        swing.at =
            path + self.clear_of_other(side, path, context, tuning) * arc + Vec3::Y * lift * arc;

        if swing.progress >= 1.0 {
            if swing.cause == StepCause::Handback {
                self.handed[side.index()] = true;
            }
            self.feet[side.index()] = Foot::Planted { at: target };
            return Some(Landing {
                side,
                cause: swing.cause,
                length_m: length,
            });
        }
        self.feet[side.index()] = Foot::Swinging(swing);
        None
    }

    /// How far to move a swinging foot at `at` across the legs to stand `min_gap_m` from the other
    /// foot on its own side: zero where it already does.
    fn clear_of_other(
        &self,
        side: Side,
        at: Vec3,
        context: &StepContext,
        tuning: &StepperTuning,
    ) -> Vec3 {
        let across = right(context.legs);
        let other = flat(self.position(side.other())).dot(across);
        let mine = flat(at).dot(across);
        let held = match side {
            Side::Left => mine.min(other - tuning.min_gap_m),
            Side::Right => mine.max(other + tuning.min_gap_m),
        };
        Vec3::new(across.x, 0.0, across.y) * (held - mine)
    }
}

/// The ankle's height standing on the ground under the landing of the foot `side` indexes: the
/// known ground's, or the root's.
fn standing_height(context: &StepContext, side: usize, tuning: &StepperTuning) -> f32 {
    context.ground[side].unwrap_or(context.root.y) + tuning.ankle_height_m
}

/// The furthest the phase moves in one frame, so that a long frame cannot carry the phase past a
/// foot's whole window: a quarter of a cycle is less than any window's length.
const MAX_PHASE_STEP: f32 = 0.25;

#[derive(Debug, Copy, Clone, PartialEq)]
enum Foot {
    Planted { at: Vec3 },
    Swinging(Swing),
}

#[derive(Debug, Copy, Clone, PartialEq)]
struct Swing {
    from: Vec3,
    at: Vec3,
    target: Vec3,
    /// How far along its path the foot is, `0..=1`.
    progress: f32,
    /// The progress the swing makes per cycle of phase while the body moves.
    per_cycle: f32,
    cause: StepCause,
}

/// The stride at a speed and a travel against the legs.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Gait {
    cycle_hz: f32,
    stride_m: f32,
    /// The travel's share across the legs, positive to the right.
    across: f32,
    /// The share of a cycle by which the trailing foot follows the leading one.
    lag: f32,
    /// The ankles' spread across the legs.
    width_m: f32,
    /// How far ahead of where it belongs a foot lands, along the travel.
    reach_m: f32,
}

impl Gait {
    fn at(speed: f32, travel: Vec2, context: &StepContext, tuning: &StepperTuning) -> Gait {
        let speed = speed.max(0.0);
        let cycle_hz =
            (tuning.cycle_base_hz + tuning.cycle_per_mps * speed).min(tuning.cycle_max_hz);
        let stride_m = speed / cycle_hz.max(f32::EPSILON);
        let across = travel.dot(right(context.legs));
        let lag = lag(across, tuning);
        let width_m = tuning
            .stance_width_m
            .max(tuning.min_gap_m + lag * stride_m * across.abs());
        Gait {
            cycle_hz,
            stride_m,
            across,
            lag,
            width_m,
            reach_m: (1.0 - tuning.swing_share) * stride_m * 0.5,
        }
    }
}

/// The trailing foot's lag for a travel `across` the legs: a half forward and back, `side_lag`
/// sideways.
fn lag(across: f32, tuning: &StepperTuning) -> f32 {
    0.5 + (tuning.side_lag - 0.5) * across.abs().min(1.0)
}

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}
