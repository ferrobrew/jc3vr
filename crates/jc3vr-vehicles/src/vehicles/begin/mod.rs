//! The first half of the vehicle handling's input tick: read the mounted gun, fit the wheel and the
//! handlebars, and provide the vehicle handling's grip targets ([`jc3vr_body::controllers::grab`]):
//! the driver's controls, the cockpit's buttons, the parachute's handles, the ripcord, and the
//! mounted gun's handles.

use std::{ptr, sync::atomic::Ordering, time::Instant};

use glam::Vec3;
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    body,
    body::BodyDimensions,
    body_frame,
    fingers::{
        grip,
        grip::{Grip, GripSource},
    },
    grab,
    grab::{
        GrabVolume, GripTarget, Mark, MarkAt, MarkStyle, Shown, Tier,
        cockpit::{Button, ControlKind},
    },
    hands,
    hands::tiers,
    mode::{Mode, VehicleSeat},
};
use jc3vr_core::{game_ptr::GamePtr, game_tick::GameTick};
use jc3vr_input::frame::Hand;
use jc3vr_view::{controllers::cockpit::CockpitTransform, headpose};
use jc3vr_weapons::controllers::loadout::live;
use parking_lot::Mutex;

use crate::vehicles::{
    config::VehicleSettings,
    driving,
    driving::{
        fit::{FitInputs, VehicleLatch},
        physical::{
            ControlEvent, Placement,
            buttons::{ButtonPlacement, PushPhase},
        },
    },
    entry::{VehicleEntry, VehicleEntryIdentity},
    grip_sources, health, impact, mounted,
    mounted::input_tick::{MountedTick, mounted_tick, offered},
    parachute,
    parachute::{handle_tick::handles_act, handles::HandlePlaces},
    state::{
        MOUNTED_TARGET, MOUNTED_WEAPON, MountedHandWeight, STATE, State, log_handle_events,
        mounted_hand_weight, push_events,
    },
    tuning::{MOUNTED, PARACHUTE, PhysicalControlsTuning, VEHICLES},
    types::TickVolumes,
    wingsuit,
    wingsuit::arm_tick::arms_act,
};

