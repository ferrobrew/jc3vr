//! The hands' script: a request's `[stage.hands]` table checked into timed steps, and the player that
//! turns them into a pair of controllers each frame. Pure.

use std::time::Duration;

use glam::{EulerRot, Quat, Vec2, Vec3};
use jc3vr_body::controllers::grab::{GrabVolume, socket::Socket};
use jc3vr_input::frame::{Hand, HandInputs, Pose};
use jc3vr_view::vr::input::scripted::{Controller, HeadMove};
use serde::Deserialize;

use crate::testing::occupant::StagedSeat;

/// The `[stage.hands]` table of a request file, before validation.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HandsTable {
    /// How long into the settle the script begins, seconds: the hands rest before the player until
    /// then.
    start_s: f32,
    /// Whether the hands stay as the script leaves them once the stage is over, until the next
    /// stage, so that a visual configuration can capture them.
    #[serde(default)]
    hold: bool,
    /// Whether the player's guns have all the ammunition they ask for while the script plays: a
    /// weapon just given may come with none beyond what is in it.
    #[serde(default)]
    unlimited_ammo: bool,
    #[serde(default)]
    step: Vec<StepTable>,
}

/// One `[[stage.hands.step]]`: a hand's move, its inputs, or both; the head's lean; a weapon given; or
/// the player seated.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct StepTable {
    /// When the step begins, seconds since the script began.
    at_s: f32,
    #[serde(deserialize_with = "hand")]
    hand: Option<Hand>,
    /// The grab target to bring the grip to, by the label the grip's log and readouts give it.
    to: Option<String>,
    /// The point to bring the drawn grip to, from the head along the cockpit frame's axes.
    at: Option<[f32; 3]>,
    /// Added to where `to` or `at` is, or on its own a move from where the hand is.
    by: Option<[f32; 3]>,
    /// Where the head leans to, from where it was held as the script began, along the cockpit frame's
    /// axes. The hands that are not on a target go with it.
    lean: Option<[f32; 3]>,
    /// Where the head looks: pitch up and yaw to the left, degrees, from level and ahead. The hands stay
    /// where they are.
    look_deg: Option<[f32; 2]>,
    /// How long the hand or the head takes to get there, seconds.
    over_s: Option<f32>,
    /// Where the hand points: pitch up, yaw to the left, and roll to the left, degrees.
    aim_deg: Option<[f32; 3]>,
    squeeze: Option<f32>,
    trigger: Option<f32>,
    stick: Option<[f32; 2]>,
    /// The buttons held from this step until the hand's next step that names some.
    buttons: Option<Vec<ScriptButton>>,
    /// The shipped weapon definition to give the player: into `hand`, or onto `socket`.
    give: Option<String>,
    socket: Option<String>,
    /// The front seat of the nearest vehicle to put the player in.
    seat: Option<StagedSeat>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ScriptButton {
    A,
    B,
    Stick,
    System,
}

/// A checked script.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HandsScript {
    pub(super) start: Duration,
    pub(super) hold: bool,
    pub(super) unlimited_ammo: bool,
    steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq)]
struct Step {
    at_s: f32,
    does: Does,
}

#[derive(Debug, Clone, PartialEq)]
enum Does {
    Hand {
        hand: Hand,
        change: Change,
    },
    /// What a step leaves out of the head's move stays as it was.
    Head {
        lean: Option<Vec3>,
        look: Option<Vec2>,
        over_s: f32,
    },
    Act(Act),
}

/// What a step changes about a hand: what it leaves out stays as it was.
#[derive(Debug, Clone, PartialEq)]
struct Change {
    goal: Option<Goal>,
    over_s: f32,
    aim: Option<Quat>,
    squeeze: Option<f32>,
    trigger: Option<f32>,
    stick: Option<Vec2>,
    buttons: Option<Vec<ScriptButton>>,
}

/// Where a step brings the grip.
#[derive(Debug, Clone, PartialEq)]
enum Goal {
    /// By a grab target, from its grab point.
    Target { label: String, by: Vec3 },
    /// A point from the head.
    Point(Vec3),
    /// From where the hand is when the step begins.
    By(Vec3),
}

/// Something a step does to the player rather than to a hand.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Act {
    GiveHand { hand: Hand, name: String },
    GiveSocket { socket: Socket, name: String },
    Seat(StagedSeat),
}

