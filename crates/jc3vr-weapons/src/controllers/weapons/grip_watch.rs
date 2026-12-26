//! A watch on how each held gun sits in its hand, for diagnosing a gun that turns in the hand.
//!
//! The rigid grip ([`jc3vr_body::controllers::hands::grip`]) holds a gun in a controller-driven
//! hand at a fixed pose on the solved wrist, and records at each placement how the gun sits on that
//! wrist.
//! On every input tick the watch reads each hand's last record and compares the gun's rotation on
//! the solved wrist, and relative to the wrist's target (the controller's pose for it, which a
//! wrist the solve leaves behind turns the gun away from), with two references, taking the larger
//! change:
//!
//! - the previous tick's: a change past [`GripWatchTuning::flip_deg`] is a snap;
//! - the rotation the gun had when the hand took it (a grab, taken once the gun's slide into the
//!   grip has ended, since the slide turns it on the wrist by design, started afresh when the gun
//!   moves to another attach bone or the pin takes hold or lets go, across which the rotation is
//!   expected to change, and forgotten when the hold ends): a departure past
//!   [`GripWatchTuning::sweep_deg`] held for [`GripWatchTuning::sweep_hold_ms`] is a sweep, which
//!   catches a turn the animation blends over several ticks.
//!
//! A move to another attach bone is logged too. Each warning carries what tells the causes apart:
//! the attach bone and the weapon state, whether the bone was pinned, how far the animation had put
//! the attach bone from the canonical grip, the solved wrist's distance and drift from its target,
//! the IK weight, the hand tier, and the character's animation state. With the grip pinned the
//! gun's rotation on the wrist is constant, so a warning means the pin did not act; the fields say
//! why. Warnings are rate-limited per hand.

use std::time::Duration;

use body_rig::math::rotation::angle_between;
use glam::Quat;
use jc3gi::{
    character::character::Character,
    equipment::weapon::{WeaponBase, WeaponState},
};
use jc3vr_body::{
    controllers::{
        hands::{grip, grip::HandGrip, tiers},
        held::guns::HeftClass,
    },
    hooks::animation,
    tuning::Millis,
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;
use serde::Deserialize;

use crate::controllers::weapons::{engine::FULL_WEIGHT, handling_tuning::HANDLING};

/// When a diagnostic warning is logged for a gun turning in the hand.
///
/// The watch's tuning: the `grip_watch` section of the handling tuning ([`HANDLING`]).
#[derive(Debug, Copy, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GripWatchTuning {
    /// How far a gun must turn in the hand from one tick to the next to be logged as a snap.
    pub(crate) flip_deg: f32,
    /// How far a gun must turn in the hand from how it was taken, for a while, to be logged as a
    /// sweep.
    ///
    /// A departure from the grab's rotation larger than this, held for
    /// [`GripWatchTuning::sweep_hold_ms`], is a sweep.
    pub sweep_deg: f32,
    /// How far back a swept gun must turn, as a share of the sweep angle, before another sweep can
    /// be logged.
    ///
    /// The share is of [`GripWatchTuning::sweep_deg`].
    pub(crate) sweep_rearm_share: f32,
    /// How long a gun must stay turned past the sweep angle to be logged as a sweep.
    ///
    /// The angle is [`GripWatchTuning::sweep_deg`].
    pub(crate) sweep_hold_ms: Millis,
    /// How long the hand's last grip reading is trusted without an update.
    ///
    /// A grip record older than this is from a placement that no longer runs.
    pub(crate) record_ms: Millis,
}

