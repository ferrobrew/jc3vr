//! A scripted pair of controllers in place of the runtime's, for the harness's stages that work the
//! hands without a headset (`docs/mod/testing/scripted-hands.md`).
//!
//! A script publishes both controllers' poses and raw inputs once a frame ([`publish`]). While it
//! does, the frame's input update reads every raw input, every semantic action, and both poses from
//! them instead of the runtime ([`Controllers`]), as a pair of Index controllers with the default
//! bindings: each action reads the input its suggested binding names, and the bound sources are the
//! suggested paths. Everything above the reads (the derived presses, the published frames, the
//! ordered history, the recovery's wait for rest, the chords, and the recorder) runs as it does for
//! the player's own controllers.
//!
//! The head stays where it was as the script began, level and facing ahead ([`hold_head`]): the
//! harness's simulated headset sways further and faster than a player's head, and Rico's body with
//! its holsters follows it out from under the hands. The sway would also give every run another
//! gaze, which decides whether a gun counts as aimed.
//!
//! A script that stops publishing without [`clear`]ing loses the hands after [`MAX_SILENCE`], and
//! the runtime's controllers are read again.

use std::time::{Duration, Instant};

use glam::{Vec2, Vec3};
use jc3vr_input::{
    frame::{Hand, HandInputs, Pose, TrackedPose},
    semantic::{ActionKind, SemanticSet},
};
use openxr as xr;
use parking_lot::Mutex;

use crate::vr::{
    input::{
        layout::{Input, Profile, binding},
        semantic::{
            defaults,
            frame::{ActionState, ActionValue},
        },
    },
    recenter::Baseline,
};

/// The profile a script's controllers read as.
pub(crate) const PROFILE: Profile = Profile::ValveIndex;

/// One scripted controller, in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Controller {
    pub grip: Pose,
    pub aim: Pose,
    /// The grip's and the aim's velocities, metres and radians per second.
    pub linear_velocity: Vec3,
    pub angular_velocity: Vec3,
    pub inputs: HandInputs,
}

impl Default for Controller {
    /// At the cockpit origin, still, with every input at rest.
    fn default() -> Self {
        Self {
            grip: Pose::IDENTITY,
            aim: Pose::IDENTITY,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            inputs: HandInputs::default(),
        }
    }
}

/// Where a script has the head, from where it was held as the script began.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct HeadMove {
    /// Its offset along the cockpit frame's axes, metres.
    pub lean: Vec3,
    /// How far up and how far to the left it looks, radians.
    pub look: Vec2,
}

/// Hold both controllers as `controllers`, by [`Hand::index`], and the head moved by `head`, until the
/// next call or until the script falls silent. Any thread.
pub fn publish(controllers: [Controller; 2], head: HeadMove) {
    *SLOT.lock() = Some(Published {
        at: Instant::now(),
        controllers: Controllers(controllers),
        head,
    });
}

/// Give the hands back to the runtime's controllers.
pub fn clear() {
    *SLOT.lock() = None;
}

/// While a script holds the controllers, hold the located `views` where they were when it began, but
/// for the script's move of it, the head level and facing the way of the cockpit's `baseline`. Called by the
/// frame loop once per frame, as it locates them.
pub(crate) fn hold_head(views: &mut [xr::View], baseline: Option<Baseline>, now: Instant) {
    let mut held = HELD_HEAD.lock();
    let Some(head) = published(now).map(|published| published.head) else {
        *held = None;
        return;
    };
    let [left, right] = views else {
        return;
    };
    let poses =
        *held.get_or_insert_with(|| Baseline::face_ahead(baseline, [left.pose, right.pose]));
    [left.pose, right.pose] = Baseline::moved(baseline, poses, &head);
}

/// The scripted controllers at `now`, while a script holds them.
pub(crate) fn latest(now: Instant) -> Option<Controllers> {
    published(now).map(|published| published.controllers)
}

fn published(now: Instant) -> Option<Published> {
    SLOT.lock()
        .filter(|published| now.saturating_duration_since(published.at) <= MAX_SILENCE)
}

/// What the script last published.
#[derive(Debug, Copy, Clone)]
struct Published {
    at: Instant,
    controllers: Controllers,
    head: HeadMove,
}

/// Both scripted controllers, read by the paths the actions are bound to.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Controllers([Controller; 2]);

impl Controllers {
    pub(crate) fn grip(&self, hand: Hand) -> TrackedPose {
        self.tracked(hand, |c| c.grip)
    }

    pub(crate) fn aim(&self, hand: Hand) -> TrackedPose {
        self.tracked(hand, |c| c.aim)
    }

    /// The boolean raw input `input` on `hand`.
    pub(crate) fn bool(&self, input: Input, hand: Hand) -> bool {
        self.raw(input, hand).is_some_and(Value::bool)
    }

