//! The grapple button's gestures. Pure.
//!
//! The grapple is on the off-hand's upper face button (B on the Index controller, Y on the left
//! Touch controller). With nothing attached, the button is the gamepad's grapple button and the
//! game reads it as it does that one: a tap fires the grapple (a zip, or a grab of what it hits),
//! and a hold on a target, then aiming at a second target and letting go, tethers the two. With
//! tethers or a line attached, the button does more, and the gesture is read before the game sees
//! it:
//!
//! - a tap fires the grapple, once a second tap has not followed within the grapple tuning's
//!   `button.double_tap_s`;
//! - a double tap releases every tether, and fires nothing: on foot and in the wingsuit it is the
//!   gamepad's B, which also cancels and steps off a ledge, since the grapple took that button;
//! - a hold with a grapple target under the aim is the game's hold, a new tether;
//! - a hold with nothing new under the aim tightens the tethers, the retract rising from the
//!   grapple tuning's `button.tighten_start` to `tighten_held` over `tighten_ramp_s`; pulling the
//!   hand back while holding tightens harder, by the physical grapple's pull (`grapple::physical`),
//!   which the bindings merge with this retract, the larger winning;
//! - a sharp pull of the hand while the button is held, with a line attached, zips along the
//!   line, as a tap would ([`crate::controllers::yank`]).
//!
//! The pulls act only while the button is held, so a pull of the hand never zips or tightens by
//! itself.
//!
//! While the hook reels in along a line to a target the lock can hold
//! ([`GrappleContext::reeling`]), from the reel's wind-up on, the button is the lock's
//! (`grapple::physical::lock`): a press locks the line's length at once, or, in the wind-up, as
//! soon as the reel carries the character; a release within the tuning's `button.tap_s` unlocks it
//! and resumes the reel, firing nothing, since a fire onto the attached line can release it; a
//! release after a longer hold lets go of the line; and a yank of the grapple hand while it is held
//! unlocks it and resumes the reel. The game sees no held fire input through any of it. A press
//! that reached the game just before the reel took the line (the hold of a tap and hold, landing as
//! the hook attaches) becomes the lock's as soon as the reel does, while it is still held.
//!
//! Holding the button on a tether's first end, still on the wrist, a jump or a fall
//! ([`GrappleTick::tether_swing`]) stiffens the line into the lock's swing: the game sees the
//! button come up, which reels along the line, and the button is the lock's from there, held past
//! a tap, so its release lets go of the line.
//!
//! In a vehicle seat ([`GrappleContext::seated`]), where the game takes no grapple fire, the
//! button's fire is the seat grapple's (`grapple::seat`): a press with nothing attached, and a tap
//! read as a fire with tethers attached, fire it ([`GrappleOutput::seat_fire`]), and the game sees
//! no fire input; the double tap and the tightening hold stay as they are.

use jc3gi::input::input_action_map::Action;
use jc3vr_body::controllers::{
    intent::{
        controls::{ButtonControl, GrappleContext},
        hold::{Desired, MapKind, Target, Want},
    },
    mode::{AirborneVariant, Mode, VehicleClass},
};
use jc3vr_input::semantic::vocabulary::{
    ActionId, HelicopterAction, LandVehicleAction, OnFootAction, PlaneAction, WingsuitAction,
};

use crate::grapple::tuning;

/// Current eligibility of the grapple button's tether gestures.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct GrapplePermissions {
    /// Tethers exist for the double tap to release.
    pub release: bool,
    /// A hold starts tightening, or the current hold already tightens.
    pub tighten: bool,
    /// The button is the lock's: the reel carries the character on a line the lock can hold, or
    /// the lock already holds it. Never in a vehicle seat, where the lock does not run.
    pub lock: bool,
}

/// One tick of the button, for [`GrappleButton::step`].
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct GrappleTick {
    pub button: ButtonControl,
    pub context: GrappleContext,
    /// The yank gesture fired this tick: a sharp pull of the grapple hand.
    pub yank: bool,
    /// The physical grapple's yank fired this tick while the lock held the line. The lock hears
    /// the yank itself (`lock::LockTickInput::yank`); the button spends the press, so that its
    /// release neither ends the lock again nor fires.
    pub lock_yank: bool,
    /// The grapple's aim is on a valid target away from the locked line's hook: a tap that resumes
    /// the reel fires the hook again at it, which the game takes from the reel as a retarget.
    pub retarget: bool,
    /// A tether's first end, still on the wrist, can stiffen into a swing: the character jumped or
    /// fell holding the button on it, with the tether swing on.
    pub tether_swing: bool,
    pub dt: f32,
}

