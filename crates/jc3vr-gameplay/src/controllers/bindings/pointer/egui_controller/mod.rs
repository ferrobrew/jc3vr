//! The egui debug panel's controller pointer: either hand's aim ray against the panel, accepted
//! menu pointer-select delivery as the primary button, its upper face button as the secondary, and
//! its thumbstick as the wheel.
//!
//! The input tick steps it once per tick ([`update_egui_controller`]) from the controller frame
//! with the debug panel chord's presses already masked out, and queues one [`ControllerUpdate`] per
//! tick. The egui pump drains the queue on the same thread before the next egui frame and decides
//! whether the controller or the desktop mouse owns egui's pointer
//! (`hud::pointer::egui_route`). The queue's lock is a leaf.
//!
//! The pointing hand starts as the dominant hand. It passes to the other hand when that hand pulls
//! its trigger with its ray on the panel, or when only the other hand's ray is on the panel, but
//! never while the pointing hand holds a press. The press that hands the pointer over does not
//! click: the new hand's trigger must be released first, since the player has not seen where that
//! hand points until its cursor appears.
//!
//! A trigger press is the derived [`Button::TriggerPress`], whose press and release thresholds
//! differ, so a partial pull resting near one threshold does not chatter. The press logic itself is
//! the game-UI pointer's ([`ControllerState`]): a press clicks only after a released sample and
//! only when it begins with the ray on the panel, and a press held across the ray leaving the panel
//! drags along the panel's edge.
//!
//! A hand grabs the panel by pressing its grip with its ray on the panel ([`GrabTracker`]): the
//! panel then follows the hand rigidly, and the hand's thumbstick pushes and pulls it along the aim
//! ray instead of scrolling, until the grip is released. The grip is not a pointer button, so a
//! grab never clicks.
//!
//! A held press stays a click however long it is held, until the hit moves past the click slop
//! ([`ClickSlop`]): until then the pointer stays where the press began, so a hand's tremor never
//! turns a press into a drag. Once the hit leaves the slop, the pointer jumps to it and follows it
//! for the rest of the press, which drags a slider or a scroll area. egui also stops counting a
//! press as a click once it has been held for its click duration, which the panel raises
//! (`hud::pointer::apply_panel_input_options`).

use std::{
    cmp::Ordering,
    collections::VecDeque,
    time::{Duration, Instant},
};

use glam::{Vec2, Vec3};
use jc3vr_input::frame::{Button, ControllerFrame, Edges, Hand, Pose};
use jc3vr_view::{
    controllers::overlay::{
        primitive::{Anchor, DepthMode, HandPose, Primitive, Source},
        store,
    },
    hud::panel::{PanelHit, aim_at_egui_panel, intersect_panel},
    vr::PANEL_CONFIG,
};
use parking_lot::Mutex;

use crate::controllers::{
    bindings::{
        intents::Intent,
        pointer::{
            PointerHud,
            controller::{ControllerState, TriggerSample},
            egui_grab::{GrabSample, GrabStep, GrabTracker},
            registered_hud,
        },
    },
    tuning::POINTER,
};

/// One input tick of the controller pointer, as the egui pump consumes it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ControllerUpdate {
    /// The panel UV the pointer is at, or `None` while it is off the panel.
    pub uv: Option<(f32, f32)>,
    /// Bit zero is the primary button, bit one the secondary.
    pub buttons: u32,
    /// The wheel motion this tick, in egui points, in egui's wheel convention.
    pub scroll: Vec2,
}

impl ControllerUpdate {
    /// The controller has stopped pointing: off the panel, nothing held.
    pub const GONE: Self = Self {
        uv: None,
        buttons: 0,
        scroll: Vec2::ZERO,
    };
}