    /// The scalar raw input `input` on `hand`.
    pub(crate) fn float(&self, input: Input, hand: Hand) -> f32 {
        self.raw(input, hand).map_or(0.0, Value::float)
    }

    /// The two-axis raw input `input` on `hand`.
    pub(crate) fn vec2(&self, input: Input, hand: Hand) -> Vec2 {
        self.raw(input, hand).map_or(Vec2::ZERO, Value::vec2)
    }

    /// The state of action `index` of `set` on `hand`, for a player whose dominant hand is
    /// `dominant`: its default binding's input there, and inactive on a hand without one.
    pub(crate) fn semantic(
        &self,
        set: SemanticSet,
        index: usize,
        hand: Hand,
        dominant: Hand,
    ) -> ActionState {
        let kind = set.actions()[index].kind;
        let value = defaults::default_path(set, index, PROFILE, hand, dominant)
            .and_then(|path| read(&self.0[hand.index()].inputs, path));
        ActionState {
            active: value.is_some(),
            value: value.map_or(ActionValue::rest(kind), |value| match kind {
                ActionKind::Bool => ActionValue::Bool(value.bool()),
                ActionKind::Float => ActionValue::Float(value.float()),
                ActionKind::Vec2 => ActionValue::Vec2(value.vec2()),
            }),
            down: false,
        }
    }

    fn tracked(&self, hand: Hand, pose: impl Fn(&Controller) -> Pose) -> TrackedPose {
        let controller = &self.0[hand.index()];
        TrackedPose {
            pose: pose(controller),
            position_valid: true,
            orientation_valid: true,
            position_tracked: true,
            orientation_tracked: true,
            linear_velocity: Some(controller.linear_velocity),
            angular_velocity: Some(controller.angular_velocity),
        }
    }

    fn raw(&self, input: Input, hand: Hand) -> Option<Value> {
        read(&self.0[hand.index()].inputs, binding(PROFILE, hand, input)?)
    }
}

/// An input's value as its component gives it, which a differently typed action converts as the
/// runtime does.
#[derive(Debug, Copy, Clone, PartialEq)]
enum Value {
    Bool(bool),
    Float(f32),
    Vec2(Vec2),
}

impl Value {
    fn bool(self) -> bool {
        match self {
            Self::Bool(value) => value,
            Self::Float(value) => value > 0.5,
            Self::Vec2(_) => false,
        }
    }

    fn float(self) -> f32 {
        match self {
            Self::Bool(value) => f32::from(value),
            Self::Float(value) => value,
            Self::Vec2(_) => 0.0,
        }
    }

    fn vec2(self) -> Vec2 {
        match self {
            Self::Vec2(value) => value,
            Self::Bool(_) | Self::Float(_) => Vec2::ZERO,
        }
    }
}

/// The value at the component path `path`, relative to the hand's user path, or `None` for one the
/// Index controller lacks.
fn read(inputs: &HandInputs, path: &str) -> Option<Value> {
    Some(match path {
        "input/trigger/click" => Value::Bool(inputs.trigger_click),
        "input/trigger/touch" => Value::Bool(inputs.trigger_touch),
        "input/trigger/value" => Value::Float(inputs.trigger),
        "input/squeeze/value" => Value::Float(inputs.squeeze),
        "input/squeeze/force" => Value::Float(inputs.squeeze_force),
        "input/thumbstick" => Value::Vec2(inputs.thumbstick),
        "input/thumbstick/x" => Value::Float(inputs.thumbstick.x),
        "input/thumbstick/y" => Value::Float(inputs.thumbstick.y),
        "input/thumbstick/click" => Value::Bool(inputs.thumbstick_click),
        "input/thumbstick/touch" => Value::Bool(inputs.thumbstick_touch),
        "input/trackpad" => Value::Vec2(inputs.trackpad),
        "input/trackpad/force" => Value::Float(inputs.trackpad_force),
        "input/trackpad/touch" => Value::Bool(inputs.trackpad_touch),
        "input/a/click" => Value::Bool(inputs.a_click),
        "input/a/touch" => Value::Bool(inputs.a_touch),
        "input/b/click" => Value::Bool(inputs.b_click),
        "input/b/touch" => Value::Bool(inputs.b_touch),
        "input/system/click" => Value::Bool(inputs.system_click),
        _ => return None,
    })
}

/// How long a script may be silent and keep the hands. A game thread that stalls (a Steam callback
/// holds it for half a second) reads real controllers afresh as it comes back, so the script's have
/// to outlast the stall: hands gone for one frame put every weapon away.
const MAX_SILENCE: Duration = Duration::from_secs(3);