/// What the button asks of the game this tick, when its gestures are read.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct GrappleOutput {
    /// The button's own presses are replaced by these, rather than passed through.
    pub gestures: bool,
    /// The grapple's fire input.
    pub fire: Option<Want>,
    /// Release every tether.
    pub release: bool,
    /// The tethers' retract, `0..=1`.
    pub tighten: Option<f32>,
    /// What the button asks of the lock this tick.
    pub lock: Option<LockButton>,
    /// Fire the seat grapple: the button's fire in a vehicle seat, in place of
    /// [`fire`](Self::fire).
    pub seat_fire: Option<SeatRequest>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum SeatRequest {
    Press,
    Tap,
    Hold,
}

/// What the grapple button asks of the lock.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LockButton {
    /// The button went down during the reel: lock the line.
    Pressed,
    /// The button is held into the lock.
    Held,
    /// The button came up within the grapple tuning's `button.tap_s`: unlock, the reel resuming.
    /// Nothing is fired onto the attached line.
    Tapped,
    /// The button came up after a longer hold: let go of the line.
    LetGo,
    /// The button's hold on a tether's first end stiffens it into a swing: the game sees the
    /// button come up, and the lock takes the reel that starts in its place.
    Stiffen,
}

/// The gesture under way.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
enum Phase {
    /// The button is up, with no tap waiting.
    #[default]
    Idle,
    /// The button is up after a tap, which fires once no second tap follows: `waited_s` since it.
    TapWaiting { waited_s: f32 },
    /// The button is down, for `held_s`; `second` when a tap was waiting at the press.
    Pressed { held_s: f32, second: bool },
    /// The button is held as the game's own hold: a new tether.
    Firing,
    /// The button is held with nothing new under the aim: the tethers tighten, `held_s` into it.
    Tightening { held_s: f32 },
    /// The press is spent (a zip or a release); nothing more until the button is up.
    Spent,
    /// The button is passed through to the game, nothing being attached at its press.
    Passing,
    /// The button holds the lock on a reel, for `held_s`.
    Locking { held_s: f32 },
}

/// The button's gesture state across ticks.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct GrappleButton {
    phase: Phase,
    /// The snatch owns the current press: the gestures ignore the button until it reads up.
    snatch_owned: bool,
    /// Another traversal spent the current press: the gestures ignore the button until it reads
    /// up, across mode changes.
    traversal_spent: bool,
}

/// How long a press may be held and still be a tap, seconds (the grapple tuning's
/// `button.tap_s`).
pub fn tap_s() -> f32 {
    tuning::GRAPPLE.get().button.tap_s
}