/// The first half of the vehicle handling's input tick: read the mounted gun, place the physical
/// controls, and return the vehicle handling's grip targets. Called while the bindings inject,
/// before the tables.
pub fn begin_tick(game: &GameTick<'_>, mode: Mode) -> TickVolumes {
    let Some(active) = hands::active_hands_raw() else {
        crate::vehicles::stand_down();
        driving::physical::visual::clear();
        return TickVolumes::default();
    };
    let config = VehicleSettings::read();
    let seat = match mode {
        Mode::Vehicle(seat) => Some(seat),
        _ => None,
    };
    let physical_config = PhysicalControlsTuning::of(&config.vehicles.physical);
    let xf = CockpitTransform::current(active.head.position, active.world_scale);
    let entry = seat.and_then(|_| VehicleEntry::read(game));
    health::observe(entry.as_ref());
    impact::observe(entry.as_ref());
    // The nitrous button is only on a vehicle with nitrous, where the game's own nitrous meter
    // shows: elsewhere it would be a marker and a press that do nothing.
    let nitrous = entry.as_ref().is_some_and(VehicleEntry::has_nitrous);
    let mut events = Vec::new();
    let mut state = STATE.lock();
    let mut latch = prepare_entry(
        &mut state,
        seat,
        entry.as_ref().map(|e| e.identity),
        &mut events,
    );
    let retired_owner = state.entry_owner.take();
    drop(state);
    drop(retired_owner);
    let view_eyes =
        headpose::anchor().map(|anchor| anchor + jc3vr_view::hooks::camera::head_to_eye_point());
    let fit = driving::fit::fit(
        &FitInputs {
            physical: &physical_config,
            view_enabled: config.vehicles.driving_view.enabled,
            seat,
            xf: &xf,
            eyes: view_eyes,
            hands: active
                .hands
                .map(|hand| hand.map(|hand| xf.point_to_world(hand.grip.position))),
        },
        entry.as_ref(),
        &mut latch,
    );
    STATE.lock().entry_owner = entry.map(VehicleEntry::into_owner);
    let yoke = fit
        .cockpit
        .is_some_and(|fit| fit.asset.stick_kind == ControlKind::Yoke);
    let offered = offered(seat, fit.fork, yoke);
    if offered.is_empty() {
        driving::physical::visual::clear();
    }
    let placement = Placement {
        wheel: fit.wheel,
        bars: fit.bars,
        native_stick: fit.native_stick,
        cockpit: fit.cockpit,
        nitrous,
        ..Placement::new(physical_config, config.dominant)
    };
    let grips = active.hands.map(|h| h.map(|h| h.grip.position));
    let aiming = STATE.lock().mounted_grip.aiming(grips.map(|g| g.is_some()));
    let mounted = mounted_tick(game, &active, aiming);
    // A gunner seat's view is corrected from its gun's handles, as a driver's from the wheel.
    let gunner_view = (seat.is_some_and(|s| !s.driver) && fit.view.is_none())
        .then(|| gunner_view_target(&xf, view_eyes, &mounted))
        .flatten();
    if gunner_view.is_none() {
        *GUNNER_VIEW.lock() = None;
    }
    driving::view::publish(fit.view.or(gunner_view));
    let handles_on = handles_act(mode, &config);
    // The handles hang from the player's shoulders; where the game's rig has its props is kept for
    // the take's log line.
    let rig = parachute::rig::centres(handles_on, &xf);
    let handle_places = handles_on.then(|| {
        let torso = active.torso;
        let shoulders = body::shoulder_positions(active.head.position, torso, &body::player());
        HandlePlaces {
            centres: parachute::handles::centres(
                &PARACHUTE.get().parachute_handles,
                shoulders,
                torso,
            ),
            shoulders,
            torso,
            rig,
        }
    });

    let mut handle_events = Vec::new();
    let mut state = STATE.lock();
    let previous_native = state.placement.and_then(|placement| placement.native_stick);
    driving::physical::refresh_native(
        &mut state.controls,
        previous_native,
        placement.native_stick,
        &mut events,
    );
    let previous_cockpit = state.placement.and_then(|placement| placement.cockpit);
    driving::physical::refresh_cockpit(
        &mut state.controls,
        previous_cockpit,
        placement.cockpit,
        &mut events,
    );
    if !handles_on {
        parachute::handles::release_all(&mut state.handles, &mut handle_events);
    }
    // What a hand holds goes first, so that it keeps it over anything as near.
    let mut targets = Vec::new();
    for hand in Hand::BOTH {
        let i = hand.index();
        let Some(point) = grips[i] else {
            continue;
        };
        if let Some(hold) = state.controls.holds[i] {
            grip::declare(hand, Grip::new(GripSource::of_control(hold.kind)));
            targets.push(
                control_target(
                    GrabVolume::VehicleControl(hold.kind),
                    point,
                    physical_config.grab_radius_m,
                    hand,
                )
                .held(hand),
            );
        }
        if state.mounted_grip.holds[i] {
            targets.push(
                handle_target(
                    GrabVolume::MountedHandle(hand),
                    mounted.handle_points[i].unwrap_or(point),
                    MOUNTED.get().mounted.grab_radius_m,
                    hand,
                )
                .held(hand),
            );
        }
    }
    // A hand holding something of the table's (a weapon, a prop, a grenade, or a charge) takes no
    // new control, button, or handle: it keeps only the one it holds, so the player drives
    // one-handed or docks first.
    let holding = Hand::BOTH.map(|hand| {
        state.controls.holds[hand.index()].is_some()
            || state.mounted_grip.holds[hand.index()]
            || live::held_kind(hand).is_some()
    });
    let controls = driving::physical::candidates(&placement, &state.controls, offered, grips);
    targets.extend(
        controls
            .iter()
            .filter(|c| c.hand.is_none_or(|h| !holding[h.index()]))
            .map(|c| {
                let mark = Mark::ring(
                    MarkAt::Cockpit(c.centre),
                    VEHICLES.get().guides.control_mark_m,
                );
                let mark = match c.volume {
                    GrabVolume::VehicleControl(kind)
                        if matches!(
                            kind,
                            ControlKind::Cyclic
                                | ControlKind::FlightStick
                                | ControlKind::Yoke
                                | ControlKind::Collective
                                | ControlKind::Throttle
                        ) =>
                    {
                        mark.labelled(kind.label()).showing(Shown::InReach)
                    }
                    _ => mark.showing(Shown::Always),
                };
                c.target(mark)
            }),
    );
    targets.extend(
        mounted::grip::candidates(mounted.handle_points)
            .iter()
            .filter(|c| c.hand.is_none_or(|h| !holding[h.index()]))
            .map(|c| handle_target(c.volume, c.centre, c.radius, c.hand.unwrap_or(Hand::Right))),
    );
    let buttons = ButtonPlacement::for_seat(
        offered,
        &physical_config.buttons,
        &placement.wheel,
        placement.nitrous,
    );
    for button in Button::ALL {
        let Some(at) = buttons.button(button) else {
            continue;
        };
        let pressed_by = Hand::BOTH
            .into_iter()
            .find(|&h| state.controls.buttons.phase(button, h) == PushPhase::Pressed);
        // Each button is marked only once a hand is at it: the horn is the wheel's drawn hub, and
        // the nitrous button is named by its label then.
        let label = match button {
            Button::Horn => None,
            Button::Nitrous => Some(NITROUS_LABEL),
        };
        // A button is pressed by a free hand, or by the one already pressing it.
        let pressers: Vec<Hand> = Hand::BOTH
            .into_iter()
            .filter(|&h| pressed_by == Some(h) || !holding[h.index()])
            .collect();
        let only = match pressers.as_slice() {
            [] => continue,
            [hand] => Some(*hand),
            _ => None,
        };
        let mark = Mark::ring(MarkAt::Cockpit(at.centre), at.radius * 2.0)
            .on_surface(at.normal)
            .styled(MarkStyle::Button)
            .showing(Shown::InReach);
        let target = GripTarget::sphere(
            GrabVolume::CockpitButton(button),
            only,
            at.centre,
            at.radius,
            match label {
                Some(label) => mark.labelled(label),
                None => mark,
            },
        );
        targets.push(match pressed_by {
            Some(hand) => GripTarget {
                held_by: Some(hand),
                ..target
            },
            None => target,
        });
    }
    if let Some(places) = handle_places {
        let centres = places.centres;
        let placed = parachute::handles::candidates(
            &PARACHUTE.get().parachute_handles,
            &state.handles,
            centres,
            grips,
        );
        for (hand, c) in Hand::BOTH.into_iter().zip(placed) {
            let target = handle_target(c.volume, c.centre, c.radius, hand);
            let target = GripTarget {
                mark: target.mark.showing(Shown::Always),
                ..target
            };
            if state.handles.holds[hand.index()].is_some() {
                grip::declare(hand, Grip::new(grip_sources::PARACHUTE_HANDLE));
                targets.insert(0, target.held(hand));
            } else if !holding[hand.index()] {
                targets.push(target);
            }
        }
        // A hand that misses a free handle by a little still takes it when nothing else is in
        // reach.
        targets.extend(
            parachute::handles::reach_candidates(&state.handles, centres)
                .filter(|c| c.hand.is_some_and(|hand| !holding[hand.index()]))
                .map(|c| {
                    // The reach is where a press takes the handle, so it shows while a hand is
                    // in it rather than only the handle's own smaller ring.
                    c.target(
                        Mark::ring(MarkAt::Cockpit(c.centre), c.radius).showing(Shown::InReach),
                    )
                    .ranked(Tier::Fallback)
                }),
        );
    }
    targets.extend(parachute::ripcord_tick::targets(mode, &active, &config));
    let grips = grab::tick::hand_grips(&active);
    let volumes = grab::resolve::resolve(&targets, grips).map(|r| r.chosen.map(|c| c.volume));
    state.handles_on = handles_on;
    state.handle_places = handle_places;
    state.placement = Some(placement);
    state.latch = latch;
    state.render = fit.render;
    state.steering_turn = fit.steering_turn;
    state.status.fit = fit.readout;
    state.status.wheel = seat.is_some_and(|s| s.driver).then_some(fit.wheel);
    match mounted.target {
        Some(target) => MOUNTED_TARGET.publish(target),
        None => MOUNTED_TARGET.clear(),
    }
    MOUNTED_WEAPON.store(
        mounted.weapon.map_or(ptr::null_mut(), GamePtr::as_ptr),
        Ordering::Relaxed,
    );
    state.mounted_handles = mounted.handles.or(state.mounted_handles);
    state.mounted_handle_points = mounted.handle_points;
    state.mounted_barrel = mounted.barrel;
    declare_mounted_grips(mounted.handles, state.mounted_grip.shares());
    state.status.active = true;
    state.status.seat = seat;
    state.status.offered = offered;
    state.status.volumes = volumes;
    state.status.mounted = mounted.readout;
    let arms_engaged = state.status.arms.is_some_and(|a| a.arms.is_some());
    if !handles_on {
        state.status.handles = None;
    }
    push_events(&mut state.status, events);
    let controls_now = state.controls;
    drop(state);
    log_handle_events(&handle_events, handle_places.as_ref());
    // A hand pressing a cockpit button presses it with a flat palm.
    for hand in Hand::BOTH {
        let pressing = Button::ALL
            .into_iter()
            .any(|b| controls_now.buttons.phase(b, hand) == PushPhase::Pressed);
        if pressing {
            grip::declare(hand, Grip::new(grip::SURFACE));
        }
    }
    wingsuit::guide::submit(arms_act(mode, &config), arms_engaged);
    TickVolumes { targets }
}

