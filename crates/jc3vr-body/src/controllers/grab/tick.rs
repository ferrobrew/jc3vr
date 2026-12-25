//! The grip model's part of the input tick: resolve the hands among the targets the providers
//! placed, then, after the tables have latched the grips, publish the result for the readouts,
//! submit the markers, and log each grip press.
//!
//! The readout is a leaf slot that any thread may read ([`status`]), as the status rows (`status`)
//! do in the middle of a frame (`docs/mod/threading.md`).

use std::fmt::Write as _;

use glam::Vec3;
use jc3vr_core::published::Stamp;
use jc3vr_input::frame::Hand;
use parking_lot::Mutex;

use crate::{
    contributions,
    controllers::{
        grab::{
            GrabVolume, GripTarget, Reach, Resolved, Tier, glow,
            latch::GripLatch,
            markers::{self, MarkerFrame},
            resolve::{self, losers, nearest_control, nearest_miss},
            tuning::GRAB,
        },
        hands::ActiveHands,
        intent::controls::ButtonControl,
    },
    tuning::FRESHNESS,
};

/// One input tick's targets and how each hand stands among them.
#[derive(Debug, Clone, Default)]
pub struct Tick {
    pub targets: Vec<GripTarget>,
    pub resolved: [Resolved; 2],
    /// Each hand's grip as it is drawn, by [`Hand::index`].
    pub grips: [Option<Vec3>; 2],
    /// Whether each hand moves slowly enough for a fist to take what it comes to.
    pub slow: [bool; 2],
    /// What the providers noted about each hand's reach this tick, logged with its grip press.
    pub notes: [Vec<String>; 2],
}

impl Tick {
    /// What each hand's grip would take, by [`Hand::index`].
    pub fn chosen(&self) -> [Option<GrabVolume>; 2] {
        self.resolved.clone().map(|r| r.chosen.map(|c| c.volume))
    }

    /// The actual selected provider targets for summary-only eligibility, before losing identity.
    pub fn selected_for_summary(&self) -> [Option<GripTarget>; 2] {
        Hand::BOTH.map(|hand| {
            self.resolved[hand.index()]
                .chosen
                .and_then(|chosen| self.targets.get(chosen.index).copied())
        })
    }
}

/// Resolve the hands of `active` among `targets`, with the providers' `notes`.
pub fn resolve(
    targets: Vec<GripTarget>,
    notes: [Vec<String>; 2],
    active: Option<&ActiveHands>,
) -> Tick {
    let grips = active.map_or([None; 2], hand_grips);
    let mut resolved = resolve::resolve(&targets, grips);
    let mut notes = notes;
    let now = Stamp::now();
    let slow = step_speeds(grips, now);
    recall_body_slots(&targets, grips, &mut resolved, &mut notes, now);
    seat_fists(&targets, &mut resolved, &mut notes);
    Tick {
        targets,
        resolved,
        grips,
        slow,
        notes,
    }
}

/// Note the body slots each hand is in reach of this tick, and let a hand in reach of nothing (or
/// only a remote target) take the one it was in reach of within the grab tuning's `reach.recall_s`,
/// most recent first.
fn recall_body_slots(
    targets: &[GripTarget],
    grips: [Option<Vec3>; 2],
    resolved: &mut [Resolved; 2],
    notes: &mut [Vec<String>; 2],
    now: Stamp,
) {
    let recall_s = GRAB.get().reach.recall_s;
    let mut recent = RECENT.lock();
    for hand in Hand::BOTH {
        let i = hand.index();
        let seen = &mut recent[i];
        seen.retain(|&(_, at)| now.saturating_duration_since(at).as_secs_f32() <= recall_s);
        for reach in &resolved[i].reaches {
            if reach.volume.on_body() && reach.tier != Tier::Touch {
                seen.retain(|&(volume, _)| volume != reach.volume);
                seen.push((reach.volume, now));
            }
        }
        if !resolve::recalls(resolved[i].chosen) {
            continue;
        }
        let latest_first = seen.iter().rev().map(|&(volume, _)| volume);
        if let Some(recalled) = resolve::recall(hand, targets, grips[i], latest_first) {
            let age = seen
                .iter()
                .find(|&&(volume, _)| volume == recalled.volume)
                .map_or(0.0, |&(_, at)| {
                    now.saturating_duration_since(at).as_secs_f32()
                });
            notes[i].push(format!(
                "recalled the {} the hand left {:.0} ms ago",
                recalled.volume.label(),
                age * 1000.0
            ));
            resolved[i].chosen = Some(recalled);
        }
    }
}