impl GrappleButton {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Idle,
            snatch_owned: false,
            traversal_spent: false,
        }
    }

    /// Give a fresh press to the snatch while it is `eligible`, before the gestures see it.
    /// Returns whether the snatch owns the press.
    pub fn claim_snatch(&mut self, button: ButtonControl, eligible: bool) -> bool {
        if eligible
            && button.pressed
            && self.phase == Phase::Idle
            && !self.snatch_owned
            && !self.traversal_spent
        {
            self.snatch_owned = true;
        }
        self.snatch_owned
    }

    /// Free the button once a `usable` sample reads it up, its release included, from the snatch
    /// and from a traversal that spent it; a masked or missing sample frees nothing.
    pub fn observe_snatch_neutral(&mut self, button: ButtonControl, usable: bool) {
        if usable && !button.held() && !button.released {
            self.snatch_owned = false;
            self.traversal_spent = false;
        }
    }

    /// End a press a traversal spent once the button reads up, in whatever mode: the wingsuit's
    /// gesture deploy spends the press in the air, where the snatch's neutral observation never
    /// runs, and the grapple would otherwise stay dead until Rico is back on foot. `readable` says
    /// the button's sample is trustworthy (present, unmasked, and every source neutral).
    pub fn observe_spent_neutral(&mut self, button: ButtonControl, readable: bool) {
        if readable && !button.held() && !button.released {
            self.traversal_spent = false;
        }
    }

    /// Read the current gesture permissions without advancing the button or its timers.
    pub fn current_permissions(&self, context: GrappleContext) -> GrapplePermissions {
        if self.snatch_owned || self.traversal_spent {
            return GrapplePermissions::default();
        }
        // While the reel is the lock's, a press locks rather than tightens, so a fresh press is
        // offered the lock alone.
        let lock_owns_press = context.reeling && !context.seated;
        let tighten = match self.phase {
            Phase::Idle | Phase::TapWaiting { .. } | Phase::Pressed { .. } => {
                context.tethers && !context.aim_target && !lock_owns_press
            }
            Phase::Tightening { .. } => true,
            Phase::Firing | Phase::Spent | Phase::Passing | Phase::Locking { .. } => false,
        };
        let lock = !context.seated
            && match self.phase {
                Phase::Locking { .. } => true,
                Phase::Idle | Phase::TapWaiting { .. } | Phase::Passing => context.reeling,
                Phase::Pressed { .. } | Phase::Firing | Phase::Tightening { .. } | Phase::Spent => {
                    false
                }
            };
        GrapplePermissions {
            release: context.tethers,
            tighten,
            lock,
        }
    }

    #[inline]
    pub fn pending(&self) -> bool {
        self.phase != Phase::Idle || self.traversal_spent
    }

    /// Forget the gesture under way, with no release or waiting tap reaching the game. A press the
    /// snatch or a traversal owns stays owned.
    pub fn cancel(&mut self) {
        self.phase = Phase::Idle;
    }

    /// Spend the current press: another traversal took it in place of the grapple.
    pub fn spend(&mut self) {
        self.phase = Phase::Spent;
        self.traversal_spent = true;
    }

    /// Whether the physical grapple's pulls see the button `held`: only while the press is the
    /// gestures', not the snatch's or a spent traversal's.
    pub fn physical_button_held(&self, held: bool) -> bool {
        held && !self.snatch_owned && !self.traversal_spent
    }

    /// Advance one tick.
    pub fn step(&mut self, tick: GrappleTick) -> GrappleOutput {
        if self.snatch_owned || self.traversal_spent {
            return GrappleOutput {
                gestures: true,
                ..Default::default()
            };
        }
        let GrappleTick {
            button,
            context,
            yank,
            lock_yank,
            retarget,
            tether_swing,
            dt,
        } = tick;
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let held = button.held();
        let fresh = button.pressed;
        let mut out = GrappleOutput {
            gestures: true,
            ..GrappleOutput::default()
        };
        if context.seated {
            self.phase = self.seated(button, context, dt, &mut out);
            return out;
        }
        self.phase = match self.phase {
            Phase::Idle | Phase::TapWaiting { .. } if fresh && context.reeling => {
                // The press is the lock's at once, so the line holds from the press rather than
                // after a tap window. A tap still waiting is dropped, never fired onto the
                // attached line.
                out.lock = Some(LockButton::Pressed);
                Phase::Locking { held_s: 0.0 }
            }
            Phase::Locking { .. } if lock_yank => Phase::Spent,
            Phase::Locking { held_s } if held && !(button.released && !button.down) => {
                out.lock = Some(LockButton::Held);
                Phase::Locking {
                    held_s: held_s + dt,
                }
            }
            Phase::Locking { held_s } => {
                // A quick release resumes the reel; a longer hold lets go of the line. A quick
                // release with the aim on a new target fires the hook again at it, which the game
                // takes from the reel; with the aim on the attached line it fires nothing, since a
                // fire onto the line can release it.
                let tapped = held_s < tap_s();
                out.lock = Some(if tapped {
                    LockButton::Tapped
                } else {
                    LockButton::LetGo
                });
                if tapped && retarget {
                    out.fire = Some(Want::Click);
                }
                Phase::Idle
            }
            Phase::Idle | Phase::TapWaiting { .. } if fresh && !gestures(context) => {
                // A tap still waiting fires first, and the new press reaches the game from the
                // next tick.
                if matches!(self.phase, Phase::TapWaiting { .. }) {
                    out.fire = Some(Want::Click);
                } else {
                    out.gestures = false;
                }
                Phase::Passing
            }
            Phase::Idle if fresh => Phase::Pressed {
                held_s: 0.0,
                second: false,
            },
            Phase::Idle => {
                out.gestures = gestures(context) || context.reeling;
                Phase::Idle
            }
            Phase::TapWaiting { .. } if fresh => Phase::Pressed {
                held_s: 0.0,
                second: true,
            },
            Phase::TapWaiting { waited_s } => {
                let waited_s = waited_s + dt;
                if waited_s >= tuning::GRAPPLE.get().button.double_tap_s {
                    out.fire = Some(Want::Click);
                    Phase::Idle
                } else {
                    Phase::TapWaiting { waited_s }
                }
            }
            Phase::Passing if held && tether_swing => {
                // The game's hold sees the button come up, with no fire written. The hold counts
                // as past a tap, so a release lets go of the line rather than resuming the reel.
                out.lock = Some(LockButton::Stiffen);
                Phase::Locking { held_s: tap_s() }
            }
            Phase::Passing if held && context.reeling => {
                // The press reached the game a tick before the reel took the line (the second
                // press of a tap and hold, landing as the hook attaches): the lock takes it from
                // here, and the game sees it come up, as it would for a tap.
                out.lock = Some(LockButton::Pressed);
                Phase::Locking { held_s: 0.0 }
            }
            Phase::Passing if held => {
                out.gestures = false;
                Phase::Passing
            }
            Phase::Passing => {
                out.gestures = false;
                Phase::Idle
            }
            Phase::Pressed { .. } if yank && context.line => {
                out.fire = Some(Want::Click);
                Phase::Spent
            }
            Phase::Pressed { second, .. } if !held || (button.released && !button.down) => {
                if second {
                    if context.tethers {
                        out.release = true;
                    }
                    Phase::Idle
                } else if context.tethers {
                    Phase::TapWaiting { waited_s: 0.0 }
                } else {
                    // A line with no tethers has nothing a double tap releases: the tap fires.
                    out.fire = Some(Want::Click);
                    Phase::Idle
                }
            }
            Phase::Pressed { held_s, second } => {
                let held_s = held_s + dt;
                if held_s < tap_s() {
                    Phase::Pressed { held_s, second }
                } else if context.aim_target || !context.tethers {
                    out.fire = Some(Want::Hold(1.0));
                    Phase::Firing
                } else {
                    out.tighten = Some(tuning::GRAPPLE.get().button.tighten_start);
                    Phase::Tightening { held_s: 0.0 }
                }
            }
            Phase::Firing if held => {
                out.fire = Some(Want::Hold(1.0));
                Phase::Firing
            }
            Phase::Tightening { held_s } if held => {
                let held_s = held_s + dt;
                out.tighten = Some(tighten_at(held_s));
                Phase::Tightening { held_s }
            }
            Phase::Spent if held => Phase::Spent,
            Phase::Firing | Phase::Tightening { .. } | Phase::Spent => Phase::Idle,
        };
        out
    }

    /// Advance one tick in a vehicle seat: the ordinary gestures, with every fire they ask of the
    /// game turned into the seat grapple's, and a press with nothing attached firing it at once
    /// rather than reaching the game.
    fn seated(
        &mut self,
        button: ButtonControl,
        context: GrappleContext,
        dt: f32,
        out: &mut GrappleOutput,
    ) -> Phase {
        let phase = match self.phase {
            Phase::Idle | Phase::TapWaiting { .. } if button.pressed && !gestures(context) => {
                // A tap still waiting is taken up by the new press's fire.
                out.seat_fire = Some(SeatRequest::Press);
                Phase::Firing
            }
            Phase::Passing => Phase::Spent,
            Phase::Firing if button.held() && !(button.released && !button.down) => Phase::Firing,
            Phase::Firing => Phase::Idle,
            _ => {
                let unseated = GrappleContext {
                    seated: false,
                    ..context
                };
                let mut inner = *self;
                let step = inner.step(GrappleTick {
                    button,
                    context: unseated,
                    yank: false,
                    lock_yank: false,
                    retarget: false,
                    tether_swing: false,
                    dt,
                });
                *out = step;
                inner.phase
            }
        };
        if let Some(want) = out.fire.take() {
            out.seat_fire = match want {
                Want::Click => Some(SeatRequest::Tap),
                Want::Hold(_) if self.phase != Phase::Firing => Some(SeatRequest::Hold),
                _ => out.seat_fire,
            };
        }
        out.gestures = true;
        out.lock = None;
        phase
    }

    /// Whether the button is held into a gesture.
    #[cfg(test)]
    fn holding(&self) -> bool {
        matches!(
            self.phase,
            Phase::Pressed { .. }
                | Phase::Firing
                | Phase::Tightening { .. }
                | Phase::Spent
                | Phase::Passing
                | Phase::Locking { .. }
        )
    }

    /// Apply this tick's gestures to the tables' `desired`, whose grapple press drives
    /// `actions.fire` and whose release clicks `actions.release`: with the gestures read, the
    /// press's own writes are replaced by theirs.
    pub fn apply(
        &mut self,
        tick: GrappleTick,
        actions: GrappleActions,
        desired: &mut Vec<Desired>,
    ) -> GrappleOutput {
        let fire_actions = actions.fire;
        let out = self.step(tick);
        if !out.gestures {
            return out;
        }
        let player = |action| Target {
            map: MapKind::Player,
            action,
        };
        desired.retain(|d| {
            !(d.target.map == MapKind::Player && fire_actions.contains(&d.target.action))
        });
        if let Some(want) = out.fire {
            desired.extend(fire_actions.iter().map(|&action| Desired {
                target: player(action),
                want,
            }));
        }
        if out.release {
            desired.extend(actions.release.iter().map(|&action| Desired {
                target: player(action),
                want: Want::Click,
            }));
        }
        if let Some(value) = out.tighten {
            desired.push(Desired {
                target: player(Action::RETRACT_GRAPPLE),
                want: Want::Analog(value),
            });
        }
        out
    }
}