/// Step the controller pointer from the latest frame and the edges since the last tick, both with
/// the debug panel chord masked, or `None` when no focused frame is available. Runs on the input
/// tick, which owns the controller edges.
pub fn update_egui_controller(
    input: Option<(&ControllerFrame, &Edges)>,
    dominant: Hand,
    select: [Intent; 2],
) {
    let now = Instant::now();
    let hud = registered_hud();
    let aspect = PANEL_CONFIG.query(|c| c.aspect);
    let samples = hud
        .zip(input)
        .filter(|(hud, (frame, _))| frame.is_fresh_at(now) && (hud.panel_accepts_edit_input)())
        .map(|(hud, (frame, edges))| {
            let samples = Hand::BOTH.map(|hand| {
                let mut sample = sample(frame, edges, hand);
                let select = select[hand.index()];
                sample.trigger = TriggerSample::from(select.button);
                sample.trigger_value = select.raw;
                sample
            });
            (hud, samples)
        });
    let placed = hud.is_some_and(|hud| (hud.panel_is_placed)());
    let mut state = STATE.lock();
    let Some((hud, mut samples)) = samples else {
        let grabbed = state.grab.hand().is_some();
        if state.hand.is_some() || grabbed {
            *state = EguiControllerState::new();
            push(ControllerUpdate::GONE);
        }
        drop(state);
        if let Some(hud) = hud.filter(|_| grabbed) {
            (hud.end_grab)();
        }
        store::clear(Source::PanelPointer);
        return;
    };
    let slop = ClickSlop {
        radius: POINTER.get().pointer.click_slop,
        aspect,
    };
    let dt = state.last_tick.map_or(0.0, |last| {
        now.saturating_duration_since(last).as_secs_f32()
    });
    state.last_tick = Some(now);
    let preferred = state.hand.unwrap_or(dominant);
    let grab = state
        .grab
        .step(samples.map(|sample| sample.grab), preferred, placed);
    // The holding hand's stick moves the panel, so it does not scroll.
    let push_rate = grab.holding().map_or(0.0, |hand| {
        let stick = &mut samples[hand.index()].stick;
        let rate = axis_rate(stick.y);
        *stick = Vec2::ZERO;
        rate
    });
    let (hand, update, laser) = state.step(&samples, dominant, slop, dt, now);
    drop(state);
    apply_grab(hud, grab, &samples, push_rate, dt);
    push(update);
    draw_laser(hand, laser);
}

/// Drain the updates queued since the last call, oldest first.
pub fn take_updates() -> Vec<ControllerUpdate> {
    UPDATES.lock().drain(..).collect()
}

/// Forget the queued updates, for a panel that is not shown. The pointer's own state resets on the
/// next input tick, which finds the panel hidden.
pub fn reset_egui_controller() {
    UPDATES.lock().clear();
}

/// The wheel motion for a thumbstick deflection held for `dt` seconds: each axis scrolls past
/// the tuning's `pointer.scroll.deadzone` at a speed proportional to its deflection beyond it, up
/// to `pointer.scroll.speed`.
/// Pushing the stick up or right reveals what lies above or to the right, so the stick's Y keeps
/// its sign and its X flips in egui's content-motion convention.
pub(crate) fn scroll_delta(stick: Vec2, dt: f32) -> Vec2 {
    if !dt.is_finite() || dt <= 0.0 {
        return Vec2::ZERO;
    }
    let tuning = &POINTER.get().pointer.scroll;
    let dt = dt.min(tuning.max_dt_s);
    Vec2::new(-axis_rate(stick.x), axis_rate(stick.y)) * tuning.speed * dt
}

/// How far a held press's hit may wander from where the press began and still click.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct ClickSlop {
    /// The radius, as a fraction of the panel's height.
    pub(crate) radius: f32,
    /// The panel's aspect ratio (width / height), which turns a UV distance into panel heights.
    pub(crate) aspect: f32,
}

impl ClickSlop {
    /// Whether `uv` lies outside the slop around `origin`.
    fn exceeded(self, origin: (f32, f32), uv: (f32, f32)) -> bool {
        let aspect = if self.aspect.is_finite() && self.aspect > 0.0 {
            self.aspect
        } else {
            1.0
        };
        let offset = Vec2::new((uv.0 - origin.0) * aspect, uv.1 - origin.1);
        // A slop that is not a positive number never holds the pointer.
        !matches!(
            offset.length().partial_cmp(&self.radius),
            Some(Ordering::Less | Ordering::Equal)
        )
    }
}

/// What one hand offers the pointer on one tick.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct HandSample {
    hit: Option<PanelHit>,
    trigger: TriggerSample,
    /// The trigger's value behind [`trigger`](Self::trigger), for the aim hold.
    trigger_value: f32,
    secondary: TriggerSample,
    stick: Vec2,
    /// The hand's cockpit-frame aim pose, while its poses are usable.
    aim: Option<Pose>,
    grab: GrabSample,
}

impl HandSample {
    fn on_panel(&self) -> bool {
        self.hit.is_some_and(|hit| hit.inside)
    }
}

/// The queued updates beyond which the oldest are dropped, so a pump that stops draining (the
/// panel hidden between the gate and the drain) cannot grow the queue.
const MAX_QUEUED: usize = 16;

static UPDATES: Mutex<VecDeque<ControllerUpdate>> = Mutex::new(VecDeque::new());

static STATE: Mutex<EguiControllerState> = Mutex::new(EguiControllerState::new());

