//! The two-handed insertion: a magazine (or a shell, or a rocket) taken from the pouch, carried to
//! the gun's well, caught by it, and seated. Pure.
//!
//! The hand holds the round with its top ahead of the closed fist ([`Held`]). The well is a mouth
//! on the gun's surface and the axis a round travels along into the gun ([`Well`]). The top of the
//! held round catches the well when it is within the capture radius of the mouth, turned no more
//! than the capture angle from the axis, and moving into the gun. A caught round slides only along
//! the axis; once its top is the seat depth past the mouth it seats. Pulled back out of the capture
//! it is held again. Letting go of the grip seats a caught round within the tuning's release
//! window of the seat depth (`release_seat_shares`). A round let go of near the mouth and pointing
//! roughly into the well floats in
//! ([`FloatTuning`](crate::controllers::weapons::reload::tuning::FloatTuning)): its top travels
//! from where the hand left it onto the axis and down to the seat depth, turning onto the axis as
//! it goes, and seats when it arrives. Anything else let go of drops.

use body_rig::math::smooth::smoothstep;
use glam::{Quat, Vec3};
use jc3vr_input::frame::Hand;

use crate::controllers::weapons::reload::tuning::Reload;

/// Where the insertion is.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub enum InsertStage {
    #[default]
    Idle,
    /// A round is in the hand, taken `elapsed_s` ago.
    Holding { elapsed_s: f32 },
    /// The round is caught by the well, its top `depth_m` past the mouth along the axis.
    Captured { elapsed_s: f32, depth_m: f32 },
}

/// What the insertion reports.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum InsertEvent {
    /// A round was taken from the pouch.
    Taken,
    /// The round caught the well.
    Captured,
    /// The round left the capture without seating.
    Released,
    /// The round seated: load it.
    Seated,
    /// The round was let go, timed out, or its gun went away.
    Dropped,
    /// The round was pushed at a well that already holds a round, which refuses it.
    Refused,
    /// The round was pushed into a well that already holds a round at the push-knock speed or
    /// faster ([`Reload::push_knock_mps`]), which knocks the round in the well out: the push's speed
    /// into the gun, relative to the gun, metres per second.
    Pushed { speed_mps: f32 },
}

/// The held round in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Held {
    /// The point of the round that enters first.
    pub top: Vec3,
    /// The direction the round points out of the hand, unit length.
    pub axis: Vec3,
    /// The top's velocity, metres per second.
    pub velocity: Vec3,
}

/// A gun's well in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Well {
    pub mouth: Vec3,
    /// The direction a round travels into the gun, unit length.
    pub axis: Vec3,
}

impl Well {
    pub(super) fn rotation(self) -> Option<Quat> {
        Some(Quat::from_rotation_arc(Vec3::Y, self.axis.try_normalize()?))
    }

    pub(super) fn local(self, point: Vec3) -> Option<Vec3> {
        (self.mouth.is_finite() && point.is_finite())
            .then_some(self.rotation()?.inverse() * (point - self.mouth))
    }

    pub(super) fn point(self, local: Vec3) -> Option<Vec3> {
        (self.mouth.is_finite() && local.is_finite())
            .then_some(self.mouth + self.rotation()? * local)
    }
}

/// One tick's inputs.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct InsertInputs {
    /// The hand took a round from the pouch this tick.
    pub taken: bool,
    /// The hand's grip is held.
    pub grip_held: bool,
    pub held: Option<Held>,
    /// The well of the gun the round is for, or `None` without a gun that can take it now.
    pub well: Option<Well>,
    /// The well still holds a magazine, so the round is only held: it neither catches nor floats
    /// in until that one is knocked out, ejected, or pulled.
    pub occupied: bool,
    pub dt: f32,
}

/// The origin determines whether an actively held round has the pouch lifetime.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(crate) enum InsertionSource {
    #[default]
    Pouch,
    RetainedMagazine,
}