/// The game actions the grapple's gestures drive in a mode.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct GrappleActions {
    /// What the grapple's press drives.
    pub fire: &'static [Action],
    /// What a double tap clicks to release the tethers.
    pub release: &'static [Action],
}

/// The grapple's semantic actions in `mode`, and the game actions its gestures drive there.
pub const fn grapple_press(mode: Mode) -> Option<(&'static [ActionId], GrappleActions)> {
    // On foot and in the wingsuit the release is the gamepad's B, which the grapple's button
    // took. In a vehicle it is the vehicle's own release, which the vehicle reads for a tether
    // fired from it, with the character's for one fired from a passenger's seat.
    const ON_FOOT: GrappleActions = GrappleActions {
        fire: GRAPPLE,
        release: PAD_B,
    };
    const VEHICLE: GrappleActions = GrappleActions {
        fire: GRAPPLE_VEHICLE,
        release: &[Action::VEHICLE_RELEASE_GRAPPLE, Action::RELEASE_GRAPPLE],
    };
    match mode {
        Mode::OnFoot(_) | Mode::Airborne(AirborneVariant::Falling | AirborneVariant::Parachute) => {
            Some((&ON_FOOT_GRAPPLE, ON_FOOT))
        }
        Mode::Airborne(AirborneVariant::Wingsuit) => Some((&WINGSUIT_GRAPPLE, ON_FOOT)),
        Mode::Vehicle(seat) => Some((
            match seat.class {
                VehicleClass::Helicopter => &HELICOPTER_GRAPPLE,
                VehicleClass::Plane => &PLANE_GRAPPLE,
                VehicleClass::Car
                | VehicleClass::Motorcycle
                | VehicleClass::Sea
                | VehicleClass::Mech
                | VehicleClass::Unknown => &LAND_GRAPPLE,
            },
            VEHICLE,
        )),
        Mode::Ui => None,
    }
}