/// Hold each hand's fist at a seat's controls off the body ([`resolve::seated_fist`]), by the grips
/// as the last tick left them, and log the first slot, per slot and per closing of the hand, that
/// such a fist left alone.
fn seat_fists(targets: &[GripTarget], resolved: &mut [Resolved; 2], notes: &mut [Vec<String>; 2]) {
    let latches = *LATCHES.lock();
    let mut declined = SEATED_DECLINED.lock();
    for hand in Hand::BOTH {
        let i = hand.index();
        let latch = latches[i];
        if !matches!(latch, GripLatch::Fist { .. }) {
            declined[i] = None;
        }
        let Some(left) = resolve::seated_fist(hand, targets, &mut resolved[i], latch) else {
            continue;
        };
        notes[i].push(format!(
            "a fist at the vehicle's controls left the {} alone",
            left.volume.label()
        ));
        if declined[i] == Some(left.volume) {
            continue;
        }
        declined[i] = Some(left.volume);
        tracing::info!(
            target: "controllers",
            hand = hand.label(),
            slot = left.volume.label(),
            distance_mm = left.distance * 1000.0,
            "grip: a fist at the vehicle's controls left a body slot alone"
        );
    }
}

/// Each hand's grip as the last tick left it, for [`seat_fists`].
static LATCHES: Mutex<[GripLatch; 2]> = Mutex::new([GripLatch::Open; 2]);

/// The body slot each hand's fist at a seat's controls last left alone, cleared when the fist opens.
static SEATED_DECLINED: Mutex<[Option<GrabVolume>; 2]> = Mutex::new([None; 2]);

/// Each hand's grip as it is drawn, where every target is reached.
pub fn hand_grips(active: &ActiveHands) -> [Option<Vec3>; 2] {
    active.hands.map(|hand| hand.map(|h| h.grip.position))
}

/// What the input tick hands the grip model after the tables.
pub struct Finish<'a> {
    pub tick: &'a Tick,
    pub latches: [GripLatch; 2],
    pub grips: [ButtonControl; 2],
    /// What each hand's grip took this tick.
    pub grabs: [Option<GrabVolume>; 2],
    /// Where the markers are placed, or `None` while the markers are off.
    pub markers: Option<MarkerFrame>,
    /// Whether what has a model glows in place of its marker, while the markers are on.
    pub glow: bool,
}

/// Publish the tick, submit its markers, and log each grip press and what a fist took.
pub fn finish(finish: &Finish) {
    let Finish {
        tick,
        latches,
        grips,
        grabs,
        markers,
        glow,
    } = *finish;
    for hand in Hand::BOTH {
        let i = hand.index();
        let pressed = grips[i].pressed;
        let acquired = !pressed && grabs[i].is_some();
        if pressed || acquired {
            log_press(hand, tick, latches[i], acquired);
        }
        note_line_fist(hand, tick, latches[i]);
    }
    *LATCHES.lock() = latches;
    match markers {
        Some(frame) => markers::submit(&tick.targets, &tick.resolved, &frame, glow),
        None => markers::clear(),
    }
    if glow && markers.is_some() {
        glow::submit(&tick.targets, &tick.resolved);
    } else {
        glow::clear();
    }
    {
        let mut placed = PLACED.lock();
        placed.targets.clone_from(&tick.targets);
        placed.grips = tick.grips;
    }
    let mut published = STATUS.lock();
    published.1 = Some(Stamp::now());
    let status = &mut published.0;
    status.live = true;
    status.targets = tick.targets.len();
    for hand in Hand::BOTH {
        let i = hand.index();
        status.hands[i] = HandStatus {
            latch: latches[i],
            chosen: tick.resolved[i].chosen.map(|c| (c.volume, c.distance)),
            in_reach: tick.resolved[i].reaches.len(),
        };
        status.grabs += u64::from(grabs[i].is_some());
    }
}

/// Forget the hands' speeds and clear the markers: the bindings stand down.
pub fn stand_down() {
    *SPEEDS.lock() = [None; 2];
    *RECENT.lock() = [Vec::new(), Vec::new()];
    *LINE_DECLINED.lock() = [None; 2];
    *LATCHES.lock() = [GripLatch::Open; 2];
    *SEATED_DECLINED.lock() = [None; 2];
    *PLACED.lock() = Placed::default();
    markers::clear();
    glow::clear();
    let mut published = STATUS.lock();
    published.0.live = false;
    published.0.hands = [HandStatus::default(); 2];
}

/// The grip model's readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct GrabStatus {
    /// Whether the input tick resolved the hands recently.
    pub live: bool,
    /// The targets placed on the last tick.
    pub targets: usize,
    pub hands: [HandStatus; 2],
    /// Grabs taken since the payload loaded.
    pub grabs: u64,
}