fn prepare_entry(
    state: &mut State,
    seat: Option<VehicleSeat>,
    identity: Option<VehicleEntryIdentity>,
    events: &mut Vec<ControlEvent>,
) -> Option<VehicleLatch> {
    state.observe_entry(seat, identity, events);
    state.latch.take()
}

/// The gunner seat's view correction for the manned gun of `mounted`: its handles' midpoint from
/// the character's eyes `eyes` (the anchor's, before any correction), averaged once the gunner has
/// settled ([`driving::view::Entry`]) and kept for the seat.
fn gunner_view_target(
    xf: &CockpitTransform,
    eyes: Option<Vec3>,
    mounted: &MountedTick,
) -> Option<driving::view::Target> {
    let gun = mounted.weapon?;
    let [Some(left), Some(right)] = mounted.handle_points else {
        return None;
    };
    let midpoint = xf.point_to_world((left + right) * 0.5);
    let from_eyes = eyes
        .map(|eyes| xf.offset_to_cockpit(midpoint - eyes))
        .filter(|offset| offset.is_finite());
    let mut latch = GUNNER_VIEW.lock();
    let (latched_gun, since, entry) =
        latch.get_or_insert_with(|| (gun, Instant::now(), driving::view::Entry::new()));
    if *latched_gun != gun {
        *latch = Some((gun, Instant::now(), driving::view::Entry::new()));
        return None;
    }
    if entry.observe(since.elapsed(), from_eyes) {
        tracing::info!(
            target: "controllers",
            handles_from_eyes = ?entry.mean(),
            "vehicles: the gunner seat's handles measured for the view"
        );
    }
    entry.mean().map(|mean| driving::view::Target {
        entry: gun.address(),
        correction: driving::view::derive_handles(mean),
    })
}

