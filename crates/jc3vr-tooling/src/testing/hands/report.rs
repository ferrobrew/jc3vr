//! What a stage's scripted hands did, as the mod saw it: each thing the hands hold, their grips,
//! their guns, the holsters, and the grapple's line and the climb, written down when it changes, among
//! the script's steps, the haptic cues that played, and Rico's footsteps.

use std::collections::BTreeMap;

use jc3gi::character::character::Character;
use jc3vr_body::controllers::{
    body::{
        ik_body::{self, FootfallStatus},
        rig::grounded::body_yaw,
    },
    grab::{latch::GripLatch, tick as grab_tick},
    haptics, mode,
};
use jc3vr_input::frame::Hand;
use jc3vr_physical::controllers::physical_hands::climb;
use jc3vr_view::controllers::lens_frame::{LensPicture, LensView};
use jc3vr_weapons::controllers::{
    loadout::live,
    spawn,
    weapons::{reload, reload::insert::InsertStage, scope},
};
use serde::Serialize;

use crate::testing::hands::script::{Act, Happening};

/// What a stage's result says of the hands.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct HandsReport {
    /// What happened, in order.
    events: Vec<HandsEvent>,
    /// How many events came after the most the report keeps.
    dropped: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
struct HandsEvent {
    /// Seconds since the script began; negative before it.
    at_s: f32,
    what: String,
}

/// Writes down what changes.
pub(super) struct Observer {
    events: Vec<HandsEvent>,
    dropped: usize,
    /// Each fact as it was last written down, by its subject.
    facts: BTreeMap<String, String>,
    /// How many haptic cues had played at the last look.
    cues: u64,
    /// The footfalls at the last look.
    footfalls: FootfallStatus,
}

impl Observer {
    pub(super) fn new() -> Self {
        Self {
            events: Vec::new(),
            dropped: 0,
            facts: BTreeMap::new(),
            cues: haptics::status().recent.total(),
            footfalls: ik_body::footfall_status(),
        }
    }

    pub(super) fn note(&mut self, at_s: f32, what: String) {
        tracing::info!(at_s, "hands: {what}");
        if self.events.len() < MAX_EVENTS {
            self.events.push(HandsEvent { at_s, what });
        } else {
            self.dropped += 1;
        }
    }

    pub(super) fn note_step(&mut self, at_s: f32, happening: &Happening) {
        let what = match happening {
            Happening::Act { step, act } => match act {
                Act::GiveHand { hand, name } => {
                    format!("step {step}: give {name} to the {} hand", hand.label())
                }
                Act::GiveSocket { socket, name } => {
                    format!("step {step}: give {name} to {socket}")
                }
                Act::Seat(_) => format!("step {step}: take the seat"),
            },
            Happening::SetOff {
                step,
                hand,
                label,
                at,
            } => format!(
                "step {step}: the {} hand sets off for the {label} at {at:.3}",
                hand.label()
            ),
            Happening::Arrived {
                step,
                hand,
                at,
                short_m,
            } => {
                let short = if *short_m > SHORT_M {
                    format!(", {:.0} cm short", short_m * 100.0)
                } else {
                    String::new()
                };
                format!(
                    "step {step}: the {} hand is at {at:.3}{short}",
                    hand.label()
                )
            }
            Happening::Missing { step, hand, label } => format!(
                "step {step}: the {} hand found no {label} to go to",
                hand.label()
            ),
        };
        self.note(at_s, what);
    }

    /// Look at the hands, and write down what changed since the last look.
    pub(super) fn observe(&mut self, at_s: f32) {
        let now: BTreeMap<_, _> = facts().into_iter().collect();
        for (subject, value) in &now {
            if self.facts.get(subject) != Some(value) {
                self.note(at_s, format!("{subject}: {value}"));
            }
        }
        // What is no longer there (a gun let go of) is news again when it comes back.
        self.facts = now;
        let status = haptics::status();
        let played = status.recent.total().saturating_sub(self.cues);
        self.cues = status.recent.total();
        let kept = status.recent.len();
        let new = usize::try_from(played).unwrap_or(usize::MAX).min(kept);
        for cue in status.recent.iter().skip(kept - new) {
            self.note(
                at_s,
                format!(
                    "{} hand feels: {} ({} at {:.2})",
                    cue.hand.label(),
                    cue.event.label(),
                    cue.primitive.label(),
                    cue.amplitude
                ),
            );
        }
        self.observe_feet(at_s);
    }

    /// Write down the feet the mod landed since the last look, and the footsteps the game was left to play.
    fn observe_feet(&mut self, at_s: f32) {
        let now = ik_body::footfall_status();
        for (i, foot) in SIDES.into_iter().enumerate() {
            if now.landed[i] != self.footfalls.landed[i] {
                self.note(at_s, format!("the {foot} foot lands"));
            }
            if now.heard[i] != self.footfalls.heard[i] {
                self.note(at_s, format!("the {foot} footstep is heard"));
            }
        }
        self.footfalls = now;
    }

    pub(super) fn report(self) -> HandsReport {
        HandsReport {
            events: self.events,
            dropped: self.dropped,
        }
    }
}

