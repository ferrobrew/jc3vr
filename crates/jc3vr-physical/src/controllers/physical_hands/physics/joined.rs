//! A hand joined to what it holds: the hand drawn at the seat its joint gives it on the held body,
//! and a readout of how the hold went.
//!
//! A hand body joined to a ragdoll, an articulated object, or a door is driven by an impulse the
//! held assembly does not take in the step it is given, so the body can leave its seat and be
//! pulled back from one step to the next. The held body moves smoothly through it, so a hand drawn
//! at the body's seat on the held body stays on what it holds however the hand body moves.
//!
//! The readout sums the steps of a hold over a window and logs one line for it, with the hand
//! body's offset from its seat, the change the drive gave its velocity, and the gain it drove with,
//! which together tell a hold that settles from one that cycles between two steps.

use glam::{Affine3A, Quat, Vec3};
use jc3vr_body::controllers::telemetry::report;
use jc3vr_input::frame::{Hand, Pose};
use parking_lot::Mutex;

use crate::controllers::physical_hands::physics::{
    joint::JointKind,
    lifecycle::{Hands, RenderTuning},
    render::RenderOffset,
};

/// A joined hold's hand body and its seat on the held body, read before the step.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Before {
    joint: u32,
    body: u32,
    pub kind: JointKind,
    /// Where the joint holds the hand body, game space.
    pub seat: Pose,
    /// The hand body's place, turn, and velocity, game space.
    pub position: Vec3,
    pub orientation: Quat,
    pub linear: Vec3,
}

impl Before {
    /// The step's sample, once the drive has changed the hand body's velocity by `injected`.
    pub(super) fn sample(
        &self,
        injected: Vec3,
        linear_gain: f32,
        load: f32,
        slack_m: Option<f32>,
        stretched_m: f32,
    ) -> Sample {
        Sample {
            joint: self.joint,
            body: self.body,
            kind: self.kind,
            offset_m: self.position.distance(self.seat.position),
            injected,
            linear_gain,
            load,
            slack_m,
            stretched_m,
        }
    }
}

/// Read `hand`'s body and the seat its joint gives it, if it holds something through a joint.
///
/// # Safety
///
/// The thread that steps the physics world, outside the step.
pub(super) unsafe fn before(hands: &Hands, hand: Hand) -> Option<Before> {
    let i = hand.index();
    let joint = hands.joints[i].as_ref()?;
    let body = hands.bodies[i].as_ref()?;
    // SAFETY: forwarded from the caller.
    let seat = unsafe { joint.seat() }?;
    // SAFETY: forwarded from the caller.
    let motion = unsafe { body.motion() }.ok()?;
    Some(Before {
        joint: joint.id(),
        body: joint.target().1,
        kind: joint.kind(),
        seat,
        position: motion.position,
        orientation: motion.orientation,
        linear: motion.linear,
    })
}

/// What one step of a joined hold measured, before the step moved the bodies.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Sample {
    /// The joint's constraint, which tells one hold from the next.
    pub joint: u32,
    /// The held body.
    pub body: u32,
    pub kind: JointKind,
    /// How far the hand body was from its seat on the held body, metres.
    pub offset_m: f32,
    /// The change the drive gave the hand body's velocity, world space, metres per second.
    pub injected: Vec3,
    /// The linear gain the drive used.
    pub linear_gain: f32,
    /// The share of the hand's strongest pull the drive asked for, `0..=1`.
    pub load: f32,
    /// How far the body may open its joint in one step, metres, when the drive is bounded by it.
    pub slack_m: Option<f32>,
    /// The offset past which the body counts as stretched from its seat, metres.
    pub stretched_m: f32,
}

/// Count one step of `hand`'s joined hold, or end its window when the hand holds nothing through
/// a joint: the window's line is logged, so a hold's last steps are never left out of it.
pub(super) fn observe(hand: Hand, sample: Option<Sample>) {
    let mut windows = WINDOWS.lock();
    let window = &mut windows[hand.index()];
    match sample {
        Some(sample) => {
            if window.joint().is_some_and(|joint| joint != sample.joint) {
                window.log(hand);
            }
            window.add(sample);
        }
        None => window.log(hand),
    }
}

/// Log each hand's window so far: the readout's period came round.
pub(super) fn log_due() {
    let mut windows = WINDOWS.lock();
    for hand in Hand::BOTH {
        windows[hand.index()].log(hand);
    }
}

