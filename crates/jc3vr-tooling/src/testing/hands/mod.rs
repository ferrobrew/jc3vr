//! Working the player's hands from a stage, without a headset: the check that a draw, a reload, or a
//! grip on a vehicle's controls does what it should, seen through the same input path as a pair of
//! controllers (`docs/mod/testing/scripted-hands.md`).
//!
//! A stage's `[stage.hands]` table is a [`script`]: timed steps that bring a hand to one of the grip
//! model's targets or to a point, work its trigger, grip, stick, and buttons, give the player a
//! weapon, or seat them. While the stage settles, the script's hands stand in for the controllers
//! ([`jc3vr_view::vr::input::scripted`]), and what the mod makes of them is written down as it
//! changes ([`report`]): what each hand holds, its grip, its gun, the holsters, and the haptic cues.

mod report;
mod script;

use std::time::Duration;

use glam::Vec3;
use jc3gi::{character::character::Character, vehicle::vehicle::Vehicle};
use jc3vr_body::controllers::{
    grab::{GripTarget, MarkAt, target::TargetReach, tick as grab_tick},
    hands,
};
use jc3vr_gameplay::controllers::bindings::pointer;
use jc3vr_input::frame::Hand;
use jc3vr_view::{
    headpose,
    vr::input::{
        config::CONTROLLERS_ENABLED,
        scripted,
        scripted::{Controller, HeadMove},
    },
};
use jc3vr_weapons::controllers::{
    spawn,
    weapons::{
        inventory::restore::give::{self, GiveRequest},
        reload,
    },
};
use parking_lot::Mutex;

pub(crate) use crate::testing::hands::{
    report::HandsReport,
    script::{HandsError, HandsScript, HandsTable},
};
use crate::{
    director::DIRECTOR_CONFIG,
    testing::{
        hands::{
            report::Observer,
            script::{Act, Body, Happening, Player},
        },
        occupant,
    },
};

/// The hands' part of a running stage.
pub(crate) struct HandsRun {
    start: Duration,
    hold: bool,
    /// Whether the player had unlimited ammunition before the script.
    unlimited_ammo_was: bool,
    player: Player,
    observer: Observer,
}

impl HandsRun {
    /// Take the hands over for `script`, or say why they cannot be. The debug panel is closed: it
    /// would keep the controls to itself.
    pub(crate) fn new(script: HandsScript) -> Result<Self, String> {
        if !*CONTROLLERS_ENABLED.lock() {
            return Err(
                "hands: the controllers are off; the session must start with them on".to_owned(),
            );
        }
        pointer::hide_panel();
        let unlimited_ammo_was = std::mem::replace(
            &mut DIRECTOR_CONFIG.edit().unlimited_ammo,
            script.unlimited_ammo,
        );
        Ok(Self {
            start: script.start,
            hold: script.hold,
            unlimited_ammo_was,
            player: Player::new(script),
            observer: Observer::new(),
        })
    }

    /// Advance to `elapsed` into the settle.
    ///
    /// # Safety
    ///
    /// The game thread, outside the physics step and the game's update.
    pub(crate) unsafe fn update(&mut self, elapsed: Duration) {
        let now_s = elapsed.as_secs_f32() - self.start.as_secs_f32();
        let placed = grab_tick::placed();
        let held = hands::controller_grips();
        let head = headpose::cockpit_pose().map_or(Vec3::ZERO, |pose| pose.position);
        let reload = reload::status();
        let round = reload
            .insert_hands
            .map(|(hand, _)| hand)
            .zip(reload.round_top);
        // The drawn hand is the controller's carried onto Rico's arms. A player watches the drawn
        // hand, or the top of the round in it, and moves until that is there, so the script does.
        let carried = Hand::BOTH.map(|hand| {
            let i = hand.index();
            let seen = round
                .filter(|(holder, _)| *holder == hand)
                .map(|(_, top)| top)
                .or(placed.grips[i]);
            held[i]
                .zip(seen)
                // A hand at the end of its arm falls short however far the controller goes.
                .map_or(Vec3::ZERO, |(held, seen)| {
                    (seen - held).clamp_length_max(MAX_CARRIED_M)
                })
        });
        let (controllers, happened) =
            self.player
                .advance(now_s, Body { head, carried }, |label, hand| {
                    find(&placed.targets, label, hand)
                });
        scripted::publish(controllers, self.player.head());
        for happening in happened {
            self.observer.note_step(now_s, &happening);
            if let Happening::Act { step, act } = happening {
                // SAFETY: forwarded from the caller.
                if let Err(error) = unsafe { perform(&act) } {
                    self.observer.note(now_s, format!("step {step}: {error}"));
                }
            }
        }
        self.observer.observe(now_s);
    }

