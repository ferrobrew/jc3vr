//! A take's final poses, each with the game's state as of it: one [`Sample`] per final pose, since
//! the drawn feet change only with a pose.

use body_rig::math::angle::heading;
use glam::{Vec2, Vec3};
use tracking_format::{
    Recording,
    event::{BODY_BONES, EventKind, PoseStage},
};

/// One final pose and the game's state as of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// Seconds on the recording's clock.
    pub time_s: f64,
    /// Rico's root, world.
    pub root: Vec3,
    /// Rico's facing, a heading.
    pub facing: f32,
    /// The head's world heading, once a view state has been recorded.
    pub head: Option<f32>,
    /// The drawn ankles (`LeftFoot`, `RightFoot`), world.
    pub ankles: [Vec3; 2],
    /// The drawn pelvis (`Hips`), world, when the pose has it.
    pub pelvis: Option<Vec3>,
    /// The drawn hip joints (`LeftUpLeg`, `RightUpLeg`), world, when the pose has them.
    pub hips: Option<[Vec3; 2]>,
    /// How far each hip reaches its ankle with the knee straight, metres: the thigh and the shin as
    /// drawn (`LeftLeg` and `RightLeg` between the hip and the ankle).
    pub legs_m: Option<[f32; 2]>,
    /// The stick locomotion's velocity, world `(x, z)` metres per second.
    pub stick: Vec2,
    /// Whether Rico is on foot and supported, not jumping, with the root's hook running and the
    /// animation not carrying the body.
    pub on_foot: bool,
    /// The head's position in the cockpit frame, metres.
    pub head_cockpit: Option<Vec3>,
}

/// The take's final poses with feet, in time order.
pub fn load(recording: &Recording) -> Vec<Sample> {
    let mut events: Vec<_> = recording.events.iter().collect();
    events.sort_by_key(|event| event.time_ns);
    let bone = |name: &str| BODY_BONES.iter().position(|bone| *bone == name);
    let (Some(left_foot), Some(right_foot), Some(left_hip), Some(right_hip)) = (
        bone("LeftFoot"),
        bone("RightFoot"),
        bone("LeftUpLeg"),
        bone("RightUpLeg"),
    ) else {
        return Vec::new();
    };
    let (Some(pelvis), Some(left_knee), Some(right_knee)) =
        (bone("Hips"), bone("LeftLeg"), bone("RightLeg"))
    else {
        return Vec::new();
    };

    let mut state = State::default();
    let mut samples = Vec::new();
    for event in events {
        let time_s = event.time_ns as f64 / 1.0e9;
        match &event.kind {
            EventKind::ControllerState(controller) => {
                state.on_foot_mode = controller.mode.as_ref() == "on_foot";
                if let Some(root) = &controller.root {
                    state.stick = root.stick_mps;
                    state.supported = root.support.as_ref() == "supported";
                    state.authored = root.authored;
                    state.root_s = time_s;
                }
                if let Some(view) = &controller.view {
                    state.head = Some(heading(view.head_world.orientation));
                    state.head_cockpit = Some(view.head_cockpit);
                }
            }
            // The hand-over table's case leaves the ground with the jump itself, a few ticks before
            // the root's support does; the live gait lets go on it.
            EventKind::IkBody(sample) => {
                state.off_foot = !ON_FOOT_CASES.contains(&sample.case.as_ref());
            }
            EventKind::Pose(pose) if pose.stage == PoseStage::Final => {
                let character = pose.character;
                let world = |index: usize| {
                    pose.bones
                        .get(index)
                        .copied()
                        .flatten()
                        .map(|bone| character.position + character.orientation * bone.position)
                };
                let (Some(left), Some(right)) = (world(left_foot), world(right_foot)) else {
                    continue;
                };
                let hips = world(left_hip).zip(world(right_hip)).map(|(l, r)| [l, r]);
                let leg = |hip: usize, knee: usize, ankle: Vec3| {
                    let (hip, knee) = (world(hip)?, world(knee)?);
                    Some(hip.distance(knee) + knee.distance(ankle))
                };
                let legs_m = leg(left_hip, left_knee, left)
                    .zip(leg(right_hip, right_knee, right))
                    .map(|(l, r)| [l, r]);
                samples.push(Sample {
                    time_s,
                    root: character.position,
                    facing: heading(character.orientation),
                    head: state.head,
                    ankles: [left, right],
                    pelvis: world(pelvis),
                    hips,
                    legs_m,
                    stick: state.stick,
                    on_foot: state.on_foot_mode
                        && !state.off_foot
                        && state.supported
                        && !state.authored
                        && time_s - state.root_s < ROOT_FRESH_S,
                    head_cockpit: state.head_cockpit,
                });
            }
            _ => {}
        }
    }
    samples
}

/// The root's horizontal velocity at each sample, `(x, z)` metres per second: the central
/// difference over the poses within `half_s` either side.
pub fn velocities(samples: &[Sample], half_s: f64) -> Vec<Vec2> {
    (0..samples.len())
        .map(|i| {
            let time = samples[i].time_s;
            let first = samples[..i]
                .iter()
                .rposition(|s| time - s.time_s > half_s)
                .map_or(0, |j| j + 1);
            let last = samples[i..]
                .iter()
                .position(|s| s.time_s - time > half_s)
                .map_or(samples.len() - 1, |j| i + j - 1);
            let span = samples[last].time_s - samples[first].time_s;
            if span <= 0.0 {
                return Vec2::ZERO;
            }
            let moved = samples[last].root - samples[first].root;
            Vec2::new(moved.x, moved.z) / span as f32
        })
        .collect()
}

/// How recently the root's hook must have run for Rico to count as on foot, seconds.
const ROOT_FRESH_S: f64 = 0.1;

/// The hand-over table's cases the live gait runs in, by label.
const ON_FOOT_CASES: [&str; 2] = ["on foot", "standing on a vehicle"];

#[derive(Debug, Default)]
struct State {
    on_foot_mode: bool,
    /// Whether the hand-over table's last case, where the take records it, was not on foot.
    off_foot: bool,
    supported: bool,
    authored: bool,
    stick: Vec2,
    root_s: f64,
    head: Option<f32>,
    head_cockpit: Option<Vec3>,
}