/// The watch's readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct GripWatchStatus {
    /// The change in each hand's gun-on-wrist rotation over the last tick, degrees, indexed by
    /// [`Hand::index`].
    pub change_deg: [Option<f32>; 2],
    /// Each hand's gun-on-wrist rotation away from its grab, degrees.
    pub from_grab_deg: [Option<f32>; 2],
    /// Snaps and sweeps seen per hand since the payload loaded.
    pub flips: [u64; 2],
    pub sweeps: [u64; 2],
    /// The last flip or sweep: its hand and its size, degrees.
    pub last_flip: Option<(Hand, f32)>,
    /// Each hand's last grip record: whether it was pinned, and how far the animation had put the
    /// attach bone from the canonical grip, degrees.
    pub pinned: [Option<bool>; 2],
    pub animated_deviation_deg: [Option<f32>; 2],
    /// The animated deviation last seen for each weight class, by [`HeftClass::index`], from a
    /// hand on its controller at full weight: how far the clips hold each kind of gun from the
    /// bind pose's grip, which the sight corrections were tuned against.
    pub by_class: [Option<f32>; 4],
}

pub fn status() -> GripWatchStatus {
    STATE.lock().status
}

/// The change between two gun-on-wrist rotations, degrees.
pub fn change_deg(previous: Quat, current: Quat) -> f32 {
    angle_between(previous, current).to_degrees()
}

/// Measure `weapon`'s hand-held guns from the rigid grip's last records.
///
/// # Safety
///
/// `weapon` must be live, read on the game thread before the world update.
pub(super) unsafe fn observe(weapon: &WeaponBase, class: HeftClass) {
    let now = Stamp::now();
    let record_age = HANDLING.get().grip_watch.record_ms.duration();
    let records = grip::status().hands;
    let address = GamePtr::from_ref(weapon);
    let character = unsafe { weapon.m_User[0].cast::<Character>().as_ref() };
    let animation_state = character.and_then(|c| unsafe { animation::active_state_type_id(c) });
    let mut guard = STATE.lock();
    let state = &mut *guard;
    for hand in Hand::BOTH {
        let record = records[hand.index()]
            .filter(|r| r.weapon == address && now.saturating_duration_since(r.at) <= record_age);
        let context = Context {
            hand,
            weapon_state: weapon.m_State,
            animation_state,
        };
        let events = state.hands[hand.index()].observe(record, now);
        let status = &mut state.status;
        status.change_deg[hand.index()] = events.change_deg;
        status.from_grab_deg[hand.index()] = events.from_grab_deg;
        status.pinned[hand.index()] = record.map(|r| r.pinned);
        status.animated_deviation_deg[hand.index()] = record.map(|r| r.animated_deviation_deg);
        if let Some(deviation) = record.and_then(at_full_weight) {
            status.by_class[class.index()] = Some(deviation);
        }
        let Some(record) = record else {
            continue;
        };
        if let Some(from) = events.bone_change
            && state.hands[hand.index()].limiter.allow(now)
        {
            tracing::info!(
                target: "controllers",
                ?hand,
                from = grip::bone_label(from),
                to = grip::bone_label(record.bone),
                "a held gun moved to another attach bone"
            );
            log_context(&context, &record, &events);
        }
        let flip = events.snap.map(|c| (Kind::Snap, c));
        let sweep = events.sweep.map(|c| (Kind::Sweep, c));
        for (kind, size) in flip.into_iter().chain(sweep) {
            let status = &mut state.status;
            match kind {
                Kind::Snap => status.flips[hand.index()] += 1,
                Kind::Sweep => status.sweeps[hand.index()] += 1,
            }
            status.last_flip = Some((hand, size));
            let suppressed = state.hands[hand.index()].limiter.suppressed;
            if state.hands[hand.index()].limiter.allow(now) {
                tracing::warn!(
                    target: "controllers",
                    ?hand,
                    kind = kind.label(),
                    size_deg = size,
                    suppressed,
                    "a held gun turned in its hand"
                );
                log_context(&context, &record, &events);
            }
        }
    }
}

/// Forget the measurements, for when the weapon handling stands down or no gun is held: the next
/// hold, of the same gun or another, starts a grab of its own.
pub(super) fn clear() {
    let mut state = STATE.lock();
    state.hands = [HandWatch::new(), HandWatch::new()];
}