/// One hand's readout.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct HandStatus {
    pub latch: GripLatch,
    /// What a squeeze would take, and how far its grab point is.
    pub chosen: Option<(GrabVolume, f32)>,
    /// How many targets the hand is within reach of.
    pub in_reach: usize,
}

/// The latest readout. Safe from any thread: it takes only a leaf lock.
pub fn status() -> GrabStatus {
    let (status, at) = *STATUS.lock();
    GrabStatus {
        live: status.live
            && FRESHNESS
                .get()
                .hands
                .grab_status_ms
                .window()
                .holds(at, Stamp::now()),
        ..status
    }
}

/// What the last input tick placed, for the test tools that bring a hand to a target by name.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Placed {
    pub targets: Vec<GripTarget>,
    /// Each hand's grip as it is drawn, by [`Hand::index`].
    pub grips: [Option<Vec3>; 2],
}

/// The latest [`Placed`]. Safe from any thread: it takes only a leaf lock.
pub fn placed() -> Placed {
    PLACED.lock().clone()
}

static PLACED: Mutex<Placed> = Mutex::new(Placed {
    targets: Vec::new(),
    grips: [None; 2],
});

/// Log a grip press of `hand` (or what its fist took, with `acquired`): what it was within reach
/// of, what it took or why not, and why the others lost.
fn log_press(hand: Hand, tick: &Tick, latch: GripLatch, acquired: bool) {
    let resolved = &tick.resolved[hand.index()];
    let mut considered = String::new();
    match resolved.chosen {
        Some(chosen) => {
            for (reach, lost) in losers(&resolved.reaches, chosen) {
                let _ = write!(
                    considered,
                    "{}{} at {:.0} mm ({})",
                    if considered.is_empty() { "" } else { "; " },
                    reach.volume.label(),
                    reach.distance * 1000.0,
                    lost.describe()
                );
            }
        }
        None => {
            for reach in &resolved.reaches {
                let _ = write!(
                    considered,
                    "{}{} at {:.0} mm (worked by the palm)",
                    if considered.is_empty() { "" } else { "; " },
                    reach.volume.label(),
                    reach.distance * 1000.0,
                );
            }
        }
    }
    let notes = tick.notes[hand.index()].join("; ");
    let chosen = resolved.chosen.map(describe);
    let missed = match resolved.chosen {
        Some(_) => None,
        None => {
            nearest_miss(hand, &tick.targets, tick.grips[hand.index()]).map(|(index, outside)| {
                format!(
                    "{} is {:.0} mm out of reach",
                    tick.targets[index].volume.label(),
                    outside * 1000.0
                )
            })
        }
    };
    // Seated, a press says how near the vehicle's nearest control was, so a press that took a slot
    // on the body by a control reads as such.
    let control =
        nearest_control(hand, &tick.targets, tick.grips[hand.index()]).map(|(index, outside)| {
            let label = tick.targets[index].volume.label();
            if outside > 0.0 {
                format!("{label} is {:.0} mm out of reach", outside * 1000.0)
            } else {
                format!("{label} is in reach")
            }
        });
    tracing::info!(
        target: "controllers",
        hand = hand.label(),
        took = acquired,
        grip = latch.label(),
        chosen = chosen.as_deref().unwrap_or("nothing in reach"),
        others = if considered.is_empty() { "none" } else { considered.as_str() },
        nearest_miss = missed.as_deref().unwrap_or("none"),
        nearest_control = control.as_deref(),
        notes = if notes.is_empty() { "none" } else { notes.as_str() },
        palms = contributions::get()
            .and_then(|contributions| contributions.palm_summary)
            .map_or_else(String::new, |summary| summary(hand)),
        slow = tick.slow[hand.index()],
        targets = tick.targets.len(),
        "{}",
        if acquired {
            "grip: the closed hand came to a target and took it"
        } else {
            "grip: pressed"
        }
    );
}

/// Log the first body slot, per slot and per closing of the hand, that a fist which held the
/// grapple's line left alone: the hand was in reach of it, or passed it a moment ago, and would
/// have taken it had the fist not held the line ([`GripLatch::step`]).
fn note_line_fist(hand: Hand, tick: &Tick, latch: GripLatch) {
    let i = hand.index();
    let mut declined = LINE_DECLINED.lock();
    let Some(left) = line_fist_leaves(latch, tick.resolved[i].chosen) else {
        if !matches!(latch, GripLatch::Fist { line: true, .. }) {
            declined[i] = None;
        }
        return;
    };
    if declined[i] == Some(left.volume) {
        return;
    }
    declined[i] = Some(left.volume);
    let GripLatch::Fist { closed_s, .. } = latch else {
        return;
    };
    tracing::info!(
        target: "controllers",
        hand = hand.label(),
        slot = left.volume.label(),
        distance_mm = left.distance * 1000.0,
        closed_s,
        notes = tick.notes[i].join("; "),
        "grip: a fist that held the grapple's line left a body slot alone"
    );
}