/// The insertion's state and counts.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct Insertion {
    pub stage: InsertStage,
    pub taken: u64,
    pub seated: u64,
    pub dropped: u64,
    /// The held top's distance from the mouth on the last tick with a round in hand, metres.
    pub distance_m: Option<f32>,
    /// The previous held top in the well's rotating frame.
    pub(super) previous_local_top: Option<Vec3>,
    /// The float of a round let go of near the well, while it travels in.
    pub(super) float: Option<Float>,
    /// Whether this approach to the well has already reported that it refuses the round, so the
    /// feedback plays once per push rather than every tick.
    pub(super) refused: bool,
}

/// A round floating into the well, in the well's frame (+Y along the axis into the gun, the mouth
/// at the origin).
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Float {
    /// Where the top was let go of.
    from: Vec3,
    /// The direction the round pointed when it was let go of, unit length.
    from_axis: Vec3,
    /// How far past the mouth the top seats.
    seat_m: f32,
    /// The share of the float spent bringing the top onto the axis.
    approach_share: f32,
    elapsed_s: f32,
    duration_s: f32,
}

impl Float {
    /// The float of a round let go of with its top at `local` pointing along `axis` (both in the
    /// well's frame), or `None` when it is too far from the mouth, turned too far from the axis,
    /// or beside the gun past the mouth.
    fn start(local: Vec3, axis: Vec3, config: &Reload) -> Option<Self> {
        let tuning = &config.float;
        let axis = axis.try_normalize()?;
        let radius = tuning
            .radius_m
            .max(config.capture_radius_m * tuning.capture_radius_scale);
        let distance = local.length();
        let off_axis = Vec3::new(local.x, 0.0, local.z).length();
        let near = distance <= radius
            && local.y <= config.seat_depth_m
            && (local.y <= 0.0 || off_axis <= config.capture_radius_m);
        let angle = tuning.angle_deg.max(config.capture_angle_deg);
        let aligned = axis.y >= angle.to_radians().cos();
        if !(near && aligned && local.is_finite()) {
            return None;
        }
        let travel = (distance + config.seat_depth_m) / tuning.speed_mps.max(f32::EPSILON);
        Some(Self {
            from: local,
            from_axis: axis,
            seat_m: config.seat_depth_m,
            approach_share: tuning.approach_share,
            elapsed_s: 0.0,
            duration_s: travel.clamp(tuning.min_s, tuning.max_s.max(tuning.min_s)),
        })
    }

    fn advanced(self, dt: f32) -> Self {
        Self {
            elapsed_s: (self.elapsed_s + dt).min(self.duration_s),
            ..self
        }
    }

    fn arrived(&self) -> bool {
        self.elapsed_s >= self.duration_s
    }

    /// The top now. It first comes onto the axis without passing the mouth, then slides down the
    /// axis to the seat depth, eased in and out, so it never cuts through the gun's side.
    fn top(&self) -> Vec3 {
        let t = (self.elapsed_s / self.duration_s.max(f32::EPSILON)).clamp(0.0, 1.0);
        let share = self.approach_share;
        let approach = smoothstep((t / share).min(1.0));
        let slide = smoothstep(((t - share) / (1.0 - share)).max(0.0));
        let entry = self.from.y.min(0.0);
        let lateral = Vec3::new(self.from.x, 0.0, self.from.z) * (1.0 - approach);
        let depth = if t < share {
            self.from.y + (entry - self.from.y) * approach
        } else {
            entry + (self.seat_m - entry) * slide
        };
        lateral + Vec3::Y * depth
    }

    /// The direction the round points now: from where it pointed onto the axis.
    fn axis(&self) -> Vec3 {
        let t = (self.elapsed_s / self.duration_s.max(f32::EPSILON)).clamp(0.0, 1.0);
        Quat::from_rotation_arc(self.from_axis, Vec3::Y)
            .slerp(Quat::IDENTITY, 1.0 - smoothstep(t))
            .mul_vec3(self.from_axis)
    }
}

impl Insertion {
    pub const fn new() -> Self {
        Self {
            stage: InsertStage::Idle,
            taken: 0,
            seated: 0,
            dropped: 0,
            distance_m: None,
            previous_local_top: None,
            float: None,
            refused: false,
        }
    }

