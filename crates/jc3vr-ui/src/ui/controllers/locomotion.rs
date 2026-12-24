//! The stick locomotion: its status rows, the stick and the movement task's velocities, the on-foot
//! view anchor's height smoothing, neutral head, pitch ride, and swing with the canopy, the blackout
//! of an eye inside Rico's body, the stick gait and the backward cap, and the arm strokes in water.

use egui::Ui;
use jc3vr_body::{
    controllers::{
        body::ik_body::{self, StickGaitConfig},
        locomotion::{
            LocomotionFrame,
            anchor::{AnchorStatus, HeldSource, remeasure},
            config::{NearFieldConfig, RideConfig, SkipsConfig},
            eye_in_body,
            ride::RideGroup,
            strokes::StrokeStatus,
        },
    },
    hooks::input::backward_cap,
};
use jc3vr_core::published::Stamp;

use crate::{
    status::controllers::{ACT_FILTER, ACT_WATCHDOG, NEUTRAL_HEAD, STEADY_VIEW, STICK_VELOCITY},
    ui::{controllers::vec3, status_row::headlines},
};

/// The switches of the authored motions Rico skips.
pub(super) fn skips_settings(ui: &mut Ui, skips: &mut SkipsConfig) {
    ui.checkbox(
        &mut skips.fast_fall_landing,
        "Skip the fast-fall landing's kneel",
    )
    .on_hover_text(
        "Stand at once after a fast fall's landing instead of kneeling. The fall's damage is \
             still dealt.",
    );
    ui.checkbox(&mut skips.getup, "Recover from a ragdoll at once")
        .on_hover_text(
            "Stand at once, facing where the body is steered, when the ragdoll has settled, \
             instead of blending back and playing the get-up clip.",
        );
    ui.checkbox(
        &mut skips.wingsuit_opening_dive,
        "Keep the wingsuit's opening from diving",
    )
    .on_hover_text(
        "Turn the opening's flight toward where you look, but no steeper than the fall, rather \
             than diving at the ground you look down at.",
    );
    ui.checkbox(&mut skips.frontend_pose, "Stand behind the main menu")
        .on_hover_text(
            "Stand Rico in the idle behind the main menu, with his body following yours, rather \
             than in the menu scene's lean. Takes effect the next time the menu's scene is set \
             up.",
        );
}

/// The switches of the held view's ride of Rico's body.
pub(super) fn ride_settings(ui: &mut Ui, ride: &mut RideConfig) {
    ui.checkbox(
        &mut ride.enabled,
        "Ride Rico's pitch where the game moves him",
    )
    .on_hover_text(
        "Turn the view with Rico's pitch, eased, where the game pitches his body under it (a \
             ragdoll, a death, a grapple reel's fall, and the wingsuit's and the canopy's \
             openings), and follow his head tightly while he is thrown about.",
    );
    ui.checkbox(&mut ride.canopy_swing, "Swing the view with the canopy")
        .on_hover_text(
            "Under the canopy, keep the eyes at Rico's head as the game swings his body about his \
             feet, rather than straight above his feet.",
        );
    ui.checkbox(&mut ride.canopy_tilt, "Tilt the view with the canopy")
        .on_hover_text(
            "Under the canopy, bank and pitch the view with Rico's body as the game swings it, \
             with your own head turning on top, rather than holding the view level.",
        );
}

/// The stick gait's switches.
pub(super) fn stick_gait_settings(ui: &mut Ui, gait: &mut StickGaitConfig) {
    ui.checkbox(&mut gait.enabled, "Step the legs with the stick")
        .on_hover_text(
            "Turn Rico's legs toward where the stick moves him and step them sideways and \
             backward, rather than playing the forward walk or run under a body sliding another \
             way.",
        );
    ui.checkbox(&mut gait.backward_cap, "Hold the backward speed to a jog")
        .on_hover_text(
            "Ease the stick's speed down to a jog as it is pushed backward, so that the stepped \
             legs keep up. Needs the stepped legs.",
        );
}

/// The switch of the footsteps heard for the feet the mod places.
pub(super) fn footfall_settings(ui: &mut Ui, footfalls: &mut bool) {
    ui.checkbox(footfalls, "Hear Rico's feet where they land")
        .on_hover_text(
            "Play a footstep, with its dust, as a foot the mod steps comes down, on the spot, \
             sideways, and backward, rather than when the hidden walk's would.",
        );
}

/// The stick gait's and the backward cap's state.
pub(super) fn stick_gait_readout(ui: &mut Ui) {
    let footfalls = ik_body::footfall_status();
    ui.label(format!(
        "Placed feet landed {} left, {} right · footsteps heard {} left, {} right · the \
         animation's muted {}",
        footfalls.landed[0],
        footfalls.landed[1],
        footfalls.heard[0],
        footfalls.heard[1],
        footfalls.muted,
    ));
    let gait = ik_body::gait_status();
    let now = Stamp::now();
    let running = gait.fresh(now);
    ui.label(format!(
        "Stick gait {} on {} · weight {:.2} · {} band · held by the {} · {:.2} m/s, travel {:+.0}°",
        if running {
            gait.mode.label()
        } else {
            "not running"
        },
        gait.stands_on.label(),
        gait.weight,
        gait.band.map_or("no", |band| band.label()),
        gait.holder.map_or("game", |holder| holder.label()),
        gait.speed_mps,
        gait.travel_deg,
    ));
    ui.label(format!(
        "Legs turned {:+.0}° · chest {:+.0}° · neck {:+.0}° · steps {} (leash {}) · the \
         stepper took the feet {} times · landings on probed ground {}/{}",
        gait.legs_turn_deg,
        gait.chest_deg,
        gait.neck_deg,
        gait.steps,
        gait.leash_steps,
        gait.engagements,
        u8::from(gait.probed[0]),
        u8::from(gait.probed[1]),
    ));
    let gap = |gap: Option<f32>| gap.map_or("-".to_owned(), |m| format!("{:.0}", m * 100.0));
    ui.label(format!(
        "Pelvis down {:.0} cm for the steps · planted feet off their targets by {} and {} cm",
        gait.drop_m * 100.0,
        gap(gait.ankle_gap_m[0]),
        gap(gait.ankle_gap_m[1]),
    ));
    let cap = backward_cap::status();
    ui.label(format!(
        "Backward cap: stick {:+.0}° · share {:.2} · the game's {:.2} m/s held to {:.2} m/s{} · \
         spells {}",
        cap.travel_deg,
        cap.share,
        cap.game_mps,
        cap.capped_mps,
        if cap.on_roof { " on a roof" } else { "" },
        cap.spells,
    ));
}