/// Carry the tick's grab to the panel's placement: take hold with the hand's aim pose, move the
/// held panel with the hand and push it along the ray at `push_rate` for `dt` seconds, or let go.
fn apply_grab(
    hud: &PointerHud,
    grab: GrabStep,
    samples: &[HandSample; 2],
    push_rate: f32,
    dt: f32,
) {
    match grab {
        GrabStep::Idle => {}
        GrabStep::Begin(hand) => {
            if let Some(aim) = samples[hand.index()].aim {
                (hud.begin_grab)(hand, aim);
            }
        }
        GrabStep::Hold(hand) => {
            (hud.hold_grab)(hand, samples[hand.index()].aim, push_rate, dt);
        }
        GrabStep::Release(_) => (hud.end_grab)(),
    }
}

fn push(update: ControllerUpdate) {
    let mut updates = UPDATES.lock();
    if updates.len() >= MAX_QUEUED {
        updates.pop_front();
    }
    updates.push_back(update);
}

fn sample(frame: &ControllerFrame, edges: &Edges, hand: Hand) -> HandSample {
    let side = frame.hand(hand);
    let hit = usable(frame, hand)
        .then(|| aim_at_egui_panel(side.aim.pose))
        .flatten()
        .and_then(|(ray, corners)| intersect_panel(ray, &corners));
    read_hand(frame, edges, hand, hit)
}

fn usable(frame: &ControllerFrame, hand: Hand) -> bool {
    let side = frame.hand(hand);
    side.active && side.grip.is_valid() && side.aim.is_valid()
}

/// A hand's buttons and stick from `frame` and `edges`, with its ray's `hit` on the panel.
fn read_hand(
    frame: &ControllerFrame,
    edges: &Edges,
    hand: Hand,
    hit: Option<PanelHit>,
) -> HandSample {
    let side = frame.hand(hand);
    let button = |button: Button| TriggerSample {
        level: side.buttons.contains(button),
        pressed: edges.pressed(hand, button),
        released: edges.released(hand, button),
    };
    let usable = usable(frame, hand);
    let hit_inside = hit.is_some_and(|hit| hit.inside);
    HandSample {
        hit,
        trigger: button(Button::TriggerPress),
        trigger_value: side.inputs.trigger,
        secondary: button(Button::BClick),
        stick: if usable {
            side.inputs.thumbstick
        } else {
            Vec2::ZERO
        },
        aim: usable.then_some(side.aim.pose),
        grab: GrabSample {
            grip: button(Button::SqueezePress),
            on_panel: hit_inside,
            usable,
        },
    }
}

fn axis_rate(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    let deadzone = POINTER.get().pointer.scroll.deadzone;
    let magnitude = value.abs().min(1.0);
    if magnitude <= deadzone {
        0.0
    } else {
        value.signum() * (magnitude - deadzone) / (1.0 - deadzone)
    }
}

/// Draw the pointing hand's laser from its aim pose to the panel, `distance` along its ray, or
/// clear it. Both ends are anchored to the hand, so the laser follows the controller at frame rate
/// between input ticks.
fn draw_laser(hand: Hand, distance: Option<f32>) {
    let Some(distance) = distance.filter(|d| d.is_finite() && *d > 0.0) else {
        store::clear(Source::PanelPointer);
        return;
    };
    let laser = &POINTER.get().pointer.laser;
    let mut prims = vec![Primitive::Line {
        from: Anchor::hand(hand, HandPose::Aim),
        to: Anchor::Hand {
            hand,
            pose: HandPose::Aim,
            offset: Vec3::new(0.0, 0.0, -distance),
        },
        width: laser.width_m,
        color: laser.color,
        depth: DepthMode::XRay {
            occluded_alpha: laser.occluded_alpha,
        },
    }];
    store::submit(
        Source::PanelPointer,
        &mut prims,
        Duration::from_millis(laser.ttl_ms),
    );
}

/// The pointing hand and its press state.
struct EguiControllerState {
    /// The pointing hand, `None` until the pointer has run since it was last reset.
    hand: Option<Hand>,
    press: ControllerState,
    secondary: SecondaryButton,
    /// Where the held primary press began, and whether its hit has left the slop since.
    press_origin: Option<PressOrigin>,
    /// Each hand's trigger as the pointer saw it on the previous tick, in [`Hand::index`] order.
    triggers: [bool; 2],
    last_tick: Option<Instant>,
    grab: GrabTracker,
}

/// Where a held primary press began.
#[derive(Debug, Copy, Clone, PartialEq)]
struct PressOrigin {
    uv: (f32, f32),
    /// The hit has left the slop: the pointer follows it.
    dragging: bool,
}