/// Why a script is invalid.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum HandsError {
    /// A value of the step is not finite, or an input is outside its range.
    Value(usize),
    TooManySteps(usize),
    /// The step does nothing, or does two things at once.
    Unclear(usize),
    /// The step comes before the one ahead of it.
    Order(usize),
    /// The step begins or arrives after the settle ends.
    AfterSettle(usize),
    /// The step names no socket on the body.
    Socket(usize, String),
}

impl std::fmt::Display for HandsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Value(step) => write!(f, "hands: step {step} has a value out of range"),
            Self::TooManySteps(count) => {
                write!(f, "hands: {count} steps exceed the limit of {MAX_STEPS}")
            }
            Self::Unclear(step) => write!(
                f,
                "hands: step {step} must do one thing: work a hand, give a weapon, or take a seat"
            ),
            Self::Order(step) => write!(f, "hands: step {step} comes before the one ahead of it"),
            Self::AfterSettle(step) => write!(f, "hands: step {step} runs past the settle"),
            Self::Socket(step, name) => {
                write!(f, "hands: step {step} names \"{name}\", which is no socket")
            }
        }
    }
}

impl HandsScript {
    pub(crate) fn new(table: HandsTable, settle: Duration) -> Result<Self, HandsError> {
        let start = Duration::try_from_secs_f32(table.start_s).map_err(|_| HandsError::Value(0))?;
        if table.step.len() > MAX_STEPS {
            return Err(HandsError::TooManySteps(table.step.len()));
        }
        let mut last_s = 0.0;
        let mut steps = Vec::with_capacity(table.step.len());
        for (index, step) in table.step.into_iter().enumerate() {
            let at_s = step.at_s;
            let over_s = step.over_s.unwrap_or(DEFAULT_OVER_S);
            if !at_s.is_finite() || !(0.0..=MAX_OVER_S).contains(&over_s) {
                return Err(HandsError::Value(index));
            }
            if at_s < last_s {
                return Err(HandsError::Order(index));
            }
            last_s = at_s;
            if table.start_s + at_s + over_s > settle.as_secs_f32() {
                return Err(HandsError::AfterSettle(index));
            }
            steps.push(Step {
                at_s,
                does: step.does(index, over_s)?,
            });
        }
        Ok(Self {
            start,
            hold: table.hold,
            unlimited_ammo: table.unlimited_ammo,
            steps,
        })
    }
}

impl StepTable {
    fn does(self, index: usize, over_s: f32) -> Result<Does, HandsError> {
        let unclear = || HandsError::Unclear(index);
        let works_hand = self.to.is_some()
            || self.at.is_some()
            || self.by.is_some()
            || self.aim_deg.is_some()
            || self.squeeze.is_some()
            || self.trigger.is_some()
            || self.stick.is_some()
            || self.buttons.is_some();
        let acts = usize::from(works_hand)
            + usize::from(self.lean.is_some() || self.look_deg.is_some())
            + usize::from(self.give.is_some())
            + usize::from(self.seat.is_some());
        if acts != 1 {
            return Err(unclear());
        }
        if self.lean.is_some() || self.look_deg.is_some() {
            let lean = self.lean.map(Vec3::from_array);
            let look = self
                .look_deg
                .map(|degrees| Vec2::from_array(degrees.map(f32::to_radians)));
            let finite = lean.is_none_or(Vec3::is_finite) && look.is_none_or(Vec2::is_finite);
            return match (self.hand, self.socket) {
                (None, None) if finite => Ok(Does::Head { lean, look, over_s }),
                (None, None) => Err(HandsError::Value(index)),
                _ => Err(unclear()),
            };
        }
        if let Some(seat) = self.seat {
            return match (self.hand, self.socket) {
                (None, None) => Ok(Does::Act(Act::Seat(seat))),
                _ => Err(unclear()),
            };
        }
        if let Some(name) = self.give {
            return Ok(Does::Act(match (self.hand, self.socket) {
                (Some(hand), None) => Act::GiveHand { hand, name },
                (None, Some(label)) => Act::GiveSocket {
                    socket: Socket::ALL
                        .into_iter()
                        .find(|&socket| GrabVolume::Socket(socket).label() == label)
                        .ok_or(HandsError::Socket(index, label))?,
                    name,
                },
                _ => return Err(unclear()),
            }));
        }
        let hand = self
            .hand
            .filter(|_| self.socket.is_none())
            .ok_or_else(unclear)?;
        let point = |point: Option<[f32; 3]>| -> Result<Option<Vec3>, HandsError> {
            match point.map(Vec3::from_array) {
                Some(point) if !point.is_finite() => Err(HandsError::Value(index)),
                point => Ok(point),
            }
        };
        let within = |value: Option<f32>| -> Result<Option<f32>, HandsError> {
            match value {
                Some(value) if !(0.0..=1.0).contains(&value) => Err(HandsError::Value(index)),
                value => Ok(value),
            }
        };
        let by = point(self.by)?;
        let goal = match (self.to, point(self.at)?) {
            (Some(_), Some(_)) => return Err(unclear()),
            (Some(label), None) => Some(Goal::Target {
                label,
                by: by.unwrap_or(Vec3::ZERO),
            }),
            (None, Some(at)) => Some(Goal::Point(at + by.unwrap_or(Vec3::ZERO))),
            (None, None) => by.map(Goal::By),
        };
        let aim = point(self.aim_deg)?.map(aim_rotation);
        let stick = self.stick.map(Vec2::from_array);
        if stick.is_some_and(|stick| !stick.is_finite() || stick.abs().max_element() > 1.0) {
            return Err(HandsError::Value(index));
        }
        Ok(Does::Hand {
            hand,
            change: Change {
                goal,
                over_s,
                aim,
                squeeze: within(self.squeeze)?,
                trigger: within(self.trigger)?,
                stick,
                buttons: self.buttons,
            },
        })
    }
}