    /// End the script: leave the hands as they are when it holds them, and report.
    pub(crate) fn finish(mut self, elapsed: Duration) -> HandsReport {
        let now_s = elapsed.as_secs_f32() - self.start.as_secs_f32();
        for happening in self.player.end() {
            self.observer.note_step(now_s, &happening);
        }
        if self.hold {
            *HELD.lock() = Some((self.player.still(), self.player.head()));
        }
        std::mem::replace(&mut self.observer, Observer::new()).report()
    }
}

/// However the stage ends, the player gets their own ammunition back, and their hands unless the
/// script left them up.
impl Drop for HandsRun {
    fn drop(&mut self) {
        DIRECTOR_CONFIG.edit().unlimited_ammo = self.unlimited_ammo_was;
        if HELD.lock().is_none() {
            scripted::clear();
        }
    }
}

/// Keep the hands a finished stage left up as they are. Game thread, once per frame.
pub(crate) fn hold_up() {
    if let Some((controllers, head)) = *HELD.lock() {
        scripted::publish(controllers, head);
    }
}

/// Give the hands back to the runtime's controllers, whatever a stage left them doing.
pub(crate) fn let_go() {
    if HELD.lock().take().is_some() {
        scripted::clear();
    }
}

/// Where the grab target labelled `label` is for `hand`, in the cockpit frame: where a hand takes it,
/// or where its marker is when its provider measures the reach itself.
fn find(targets: &[GripTarget], label: &str, hand: Hand) -> Option<Vec3> {
    targets
        .iter()
        .filter(|target| target.volume.label() == label && target.for_hand(hand))
        .find_map(|target| match (target.reach, target.mark.at) {
            (TargetReach::Sphere { centre, .. }, _) => Some(centre),
            (_, MarkAt::Cockpit(point) | MarkAt::OnHand { point, .. }) => Some(point),
            (TargetReach::Measured { .. }, MarkAt::World(_)) => None,
        })
}

/// Do what a step does to the player.
///
/// # Safety
///
/// The game thread, outside the physics step and the game's update.
unsafe fn perform(act: &Act) -> Result<(), String> {
    let known = |name: &str| {
        spawn::definitions()
            .iter()
            .any(|def| def.name == name)
            .then_some(())
            .ok_or_else(|| format!("no weapon is named \"{name}\""))
    };
    match act {
        Act::GiveHand { hand, name } => {
            known(name)?;
            give::request(GiveRequest::Hand {
                hand: *hand,
                name: name.clone(),
            });
        }
        Act::GiveSocket { socket, name } => {
            known(name)?;
            give::request(GiveRequest::Weapon {
                socket: *socket,
                name: name.clone(),
            });
        }
        Act::Seat(seat) => {
            // SAFETY: forwarded from the caller; the nearest vehicle owned a body this tick.
            unsafe {
                let player = Character::GetLocalPlayerCharacter()
                    .as_mut()
                    .ok_or("there is no player character")?;
                let at = Vec3::from_slice(&player.m_WorldMatrixT1.data[12..15]);
                let vehicle = occupant::nearest_vehicle(at, SEAT_WITHIN_M)?;
                if !player.EnterVehicleInstantly(vehicle.get() as *mut Vehicle, seat.seat()) {
                    return Err("the vehicle has no such seat".to_owned());
                }
            }
        }
    }
    Ok(())
}

/// The hands the last stage left up.
static HELD: Mutex<Option<([Controller; 2], HeadMove)>> = Mutex::new(None);

/// The farthest a drawn hand, or a round's top in it, is taken to be from its controller, metres.
const MAX_CARRIED_M: f32 = 0.5;

/// How far from the player the vehicle to seat them in may be, metres.
const SEAT_WITHIN_M: f32 = 30.0;