    #[inline]
    pub fn holding(&self) -> bool {
        self.stage != InsertStage::Idle
    }

    /// Fold one tick in for a pouch round.
    #[cfg(test)]
    pub fn step(&mut self, inputs: InsertInputs, config: &Reload) -> Option<InsertEvent> {
        self.step_with_source(inputs, InsertionSource::Pouch, config)
    }

    /// Physical magazines remain held until release or tracking loss; only pouch ammunition expires.
    pub(super) fn step_with_source(
        &mut self,
        inputs: InsertInputs,
        source: InsertionSource,
        config: &Reload,
    ) -> Option<InsertEvent> {
        let dt = if inputs.dt.is_finite() {
            inputs.dt.max(0.0)
        } else {
            0.0
        };
        let event = match self.stage {
            InsertStage::Idle => {
                if inputs.taken {
                    self.stage = InsertStage::Holding { elapsed_s: 0.0 };
                    self.refused = false;
                    Some(InsertEvent::Taken)
                } else {
                    None
                }
            }
            InsertStage::Holding { elapsed_s } | InsertStage::Captured { elapsed_s, .. } => {
                self.step_held(inputs, elapsed_s + dt, source, config)
            }
        };
        match event {
            Some(InsertEvent::Taken) => self.taken += 1,
            Some(InsertEvent::Seated) => self.seated += 1,
            Some(InsertEvent::Dropped) => self.dropped += 1,
            _ => {}
        }
        self.previous_local_top = if self.stage == InsertStage::Idle {
            self.distance_m = None;
            None
        } else {
            inputs
                .held
                .zip(inputs.well)
                .and_then(|(held, well)| relative_top(held, well).map(|(local, _, _)| local))
        };
        event
    }

    fn step_held(
        &mut self,
        inputs: InsertInputs,
        elapsed_s: f32,
        source: InsertionSource,
        config: &Reload,
    ) -> Option<InsertEvent> {
        if let Some(float) = self.float {
            return self.step_float(float, inputs, elapsed_s);
        }
        let captured = match self.stage {
            InsertStage::Captured { depth_m, .. } => Some(depth_m),
            _ => None,
        };
        let (Some(held), Some(well)) = (inputs.held, inputs.well) else {
            self.stage = InsertStage::Idle;
            return Some(InsertEvent::Dropped);
        };
        let Some((local, aligned_cos, axis)) = relative_top(held, well) else {
            self.stage = InsertStage::Idle;
            return Some(InsertEvent::Dropped);
        };
        if inputs.occupied {
            self.distance_m = Some(local.length());
            if !inputs.grip_held
                || (source == InsertionSource::Pouch && elapsed_s > config.timeout_s)
            {
                self.stage = InsertStage::Idle;
                return Some(InsertEvent::Dropped);
            }
            self.stage = InsertStage::Holding { elapsed_s };
            if let Some(event) = captured.map(|_| InsertEvent::Released) {
                return Some(event);
            }
            if !self.refused && local.length() <= config.capture_radius_m {
                self.refused = true;
                // The push's speed into the gun, in the well's moving frame where the last tick's
                // top is known, so the gun's own motion does not count.
                let speed_mps = match self.previous_local_top {
                    Some(previous) if inputs.dt > 1e-4 => (local.y - previous.y) / inputs.dt,
                    _ => held.velocity.dot(axis),
                };
                return Some(if speed_mps >= config.push_knock_mps {
                    InsertEvent::Pushed { speed_mps }
                } else {
                    InsertEvent::Refused
                });
            }
            return None;
        }
        self.refused = false;
        let depth = local.y;
        let off_axis = Vec3::new(local.x, 0.0, local.z).length();
        let aligned = aligned_cos >= config.capture_angle_deg.to_radians().cos();
        let slack = config.capture_radius_m * config.retain_radius_scale;
        let retained = aligned && off_axis <= slack && depth >= -slack;
        self.distance_m = Some(local.length());
        if !inputs.grip_held {
            if captured.is_some()
                && retained
                && off_axis <= config.capture_radius_m
                && depth >= config.seat_depth_m * config.release_seat_shares.0
                && depth <= config.seat_depth_m * config.release_seat_shares.1
            {
                self.stage = InsertStage::Idle;
                return Some(InsertEvent::Seated);
            }
            let pointing = Quat::from_rotation_arc(axis, Vec3::Y) * held.axis;
            if let Some(float) = Float::start(local, pointing, config) {
                self.float = Some(float);
                self.stage = InsertStage::Captured {
                    elapsed_s,
                    depth_m: depth,
                };
                return captured.is_none().then_some(InsertEvent::Captured);
            }
            self.stage = InsertStage::Idle;
            return Some(InsertEvent::Dropped);
        }
        if source == InsertionSource::Pouch && captured.is_none() && elapsed_s > config.timeout_s {
            self.stage = InsertStage::Idle;
            return Some(InsertEvent::Dropped);
        }
        match captured {
            Some(_) => {
                if !retained {
                    self.stage = InsertStage::Holding { elapsed_s };
                    Some(InsertEvent::Released)
                } else if depth >= config.seat_depth_m {
                    self.stage = InsertStage::Idle;
                    Some(InsertEvent::Seated)
                } else {
                    self.stage = InsertStage::Captured {
                        elapsed_s,
                        depth_m: depth,
                    };
                    None
                }
            }
            None => {
                let entering = self.previous_local_top.map_or_else(
                    || held.velocity.dot(axis) > 0.0,
                    |previous| local.y > previous.y + 1.0e-5,
                );
                let near = local.length() <= config.capture_radius_m
                    || self.previous_local_top.is_some_and(|previous| {
                        swept_mouth(previous, local, config.capture_radius_m)
                    });
                if near && aligned && entering {
                    self.stage = InsertStage::Captured {
                        elapsed_s,
                        depth_m: depth,
                    };
                    Some(InsertEvent::Captured)
                } else {
                    self.stage = InsertStage::Holding { elapsed_s };
                    None
                }
            }
        }
    }

