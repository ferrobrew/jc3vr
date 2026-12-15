//! The controller states: Rico's root and motion, the aim targets, the grapple's aim and its line,
//! the vehicle, and the drawn wrists in the world, with their scalars, their state lanes, and the
//! log lines for a standing error that starts or a root move the tick does not explain. One lane,
//! `states/move`, is coarse on purpose: the mode alone, with a vehicle's class, in fixed colours
//! ([`MOVE_STATES`]), for the always-visible row across the bottom of the layout.

use glam::Vec3;
use rerun::{
    Arrows3D, Clear, Color, LineStrips3D, Points3D, RecordingStreamResult, Rgba32, Scalars,
    StateChange, StateConfiguration, TextLog, Transform3D, TransformAxes3D,
    components::TextLogLevel,
};
use tracking_format::{
    event::{ControllerState, GrappleState, VehicleState},
    model::Hand,
};

use crate::rerun_export::{
    Context,
    scene::{ARROW_S, rotation},
};

/// Log the stretch's controller states.
pub(crate) fn log(context: &Context<'_>) -> RecordingStreamResult<()> {
    let rec = context.rec;
    log_trail(context)?;
    rec.log_static(
        "world/rico/root",
        &Points3D::new([[0.0, 0.0, 0.0]])
            .with_radii([0.08])
            .with_colors([RICO])
            .with_labels(["Rico"]),
    )?;
    rec.log_static(MOVE_LANE, &move_configuration())?;
    let mut lanes = Lanes::default();
    let mut previous: Option<&ControllerState> = None;
    for &(time_ns, state) in &context.states.all {
        context.set_time(time_ns);
        log_rico(context, state, previous)?;
        log_aim(context, state)?;
        log_grapple(context, state, previous)?;
        log_vehicle(context, state, previous)?;
        log_scalars(context, state)?;
        lanes.log(context, state)?;
        log_changes(context, state, previous)?;
        previous = Some(state);
    }
    Ok(())
}

/// Log `value` on the lane at `path` when it differs from `last`.
pub(crate) fn lane(
    context: &Context<'_>,
    path: &str,
    last: &mut Option<String>,
    value: String,
) -> RecordingStreamResult<()> {
    if last.as_deref() == Some(value.as_str()) {
        return Ok(());
    }
    context
        .rec
        .log(path, &StateChange::single(value.as_str()))?;
    *last = Some(value);
    Ok(())
}

/// The coarse movement lane's entity path.
pub(crate) const MOVE_LANE: &str = "states/move";

/// The coarse movement lane's known values, each with its label and its colour (RGBA): the
/// controller modes, a vehicle by its class, and a vehicle whose class the recording lacks.
pub(crate) const MOVE_STATES: [(&str, &str, u32); 14] = [
    ("on_foot", "on foot", 0x4C_AF_50_FF),
    ("swimming", "swimming", 0x29_B6_F6_FF),
    ("falling", "falling", 0xEF_53_50_FF),
    ("wingsuit", "wingsuit", 0xAB_47_BC_FF),
    ("parachute", "parachute", 0xFF_A7_26_FF),
    ("vehicle", "vehicle", 0x78_90_9C_FF),
    ("vehicle_car", "car", 0x8D_6E_63_FF),
    ("vehicle_motorcycle", "motorcycle", 0xD4_A0_17_FF),
    ("vehicle_sea", "boat", 0x00_83_8F_FF),
    ("vehicle_helicopter", "helicopter", 0x5C_6B_C0_FF),
    ("vehicle_plane", "plane", 0x9C_CC_65_FF),
    ("vehicle_mech", "mech", 0xEC_40_7A_FF),
    ("vehicle_unknown", "vehicle (unknown)", 0x60_7D_8B_FF),
    ("ui", "menu", 0xBD_BD_BD_FF),
];

/// The coarse movement lane's value for a controller `mode` and, in a vehicle, the vehicle lane's
/// `class`: the mode alone, or `vehicle_` and the class in lower case. A mode the lane does not
/// know passes through, and draws in a colour of the viewer's choosing.
pub(crate) fn move_state(mode: &str, class: Option<&str>) -> String {
    match (mode, class) {
        ("vehicle", Some(class)) => format!("vehicle_{}", class.to_lowercase()),
        (mode, _) => mode.to_owned(),
    }
}

/// The coarse movement lane's static configuration: every known value's label and colour.
fn move_configuration() -> StateConfiguration {
    StateConfiguration::new()
        .with_values(MOVE_STATES.map(|(value, _, _)| value))
        .with_labels(MOVE_STATES.map(|(_, label, _)| label))
        .with_colors(MOVE_STATES.map(|(_, _, colour)| colour))
}