/// What the report follows, as it is now: each subject and its value.
fn facts() -> Vec<(String, String)> {
    let detection = mode::current();
    let mut facts = vec![("mode".to_owned(), format!("{:?}", detection.mode))];
    facts.push((
        "line".to_owned(),
        match detection.traversal {
            Some(traversal) => format!("{traversal:?}"),
            None => "none".to_owned(),
        },
    ));
    // SAFETY: the report looks from the game tick, where the local character is live or null.
    if let Some(character) = unsafe { Character::GetLocalPlayerCharacter().as_ref() } {
        // To the half metre, so that a step or a bend says nothing.
        let height = (character.m_WorldMatrixT1.data[13] * 2.0).round() / 2.0;
        facts.push(("feet".to_owned(), format!("{height:.1} m high")));
    }
    let climb = climb::status();
    facts.push((
        "climb".to_owned(),
        match (climb.mantling, climb.hands.map(|hand| hand.grip.is_some())) {
            (true, _) => "over the ledge".to_owned(),
            (false, [false, false]) => "none".to_owned(),
            (false, [true, true]) => "both hands hold on".to_owned(),
            (false, [left, _]) => {
                let hand = if left { Hand::Left } else { Hand::Right };
                format!("the {} hand holds on", hand.label())
            }
        },
    ));
    if let Some(yaw) = body_yaw() {
        // Coarse, so that a body following the head's small movements says nothing.
        let degrees = (yaw.to_degrees() / BODY_STEP_DEG).round() * BODY_STEP_DEG;
        let faces = if degrees == 0.0 {
            "ahead".to_owned()
        } else {
            let side = if degrees > 0.0 { "left" } else { "right" };
            format!("{:.0} degrees to the {side}", degrees.abs())
        };
        facts.push(("body faces".to_owned(), faces));
    }
    let grips = grab_tick::status();
    let guns = reload::status();
    let loadout = live::status().snapshot;
    for hand in Hand::BOTH {
        let i = hand.index();
        let of = |what: &str| format!("{} hand {what}", hand.label());
        let held = loadout.as_ref().and_then(|table| table.held(hand));
        facts.push((
            of("holds"),
            held.map_or("nothing".to_owned(), |item| match guns.weapons[i] {
                Some(gun) => weapon_name(gun.name_hash),
                None => item.kind.to_string(),
            }),
        ));
        let grip = grips.hands[i];
        facts.push((
            of("grip"),
            match grip.latch {
                GripLatch::Grab(volume) => format!("holding the {}", volume.label()),
                other => other.label().to_owned(),
            },
        ));
        facts.push((
            of("is by"),
            grip.chosen
                .map_or("nothing", |(volume, _)| volume.label())
                .to_owned(),
        ));
        if let Some(gun) = guns.weapons[i] {
            facts.push((
                of("gun"),
                format!(
                    "{} of {} in the magazine{}, chamber {}",
                    gun.magazine,
                    gun.capacity,
                    if gun.out { " (out)" } else { "" },
                    format!("{:?}", gun.chamber).to_lowercase(),
                ),
            ));
            facts.push((
                of("trigger"),
                guns.fire_held[i]
                    .map_or("free to fire", |held| held.label())
                    .to_owned(),
            ));
        }
    }
    let scope = scope::status();
    if let Some(held) = scope.scope {
        facts.push((
            "scope".to_owned(),
            match (scope.idle, scope.eyepiece_distance_m) {
                (None, _) => through_scope(scope.eyes),
                // Coarse, so that a rifle carried about says little.
                (Some(why), Some(distance)) => format!(
                    "{}, the nearest eye about {:.0} cm from the {} hand's",
                    why.label(),
                    (distance * 10.0).round() * 10.0,
                    held.hand.label()
                ),
                (Some(why), None) => why.label().to_owned(),
            },
        ));
        facts.push((
            "at the scope".to_owned(),
            scope.sighting.map_or_else(
                || "neither eye".to_owned(),
                |eye| format!("the {} eye", SIDES[eye]),
            ),
        ));
    }
    facts.push((
        "round".to_owned(),
        match guns.insertion.stage {
            InsertStage::Idle => "none in a hand",
            InsertStage::Holding { .. } => "in the hand",
            InsertStage::Captured { .. } => "in the well's mouth",
        }
        .to_owned(),
    ));
    if let Some(table) = loadout {
        for item in &table.items {
            facts.push((
                format!("item {}", item.id),
                format!("{} in {}", item.kind, item.place),
            ));
        }
    }
    facts
}

/// What each eye sees through a held scope, the left one first.
fn through_scope(eyes: [Option<LensView>; 2]) -> String {
    let sees = |view: Option<LensView>| match view {
        None => "no lens".to_owned(),
        Some(view) if view.picture == LensPicture::Part => format!(
            "{}, about {:.0} cm off the axis",
            view.picture.label(),
            view.off_axis_m * 100.0
        ),
        Some(view) => view.picture.label().to_owned(),
    };
    let [left, right] = eyes.map(sees);
    if left == right {
        format!("both eyes see {left}")
    } else {
        format!("the left eye sees {left}; the right eye sees {right}")
    }
}

fn weapon_name(hash: u32) -> String {
    spawn::definitions()
        .iter()
        .find(|def| def.name_hash() == hash)
        .map_or_else(
            || format!("a weapon ({hash:#010x})"),
            |def| def.name.clone(),
        )
}

/// How far from its goal a hand that is there may be, metres: it moves a little each frame.
const SHORT_M: f32 = 0.05;
/// The eyes' and the feet's names, by index.
const SIDES: [&str; 2] = ["left", "right"];
/// How finely the body's heading is reported, degrees.
const BODY_STEP_DEG: f32 = 30.0;
/// The most events a report keeps.
const MAX_EVENTS: usize = 1024;