/// What the player reports as it goes.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Happening {
    /// A step begins; it does this to the player.
    Act { step: usize, act: Act },
    /// A hand set off for a grab target that was placed at `at`.
    SetOff {
        step: usize,
        hand: Hand,
        label: String,
        at: Vec3,
    },
    /// A hand's way to where its step sends it is over. The drawn hand is `short_m` from there: an
    /// arm reaches only so far.
    Arrived {
        step: usize,
        hand: Hand,
        at: Vec3,
        short_m: f32,
    },
    /// The grab target of a hand's step was never placed.
    Missing {
        step: usize,
        hand: Hand,
        label: String,
    },
}

/// Where the player's body has the hands, in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Body {
    /// The head. The hands sway with it between moves, as a player's do.
    pub head: Vec3,
    /// How far each drawn hand is from its controller, by [`Hand::index`]: the script's places are
    /// the drawn hand's.
    pub carried: [Vec3; 2],
}

/// A script being played.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Player {
    script: HandsScript,
    next: usize,
    hands: [Playing; 2],
    head: MovingHead,
    now_s: Option<f32>,
}

/// The head's move, on its way or done.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct MovingHead {
    from: HeadMove,
    to: HeadMove,
    since_s: f32,
    over_s: f32,
}

impl MovingHead {
    fn at(&self, now_s: f32) -> HeadMove {
        let (_, eased) = way(self.since_s, self.over_s, now_s);
        HeadMove {
            lean: self.from.lean.lerp(self.to.lean, eased),
            look: self.from.look.lerp(self.to.look, eased),
        }
    }
}

