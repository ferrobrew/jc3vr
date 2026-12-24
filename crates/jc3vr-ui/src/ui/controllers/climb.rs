//! Hand climbing: the switches of the push off a wall and the catch off the grapple's line, what each hand reaches and grips, and how the body
//! is moved.

use egui::Ui;
use jc3vr_input::frame::Hand;
use jc3vr_physical::controllers::physical_hands::{
    PhysicalHandsConfig,
    climb::{ClimbStatus, Hold},
};

pub(super) fn climb_settings(ui: &mut Ui, c: &mut PhysicalHandsConfig) {
    ui.checkbox(&mut c.climb_push_off, "Jump pushes off a climbed wall")
        .on_hover_text(
            "With only a wall's face in hand, a jump lets go and springs Rico out from the wall and \
             up, into the game's own fall. With a ledge's top in hand a jump mantles over it \
             either way; off, a jump with only a wall in hand does nothing. A player who stands \
             with nothing to mantle over jumps as the game does.",
        );
    ui.checkbox(&mut c.climb_from_line, "Hands catch ledges off the grapple")
        .on_hover_text(
            "While the grapple reels Rico in or he swings on a held line, an empty hand that closes on \
             a ledge or a wall takes hold of it: the line lets go, and he climbs from there. Off, the \
             hands take hold only once he has let go of the line.",
        );
}

pub(super) fn climb_readout(ui: &mut Ui, status: &ClimbStatus) {
    ui.label(format!(
        "{} · velocity ({:+.2}, {:+.2}, {:+.2}) m/s · gap {:.0} mm · game says {}",
        match (status.climbing, status.mantling) {
            (_, true) => "mantling",
            (true, false) => "climbing",
            (false, false) => "not climbing",
        },
        status.velocity.x,
        status.velocity.y,
        status.velocity.z,
        status.gap_m * 1000.0,
        match status.in_air {
            Some(true) => "in the air",
            Some(false) => "on the ground",
            None => "nothing",
        }
    ));
    ui.label(format!(
        "{} grips · {} releases · {} mantles · {} pushed off · {} dropped{}",
        status.grips,
        status.releases,
        status.mantles,
        status.push_offs,
        status.drops,
        status
            .last_drop
            .map_or_else(String::new, |reason| format!(" (last: {reason})"))
    ));
    if let Some(speed) = status.last_fling_mps {
        ui.label(format!("Last fling: {speed:.2} m/s"));
    }
    if let Some(speed) = status.last_push_off_mps {
        ui.label(format!("Last push off a wall: {speed:.2} m/s"));
    }
    ui.columns(2, |columns| {
        for hand in Hand::BOTH {
            let ui = &mut columns[hand.index()];
            let s = &status.hands[hand.index()];
            ui.strong(hand.label());
            ui.label(match s.grip {
                Some(hold) => format!("grips {}", hold_label(&hold)),
                None => "grips nothing".to_owned(),
            });
            ui.label(match s.reach {
                Some(hold) => format!("reaches {}", hold_label(&hold)),
                None => "reaches nothing".to_owned(),
            });
        }
    });
    if let Some(error) = &status.last_error {
        ui.label(format!("Last error: {error}"));
    }
}

fn hold_label(hold: &Hold) -> String {
    format!(
        "{} body {} at ({:.1}, {:.1}, {:.1}) facing ({:+.2}, {:+.2}, {:+.2})",
        if hold.moving { "moving" } else { "static" },
        hold.body,
        hold.point.x,
        hold.point.y,
        hold.point.z,
        hold.normal.x,
        hold.normal.y,
        hold.normal.z
    )
}