    /// Move a floating round on by the tick: it seats when it arrives, and drops when its gun can
    /// no longer take it. The grip has let it go, so neither the grip nor the hand moves it.
    fn step_float(
        &mut self,
        float: Float,
        inputs: InsertInputs,
        elapsed_s: f32,
    ) -> Option<InsertEvent> {
        if inputs
            .well
            .and_then(|well| well.point(Vec3::ZERO))
            .is_none()
            || inputs.occupied
        {
            self.stage = InsertStage::Idle;
            self.float = None;
            return Some(InsertEvent::Dropped);
        }
        let dt = if inputs.dt.is_finite() {
            inputs.dt.max(0.0)
        } else {
            0.0
        };
        let float = float.advanced(dt);
        if float.arrived() {
            self.stage = InsertStage::Idle;
            self.float = None;
            return Some(InsertEvent::Seated);
        }
        self.float = Some(float);
        self.stage = InsertStage::Captured {
            elapsed_s,
            depth_m: float.top().y,
        };
        None
    }

    /// The top of the captured round, in the cockpit frame: on the well's axis at its measured
    /// depth, or where a floating round has travelled to.
    pub(super) fn captured_top(&self, well: Well) -> Option<Vec3> {
        let InsertStage::Captured { depth_m, .. } = self.stage else {
            return None;
        };
        well.point(match self.float {
            Some(float) => float.top(),
            None => Vec3::Y * depth_m,
        })
    }

    /// Constrain the displayed round to the well while captured, keeping its measured depth, or
    /// carry a floating round along its float.
    pub(super) fn carried(&self, held: Held, well: Option<Well>) -> Held {
        let (InsertStage::Captured { .. }, Some(well)) = (self.stage, well) else {
            return held;
        };
        let (Some(axis), Some(top)) = (well.axis.try_normalize(), self.captured_top(well)) else {
            return held;
        };
        let axis = match self.float {
            Some(float) => Quat::from_rotation_arc(Vec3::Y, axis) * float.axis(),
            None => axis,
        };
        Held {
            top,
            axis,
            velocity: held.velocity,
        }
    }