static SLOT: Mutex<Option<Published>> = Mutex::new(None);

/// The pose each view is held at, while a script runs ([`hold_head`]).
static HELD_HEAD: Mutex<Option<[xr::Posef; 2]>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use glam::Quat;
    use jc3vr_input::semantic::vocabulary::OnFootAction;

    use super::*;
    use crate::vr::input::layout::{BoolInput, FloatInput, Vec2Input};

    fn controllers(right: HandInputs) -> Controllers {
        Controllers([
            Controller::default(),
            Controller {
                inputs: right,
                ..Controller::default()
            },
        ])
    }

    #[test]
    fn every_raw_input_and_default_binding_reads_from_a_component_the_script_has() {
        let inputs = HandInputs::default();
        for hand in Hand::BOTH {
            for input in BoolInput::ALL
                .map(Input::Bool)
                .into_iter()
                .chain(FloatInput::ALL.map(Input::Float))
                .chain(Vec2Input::ALL.map(Input::Vec2))
            {
                let path = binding(PROFILE, hand, input).expect("the Index has every raw input");
                assert!(read(&inputs, path).is_some(), "{path}");
            }
            for set in SemanticSet::ALL {
                for index in 0..set.actions().len() {
                    if let Some(path) =
                        defaults::default_path(set, index, PROFILE, hand, Hand::Right)
                    {
                        assert!(read(&inputs, path).is_some(), "{path}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_trigger_reads_as_the_raw_trigger_and_as_the_fire_action_of_the_dominant_hand() {
        let pulled = controllers(HandInputs {
            trigger: 1.0,
            trigger_click: true,
            ..HandInputs::default()
        });
        assert_eq!(
            pulled.float(Input::Float(FloatInput::Trigger), Hand::Right),
            1.0
        );
        assert!(pulled.bool(Input::Bool(BoolInput::TriggerClick), Hand::Right));
        assert!(!pulled.bool(Input::Bool(BoolInput::TriggerClick), Hand::Left));
        let set = SemanticSet::OnFoot;
        let fire = OnFootAction::ALL
            .iter()
            .position(|a| *a == OnFootAction::Fire)
            .unwrap();
        let right = pulled.semantic(set, fire, Hand::Right, Hand::Right);
        assert!(right.active);
        assert_eq!(right.value, ActionValue::Float(1.0));
        assert!(!pulled.semantic(set, fire, Hand::Left, Hand::Right).active);
        // For a left-handed player the same trigger is the off hand's.
        assert!(!pulled.semantic(set, fire, Hand::Right, Hand::Left).active);
    }

    #[test]
    fn a_silent_script_gives_the_hands_back() {
        publish([Controller::default(); 2], HeadMove::default());
        let now = Instant::now();
        assert!(latest(now + Duration::from_secs(1)).is_some(), "a stall");
        assert!(latest(now + MAX_SILENCE * 2).is_none());
        // The head is held from the script's first frame to its last, level and facing ahead: turned a
        // quarter to the left there, its eyes are in line ahead of it and not beside each other.
        let turned = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let view = |x: f32, side: f32| {
            let at = Vec3::X * x + turned * (Vec3::X * side);
            xr::View {
                pose: xr::Posef {
                    position: xr::Vector3f {
                        x: at.x,
                        y: at.y,
                        z: at.z,
                    },
                    orientation: xr::Quaternionf {
                        x: turned.x,
                        y: turned.y,
                        z: turned.z,
                        w: turned.w,
                    },
                },
                fov: xr::Fovf::default(),
            }
        };
        let held_at = |x, now| {
            let mut views = [view(x, -0.03), view(x, 0.03)];
            hold_head(&mut views, None, now);
            views.map(|view| (view.pose.position, view.pose.orientation.w))
        };
        let near = |(at, w): (xr::Vector3f, f32), x: f32| {
            assert!((at.x - x).abs() < 1e-6 && at.z.abs() < 1e-6, "{at:?}");
            assert!((w - 1.0).abs() < 1e-6, "{w}");
        };
        for x in [0.1, 0.3] {
            let [left, right] = held_at(x, now);
            near(left, 0.1 - 0.03);
            near(right, 0.1 + 0.03);
        }
        // A lean moves both eyes.
        let head = HeadMove {
            lean: Vec3::X * 0.2,
            ..HeadMove::default()
        };
        publish([Controller::default(); 2], head);
        let [left, _] = held_at(0.3, Instant::now());
        near(left, 0.1 + 0.2 - 0.03);
        clear();
        assert!(latest(now).is_none());
        let [left, _] = held_at(0.3, now);
        assert!((left.0.x - 0.3).abs() < 1e-6 && (left.0.z - 0.03).abs() < 1e-6);
    }
}