/// The switch of the blackout of an eye inside Rico's body.
pub(super) fn near_field_settings(ui: &mut Ui, near_field: &mut NearFieldConfig) {
    ui.checkbox(
        &mut near_field.blackout,
        "Black out the view inside Rico's body",
    )
    .on_hover_text(
        "Fade the view to black while the camera's eye stays deep inside Rico's torso, as when \
             the head goes into a wall.",
    );
}

pub(super) fn locomotion_readout(ui: &mut Ui, stick: &LocomotionFrame, anchor: &AnchorStatus) {
    headlines(
        ui,
        &[
            &STICK_VELOCITY,
            &ACT_FILTER,
            &ACT_WATCHDOG,
            &STEADY_VIEW,
            &NEUTRAL_HEAD,
        ],
    );
    let now = Stamp::now();
    if !stick.fresh(now) {
        ui.label("Inactive: the on-foot movement task has not run recently.");
    }
    ui.label(format!(
        "Stick ({:+.2}, {:+.2}) · game target speed {} · root speed {:.2} m/s",
        stick.stick.x,
        stick.stick.y,
        stick
            .game_speed
            .map_or_else(|| "none".to_owned(), |s| format!("{s:.2} m/s")),
        stick.root_speed,
    ));
    ui.label(format!(
        "Task velocity {:.2} m/s · target {:.2} m/s",
        stick.task_velocity.length(),
        stick.target.length(),
    ));
    ui.separator();
    ui.label(format!(
        "View anchor height smoothing {:+.3} m",
        anchor.height_offset
    ));
    ui.label(format!(
        "View anchor held {} · escape {} at {:.2} m",
        match anchor.held {
            Some(HeldSource::Root) => "over the root",
            Some(HeldSource::Head) => "following the animated head",
            None => "not held",
        },
        if anchor.escaped { "on" } else { "off" },
        anchor.escape_distance_m,
    ));
    ui.label(format!(
        "Pitch ride {} · share {:.2} · view {:+.0}° · body {} at {}{}",
        anchor.ride.map_or("off", RideGroup::label),
        anchor.ride_share,
        anchor.ride_deg,
        anchor
            .body_pitch_deg
            .map_or_else(|| "unmeasured".to_owned(), |p| format!("{p:+.0}°")),
        anchor
            .body_speed_mps
            .map_or_else(|| "no speed".to_owned(), |v| format!("{v:.1} m/s")),
        if anchor.at_rest { ", at rest" } else { "" },
    ));
    ui.label(format!(
        "Canopy swing {:.2} · root tilt {:.0}°",
        anchor.swing, anchor.root_tilt_deg,
    ));
    ui.label(format!(
        "Canopy tilt {:.2} · view bank {:+.0}° · pitch {:+.0}°",
        anchor.tilt, anchor.view_bank_deg, anchor.view_pitch_deg,
    ));
    let eye = eye_in_body::status();
    ui.label(format!(
        "Eye in the body: {} · {} · blackouts {}",
        match (eye.depth_m, eye.joint, eye.region) {
            (Some(depth), Some(joint), Some(region)) => {
                format!("{:+.1} cm at the {region} ({joint})", depth * 100.0)
            }
            _ => "unmeasured".to_owned(),
        },
        if eye.dark { "blacked out" } else { "clear" },
        eye.blackouts,
    ));
    if let Some(neutral) = anchor.neutral {
        ui.label(format!(
            "Neutral head {} · neck {} · eyes {}",
            vec3(neutral.head),
            vec3(neutral.neck),
            vec3(neutral.eyes),
        ));
    }
    if ui.button("Measure the neutral head again").clicked() {
        remeasure();
    }
}

pub(super) fn strokes_readout(ui: &mut Ui, strokes: &StrokeStatus) {
    if !strokes.fresh(Stamp::now()) {
        ui.label(format!(
            "Arm strokes: not swimming · strokes caught left {} · right {}",
            strokes.strokes[0], strokes.strokes[1],
        ));
        return;
    }
    let s = &strokes.step;
    let hand = |i: usize| {
        format!(
            "{} push ({:+.2}, {:+.2})",
            if s.in_water[i] { "in water" } else { "dry" },
            s.push[i].x,
            s.push[i].y,
        )
    };
    ui.label(format!(
        "Arm strokes: left {} · right {} · caught left {} · right {}",
        hand(0),
        hand(1),
        strokes.strokes[0],
        strokes.strokes[1],
    ));
    ui.label(format!(
        "Stroke speed {:.2} m/s · swim core {:.2} m/s, written {:.2} m/s · turning push {:+.3} m²/s · turn {:+.0}°/tick",
        s.speed,
        strokes.core_mps,
        strokes.written_mps,
        s.torque,
        s.turn_right.to_degrees(),
    ));
}