/// What the watch saw for one hand on one tick.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct Events {
    change_deg: Option<f32>,
    from_grab_deg: Option<f32>,
    /// The tick-to-tick change, when it was a snap.
    snap: Option<f32>,
    /// The departure from the grab, when it became a sweep this tick.
    sweep: Option<f32>,
    /// The attach bone the gun left, when it moved.
    bone_change: Option<u32>,
    /// The solved wrist's drift from its target since the grab, degrees.
    wrist_drift_deg: Option<f32>,
    /// How long the gun has been past [`GripWatchTuning::sweep_deg`], when it is.
    away_for: Option<Duration>,
}

/// One hand's watch: the grab it compares against and the previous tick.
#[derive(Debug, Copy, Clone)]
struct HandWatch {
    grab: Option<Grab>,
    previous: Option<HandGrip>,
    /// When the gun went past [`GripWatchTuning::sweep_deg`], and whether that excursion was
    /// reported.
    away_since: Option<(Stamp, bool)>,
    limiter: Limiter,
}

impl HandWatch {
    const fn new() -> Self {
        HandWatch {
            grab: None,
            previous: None,
            away_since: None,
            limiter: Limiter::new(),
        }
    }

    fn observe(&mut self, record: Option<HandGrip>, now: Stamp) -> Events {
        let tuning = &HANDLING.get().grip_watch;
        let Some(record) = record else {
            self.grab = None;
            self.previous = None;
            self.away_since = None;
            return Events::default();
        };
        let same_gun = |g: &HandGrip| g.weapon == record.weapon && g.gun == record.gun;
        if record.sliding {
            // The gun turns on the wrist by design while it slides into the grip, so the grab is
            // taken where the slide leaves it.
            let bone_change = self
                .previous
                .filter(|p| same_gun(p) && p.bone != record.bone)
                .map(|p| p.bone);
            self.grab = None;
            self.previous = Some(record);
            self.away_since = None;
            return Events {
                bone_change,
                ..Events::default()
            };
        }
        // A new gun, a move to another attach bone, or the pin taking hold or letting go each
        // start a new baseline: the gun's rotation on the wrist is expected to change across them.
        let grab = match self.grab.filter(|g| {
            g.weapon == record.weapon
                && g.gun == record.gun
                && g.bone == record.bone
                && g.pinned == record.pinned
        }) {
            Some(grab) => grab,
            None => {
                self.away_since = None;
                Grab {
                    weapon: record.weapon,
                    gun: record.gun,
                    bone: record.bone,
                    pinned: record.pinned,
                    gun_in_wrist: record.gun_in_wrist,
                    wrist_in_target: record.wrist_in_target,
                }
            }
        };
        self.grab = Some(grab);
        let previous = self.previous.filter(same_gun);
        self.previous = Some(record);

        // The gun can turn on the solved wrist, or with the wrist away from its target; either is
        // the gun turning in the hand the player holds still, so the larger of the two counts.
        let tick_change = previous.map(|p| {
            change_deg(p.gun_in_wrist, record.gun_in_wrist).max(
                gun_in_target(&p)
                    .zip(gun_in_target(&record))
                    .map_or(0.0, |(a, b)| change_deg(a, b)),
            )
        });
        let from_grab_deg = change_deg(grab.gun_in_wrist, record.gun_in_wrist).max(
            grab.wrist_in_target
                .map(|w| w * grab.gun_in_wrist)
                .zip(gun_in_target(&record))
                .map_or(0.0, |(a, b)| change_deg(a, b)),
        );
        let bone_change = previous.filter(|p| p.bone != record.bone).map(|p| p.bone);
        let wrist_drift_deg = grab
            .wrist_in_target
            .zip(record.wrist_in_target)
            .map(|(a, b)| change_deg(a, b));

        let mut sweep = None;
        let mut away_for = None;
        if from_grab_deg > tuning.sweep_deg {
            let (since, reported) = *self.away_since.get_or_insert((now, false));
            let held = now.saturating_duration_since(since);
            away_for = Some(held);
            if !reported && held >= tuning.sweep_hold_ms.duration() {
                sweep = Some(from_grab_deg);
                self.away_since = Some((since, true));
            }
        } else if from_grab_deg < tuning.sweep_deg * tuning.sweep_rearm_share {
            self.away_since = None;
        }
        Events {
            change_deg: tick_change,
            from_grab_deg: Some(from_grab_deg),
            snap: tick_change.filter(|&c| c > tuning.flip_deg),
            sweep,
            bone_change,
            wrist_drift_deg,
            away_for,
        }
    }
}