/// The body slot a fist in `latch` that held the grapple's line is in reach of or recalls, and
/// leaves alone.
fn line_fist_leaves(latch: GripLatch, chosen: Option<Reach>) -> Option<Reach> {
    match (latch, chosen) {
        (GripLatch::Fist { line: true, .. }, Some(chosen))
            if chosen.volume.on_body() && chosen.tier != Tier::Remote =>
        {
            Some(chosen)
        }
        _ => None,
    }
}

fn describe(reach: Reach) -> String {
    format!(
        "{} ({}) at {:.0} mm",
        reach.volume.label(),
        reach.volume.category().label(),
        reach.distance * 1000.0
    )
}

/// Advance the hands' speeds from their drawn grips at `now`, and return whether each is slow.
fn step_speeds(grips: [Option<Vec3>; 2], now: Stamp) -> [bool; 2] {
    let mut speeds = SPEEDS.lock();
    Hand::BOTH.map(|hand| {
        let i = hand.index();
        let point = grips[i];
        let last = std::mem::replace(&mut speeds[i], point.map(|p| (p, now)));
        slow_between(last, point.map(|p| (p, now)))
    })
}

/// Whether a hand that moved from `last` to `now` (each a point and when) moves slowly. A hand with
/// no motion to measure counts as slow.
fn slow_between(last: Option<(Vec3, Stamp)>, now: Option<(Vec3, Stamp)>) -> bool {
    let (Some((from, then)), Some((to, at))) = (last, now) else {
        return true;
    };
    let dt = at.saturating_duration_since(then).as_secs_f32();
    if dt <= f32::EPSILON {
        return true;
    }
    let speed = from.distance(to) / dt;
    !speed.is_finite() || speed <= GRAB.get().reach.slow_hand_mps
}

static SPEEDS: Mutex<[Option<(Vec3, Stamp)>; 2]> = Mutex::new([None; 2]);

/// The body slots each hand was in reach of over the last `reach.recall_s`, oldest first, by
/// [`Hand::index`].
static RECENT: Mutex<[Vec<(GrabVolume, Stamp)>; 2]> = Mutex::new([Vec::new(), Vec::new()]);

/// The body slot each hand's fist that held the grapple's line has been logged as leaving alone
/// since it closed, by [`Hand::index`].
static LINE_DECLINED: Mutex<[Option<GrabVolume>; 2]> = Mutex::new([None; 2]);

/// The published readout and when it was published.
static STATUS: Mutex<(GrabStatus, Option<Stamp>)> = Mutex::new((
    GrabStatus {
        live: false,
        targets: 0,
        hands: [HandStatus {
            latch: GripLatch::Open,
            chosen: None,
            in_reach: 0,
        }; 2],
        grabs: 0,
    },
    None,
));

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn only_a_fist_that_held_the_line_leaves_a_body_slot_alone() {
        let reach = |volume, tier| Reach {
            index: 0,
            volume,
            distance: 1.0,
            tier,
        };
        let slot = reach(GrabVolume::GrenadePouch, Tier::Fallback);
        let line_fist = GripLatch::Fist {
            closed_s: 1.0,
            line: true,
        };
        assert_eq!(line_fist_leaves(line_fist, Some(slot)), Some(slot));
        assert_eq!(line_fist_leaves(line_fist, None), None);
        let climb = reach(GrabVolume::Climb, Tier::Target);
        assert_eq!(line_fist_leaves(line_fist, Some(climb)), None);
        let remote = reach(GrabVolume::GrenadePouch, Tier::Remote);
        assert_eq!(line_fist_leaves(line_fist, Some(remote)), None);
        let free_fist = GripLatch::Fist {
            closed_s: 1.0,
            line: false,
        };
        assert_eq!(line_fist_leaves(free_fist, Some(slot)), None);
        assert_eq!(line_fist_leaves(GripLatch::Open, Some(slot)), None);
    }

    #[test]
    fn a_hand_is_slow_below_the_speed_a_fist_takes_things_at() {
        let t0 = Stamp::now();
        let t1 = t0 + Duration::from_millis(100);
        let at = |x: f32, t| Some((Vec3::new(x, 0.0, 0.0), t));
        assert!(slow_between(at(0.0, t0), at(0.05, t1)), "0.5 m/s");
        assert!(!slow_between(at(0.0, t0), at(0.3, t1)), "3 m/s, a punch");
        assert!(slow_between(None, at(0.3, t1)), "nothing to measure");
        assert!(slow_between(at(0.0, t1), at(1.0, t1)), "no time passed");
    }
}
