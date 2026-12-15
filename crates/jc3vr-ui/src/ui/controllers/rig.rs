//! The body rig: the grounded rig's step phase and demand, the bend, the lean's reach, the yaw,
//! and the standing height; who owns the root, the step drive, the push-back at walls, the cockpit
//! shift, and the ledger's attribution; and the recenter button, the firm ragdoll's readout, the
//! step switch, the IK body's firm ragdoll target switch, and the lean, step, yaw, and IK body
//! tuning.

use egui::Ui;
use jc3vr_body::controllers::body::{
    config::BodyRemapConfig,
    firm_ragdoll,
    ik_body::IkBodyConfig,
    rig::{collision::probe::stale_after, grounded, root::RootStatus},
};
use jc3vr_core::published::Stamp;

use crate::ui::controllers::{vec3, yes_no};

pub(super) fn rig_readout(ui: &mut Ui, status: &RootStatus) {
    let f = &status.frame;
    let s = &status.sim;
    let now = Stamp::now();
    if !f.fresh(now) {
        ui.label("Inactive: no VR frame is rendering.");
    }
    ui.label(format!(
        "Owner: {} · on-foot tick {}",
        s.owner.map_or("none yet", |o| o.label()),
        yes_no(stale_after().holds(s.at, now)),
    ));
    let grounded = grounded::status();
    match f.rig {
        Some(rig) => {
            let o = rig.output;
            let solve = o.solve;
            ui.label(format!(
                "Step: {} · {} committed · demand {:.3} m · neck out {:.3} m of a {:.3} m lean",
                o.phase.label(),
                o.steps,
                f.residual_m(),
                f.gap_m(),
                solve.lean_reach_m,
            ));
            ui.label(format!(
                "Bend {:.1}° (pitch {:+.1}°, roll {:+.1}°) · crouch {:.3} m · hands reaching {}",
                solve.bend.angle().to_degrees(),
                solve.bend.pitch.to_degrees(),
                solve.bend.roll.to_degrees(),
                solve.crouch_m,
                yes_no(solve.hands_reaching),
            ));
            ui.label(format!(
                "Legs {:+.1}° · chest {:+.1}° · head {:+.1}° · turning {}",
                o.body_yaw.to_degrees(),
                o.chest_yaw.to_degrees(),
                o.yaw_target.to_degrees(),
                o.turn_cause.map_or("no", |cause| cause.label()),
            ));
            ui.label(format!(
                "Neck {:.3} m over the floor · standing {:.3} m ({} samples) · spine {:.3} m",
                solve.neck.y, o.standing_neck_m, grounded.height_samples, solve.spine_m,
            ));
        }
        None => {
            ui.label("Not grounded: the rig waits for Rico to be on foot under the player.");
        }
    }
    ui.label(format!(
        "Drive ({:+.2}, {:+.2}) m/s · task ({:+.2}, {:+.2}) m/s · gap left ({:+.3}, {:+.3}) m",
        s.step_velocity.x,
        s.step_velocity.y,
        s.task_velocity.x,
        s.task_velocity.y,
        s.effective_gap.x,
        s.effective_gap.y,
    ));
    ui.label(format!("Cockpit shift {}", vec3(f.shift)));
    let p = &f.pushback;
    ui.label(format!(
        "Push-back: threshold {} · obstructed {} · pushed {:.3} m · slid {:.3} m this episode · {} episodes · fade {:.2}",
        p.threshold
            .map_or_else(|| "none".to_owned(), |t| format!("{t:.2} m")),
        yes_no(p.obstructed),
        p.push.length(),
        f.debt_m,
        f.pushbacks,
        p.fade,
    ));
    ui.label(format!(
        "Ledger: {} exact · {} projected · re-based at teleports {} · at seat exits {} · snapped at recenters {}",
        s.ledger.exact, s.ledger.projected, f.teleport_rebases, f.exit_rebases, f.snaps,
    ));
}