impl EguiControllerState {
    const fn new() -> Self {
        Self {
            hand: None,
            press: ControllerState::new(),
            secondary: SecondaryButton::after(false),
            press_origin: None,
            triggers: [false; 2],
            last_tick: None,
            grab: GrabTracker::new(),
        }
    }

    /// Advance by one tick. Returns the pointing hand, the update for egui, and the laser's length
    /// while the hand's ray is on the panel or drags a press along it.
    fn step(
        &mut self,
        samples: &[HandSample; 2],
        dominant: Hand,
        slop: ClickSlop,
        dt: f32,
        now: Instant,
    ) -> (Hand, ControllerUpdate, Option<f32>) {
        let downs = Hand::BOTH.map(|h| samples[h.index()].trigger.down(self.triggers[h.index()]));
        let pulled = Hand::BOTH.map(|h| downs[h.index()] && !self.triggers[h.index()]);
        let current = self.hand.unwrap_or(dominant);
        let on_panel = samples.each_ref().map(HandSample::on_panel);
        let hand = choose_hand(current, on_panel, pulled, self.press.captured());
        if self.hand != Some(hand) {
            self.press = ControllerState::after(self.triggers[hand.index()]);
            self.secondary = SecondaryButton::after(samples[hand.index()].secondary.level);
            self.press_origin = None;
            self.hand = Some(hand);
        }
        self.triggers = downs;

        let sample = samples[hand.index()];
        let (hit, down) = self
            .press
            .aim(sample.hit, downs[hand.index()], sample.trigger_value);
        let pointer = self
            .press
            .step(hit, down, hand, now)
            .filter(|pointer| pointer.owns_ui);
        let primary = pointer.map_or(0, |pointer| pointer.buttons & 1);
        let secondary = self
            .secondary
            .step(sample.secondary, sample.on_panel() && primary == 0);
        let uv = match pointer {
            Some(pointer) => Some(self.hold_click(pointer.uv, primary != 0, slop)),
            None => {
                self.press_origin = None;
                None
            }
        };
        let update = ControllerUpdate {
            uv,
            buttons: primary | (u32::from(secondary && uv.is_some()) << 1),
            scroll: if uv.is_some() {
                scroll_delta(sample.stick, dt)
            } else {
                Vec2::ZERO
            },
        };
        let laser = sample.hit.filter(|_| uv.is_some()).map(|hit| hit.distance);
        (hand, update, laser)
    }
}

impl EguiControllerState {
    /// The pointer position for a hit at `uv` with the primary button `held`: where the press
    /// began, until the hit leaves the slop around it, and the hit itself otherwise. The release
    /// is still reported where the press began, so egui sees no motion between press and release.
    fn hold_click(&mut self, uv: (f32, f32), held: bool, slop: ClickSlop) -> (f32, f32) {
        if !held {
            return match self.press_origin.take() {
                Some(origin) if !origin.dragging => origin.uv,
                _ => uv,
            };
        }
        let origin = self.press_origin.get_or_insert(PressOrigin {
            uv,
            dragging: false,
        });
        origin.dragging |= slop.exceeded(origin.uv, uv);
        if origin.dragging { uv } else { origin.uv }
    }
}

/// The pointing hand after a tick. `on_panel` is whether each hand's ray is on the panel, `pulled`
/// whether each hand's trigger was pulled this tick, and `holding` whether the current hand holds a
/// press, which keeps the pointer with it.
fn choose_hand(current: Hand, on_panel: [bool; 2], pulled: [bool; 2], holding: bool) -> Hand {
    if holding {
        return current;
    }
    let (cur, other) = (current.index(), current.other().index());
    let claims = |i: usize| pulled[i] && on_panel[i];
    if claims(other) && !claims(cur) {
        return current.other();
    }
    if on_panel[other] && !on_panel[cur] {
        return current.other();
    }
    current
}

/// The secondary button: down while the button is held, if its press began with the ray on the
/// panel and no primary press held.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct SecondaryButton {
    /// The button as the pointer saw it on the previous tick.
    raw: bool,
    held: bool,
}

impl SecondaryButton {
    const fn after(raw: bool) -> Self {
        Self { raw, held: false }
    }

    fn step(&mut self, sample: TriggerSample, can_press: bool) -> bool {
        let down = sample.down(self.raw);
        let began = down && !self.raw;
        self.held = down && (self.held || (began && can_press));
        self.raw = down;
        self.held
    }
}

#[cfg(test)]
mod tests;
