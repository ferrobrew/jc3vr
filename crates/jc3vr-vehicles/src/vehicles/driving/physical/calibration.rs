//! The cockpit controls' capture from the player's hands.
//!
//! The cockpit table ([`COCKPITS`]) holds each merged aircraft cockpit's controls, measured from the
//! meshes where they are modelled and placed where they are not, and a placed control can sit out
//! of reach. So the player can set a cockpit's controls from the hands: a request starts a
//! countdown ([`request`]), and when it runs out, seated at the controls, the right hand's grip
//! becomes the stick's (the cyclic, the flight stick, or the yoke's right horn) and the left hand's
//! the lever's (the collective or the throttle), in the cockpit part's own space, for that part and
//! seat. The countdown starts only once the fit sees the player seated at the controls, since the
//! debug panel the request comes from holds the controllers while it is up; each second of it ticks
//! on both hands, and at its end both hands buzz.
//!
//! The capture is saved into the cockpit table's file through the data write path
//! ([`jc3vr_core::data::save`]), so it lands in `data/vehicles/cockpits.toml` and the watcher
//! reloads the controls from there: they move at the next reload, not at the capture. A capture
//! the file refuses (it changed on disk since it was loaded) is reported and changes nothing.

use std::time::{Duration, Instant};

use glam::Vec3;
use jc3vr_body::controllers::{grab::cockpit::ControlKind, haptics};
use jc3vr_core::data::{Edit, EditValue, Pick, Step, save};
use jc3vr_input::{frame::Hand, haptics::cues::Event};
use parking_lot::Mutex;

use crate::vehicles::{
    driving::physical::{
        cockpits::COCKPITS,
        native::{CockpitAsset, YokeAsset},
    },
    tuning::VEHICLES,
};

/// The capture's readout, for the debug UI.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CalibrationStatus {
    /// Whether a capture waits for the player to sit at a cockpit's controls.
    pub waiting: bool,
    /// The seconds left before the hands are captured, once the countdown runs.
    pub countdown_s: Option<f32>,
    /// The cockpit part and seat the last fit was in.
    pub current: Option<String>,
    /// What the last capture did.
    pub last: Option<String>,
}

/// The capture's readout.
pub fn status() -> CalibrationStatus {
    let state = STATE.lock();
    CalibrationStatus {
        waiting: state.pending.is_some_and(|p| p.armed.is_none()),
        countdown_s: state
            .pending
            .and_then(|p| p.armed)
            .map(|at| (countdown().saturating_sub(at.elapsed())).as_secs_f32()),
        current: state.current.clone(),
        last: state.last.clone(),
    }
}

/// Ask to capture the hands as a cockpit's controls: the countdown starts once the player is
/// seated at the controls with the controllers free.
pub fn request() {
    STATE.lock().pending = Some(Pending {
        requested: Instant::now(),
        armed: None,
        ticks: 0,
    });
    tracing::info!(
        target: "controllers",
        "vehicles: cockpit capture: requested; the countdown starts at the controls"
    );
}