/// The gunner seat's measurement.
static GUNNER_VIEW: Mutex<Option<GunnerView>> = Mutex::new(None);

/// The gun, when the seat began, and the handles' entry.
type GunnerView = (GamePtr<WeaponBase>, Instant, driving::view::Entry);

#[cfg(test)]
mod tests;

/// A vehicle control's grab point for `hand`, at `point` in the cockpit frame.
fn control_target(volume: GrabVolume, point: Vec3, radius: f32, hand: Hand) -> GripTarget {
    GripTarget::sphere(
        volume,
        Some(hand),
        point,
        radius,
        Mark::ring(MarkAt::Cockpit(point), VEHICLES.get().guides.control_mark_m),
    )
}

/// A handle to reach for: a dot, ringed once a hand is within reach.
fn handle_target(volume: GrabVolume, point: Vec3, radius: f32, hand: Hand) -> GripTarget {
    GripTarget::sphere(
        volume,
        Some(hand),
        point,
        radius,
        Mark::ring(MarkAt::Cockpit(point), radius * 2.0).styled(MarkStyle::Handle),
    )
}

/// The nitrous button's label.
const NITROUS_LABEL: &str = "Nitrous";

/// Declare each hand the mounted gun's handles anchor, for its finger pose, at the anchor's share
/// times the hand's hold on its handle, `shares`.
fn declare_mounted_grips(handles: Option<[Option<Vec3>; 2]>, shares: [f32; 2]) {
    let tiers = body_frame::tiers();
    let Some(handles) = handles else {
        return;
    };
    for hand in Hand::BOTH {
        let i = hand.index();
        let inputs = MountedHandWeight {
            manned: tiers.state == Some(tiers::TierState::MountedGun),
            grapple: matches!(
                tiers.state,
                Some(tiers::TierState::GrappleReel | tiers::TierState::GrappleHang)
            ),
            anchor_weight: tiers.anchor_weights[i],
            share: shares[i],
        };
        if let Some(grip) = mounted_finger_grip(handles[i], inputs) {
            grip::declare(hand, grip);
        }
    }
}

fn mounted_finger_grip(handle: Option<Vec3>, inputs: MountedHandWeight) -> Option<Grip> {
    handle?;
    let weight = mounted_hand_weight(inputs);
    (weight > 0.0).then(|| Grip::new(grip_sources::MOUNTED_GUN).share(weight))
}

/// The dimensions the hands are measured against: the character's while the hands are remapped
/// onto them, the player's otherwise.
pub(super) fn body_dimensions(config: &VehicleSettings) -> BodyDimensions {
    if config.remap_hands {
        BodyDimensions::CHARACTER_ESTIMATE
    } else {
        body::player()
    }
}