const RICO: Color = Color(Rgba32::from_rgb(255, 140, 0));
const VELOCITY: Color = Color(Rgba32::from_rgb(255, 200, 80));
const WANTED: Color = Color(Rgba32::from_rgb(200, 120, 255));
const AIM: Color = Color(Rgba32::from_rgb(230, 210, 60));
const GRAPPLE_TETHER: Color = Color(Rgba32::from_rgb(80, 220, 80));
const GRAPPLE_VALID: Color = Color(Rgba32::from_rgb(230, 210, 60));
const GRAPPLE_INVALID: Color = Color(Rgba32::from_rgb(220, 60, 60));
const WRIST: Color = Color(Rgba32::from_rgb(250, 250, 250));
const SLING: Color = Color(Rgba32::from_rgb(80, 220, 255));
const VEHICLE_AIM: Color = Color(Rgba32::from_rgb(230, 210, 60));

/// A root move the tick's wanted velocity does not explain beyond this is logged, metres.
const JUMP_LOG_M: f32 = 0.25;

/// The root's path through the stretch, as one line logged at the stretch's start.
fn log_trail(context: &Context<'_>) -> RecordingStreamResult<()> {
    let mut points: Vec<[f32; 3]> = Vec::new();
    for (_, state) in &context.states.all {
        let Some(root) = &state.root else { continue };
        let point = context.world(root.position);
        if points.last() != Some(&point) {
            points.push(point);
        }
    }
    if points.len() < 2 {
        return Ok(());
    }
    context.set_time(context.frames[0].time_ns);
    context.rec.log(
        "world/rico_trail",
        &LineStrips3D::new([points])
            .with_colors([Color::from_unmultiplied_rgba(255, 140, 0, 120)])
            .with_radii([0.015]),
    )?;
    context.rec.reset_time();
    Ok(())
}

fn log_rico(
    context: &Context<'_>,
    state: &ControllerState,
    previous: Option<&ControllerState>,
) -> RecordingStreamResult<()> {
    let rec = context.rec;
    match &state.root {
        Some(root) => {
            if previous.and_then(|p| p.root.as_ref()).map(|r| r.tick) != Some(root.tick) {
                rec.log(
                    "world/rico",
                    &Transform3D::from_translation(context.world(root.position)),
                )?;
                rec.log(
                    "world/rico/wanted",
                    &Arrows3D::from_vectors([(root.wanted_mps * ARROW_S).to_array()])
                        .with_colors([WANTED]),
                )?;
            }
        }
        None => rec.log("world/rico/wanted", &Clear::flat())?,
    }
    match &state.character {
        Some(character) => rec.log(
            "world/rico/velocity",
            &Arrows3D::from_vectors([(character.velocity_mps * ARROW_S).to_array()])
                .with_colors([VELOCITY]),
        ),
        None => rec.log("world/rico/velocity", &Clear::flat()),
    }
}

fn log_aim(context: &Context<'_>, state: &ControllerState) -> RecordingStreamResult<()> {
    let rec = context.rec;
    for hand in Hand::BOTH {
        let name = hand.label();
        match &state.aim.hands[hand.index()] {
            Some(aim) => rec.log(
                format!("world/aim/{name}"),
                &Points3D::new([context.world(aim.target)])
                    .with_radii([0.03])
                    .with_colors([AIM])
                    .with_labels([format!("{name} {}", aim.source)]),
            )?,
            None => rec.log(format!("world/aim/{name}"), &Clear::flat())?,
        }
        match state.late.hands[hand.index()].latest_wrist {
            Some(wrist) => rec.log(
                format!("world/wrists/{name}"),
                &Points3D::new([context.world(wrist)])
                    .with_radii([0.02])
                    .with_colors([WRIST]),
            )?,
            None => rec.log(format!("world/wrists/{name}"), &Clear::flat())?,
        }
    }
    match &state.aim.grapple {
        Some(grapple) if grapple.hit => {
            let color = match (grapple.valid, grapple.tetherable) {
                (true, true) => GRAPPLE_TETHER,
                (true, false) => GRAPPLE_VALID,
                (false, _) => GRAPPLE_INVALID,
            };
            rec.log(
                "world/grapple",
                &Points3D::new([context.world(grapple.point)])
                    .with_radii([0.05])
                    .with_colors([color])
                    .with_labels(["grapple aim"]),
            )
        }
        _ => rec.log("world/grapple", &Clear::flat()),
    }
}