/// The gun-on-wrist rotation a grab started with.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Grab {
    weapon: GamePtr<WeaponBase>,
    gun: usize,
    bone: u32,
    pinned: bool,
    gun_in_wrist: Quat,
    wrist_in_target: Option<Quat>,
}

/// The gun's rotation relative to the tick's wrist target, the controller's pose for the wrist,
/// when the hand had one.
fn gun_in_target(record: &HandGrip) -> Option<Quat> {
    record
        .wrist_in_target
        .map(|w| (w * record.gun_in_wrist).normalize())
}

/// Allows one log line per [`LOG_INTERVAL`], counting the ones it holds back.
#[derive(Debug, Copy, Clone)]
struct Limiter {
    last: Option<Stamp>,
    suppressed: u64,
}

impl Limiter {
    const fn new() -> Self {
        Limiter {
            last: None,
            suppressed: 0,
        }
    }

    fn allow(&mut self, now: Stamp) -> bool {
        if self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < LOG_INTERVAL)
        {
            self.suppressed += 1;
            return false;
        }
        self.last = Some(now);
        self.suppressed = 0;
        true
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Kind {
    Snap,
    Sweep,
}

impl Kind {
    const fn label(self) -> &'static str {
        match self {
            Kind::Snap => "snap between two ticks",
            Kind::Sweep => "sweep away from the grab",
        }
    }
}

/// What the log lines add besides the record.
struct Context {
    hand: Hand,
    weapon_state: WeaponState,
    animation_state: Option<u32>,
}

fn log_context(context: &Context, record: &HandGrip, events: &Events) {
    let (axis, angle) = record.animated_in_wrist.to_axis_angle();
    tracing::info!(
        target: "controllers",
        hand = ?context.hand,
        bone = grip::bone_label(record.bone),
        gun = record.gun,
        weapon_state = ?context.weapon_state,
        placed_state = ?record.state,
        pinned = record.pinned,
        animated_deviation_deg = record.animated_deviation_deg,
        animated_in_wrist_axis = ?axis,
        animated_in_wrist_deg = angle.to_degrees(),
        change_deg = ?events.change_deg,
        from_grab_deg = ?events.from_grab_deg,
        away_ms = ?events.away_for.map(|d| d.as_millis()),
        wrist_miss_m = ?record.wrist_miss_m,
        wrist_drift_deg = ?events.wrist_drift_deg,
        ik_weight = ?record.weight,
        tier_state = tiers::status().state.map_or("none", |s| s.label()),
        animation_state = ?context.animation_state.map(|id| format!("{id:#010x}")),
        "held gun context"
    );
}

/// The record's animated deviation when its hand was on the controller at full weight, where the
/// clip holds the gun as it aims rather than mid draw or blending.
fn at_full_weight(record: HandGrip) -> Option<f32> {
    record
        .weight
        .filter(|&w| w >= FULL_WEIGHT)
        .map(|_| record.animated_deviation_deg)
        .filter(|d| d.is_finite())
}

const LOG_INTERVAL: Duration = Duration::from_secs(1);

struct State {
    hands: [HandWatch; 2],
    status: GripWatchStatus,
}