/// The fit's part of the capture for the cockpit part `part` and the seat of `asset`, the table's
/// entry: capture the hands `hands_in_part` (the left, then the right, in the part's own space)
/// when a countdown has run out. A hand outside the part's `bounds` is not at its controls, and
/// captures nothing.
pub(crate) fn fit(
    part: &str,
    asset: &CockpitAsset,
    hands_in_part: [Option<Vec3>; 2],
    bounds: (Vec3, Vec3),
) {
    let key = key(part, asset.seat);
    let mut state = STATE.lock();
    state.current = Some(key.clone());
    if let Some(pending) = state.pending.as_mut() {
        let now = Instant::now();
        if pending.armed.is_none() {
            tracing::info!(
                target: "controllers",
                key,
                countdown_s = countdown().as_secs_f32(),
                "vehicles: cockpit capture: hold the left hand at the lever and the right at the \
                 stick"
            );
        }
        let armed = pending.arm(now);
        let whole = armed.elapsed().as_secs() as u32;
        if whole > pending.ticks {
            pending.ticks = whole;
            if armed.elapsed() < countdown() {
                haptics::play_hands(Hand::BOTH, Event::VolumeEnter);
            }
        }
    }
    if !state
        .pending
        .and_then(|p| p.armed)
        .is_some_and(|at| at.elapsed() >= countdown())
    {
        return;
    }
    state.pending = None;
    let inside = |point: Vec3| point.cmpge(bounds.0).all() && point.cmple(bounds.1).all();
    state.last = Some(match hands_in_part {
        [Some(left), Some(right)] if left.is_finite() && right.is_finite() => {
            if inside(left) && inside(right) {
                capture(&key, part, asset, left, right)
            } else {
                tracing::warn!(
                    target: "controllers",
                    key,
                    "vehicles: cockpit capture: a hand was outside the cockpit; nothing captured"
                );
                "a hand was outside the cockpit; nothing captured".to_owned()
            }
        }
        _ => {
            tracing::warn!(
                target: "controllers",
                key,
                "vehicles: cockpit capture: a hand was not tracked; nothing captured"
            );
            "a hand was not tracked; nothing captured".to_owned()
        }
    });
}

/// Saves the hands as the seat's controls, and says what happened.
fn capture(key: &str, part: &str, asset: &CockpitAsset, left: Vec3, right: Vec3) -> String {
    let captured = moved(asset, right, left);
    match save(&COCKPITS, &edits(part, asset, &captured)) {
        Ok(_) => {
            haptics::play_hands(Hand::BOTH, Event::Take);
            tracing::info!(
                target: "controllers",
                key,
                lever = ?left,
                stick = ?right,
                "vehicles: cockpit capture: saved the hands into the cockpit table"
            );
            format!("captured {key} into the cockpit table")
        }
        Err(error) => {
            tracing::warn!(target: "controllers", "vehicles: cockpit capture: {error}");
            error.to_string()
        }
    }
}

/// Drop a request that found no cockpit's controls to count down at. Called each fit tick.
pub(crate) fn expire() {
    let mut state = STATE.lock();
    if state.pending.is_some_and(|p| {
        p.armed.is_none() && p.requested.elapsed() >= VEHICLES.get().calibration.expire_after()
    }) {
        state.pending = None;
        state.last = Some("not seated at a cockpit's controls; nothing captured".to_owned());
        tracing::warn!(
            target: "controllers",
            "vehicles: cockpit capture: not seated at a cockpit's controls; nothing captured"
        );
    }
}

/// Forget the current cockpit, once the fit has none; a countdown under way waits for the controls
/// again.
pub(crate) fn leave() {
    STATE.lock().leave();
}

/// A capture asked for: when, and when its countdown began at the controls.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Pending {
    requested: Instant,
    armed: Option<Instant>,
    /// The whole seconds of the countdown ticked so far.
    ticks: u32,
}

impl Pending {
    fn arm(&mut self, now: Instant) -> Instant {
        *self.armed.get_or_insert(now)
    }
}

/// `asset` with its stick moved to the right hand's grip (a yoke moved whole, by its right horn)
/// and its lever to the left hand's.
fn moved(asset: &CockpitAsset, right: Vec3, left: Vec3) -> CockpitAsset {
    let mut moved = *asset;
    let delta = right - stick_grip(asset);
    moved.stick_grip += delta;
    if let Some(yoke) = moved.yoke.as_mut() {
        yoke.hub += delta;
    }
    let lever_kind = asset
        .lever
        .map(|(kind, _)| kind)
        .unwrap_or(match asset.stick_kind {
            ControlKind::Cyclic => ControlKind::Collective,
            _ => ControlKind::Throttle,
        });
    moved.lever = Some((lever_kind, left));
    moved
}

/// Where the right hand grips the asset's stick: the stick's grip, or the yoke's right horn.
fn stick_grip(asset: &CockpitAsset) -> Vec3 {
    asset.yoke.map_or(asset.stick_grip, right_horn)
}