/// The offset that draws a hand joined to a ragdoll, an articulated object, or a door at its seat,
/// `seat`, against the palm `sent` the step drove the body toward. The seat of a point joint holds
/// no rotation, so the hand keeps the turn of its body.
pub(super) fn drawn_at_seat(
    sent: Pose,
    seat: Pose,
    body_orientation: Quat,
    kind: JointKind,
    render: &RenderTuning,
) -> RenderOffset {
    let orientation = match kind {
        JointKind::Fixed => seat.orientation,
        JointKind::Point => body_orientation,
    };
    RenderOffset::between(
        sent,
        Pose {
            position: seat.position,
            orientation,
        },
        render.max_shift_m,
        render.deadband_rad,
        render.max_turn_rad,
    )
}

/// Where a joint holds the hand body's frame, game space, when the held body is at `object` (world
/// frame, in the physics world's own space, which `shift` moves into game space) and the hand body
/// sits at `rest` in the held body's space.
pub(super) fn seat_of(object: Affine3A, rest: Affine3A, shift: Vec3) -> Option<Pose> {
    let frame = object * rest;
    let position = Vec3::from(frame.translation) + shift;
    let orientation = Quat::from_mat3a(&frame.matrix3);
    (position.is_finite() && orientation.is_finite() && orientation.length_squared() > 0.0).then(
        || Pose {
            position,
            orientation: orientation.normalize(),
        },
    )
}

/// A hold's steps since its line was last logged.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Window {
    first: Option<Sample>,
    last_injected: Vec3,
    steps: u32,
    stretched: u32,
    reversals: u32,
    max_offset_m: f32,
    max_injected_mps: f32,
    gain_sum: f32,
    load_sum: f32,
}

static WINDOWS: Mutex<[Window; 2]> = Mutex::new([Window::EMPTY; 2]);

/// The least change of velocity, metres per second, that counts toward a reversal.
const REVERSAL_FLOOR_MPS: f32 = 1.0;

impl Window {
    const EMPTY: Self = Self {
        first: None,
        last_injected: Vec3::ZERO,
        steps: 0,
        stretched: 0,
        reversals: 0,
        max_offset_m: 0.0,
        max_injected_mps: 0.0,
        gain_sum: 0.0,
        load_sum: 0.0,
    };

    fn joint(&self) -> Option<u32> {
        self.first.map(|sample| sample.joint)
    }

    fn add(&mut self, sample: Sample) {
        if !(sample.offset_m.is_finite() && sample.injected.is_finite()) {
            return;
        }
        self.first.get_or_insert(sample);
        let injected_mps = sample.injected.length();
        // A drive that pushes the body one way and then the other, step after step, is the cycle
        // the readout is for.
        if injected_mps > REVERSAL_FLOOR_MPS
            && self.last_injected.length() > REVERSAL_FLOOR_MPS
            && sample.injected.dot(self.last_injected) < 0.0
        {
            self.reversals += 1;
        }
        self.last_injected = sample.injected;
        self.steps += 1;
        self.stretched += u32::from(sample.offset_m > sample.stretched_m);
        self.max_offset_m = self.max_offset_m.max(sample.offset_m);
        self.max_injected_mps = self.max_injected_mps.max(injected_mps);
        self.gain_sum += sample.linear_gain;
        self.load_sum += sample.load;
    }