/// How much of a move begun at `started_s` and `over_s` long is done at `now_s`, in time and in
/// distance: a body starts and stops its reach gently.
fn way(started_s: f32, over_s: f32, now_s: f32) -> (f32, f32) {
    let share = if over_s > 0.0 {
        ((now_s - started_s) / over_s).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (share, share * share * (3.0 - 2.0 * share))
}

impl Player {
    pub(super) fn new(script: HandsScript) -> Self {
        Self {
            script,
            next: 0,
            hands: Hand::BOTH.map(Playing::at_rest),
            head: MovingHead::default(),
            now_s: None,
        }
    }

    /// The hands `now_s` seconds since the script began, or before it when negative, with what
    /// happened on the way. `placed` finds a grab target's point in the cockpit frame for a hand.
    pub(super) fn advance(
        &mut self,
        now_s: f32,
        body: Body,
        placed: impl Fn(&str, Hand) -> Option<Vec3>,
    ) -> ([Controller; 2], Vec<Happening>) {
        let dt = self.now_s.map_or(0.0, |last| now_s - last);
        self.now_s = Some(now_s);
        let mut happened = Vec::new();
        while let Some(step) = self.script.steps.get(self.next)
            && step.at_s <= now_s
        {
            let index = self.next;
            self.next += 1;
            match &step.does {
                Does::Act(act) => happened.push(Happening::Act {
                    step: index,
                    act: act.clone(),
                }),
                &Does::Head { lean, look, over_s } => {
                    self.head = MovingHead {
                        from: self.head.at(now_s),
                        to: HeadMove {
                            lean: lean.unwrap_or(self.head.to.lean),
                            look: look.unwrap_or(self.head.to.look),
                        },
                        since_s: now_s,
                        over_s,
                    };
                }
                Does::Hand { hand, change } => {
                    let playing = &mut self.hands[hand.index()];
                    happened.extend(playing.missing(*hand));
                    playing.change(index, change, now_s);
                }
            }
        }
        let controllers = Hand::BOTH.map(|hand| {
            let playing = &mut self.hands[hand.index()];
            happened.extend(playing.travel(
                hand,
                now_s,
                dt,
                body.head,
                body.carried[hand.index()],
                &placed,
            ));
            playing.controller(hand)
        });
        (controllers, happened)
    }

    /// Where the head is, as of the last frame played.
    pub(super) fn head(&self) -> HeadMove {
        self.now_s
            .map_or(HeadMove::default(), |now_s| self.head.at(now_s))
    }

    /// The hands as they were last played, still: what a script that holds leaves behind.
    pub(super) fn still(&self) -> [Controller; 2] {
        Hand::BOTH.map(|hand| {
            Playing {
                linear_velocity: Vec3::ZERO,
                angular_velocity: Vec3::ZERO,
                ..self.hands[hand.index()].clone()
            }
            .controller(hand)
        })
    }

    /// The targets the hands were still looking for when the script ended.
    pub(super) fn end(&mut self) -> Vec<Happening> {
        Hand::BOTH
            .into_iter()
            .filter_map(|hand| self.hands[hand.index()].missing(hand))
            .collect()
    }
}

/// One hand as the script has it.
#[derive(Debug, Clone, PartialEq)]
struct Playing {
    /// The grip from the head.
    grip: Vec3,
    /// The head, as of the last frame.
    head: Vec3,
    aim: Quat,
    linear_velocity: Vec3,
    angular_velocity: Vec3,
    inputs: HandInputs,
    travel: Option<Travel>,
}

/// A hand on its way.
#[derive(Debug, Clone, PartialEq)]
struct Travel {
    step: usize,
    goal: Goal,
    /// Where `goal` was last found: a grab target is followed on the way, and then for as long as
    /// the hand is open, as a player's hand stays on what it reached for until it closes.
    found: Option<Vec3>,
    /// The grip from the head as the hand set off.
    from: Vec3,
    from_aim: Quat,
    to_aim: Quat,
    started_s: f32,
    over_s: f32,
    arrived: bool,
}

impl Playing {
    /// A hand held out before the player with nothing pressed.
    fn at_rest(hand: Hand) -> Self {
        let side = match hand {
            Hand::Left => -1.0,
            Hand::Right => 1.0,
        };
        Self {
            grip: REST * Vec3::new(side, 1.0, 1.0),
            head: Vec3::ZERO,
            aim: Quat::IDENTITY,
            linear_velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            inputs: HandInputs::default(),
            travel: None,
        }
    }

    fn change(&mut self, step: usize, change: &Change, now_s: f32) {
        let inputs = &mut self.inputs;
        if let Some(squeeze) = change.squeeze {
            inputs.squeeze = squeeze;
            inputs.squeeze_force = squeeze;
        }
        if let Some(trigger) = change.trigger {
            inputs.trigger = trigger;
            inputs.trigger_click = trigger >= 1.0;
            inputs.trigger_touch = trigger > 0.0;
        }
        if let Some(stick) = change.stick {
            inputs.thumbstick = stick;
            inputs.thumbstick_touch = stick != Vec2::ZERO;
        }
        if let Some(buttons) = &change.buttons {
            let holds = |button| buttons.contains(&button);
            inputs.a_click = holds(ScriptButton::A);
            inputs.a_touch = inputs.a_click;
            inputs.b_click = holds(ScriptButton::B);
            inputs.b_touch = inputs.b_click;
            inputs.thumbstick_click = holds(ScriptButton::Stick);
            inputs.system_click = holds(ScriptButton::System);
        }
        if change.goal.is_some() || change.aim.is_some() {
            self.travel = Some(Travel {
                step,
                goal: change.goal.clone().unwrap_or(Goal::By(Vec3::ZERO)),
                found: None,
                from: self.grip,
                from_aim: self.aim,
                to_aim: change.aim.unwrap_or(self.aim),
                started_s: now_s,
                over_s: change.over_s,
                arrived: false,
            });
        } else if self.inputs.squeeze > 0.0 {
            self.travel.take_if(|travel| travel.arrived);
        }
    }

    fn travel(
        &mut self,
        hand: Hand,
        now_s: f32,
        dt: f32,
        head: Vec3,
        carried: Vec3,
        placed: &impl Fn(&str, Hand) -> Option<Vec3>,
    ) -> Vec<Happening> {
        let (from, from_aim) = (self.head + self.grip, self.aim);
        self.head = head;
        let mut happened = Vec::new();
        if let Some(travel) = self.travel.as_mut() {
            let found_now = match &travel.goal {
                Goal::Target { label, by } => placed(label, hand).map(|at| (at + *by, label)),
                Goal::Point(at) => {
                    travel.found = Some(head + *at);
                    None
                }
                Goal::By(by) => {
                    travel.found = Some(head + travel.from + carried + *by);
                    None
                }
            };
            if let Some((at, label)) = found_now {
                if travel.found.is_none() {
                    travel.started_s = now_s;
                    happened.push(Happening::SetOff {
                        step: travel.step,
                        hand,
                        label: label.clone(),
                        at,
                    });
                }
                travel.found = Some(at);
            }
            // A target gone since the hand arrived leaves the hand where it is.
            let gone = travel.arrived && found_now.is_none();
            if let Some(goal) = travel.found.filter(|_| !gone) {
                let (share, eased) = way(travel.started_s, travel.over_s, now_s);
                self.grip = travel.from.lerp(goal - carried - head, eased);
                self.aim = travel.from_aim.slerp(travel.to_aim, eased);
                if share >= 1.0 && !travel.arrived {
                    travel.arrived = true;
                    happened.push(Happening::Arrived {
                        step: travel.step,
                        hand,
                        at: goal,
                        short_m: (from + carried).distance(goal),
                    });
                }
            }
        }
        let open = self.inputs.squeeze == 0.0;
        self.travel.take_if(|travel| {
            travel.arrived && !(open && matches!(travel.goal, Goal::Target { .. }))
        });
        if dt > 0.0 {
            self.linear_velocity = (head + self.grip - from) / dt;
            self.angular_velocity = (self.aim * from_aim.inverse()).to_scaled_axis() / dt;
        }
        happened
    }

    /// The grab target the hand is looking for, if it has not found it.
    fn missing(&mut self, hand: Hand) -> Option<Happening> {
        self.travel
            .take_if(|travel| travel.found.is_none())
            .and_then(|travel| match travel.goal {
                Goal::Target { label, .. } => Some(Happening::Missing {
                    step: travel.step,
                    hand,
                    label,
                }),
                Goal::Point(_) | Goal::By(_) => None,
            })
    }

    fn controller(&self, hand: Hand) -> Controller {
        let grip = grip_in_aim(hand);
        let at = self.head + self.grip;
        Controller {
            grip: Pose {
                position: at,
                orientation: self.aim * grip.orientation,
            },
            aim: Pose {
                position: at - self.aim * grip.position,
                orientation: self.aim,
            },
            linear_velocity: self.linear_velocity,
            angular_velocity: self.angular_velocity,
            inputs: self.inputs,
        }
    }
}

/// The grip pose in the frame of the aim pose, as the runtime reports a pair of Index controllers.
fn grip_in_aim(hand: Hand) -> Pose {
    let side = match hand {
        Hand::Left => 1.0,
        Hand::Right => -1.0,
    };
    Pose {
        position: Vec3::new(0.0036 * side, -0.0708, 0.0843),
        orientation: Quat::from_xyzw(0.4648, 0.0244 * side, 0.008 * side, 0.8851).normalize(),
    }
}

fn aim_rotation(degrees: Vec3) -> Quat {
    let [pitch, yaw, roll] = degrees.to_array().map(f32::to_radians);
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll)
}