/// The yoke's right horn: across the wheel to the right, and up it to the grips.
fn right_horn(yoke: YokeAsset) -> Vec3 {
    let up = yoke.axis.cross(yoke.right).normalize_or_zero();
    yoke.hub + yoke.right * yoke.half_span + up * yoke.grip_height
}

/// The edits that turn the table's entry for `part` and the seat of `before` into `after`: the
/// stick's grip, the yoke's hub, and the lever, which the entry gains when it had none.
fn edits(part: &str, before: &CockpitAsset, after: &CockpitAsset) -> Vec<Edit> {
    let seat = [
        Step::from("cockpit"),
        Step::Match(vec![
            ("part".to_owned(), Pick::Text(part.to_owned())),
            ("seat".to_owned(), Pick::Integer(i64::from(before.seat))),
        ]),
    ];
    let at = |rest: &[&str]| -> Vec<Step> {
        seat.iter()
            .cloned()
            .chain(rest.iter().copied().map(Step::from))
            .collect()
    };
    let mut edits = vec![Edit {
        path: at(&["stick_grip"]),
        value: point(after.stick_grip),
    }];
    if let Some(yoke) = after.yoke {
        edits.push(Edit {
            path: at(&["yoke", "hub"]),
            value: point(yoke.hub),
        });
    }
    if let Some((kind, grip)) = after.lever {
        edits.push(match before.lever {
            Some(_) => Edit {
                path: at(&["lever", "grip"]),
                value: point(grip),
            },
            None => Edit {
                path: at(&["lever"]),
                value: EditValue::Record(vec![
                    (
                        "kind".to_owned(),
                        EditValue::String(kind_name(kind).to_owned()),
                    ),
                    ("grip".to_owned(), point(grip)),
                ]),
            },
        });
    }
    edits
}

/// A point as the table spells it: three numbers, to a tenth of a millimetre.
fn point(point: Vec3) -> EditValue {
    EditValue::Array(
        point
            .to_array()
            .map(|v| EditValue::Float((f64::from(v) * 1e5).round() / 1e5 + 0.0))
            .into(),
    )
}

/// A lever's kind as the table spells it.
fn kind_name(kind: ControlKind) -> &'static str {
    match kind {
        ControlKind::Throttle => "throttle",
        _ => "collective",
    }
}

/// The key a cockpit part and seat go by in the readout and the log.
fn key(part: &str, seat: u8) -> String {
    format!("{part}#{seat}")
}

struct State {
    pending: Option<Pending>,
    current: Option<String>,
    last: Option<String>,
}