    /// The window's line, and the window emptied.
    fn log(&mut self, hand: Hand) {
        let Some(first) = self.first.filter(|_| self.steps > 0) else {
            *self = Self::EMPTY;
            return;
        };
        let window = *self;
        *self = Self::EMPTY;
        let steps = window.steps as f32;
        report("hand bodies", Some(hand), "a joined hold", || {
            Some(format!(
                "body {} kind={:?} steps={} stretched_steps={} reversals={} \
                 max_offset_mm={:.0} max_injected_mps={:.1} mean_linear_gain={:.2} \
                 mean_load={:.2} slack_mm={}",
                first.body,
                first.kind,
                window.steps,
                window.stretched,
                window.reversals,
                window.max_offset_m * 1000.0,
                window.max_injected_mps,
                window.gain_sum / steps,
                window.load_sum / steps,
                first
                    .slack_m
                    .map_or_else(|| "none".to_owned(), |m| format!("{:.0}", m * 1000.0)),
            ))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(offset_m: f32, injected: Vec3) -> Sample {
        Sample {
            joint: 7,
            body: 12868,
            kind: JointKind::Fixed,
            offset_m,
            injected,
            linear_gain: 0.4,
            load: 1.0,
            slack_m: Some(0.06),
            stretched_m: 0.06,
        }
    }

    fn render() -> RenderTuning {
        RenderTuning {
            max_shift_m: 1.0,
            deadband_rad: 0.05,
            max_turn_rad: 1.5,
        }
    }

    fn pose(position: Vec3) -> Pose {
        Pose {
            position,
            orientation: Quat::IDENTITY,
        }
    }

    #[test]
    fn a_hand_drawn_at_its_seat_does_not_follow_a_body_that_flips_between_two_places() {
        let sent = pose(Vec3::new(0.0, 1.2, -0.4));
        let seat = pose(Vec3::new(0.0, 0.9, -0.5));
        // The hand body sits 30 cm either side of its seat on alternate steps; the draw measures
        // the seat, which the body does not move.
        let drawn = drawn_at_seat(sent, seat, Quat::IDENTITY, JointKind::Fixed, &render());
        assert!(drawn.shift.abs_diff_eq(seat.position - sent.position, 1e-6));
        for flip in [-0.3, 0.3] {
            let body = seat.position + Vec3::Y * flip;
            let against_body = RenderOffset::between(sent, pose(body), 1.0, 0.05, 1.5);
            assert!(!against_body.shift.abs_diff_eq(drawn.shift, 0.1));
        }
    }

    #[test]
    fn a_point_joint_keeps_the_turn_of_its_body_and_a_fixed_one_takes_the_seats() {
        let sent = pose(Vec3::ZERO);
        let seat = Pose {
            position: Vec3::X,
            orientation: Quat::from_rotation_y(0.8),
        };
        let body = Quat::from_rotation_x(0.4);
        let fixed = drawn_at_seat(sent, seat, body, JointKind::Fixed, &render());
        assert!(fixed.turn.angle_between(Quat::from_rotation_y(0.75)) < 1e-3);
        let point = drawn_at_seat(sent, seat, body, JointKind::Point, &render());
        assert!(point.turn.angle_between(Quat::from_rotation_x(0.35)) < 1e-3);
        assert!(point.shift.abs_diff_eq(Vec3::X, 1e-6));
    }

    #[test]
    fn a_seat_is_the_held_bodys_frame_carried_by_the_hands_rest_in_it() {
        let object = Affine3A::from_rotation_translation(
            Quat::from_rotation_y(1.1),
            Vec3::new(2.0, 1.0, -3.0),
        );
        let hand = Affine3A::from_rotation_translation(
            Quat::from_rotation_x(0.3),
            Vec3::new(2.2, 1.4, -2.9),
        );
        let shift = Vec3::new(500.0, 0.0, -200.0);
        let rest = object.inverse() * hand;
        let seat = seat_of(object, rest, shift).unwrap();
        assert!(
            seat.position
                .abs_diff_eq(Vec3::from(hand.translation) + shift, 1e-4)
        );
        assert!(
            seat.orientation
                .angle_between(Quat::from_mat3a(&hand.matrix3))
                < 1e-4
        );
        // The held body turning and moving takes the seat with it.
        let moved =
            Affine3A::from_rotation_translation(Quat::from_rotation_z(0.5), Vec3::Y) * object;
        let carried = seat_of(moved, rest, shift).unwrap();
        let expected = moved * rest;
        assert!(
            carried
                .position
                .abs_diff_eq(Vec3::from(expected.translation) + shift, 1e-4)
        );
        assert!(seat_of(Affine3A::from_translation(Vec3::NAN), rest, shift).is_none());
    }

    #[test]
    fn a_window_counts_stretched_steps_and_reversals_of_the_drive() {
        let mut window = Window::EMPTY;
        for step in 0..10 {
            let sign = if step % 2 == 0 { 1.0 } else { -1.0 };
            window.add(sample(0.3, Vec3::X * 11.0 * sign));
        }
        assert_eq!(window.steps, 10);
        assert_eq!(window.stretched, 10);
        assert_eq!(window.reversals, 9);
        assert!((window.max_offset_m - 0.3).abs() < 1e-6);
        assert!((window.max_injected_mps - 11.0).abs() < 1e-4);

        let mut settled = Window::EMPTY;
        for _ in 0..10 {
            settled.add(sample(0.02, Vec3::X * 0.5));
        }
        assert_eq!(settled.stretched, 0);
        assert_eq!(settled.reversals, 0);
    }

    #[test]
    fn a_sample_that_is_not_finite_is_left_out() {
        let mut window = Window::EMPTY;
        window.add(sample(f32::NAN, Vec3::X));
        window.add(sample(0.0, Vec3::NAN));
        assert_eq!(window.steps, 0);
        assert_eq!(window.joint(), None);
    }
}