/// The grapple's line from the device's end to the hook's end, green while the hook's end is fixed
/// and yellow while it is not, and the snatch's held line from its anchor to the target's centre.
fn log_grapple(
    context: &Context<'_>,
    state: &ControllerState,
    previous: Option<&ControllerState>,
) -> RecordingStreamResult<()> {
    let rec = context.rec;
    let Some(grapple) = &state.grapple else {
        if previous.is_some_and(|p| p.grapple.is_some()) {
            rec.log("world/grapple_line", &Clear::recursive())?;
            rec.log("world/grapple_sling", &Clear::recursive())?;
        }
        return Ok(());
    };
    let ends = [
        context.world(grapple.device.position),
        context.world(grapple.hook.position),
    ];
    let color = if grapple.hook.attached {
        GRAPPLE_TETHER
    } else {
        GRAPPLE_VALID
    };
    rec.log(
        "world/grapple_line",
        &LineStrips3D::new([ends])
            .with_colors([color])
            .with_radii([0.01])
            .with_labels([grapple_label(grapple)]),
    )?;
    match &grapple.sling {
        Some(sling) => {
            let points = [context.world(sling.anchor), context.world(sling.centre)];
            rec.log(
                "world/grapple_sling",
                &Points3D::new(points)
                    .with_radii([0.04, 0.05])
                    .with_colors([SLING])
                    .with_labels(["sling anchor", "target centre"]),
            )?;
            rec.log(
                "world/grapple_sling/line",
                &LineStrips3D::new([points])
                    .with_colors([SLING])
                    .with_radii([0.008]),
            )
        }
        None => rec.log("world/grapple_sling", &Clear::recursive()),
    }
}

fn grapple_label(grapple: &GrappleState) -> String {
    format!(
        "hook {} ({}), wire {}",
        grapple.hook_state, grapple.hook.state, grapple.wire_state
    )
}

/// The vehicle's rendered transform with axes, and a manned mounted gun's aim point.
fn log_vehicle(
    context: &Context<'_>,
    state: &ControllerState,
    previous: Option<&ControllerState>,
) -> RecordingStreamResult<()> {
    let rec = context.rec;
    let Some(vehicle) = &state.vehicle else {
        if previous.is_some_and(|p| p.vehicle.is_some()) {
            rec.log("world/vehicle", &Clear::recursive())?;
            rec.log("world/vehicle_aim", &Clear::flat())?;
        }
        return Ok(());
    };
    match vehicle.rendered.or(vehicle.transform) {
        Some(pose) => {
            rec.log(
                "world/vehicle",
                &Transform3D::from_translation_rotation(
                    context.world(pose.position),
                    rotation(pose.orientation),
                ),
            )?;
            rec.log("world/vehicle", &TransformAxes3D::new(1.0))?;
        }
        None => rec.log("world/vehicle", &Clear::recursive())?,
    }
    match vehicle.mounted_aim {
        Some(aim) if vehicle.mounted => rec.log(
            "world/vehicle_aim",
            &Points3D::new([context.world(aim)])
                .with_radii([0.05])
                .with_colors([VEHICLE_AIM])
                .with_labels(["mounted aim"]),
        ),
        _ => rec.log("world/vehicle_aim", &Clear::flat()),
    }
}

/// The vehicle's lane: its class, the player's seat, a manned gun, and what each hand holds.
fn vehicle_lane(vehicle: &VehicleState) -> String {
    let mut lane = format!(
        "{} ({})",
        vehicle.class,
        if vehicle.driver {
            "driving"
        } else {
            "passenger"
        }
    );
    if vehicle.mounted {
        lane.push_str(", mounted gun");
    }
    for hand in Hand::BOTH {
        if let Some(hold) = &vehicle.holds[hand.index()] {
            lane.push_str(&format!(", {} on {hold}", hand.label()));
        }
    }
    lane
}