/// The grapple on foot, falling, and in the wingsuit: the gamepad's LB.
pub const GRAPPLE: &[Action] = &[Action::FIRE_GRAPPLE, Action::L1];
/// The grapple in a vehicle.
pub const GRAPPLE_VEHICLE: &[Action] = &[Action::FIRE_GRAPPLE];
/// The gamepad's B: the gameplay actions the default gamepad keymap puts on it. `PUSH_GRAPPLE` is
/// left off: under the hammer ability it is melee, and on B it would melee on every tether release.
pub const PAD_B: &[Action] = &[
    Action::RELEASE_GRAPPLE,
    Action::CANCEL,
    Action::BYPASS_FALL_PREVENTION,
    Action::BTN_B,
];

const ON_FOOT_GRAPPLE: [ActionId; 2] = [OnFootAction::Grapple.id(), OnFootAction::FireGrapple.id()];
const WINGSUIT_GRAPPLE: [ActionId; 2] = [
    WingsuitAction::Grapple.id(),
    WingsuitAction::FireGrapple.id(),
];
const LAND_GRAPPLE: [ActionId; 1] = [LandVehicleAction::Grapple.id()];
const HELICOPTER_GRAPPLE: [ActionId; 1] = [HelicopterAction::Grapple.id()];
const PLANE_GRAPPLE: [ActionId; 1] = [PlaneAction::Grapple.id()];

/// The retract `held_s` into a tightening hold.
fn tighten_at(held_s: f32) -> f32 {
    let tuning = &tuning::GRAPPLE.get().button;
    let t = (held_s / tuning.tighten_ramp_s.max(1e-3)).clamp(0.0, 1.0);
    tuning.tighten_start + (tuning.tighten_held - tuning.tighten_start) * t
}

/// Whether the button's presses are read as gestures before the game sees them.
const fn gestures(context: GrappleContext) -> bool {
    context.tethers || context.line
}

#[cfg(test)]
mod tests;