static STATE: Mutex<State> = Mutex::new(State {
    hands: [HandWatch::new(), HandWatch::new()],
    status: GripWatchStatus {
        change_deg: [None; 2],
        from_grab_deg: [None; 2],
        flips: [0; 2],
        sweeps: [0; 2],
        last_flip: None,
        pinned: [None; 2],
        animated_deviation_deg: [None; 2],
        by_class: [None; 4],
    },
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ptr_at;

    fn record(at: Stamp, gun_in_wrist: Quat, bone: u32) -> HandGrip {
        HandGrip {
            at,
            weapon: ptr_at(1),
            gun: 0,
            bone,
            state: WeaponState::E_WS_DUAL_WIELDING,
            pinned: false,
            animated_deviation_deg: 0.0,
            animated_in_wrist: Quat::IDENTITY,
            gun_in_wrist,
            wrist_in_target: Some(Quat::IDENTITY),
            wrist_miss_m: Some(0.0),
            weight: Some(1.0),
            sliding: false,
        }
    }

    const TICK: Duration = Duration::from_millis(33);

    #[test]
    fn a_steady_grip_changes_little_and_a_flip_a_lot() {
        let held = Quat::from_rotation_y(0.3);
        assert!(change_deg(held, Quat::from_rotation_y(0.35)) < 5.0);
        let flipped = Quat::from_rotation_z(std::f32::consts::PI) * held;
        assert!(change_deg(held, flipped) > HANDLING.get().grip_watch.flip_deg);
        assert!(change_deg(held, -held) < 1e-3);
    }

    #[test]
    fn a_blended_sweep_is_caught_once_after_the_hold() {
        let mut watch = HandWatch::new();
        let start = Stamp::now();
        // The gun turns about its pitch axis by twenty degrees a tick: no single tick is a snap.
        let mut events = Vec::new();
        for tick in 0..12u32 {
            let angle = (20.0 * tick.min(9) as f32).to_radians();
            let at = start + TICK * tick;
            events.push(watch.observe(Some(record(at, Quat::from_rotation_x(angle), 1)), at));
        }
        assert!(events.iter().all(|e| e.snap.is_none()));
        let sweeps: Vec<_> = events.iter().filter_map(|e| e.sweep).collect();
        assert_eq!(sweeps.len(), 1, "{events:?}");
        assert!(sweeps[0] > HANDLING.get().grip_watch.sweep_deg);
    }

    #[test]
    fn a_short_excursion_is_not_a_sweep() {
        let mut watch = HandWatch::new();
        let start = Stamp::now();
        let angles = [0.0f32, 70.0, 0.0, 0.0];
        let events: Vec<_> = angles
            .iter()
            .enumerate()
            .map(|(tick, &a)| {
                let at = start + TICK * tick as u32;
                watch.observe(
                    Some(record(at, Quat::from_rotation_x(a.to_radians()), 1)),
                    at,
                )
            })
            .collect();
        assert!(events.iter().all(|e| e.sweep.is_none()));
    }

    #[test]
    fn a_snap_and_a_bone_change_are_reported_and_start_a_new_grab() {
        let mut watch = HandWatch::new();
        let start = Stamp::now();
        watch.observe(Some(record(start, Quat::IDENTITY, 1)), start);
        let at = start + TICK;
        let flipped = Quat::from_rotation_x(170.0f32.to_radians());
        let events = watch.observe(Some(record(at, flipped, 2)), at);
        assert!(
            events
                .snap
                .is_some_and(|c| c > HANDLING.get().grip_watch.flip_deg)
        );
        assert_eq!(events.bone_change, Some(1));
        // The gun sits differently on the new bone, which is not a sweep away from the grab.
        assert!(events.from_grab_deg.is_some_and(|d| d < 1e-3));
    }

    #[test]
    fn the_pin_taking_hold_starts_a_new_grab() {
        let mut watch = HandWatch::new();
        let start = Stamp::now();
        watch.observe(Some(record(start, Quat::from_rotation_x(1.2), 1)), start);
        let at = start + TICK;
        let pinned = HandGrip {
            pinned: true,
            ..record(at, Quat::IDENTITY, 1)
        };
        let events = watch.observe(Some(pinned), at);
        assert!(events.from_grab_deg.is_some_and(|d| d < 1e-3));
    }

    #[test]
    fn a_gun_turned_with_a_wrist_left_behind_its_target_is_seen() {
        let mut watch = HandWatch::new();
        let start = Stamp::now();
        // The gun holds still on the solved wrist, but the wrist turns away from the controller's
        // target over a few ticks, which turns the gun in the hand the player holds still.
        let mut events = Vec::new();
        for tick in 0..12u32 {
            let at = start + TICK * tick;
            let drift = Quat::from_rotation_z((25.0 * tick.min(4) as f32).to_radians());
            let r = HandGrip {
                wrist_in_target: Some(drift),
                ..record(at, Quat::IDENTITY, 1)
            };
            events.push(watch.observe(Some(r), at));
        }
        assert_eq!(events.iter().filter(|e| e.sweep.is_some()).count(), 1);
        assert!(events.iter().all(|e| e.snap.is_none()));
    }

    #[test]
    fn the_slide_into_the_grip_is_not_a_sweep_and_the_grab_is_taken_where_it_ends() {
        let mut watch = HandWatch::new();
        let start = Stamp::now();
        // A snatch's slide turns the gun 120 degrees onto the grip over eight ticks, and the gun
        // then rests there.
        let mut events = Vec::new();
        for tick in 0..20u32 {
            let at = start + TICK * tick;
            let angle = (15.0 * tick.min(8) as f32).to_radians();
            let r = HandGrip {
                sliding: tick < 8,
                ..record(at, Quat::from_rotation_x(angle), 1)
            };
            events.push(watch.observe(Some(r), at));
        }
        assert!(
            events.iter().all(|e| e.sweep.is_none() && e.snap.is_none()),
            "{events:?}"
        );
        assert!(events[..8].iter().all(|e| e.from_grab_deg.is_none()));
        assert!(
            events[9..]
                .iter()
                .all(|e| e.from_grab_deg.is_some_and(|d| d < 1e-3))
        );
        // A turn after the slide is still caught.
        let mut sweeps = 0;
        for tick in 20..30u32 {
            let at = start + TICK * tick;
            let angle = (120.0 + 20.0 * (tick - 19).min(5) as f32).to_radians();
            let e = watch.observe(Some(record(at, Quat::from_rotation_x(angle), 1)), at);
            sweeps += usize::from(e.sweep.is_some());
        }
        assert_eq!(sweeps, 1);
    }

    #[test]
    fn a_hold_ending_forgets_the_grab_of_a_gun_held_again() {
        let start = Stamp::now();
        STATE.lock().hands[Hand::Left.index()]
            .observe(Some(record(start, Quat::IDENTITY, 1)), start);
        // The gun is thrown and snatched back: with no gun held in between, the watch is cleared,
        // and the same gun at a new rotation on the wrist is a new grab rather than a sweep.
        clear();
        let mut state = STATE.lock();
        let watch = &mut state.hands[Hand::Left.index()];
        assert!(watch.grab.is_none());
        let turned = Quat::from_rotation_x(90.0f32.to_radians());
        let mut sweeps = 0;
        for tick in 1..10u32 {
            let at = start + Duration::from_secs(7) + TICK * tick;
            let e = watch.observe(Some(record(at, turned, 1)), at);
            sweeps += usize::from(e.sweep.is_some());
            assert!(e.from_grab_deg.is_some_and(|d| d < 1e-3));
        }
        assert_eq!(sweeps, 0);
    }

    #[test]
    fn the_limiter_holds_back_and_counts() {
        let mut limiter = Limiter::new();
        let start = Stamp::now();
        assert!(limiter.allow(start));
        assert!(!limiter.allow(start + Duration::from_millis(10)));
        assert_eq!(limiter.suppressed, 1);
        assert!(limiter.allow(start + LOG_INTERVAL));
        assert_eq!(limiter.suppressed, 0);
    }
}