impl State {
    fn leave(&mut self) {
        self.current = None;
        if let Some(pending) = self.pending.as_mut() {
            pending.armed = None;
            pending.ticks = 0;
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    pending: None,
    current: None,
    last: None,
});

/// How long the player has to put the hands on the controls after a request.
fn countdown() -> Duration {
    VEHICLES.get().calibration.countdown()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use jc3vr_core::data::preview;

    use super::*;
    use crate::vehicles::driving::physical::cockpits::CockpitFile;

    #[test]
    fn interrupted_capture_starts_a_fresh_countdown() {
        let requested = Instant::now();
        let mut state = State {
            pending: Some(Pending {
                requested,
                armed: Some(requested),
                ticks: 2,
            }),
            current: Some(key("utility_body", 0)),
            last: None,
        };
        state.leave();
        assert_eq!(state.current, None);
        let resumed = requested + countdown() + Duration::from_secs(1);
        let pending = state.pending.as_mut().unwrap();
        assert_eq!(pending.armed, None);
        assert_eq!(pending.ticks, 0);
        let armed = pending.arm(resumed);
        assert_eq!(resumed.duration_since(armed), Duration::ZERO);
        assert!(resumed.duration_since(armed) < countdown());
        assert_eq!(pending.requested, requested);
    }

    fn cyclic() -> CockpitAsset {
        CockpitAsset {
            yoke: None,
            seat: 0,
            stick_kind: ControlKind::Cyclic,
            stick_grip: Vec3::new(-0.4, 1.5, -1.4),
            lever: None,
        }
    }

    #[test]
    fn a_capture_moves_the_stick_and_places_the_missing_lever() {
        let moved = moved(
            &cyclic(),
            Vec3::new(-0.3, 1.4, -1.3),
            Vec3::new(-0.6, 1.2, -1.1),
        );
        assert_eq!(moved.stick_grip, Vec3::new(-0.3, 1.4, -1.3));
        assert_eq!(
            moved.lever,
            Some((ControlKind::Collective, Vec3::new(-0.6, 1.2, -1.1)))
        );
    }

    #[test]
    fn a_yoke_moves_whole_by_its_right_horn() {
        let hub = Vec3::new(0.3, 1.46, -4.5);
        let yoke = YokeAsset {
            hub,
            axis: Vec3::Z,
            right: Vec3::X,
            half_span: 0.14,
            grip_height: 0.07,
        };
        let asset = CockpitAsset {
            yoke: Some(yoke),
            seat: 1,
            stick_kind: ControlKind::Yoke,
            stick_grip: hub,
            lever: Some((ControlKind::Throttle, Vec3::ZERO)),
        };
        let horn = right_horn(yoke);
        assert!(horn.distance(hub + Vec3::new(0.14, 0.07, 0.0)) < 1e-6);
        let target = horn + Vec3::new(0.0, 0.1, 0.2);
        let moved = moved(&asset, target, Vec3::new(0.0, 1.3, -4.4));
        assert!(right_horn(moved.yoke.unwrap()).distance(target) < 1e-6);
        assert!(moved.stick_grip.distance(hub + Vec3::new(0.0, 0.1, 0.2)) < 1e-6);
        assert_eq!(moved.lever.unwrap().0, ControlKind::Throttle);
    }

    fn shipped_text() -> String {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/vehicles/cockpits.toml");
        std::fs::read_to_string(path).unwrap()
    }

    /// The capture's edits against each shipped seat give a table the file still accepts, with the
    /// hands where the controls now are.
    #[test]
    fn a_capture_saves_into_every_shipped_seat() {
        let text = shipped_text();
        let hands = (Vec3::new(-0.2, 1.1, -1.0), Vec3::new(0.2, 1.3, -1.2));
        for entry in &COCKPITS.get().cockpit {
            let before = entry.asset();
            let after = moved(&before, hands.1, hands.0);
            let edited = preview(&COCKPITS, &text, &edits(&entry.part, &before, &after)).unwrap();
            let table: CockpitFile = toml::from_str(&edited).unwrap();
            let saved = table
                .cockpit
                .iter()
                .find(|e| e.part == entry.part && e.seat == entry.seat)
                .unwrap()
                .asset();
            assert!(
                stick_grip(&saved).distance(hands.1) < 1e-4,
                "{}",
                entry.part
            );
            assert!(saved.lever.unwrap().1.distance(hands.0) < 1e-4);
            assert_eq!(
                table.cockpit.len(),
                COCKPITS.get().cockpit.len(),
                "a capture adds no seat"
            );
        }
    }

    #[test]
    fn a_seat_without_a_lever_gains_one_of_the_kind_its_stick_implies() {
        let text = shipped_text();
        let entry = COCKPITS
            .get()
            .cockpit
            .iter()
            .find(|entry| entry.lever.is_none())
            .expect("a seat without a lever");
        let before = entry.asset();
        let after = moved(&before, before.stick_grip, Vec3::new(0.1, 0.2, 0.3));
        let edited = preview(&COCKPITS, &text, &edits(&entry.part, &before, &after)).unwrap();
        assert!(edited.contains("grip = [0.1, 0.2, 0.3]"), "{edited}");
        let table: CockpitFile = toml::from_str(&edited).unwrap();
        let lever = table
            .cockpit
            .iter()
            .find(|e| e.part == entry.part && e.seat == entry.seat)
            .unwrap()
            .lever
            .as_ref()
            .unwrap();
        assert_eq!(lever.grip, Vec3::new(0.1, 0.2, 0.3));
    }
}