pub(super) fn rig_settings(ui: &mut Ui, body: &mut BodyRemapConfig) {
    if ui
        .button("Recenter the body")
        .on_hover_text(
            "As the stick-click chord does: re-base the view's yaw and height, put the pelvis \
             under the neck, face the head, and measure the standing height afresh.",
        )
        .clicked()
    {
        jc3vr_view::vr::recenter();
    }
    ui.checkbox(&mut body.firm_ragdoll, "Firm ragdoll")
        .on_hover_text(
            "Hang Rico's hips and legs from the physics on the grapple line and under the canopy. \
             Off, the line's legs take the procedural swing and the canopy keeps the game's own \
             ragdoll.",
        );
    let firm = firm_ragdoll::status();
    ui.label(match (firm.spell, firm.preset) {
        (Some(spell), Some(preset)) => format!(
            "Firm ragdoll: {} for the {} on preset {preset}, weight {:.2}",
            if firm.active { "in" } else { "going out" },
            spell.name(),
            firm.weight
        ),
        _ => "Firm ragdoll: out".to_owned(),
    });
    ui.label(format!(
        "Muscle target: {} composed, {} refused · legs from the {} · upper body moved \
         {:.3} m · thighs turned {:.0}° and {:.0}°",
        firm.targets,
        firm.refused,
        if firm.ik_legs { "IK body" } else { "clip" },
        firm.report.upper_shift_m,
        firm.report.thigh_turn_deg[0],
        firm.report.thigh_turn_deg[1],
    ));
    ui.label(format!(
        "Drawn hips {:.3} m from the root, {:.3} m at most this spell{}",
        firm.report.hips_offset_m,
        firm.peak_offset_m,
        if firm.tripped {
            " · the guard let go"
        } else {
            ""
        },
    ));
    let r = &mut body.rig;
    ui.checkbox(&mut r.steps.enabled, "Step after the head")
        .on_hover_text("Walk Rico under the player's neck once the head is out past a lean.");
    ik_body_settings(ui, &mut body.ik);
}

/// The IK body's firm ragdoll target switch and its contacts' tuning.
fn ik_body_settings(ui: &mut Ui, ik: &mut IkBodyConfig) {
    ui.checkbox(
        &mut ik.ragdoll_target,
        "IK pose as the firm ragdoll's target",
    )
    .on_hover_text(
        "Compose the firm ragdoll's muscle target from the drawn upper body and the IK body's \
             legs rather than the raw clip. With it off, the ragdoll's motors chase the clip.",
    );
    ui.collapsing("IK body", |ui| {
        let c = &mut ik.contact;
        ui.add(egui::Slider::new(&mut c.step_s, 0.1..=0.8).text("Step duration (s)"));
        ui.add(egui::Slider::new(&mut c.arc_m, 0.0..=0.2).text("Step lift (m)"));
        ui.add(egui::Slider::new(&mut c.reach_share, 0.8..=1.2).text("Out of reach past (× leg)"))
            .on_hover_text("A foot steps once its hip is this far from it, in leg lengths.");
        ui.add(
            egui::Slider::new(&mut c.reach_drop_m, 0.0..=0.3).text("Reach counts a drop of (m)"),
        )
        .on_hover_text(
            "How far the pelvis may come down to keep a planted foot before the foot steps.",
        );
        ui.add(egui::Slider::new(&mut c.twist_deg, 10.0..=90.0).text("Twist past (°)"));
        ui.add(egui::Slider::new(&mut c.twist_hold_s, 0.0..=1.5).text("Twist held for (s)"));
        ui.add(egui::Slider::new(&mut c.com_margin_m, 0.0..=0.3).text("Balance margin (m)"))
            .on_hover_text("How far outside the feet the body's weight goes before a foot steps.");
        ui.add(egui::Slider::new(&mut c.root_tolerance_m, 0.0..=1.0).text("Root carried past (m)"));
        ui.add(egui::Slider::new(&mut c.tidy_m, 0.0..=0.5).text("Tidy past (m)"))
            .on_hover_text(
                "A foot this far off its stance spot steps back to it after the tidy time.",
            );
        ui.add(egui::Slider::new(&mut c.tidy_s, 0.0..=5.0).text("Tidy after (s)"));
        ui.add(egui::Slider::new(&mut c.max_step_m, 0.2..=1.2).text("Longest step (m)"))
            .on_hover_text("A longer step hands the legs to the game's walk.");
        ui.add(egui::Slider::new(&mut c.walk_speed_mps, 0.1..=3.0).text("Walk past (m/s)"))
            .on_hover_text("Both feet due at once with the pelvis this fast is a walk.");
    });
}