/// Read a hand by its label.
fn hand<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<Hand>, D::Error> {
    let label = String::deserialize(input)?;
    Hand::BOTH
        .into_iter()
        .find(|hand| hand.label() == label)
        .map(Some)
        .ok_or_else(|| serde::de::Error::custom("a hand is \"left\" or \"right\""))
}

/// The most steps a script may have.
const MAX_STEPS: usize = 128;
/// How long a move takes when its step does not say, seconds: an ordinary reach.
const DEFAULT_OVER_S: f32 = 0.4;
/// The longest a move may take, seconds.
const MAX_OVER_S: f32 = 30.0;
/// Where the right hand rests from the head: before the player, below the eyes.
const REST: Vec3 = Vec3::new(0.2, -0.4, -0.35);

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use test_case::test_case;

    use super::*;

    const SETTLE: Duration = Duration::from_secs(20);
    /// The head at the origin, and the drawn hands where their controllers are.
    const STILL: Body = Body {
        head: Vec3::ZERO,
        carried: [Vec3::ZERO; 2],
    };

    fn script(text: &str) -> Result<HandsScript, String> {
        let table: HandsTable = toml::from_str(text).map_err(|e| e.to_string())?;
        HandsScript::new(table, SETTLE).map_err(|e| e.to_string())
    }

    fn player(steps: &str) -> Player {
        Player::new(script(&format!("start_s = 1.0\n{steps}")).unwrap())
    }

    fn nowhere(_: &str, _: Hand) -> Option<Vec3> {
        None
    }

    #[test]
    fn a_hand_goes_to_a_target_and_squeezes_there() {
        let hip = Vec3::new(0.2, -0.8, 0.0);
        let placed =
            |label: &str, hand| (label == "right hip socket" && hand == Hand::Right).then_some(hip);
        let mut player = player(
            "[[step]]\nat_s = 1.0\nhand = 'right'\nto = 'right hip socket'\nover_s = 0.5\n\
             [[step]]\nat_s = 2.0\nhand = 'right'\nsqueeze = 1.0\n",
        );
        let (rest, happened) = player.advance(0.0, STILL, placed);
        assert_eq!(happened, []);
        assert_eq!(rest[1].grip.position, REST);
        assert_eq!(rest[0].grip.position, REST * Vec3::new(-1.0, 1.0, 1.0));
        let (_, happened) = player.advance(1.0, STILL, placed);
        assert!(matches!(happened[..], [Happening::SetOff { step: 0, .. }]));
        let (halfway, _) = player.advance(1.25, STILL, placed);
        assert!((halfway[1].grip.position - REST.midpoint(hip)).length() < 1e-5);
        assert!(halfway[1].linear_velocity.y < 0.0);
        let (there, happened) = player.advance(1.6, STILL, placed);
        assert_eq!(there[1].grip.position, hip);
        assert!(matches!(happened[..], [Happening::Arrived { step: 0, .. }]));
        assert_eq!(there[1].inputs.squeeze, 0.0);
        let (closed, _) = player.advance(2.0, STILL, placed);
        assert_eq!(closed[1].inputs.squeeze, 1.0);
        assert_eq!(closed[1].inputs.squeeze_force, 1.0);
        assert_eq!(closed[1].linear_velocity, Vec3::ZERO);
        assert_eq!(closed[0].inputs, HandInputs::default());
    }

    #[test]
    fn the_drawn_hand_is_what_arrives() {
        let mut player = player(
            "[[step]]\nat_s = 0.0\nhand = 'right'\nto = 'wheel'\nover_s = 0.5\n\
             [[step]]\nat_s = 1.0\nhand = 'right'\nby = [0.0, 0.1, 0.0]\nover_s = 0.0\n",
        );
        let wheel = Vec3::new(0.1, -0.4, -0.5);
        let carried = [Vec3::ZERO, Vec3::new(0.0, -0.05, 0.1)];
        let mut at = |now_s: f32| {
            player
                .advance(now_s, Body { carried, ..STILL }, |_, _| Some(wheel))
                .0[1]
                .grip
                .position
        };
        at(0.0);
        assert!((at(0.6) + carried[1] - wheel).length() < 1e-6);
        // A move from where the hand is stays one, however the hand is carried.
        assert!((at(1.0) + carried[1] - wheel - Vec3::Y * 0.1).length() < 1e-6);
    }

    #[test]
    fn a_hand_sways_with_the_head_and_still_arrives() {
        let mut player =
            player("[[step]]\nat_s = 1.0\nhand = 'left'\nto = 'wheel'\nover_s = 0.5\n");
        let wheel = Vec3::new(0.1, -0.4, -0.5);
        let mut at = |now_s: f32, x: f32| {
            let head = Vec3::X * x;
            let (hands, _) = player.advance(now_s, Body { head, ..STILL }, |_, _| Some(wheel));
            hands[0].grip.position
        };
        let rest = at(0.0, 0.0);
        assert_eq!(at(0.5, 0.1), rest + Vec3::X * 0.1);
        at(1.0, 0.1);
        assert!((at(1.6, 0.05) - wheel).length() < 1e-6);
        // Open, it stays on the target however the head sways.
        assert!((at(2.0, 0.15) - wheel).length() < 1e-6);
    }

    #[test]
    fn a_hand_waits_for_its_target_and_says_when_it_never_comes() {
        let steps = "[[step]]\nat_s = 1.0\nhand = 'left'\nto = 'magazine well'\nover_s = 0.5\n\
                     [[step]]\nat_s = 5.0\nhand = 'left'\nat = [0.0, 0.0, -0.3]\n";
        let mut waits = player(steps);
        waits.advance(1.0, STILL, nowhere);
        let (waiting, happened) = waits.advance(2.0, STILL, nowhere);
        assert_eq!(happened, []);
        assert_eq!(waiting[0].linear_velocity, Vec3::ZERO);
        let well = Vec3::new(0.1, -0.2, -0.4);
        waits.advance(2.5, STILL, |_, _| Some(well));
        // The way there takes its whole time from when the target appears, not from the step.
        let (on_the_way, _) = waits.advance(2.75, STILL, |_, _| Some(well));
        assert_ne!(on_the_way[0].grip.position, well);
        let (there, _) = waits.advance(3.0, STILL, |_, _| Some(well));
        assert!((there[0].grip.position - well).length() < 1e-6);

        let mut never = player(steps);
        never.advance(1.0, STILL, nowhere);
        let (_, happened) = never.advance(5.0, STILL, nowhere);
        assert_eq!(
            happened,
            [Happening::Missing {
                step: 0,
                hand: Hand::Left,
                label: "magazine well".to_owned()
            }]
        );
    }

    #[test]
    fn an_open_hand_stays_on_its_target_until_it_closes() {
        let mut player = player(
            "[[step]]\nat_s = 0.0\nhand = 'left'\nto = 'wheel'\nover_s = 0.5\n\
             [[step]]\nat_s = 2.0\nhand = 'left'\nsqueeze = 1.0\n",
        );
        player.advance(0.0, STILL, |_, _| Some(Vec3::X));
        player.advance(0.6, STILL, |_, _| Some(Vec3::X));
        let (moved, happened) = player.advance(1.0, STILL, |_, _| Some(Vec3::Y));
        assert_eq!(moved[0].grip.position, Vec3::Y);
        assert_eq!(happened, []);
        let (gone, _) = player.advance(1.5, STILL, nowhere);
        assert_eq!(gone[0].grip.position, Vec3::Y);
        let (closed, _) = player.advance(2.0, STILL, |_, _| Some(Vec3::Z));
        assert_eq!(closed[0].grip.position, Vec3::Y);
        let (after, _) = player.advance(3.0, STILL, |_, _| Some(Vec3::Z));
        assert_eq!(after[0].grip.position, Vec3::Y);
    }

    #[test]
    fn the_hand_points_where_the_step_says_and_the_two_poses_stay_one_controller() {
        let mut player = player(
            "[[step]]\nat_s = 0.0\nhand = 'right'\naim_deg = [90.0, 0.0, 0.0]\nover_s = 0.0\n\
             [[step]]\nat_s = 0.0\nhand = 'left'\naim_deg = [0.0, 90.0, 0.0]\nover_s = 0.0\n",
        );
        let (hands, _) = player.advance(0.0, STILL, nowhere);
        assert!((hands[1].aim.orientation * Vec3::NEG_Z - Vec3::Y).length() < 1e-5);
        assert!((hands[0].aim.orientation * Vec3::NEG_Z - Vec3::NEG_X).length() < 1e-5);
        for hand in Hand::BOTH {
            let Controller { grip, aim, .. } = hands[hand.index()];
            let expected = grip_in_aim(hand);
            let local = aim.orientation.inverse() * (grip.position - aim.position);
            assert!((local - expected.position).length() < 1e-5);
        }
    }

    #[test]
    fn steps_that_act_on_the_player_come_out_when_they_are_due() {
        let mut player = player(
            "[[step]]\nat_s = 0.0\ngive = 'pistol'\nhand = 'right'\n\
             [[step]]\nat_s = 1.0\ngive = 'rifle'\nsocket = 'right shoulder socket'\n\
             [[step]]\nat_s = 2.0\nseat = 'driver'\n",
        );
        let acts = |happened: Vec<Happening>| {
            happened
                .into_iter()
                .map(|h| match h {
                    Happening::Act { act, .. } => act,
                    other => panic!("{other:?}"),
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            acts(player.advance(0.5, STILL, nowhere).1),
            [Act::GiveHand {
                hand: Hand::Right,
                name: "pistol".to_owned()
            }]
        );
        let later = acts(player.advance(3.0, STILL, nowhere).1);
        assert_eq!(later.len(), 2);
        assert_eq!(
            later[0],
            Act::GiveSocket {
                socket: Socket::Shoulder(Hand::Right),
                name: "rifle".to_owned()
            }
        );
        assert_eq!(later[1], Act::Seat(StagedSeat::Driver));
    }

    #[test]
    fn the_head_leans_and_comes_back() {
        let mut player = player(
            "[[step]]\nat_s = 1.0\nlean = [0.0, 0.0, -0.4]\nover_s = 1.0\n\
             [[step]]\nat_s = 3.0\nlean = [0.0, 0.0, 0.0]\nover_s = 1.0\n",
        );
        for (now_s, ahead) in [
            (0.5, 0.0),
            (1.0, 0.0),
            (1.5, 0.2),
            (2.5, 0.4),
            (3.0, 0.4),
            (3.5, 0.2),
            (5.0, 0.0),
        ] {
            player.advance(now_s, STILL, nowhere);
            let at = player.head().lean;
            assert!((at - Vec3::NEG_Z * ahead).length() < 1e-5, "{now_s}: {at}");
        }
    }

    #[test]
    fn the_head_turns_and_keeps_its_lean() {
        let mut player = player(
            "[[step]]\nat_s = 1.0\nlean = [0.1, 0.0, 0.0]\nover_s = 0.0\n\
             [[step]]\nat_s = 2.0\nlook_deg = [10.0, 90.0]\nover_s = 1.0\n",
        );
        for (now_s, share) in [(1.5, 0.0), (2.0, 0.0), (2.5, 0.5), (4.0, 1.0)] {
            player.advance(now_s, STILL, nowhere);
            let head = player.head();
            assert!(head.lean.distance(Vec3::X * 0.1) < 1e-6);
            let expected = Vec2::new(10.0, 90.0) * share;
            let look = head.look * 1.0_f32.to_degrees();
            assert!(look.distance(expected) < 1e-3, "{now_s}: {look}");
        }
    }

    #[test_case("[[step]]\nat_s = 1.0\nhand = 'right'\nlean = [0.0, 0.0, 0.0]\n"; "a lean of a hand")]
    #[test_case("[[step]]\nat_s = 1.0\nhand = 'right'\nlook_deg = [0.0, 0.0]\n"; "a look of a hand")]
    #[test_case("[[step]]\nat_s = 1.0\nhand = 'right'\n"; "nothing to do")]
    #[test_case("[[step]]\nat_s = 1.0\nsqueeze = 1.0\n"; "no hand")]
    #[test_case("[[step]]\nat_s = 1.0\nhand = 'middle'\nsqueeze = 1.0\n"; "no such hand")]
    #[test_case("[[step]]\nat_s = 1.0\nhand = 'right'\nsqueeze = 1.5\n"; "too hard a squeeze")]
    #[test_case("[[step]]\nat_s = 1.0\nhand = 'right'\nstick = [0.0, 2.0]\n"; "too far a stick")]
    #[test_case("[[step]]\nat_s = 1.0\nhand = 'right'\nto = 'wheel'\nat = [0.0, 0.0, 0.0]\n"; "two places")]
    #[test_case("[[step]]\nat_s = 1.0\nhand = 'right'\nat = [nan, 0.0, 0.0]\n"; "a place that is not finite")]
    #[test_case("[[step]]\nat_s = 1.0\ngive = 'pistol'\n"; "a weapon for nobody")]
    #[test_case("[[step]]\nat_s = 1.0\ngive = 'pistol'\nsocket = 'ankle'\n"; "no such socket")]
    #[test_case("[[step]]\nat_s = 1.0\ngive = 'pistol'\nhand = 'left'\nsqueeze = 1.0\n"; "two things at once")]
    #[test_case("[[step]]\nat_s = 1.0\nseat = 'driver'\nhand = 'left'\n"; "a seat for a hand")]
    #[test_case("[[step]]\nat_s = 19.0\nhand = 'left'\nsqueeze = 1.0\n"; "past the settle")]
    #[test_case("[[step]]\nat_s = 2.0\nhand = 'left'\nsqueeze = 1.0\n[[step]]\nat_s = 1.0\nhand = 'left'\nsqueeze = 0.0\n"; "out of order")]
    fn an_invalid_script_is_refused(steps: &str) {
        assert!(script(&format!("start_s = 1.0\n{steps}")).is_err());
    }
}