fn log_scalars(context: &Context<'_>, state: &ControllerState) -> RecordingStreamResult<()> {
    let rec = context.rec;
    let mut scalars: Vec<(String, f64)> = Vec::new();
    let mut push = |name: &str, value: f32| scalars.push((name.to_owned(), f64::from(value)));
    if let Some(age) = state.publication_age_us {
        push("frame/publication_age_ms", age as f32 / 1000.0);
    }
    if let Some(character) = &state.character {
        let v = character.velocity_mps;
        push("rico/speed_mps", v.length());
        push("rico/horizontal_mps", Vec3::new(v.x, 0.0, v.z).length());
        push("rico/vertical_mps", v.y);
        if let Some(height) = character.height {
            push("height/rico_over_ground", height.ground_m);
            push("height/rico_over_nearest", height.nearest_m);
        }
    }
    if let Some(view) = &state.view {
        push("view/loading_view", f32::from(u8::from(view.loading_view)));
        if let Some(follow) = &view.follow {
            push("view/follow_offset_deg", follow.offset_rad.to_degrees());
            push("view/follow_thrown", f32::from(u8::from(follow.thrown)));
            push("view/follow_tipped", f32::from(u8::from(follow.tipped)));
        }
    }
    if let Some(firm) = &state.firm_ragdoll {
        push("firm_ragdoll/weight", firm.weight);
        push("firm_ragdoll/hips_offset_m", firm.hips_offset_m);
        push("firm_ragdoll/tripped", f32::from(u8::from(firm.tripped)));
    }
    if let Some(vehicle) = &state.vehicle {
        push(
            "vehicle/incapacitated",
            f32::from(u8::from(vehicle.incapacitated)),
        );
        if let Some(velocity) = vehicle.linear_velocity_mps {
            push("vehicle/speed_mps", velocity.length());
        }
    }
    if let Some(root) = &state.root {
        push("rico/wanted_mps", root.wanted_mps.length());
        push("rico/unexplained_m", root.unexplained_m);
    }
    let roomscale = &state.roomscale;
    push("roomscale/gap_m", roomscale.gap_m);
    push("roomscale/residual_m", roomscale.residual_m);
    push("roomscale/pushback_m", roomscale.pushback_m);
    push("roomscale/eye_drop_m", roomscale.eye_drop_m);
    push("roomscale/fade", roomscale.fade_level);
    for hand in Hand::BOTH {
        let name = hand.label();
        let ik = &state.ik[hand.index()];
        push(&format!("ik/weight/{name}"), ik.weight);
        push(&format!("ik/reach_m/{name}"), ik.reach_distance_m);
        if let Some(displacement) = state.late.hands[hand.index()].physical_displacement_m {
            push(&format!("late/displacement_m/{name}"), displacement);
        }
    }
    if let Some(frame) = &state.frame {
        if let Some(interval) = frame.interval_ms {
            push("frame/interval_ms", interval);
        }
        push("frame/ticks", frame.ticks as f32);
        for hand in Hand::BOTH {
            if let Some(amplitude) = frame.haptics[hand.index()] {
                push(&format!("hands/haptic/{}", hand.label()), amplitude);
            }
        }
    }
    if let Some(grapple) = &state.grapple {
        push(
            "grapple/wire_m",
            grapple.device.position.distance(grapple.hook.position),
        );
        push("grapple/max_length_m", grapple.max_length_m);
        if let Some(sling) = &grapple.sling {
            push("grapple/sling_length_m", sling.length_m);
            push("grapple/tension_n", sling.tension_n);
            push("grapple/max_tension_n", sling.max_tension_n);
        }
        if let Some(lock) = &grapple.lock {
            push("grapple/lock_length_m", lock.length_m);
            push("grapple/lock_stretch_m", lock.stretch_m);
            push("grapple/lock_tension_n", lock.tension_n);
            push("grapple/lock_max_tension_n", lock.max_tension_n);
        }
    }
    if let Some(vehicle) = &state.vehicle {
        if let Some(step) = vehicle.step_m {
            push("vehicle/step_m", step.length());
        }
        if let Some(steering) = vehicle.steering {
            push("vehicle/steering/accelerate", steering.x);
            push("vehicle/steering/brake", steering.y);
            push("vehicle/steering/turn", steering.z);
        }
    }
    for (name, value) in scalars {
        if value.is_finite() {
            rec.log(format!("plots/{name}"), &Scalars::single(value))?;
        }
    }
    Ok(())
}

/// The state lanes the controller states feed, each logged when it changes.
#[derive(Debug, Default)]
struct Lanes {
    motion: Option<String>,
    mode: Option<String>,
    posture: Option<String>,
    support: Option<String>,
    owner: Option<String>,
    grapple: Option<String>,
    vehicle: Option<String>,
    proxy_support: Option<String>,
    follow: Option<String>,
    firm_ragdoll: Option<String>,
}