    /// Drop any round in hand without counting it: the reload stopped acting.
    pub fn reset(&mut self) {
        self.stage = InsertStage::Idle;
        self.distance_m = None;
        self.previous_local_top = None;
        self.float = None;
    }
}

fn relative_top(held: Held, well: Well) -> Option<(Vec3, f32, Vec3)> {
    if !(held.top.is_finite() && held.velocity.is_finite() && well.mouth.is_finite()) {
        return None;
    }
    let axis = well.axis.try_normalize()?;
    let pointing = held.axis.try_normalize()?;
    let local = well.local(held.top)?;
    local
        .is_finite()
        .then_some((local, pointing.dot(axis), axis))
}

fn swept_mouth(previous: Vec3, current: Vec3, radius: f32) -> bool {
    if previous.y >= 0.0 || current.y < 0.0 || current.y <= previous.y {
        return false;
    }
    let at_mouth = previous.lerp(current, -previous.y / (current.y - previous.y));
    at_mouth.length_squared() <= radius * radius
}

/// The held round of a hand whose grip is at `grip` pointing along `pointing` (the direction the
/// closed hand points), its top `top_m` ahead of the grip, moving at `velocity`.
pub(crate) fn held_round(grip: Vec3, pointing: Vec3, top_m: f32, velocity: Vec3) -> Option<Held> {
    let axis = pointing.try_normalize()?;
    Some(Held {
        top: grip + axis * top_m,
        axis,
        velocity,
    })
    .filter(|h| h.top.is_finite() && h.velocity.is_finite())
}

/// The hand whose gun a round from the pouch is for, from the hands holding a gun (`gun_hands`, by
/// [`Hand::index`]), the hand that would take the round (`taker`, `None` while no hand is free),
/// and the `dominant` hand: the gun in the other hand from the taker, or without a taker, the
/// dominant hand's gun and then the other hand's. `None` without a gun.
pub(crate) fn loading_hand(
    gun_hands: [bool; 2],
    taker: Option<Hand>,
    dominant: Hand,
) -> Option<Hand> {
    let first = taker.map_or(dominant, Hand::other);
    [first, first.other()]
        .into_iter()
        .find(|hand| gun_hands[hand.index()])
}

/// The gun hand's ready cue after a seat that leaves the gun able to fire, with nothing left to
/// work: it plays a moment after the seat's bump, so that the two read apart and the player can
/// tell a gun that fires now from one whose action still waits.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(super) struct ReadyCue {
    /// The hand, the seconds to the next pulse, the pulses left after it, and the seconds between
    /// pulses.
    pending: Option<ReadyPulse>,
}

#[derive(Debug, Copy, Clone, PartialEq)]
struct ReadyPulse {
    hand: Hand,
    left_s: f32,
    after: u32,
    gap_s: f32,
}

impl ReadyCue {
    pub const fn new() -> Self {
        Self { pending: None }
    }

    /// Play the cue on `hand` once `delay_s` has passed, `pulses.0` times `pulses.1` seconds apart,
    /// replacing any cue still waiting.
    pub fn arm(&mut self, hand: Hand, delay_s: f32, pulses: (u32, f32)) {
        let (count, gap_s) = pulses;
        self.pending = count.checked_sub(1).map(|after| ReadyPulse {
            hand,
            left_s: finite_or_zero(delay_s),
            after,
            gap_s: finite_or_zero(gap_s),
        });
    }

    /// Advance by `dt` seconds: the hand to play a pulse on, on each tick a pulse falls due.
    pub fn step(&mut self, dt: f32) -> Option<Hand> {
        let mut pulse = self.pending?;
        pulse.left_s -= finite_or_zero(dt);
        if pulse.left_s > 0.0 {
            self.pending = Some(pulse);
            return None;
        }
        self.pending = pulse.after.checked_sub(1).map(|after| ReadyPulse {
            left_s: pulse.gap_s,
            after,
            ..pulse
        });
        Some(pulse.hand)
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }
}

fn finite_or_zero(seconds: f32) -> f32 {
    if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests;