impl Lanes {
    fn log(&mut self, context: &Context<'_>, state: &ControllerState) -> RecordingStreamResult<()> {
        let mode = match (&state.traversal, &state.held) {
            (Some(traversal), Some(held)) => format!("{} ({traversal}, {held})", state.mode),
            (Some(refinement), None) | (None, Some(refinement)) => {
                format!("{} ({refinement})", state.mode)
            }
            (None, None) => state.mode.to_string(),
        };
        lane(context, "states/mode", &mut self.mode, mode)?;
        let class = state.vehicle.as_ref().map(|v| v.class.as_ref());
        lane(
            context,
            MOVE_LANE,
            &mut self.motion,
            move_state(state.mode.as_ref(), class),
        )?;
        lane(
            context,
            "states/posture",
            &mut self.posture,
            state.roomscale.posture.to_string(),
        )?;
        lane(
            context,
            "states/root_support",
            &mut self.support,
            state
                .root
                .as_ref()
                .map_or("no root tick".to_owned(), |root| root.support.to_string()),
        )?;
        lane(
            context,
            "states/root_owner",
            &mut self.owner,
            state
                .roomscale
                .root_owner
                .as_deref()
                .unwrap_or("none")
                .to_owned(),
        )?;
        // The lanes for the version 8 groups start with the group, so a version 7 recording has
        // none.
        if state.grapple.is_some() || self.grapple.is_some() {
            let value = state
                .grapple
                .as_ref()
                .map_or("no wire".to_owned(), grapple_label);
            lane(context, "states/grapple", &mut self.grapple, value)?;
        }
        if state.vehicle.is_some() || self.vehicle.is_some() {
            let value = state
                .vehicle
                .as_ref()
                .map_or("on foot".to_owned(), vehicle_lane);
            lane(context, "states/vehicle", &mut self.vehicle, value)?;
        }
        // The lanes for the version 9 fields start with the field, so a version 8 recording has
        // none.
        if state.proxy_support.is_some() || self.proxy_support.is_some() {
            let value = state
                .proxy_support
                .as_deref()
                .unwrap_or("no proxy")
                .to_owned();
            lane(
                context,
                "states/proxy_support",
                &mut self.proxy_support,
                value,
            )?;
        }
        let follow = state.view.as_ref().and_then(|view| view.follow.as_ref());
        if follow.is_some() || self.follow.is_some() {
            let value = follow.map_or("none".to_owned(), |follow| {
                format!(
                    "{} offset {:+.1} deg{}{}",
                    follow.mode,
                    follow.offset_rad.to_degrees(),
                    if follow.thrown { ", thrown" } else { "" },
                    if follow.tipped { ", tipped" } else { "" },
                )
            });
            lane(context, "states/view_follow", &mut self.follow, value)?;
        }
        if state.firm_ragdoll.is_some() || self.firm_ragdoll.is_some() {
            let value = state
                .firm_ragdoll
                .as_ref()
                .map_or("out".to_owned(), |firm| {
                    format!(
                        "{} weight {:.2}{}{}",
                        if firm.active { "in" } else { "out" },
                        firm.weight,
                        firm.spell
                            .as_ref()
                            .map_or(String::new(), |spell| format!(" for the {spell}")),
                        if firm.tripped { ", tripped" } else { "" },
                    )
                });
            lane(
                context,
                "states/firm_ragdoll",
                &mut self.firm_ragdoll,
                value,
            )?;
        }
        Ok(())
    }
}

/// The log lines a controller state's changes call for: a standing error that starts or ends, and
/// a root move the tick's wanted velocity does not explain.
fn log_changes(
    context: &Context<'_>,
    state: &ControllerState,
    previous: Option<&ControllerState>,
) -> RecordingStreamResult<()> {
    let rec = context.rec;
    let errors = [
        (
            "input",
            &state.input_error,
            previous.and_then(|p| p.input_error.as_ref()),
        ),
        (
            "raycast",
            &state.aim.raycast_error,
            previous.and_then(|p| p.aim.raycast_error.as_ref()),
        ),
    ];
    for (what, now, before) in errors {
        if now.as_ref() == before {
            continue;
        }
        match now {
            Some(error) => rec.log(
                "events/errors",
                &TextLog::new(format!("{what} error: {error}")).with_level(TextLogLevel::ERROR),
            )?,
            None => rec.log(
                "events/errors",
                &TextLog::new(format!("{what} error cleared")).with_level(TextLogLevel::INFO),
            )?,
        }
    }
    if let Some(root) = &state.root {
        let jumped = previous
            .and_then(|p| p.root.as_ref())
            .is_some_and(|p| root.jumps > p.jumps);
        if jumped && root.unexplained_m > JUMP_LOG_M {
            rec.log(
                "events/root",
                &TextLog::new(format!(
                    "the root moved {:.2} m that the wanted velocity does not explain ({}, proxy \
                     state {})",
                    root.unexplained_m, root.support, root.proxy_state
                ))
                .with_level(TextLogLevel::WARN),
            )?;
        }
    }
    Ok(())
}
