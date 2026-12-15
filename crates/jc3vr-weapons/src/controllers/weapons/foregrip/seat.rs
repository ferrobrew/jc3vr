//! Where the two hands sit once the other hand has the gun: its fist laid along the bore, its grip
//! on the part of the gun it holds, and the gun come part of the way to meet it.
//!
//! The other hand's controller is rarely where the gun is, and an Index controller held as a
//! handguard points 30 to 45 degrees off the bore. Moving the drawn hand the whole way onto the
//! gun leaves it drawn far from the controller, and leaving its turn leaves the fist crossing the
//! handguard. So the hand is turned onto the bore, and the distance to the gun is split: the hand
//! covers one part and the gun, which rides the holding hand, the other, so that neither hand is
//! drawn far from its controller.

use body_rig::math::smooth::smoothstep_between;
use glam::{Quat, Vec3};
use jc3vr_body::controllers::hands::CockpitHand;
use jc3vr_input::frame::Pose;

use crate::controllers::weapons::{
    foregrip::{ForegripTuning, Hold, foregrip_point},
    in_hand::away_from_palm,
};

/// The two hands seated on the gun.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct Seated {
    pub holder: CockpitHand,
    pub off: CockpitHand,
}

/// `holder` and `off` seated `hold.weight` of the way onto the gun: the other hand's fist laid
/// along the bore where it holds the handguard or the barrel, and its grip on the held point with
/// the bore a palm's gap out of the palm, the distance split between the gun and the hand
/// ([`ForegripTuning::gun_share`]). `holder` is the holding hand as the gun is turned onto the
/// line between the hands.
pub(super) fn seat(
    holder: CockpitHand,
    off: CockpitHand,
    hold: &Hold,
    config: &ForegripTuning,
) -> Seated {
    let weight = hold.weight.clamp(0.0, 1.0);
    let wraps = hold.region.slides();
    let bore = (holder.wrist.orientation * hold.geometry.barrel).try_normalize();
    let off = match bore {
        Some(bore) if wraps => lay_along(off, bore, weight, config),
        _ => off,
    };
    let gap = if wraps {
        off.grip.orientation * away_from_palm(hold.holder.other()) * config.palm_gap_m
    } else {
        Vec3::ZERO
    };
    let place = foregrip_point(&holder, &hold.geometry) - gap;
    let correction = (place - off.grip.position) * weight;
    let gun_share = config.gun_share.clamp(0.0, 1.0);
    Seated {
        holder: shifted(holder, -correction * gun_share),
        off: shifted(off, correction * (1.0 - gun_share)),
    }
}

/// `hand` with its fist, the grip's -Z, turned about its grip by the shortest swing that lays it
/// along `bore` or against it, `weight` of the way, letting go of the bore as the swing grows
/// toward [`ForegripTuning::align_deg`]. The aim pose stays where the controller points.
fn lay_along(hand: CockpitHand, bore: Vec3, weight: f32, config: &ForegripTuning) -> CockpitHand {
    if config.align_deg <= 0.0 {
        return hand;
    }
    let fist = hand.grip.orientation * Vec3::NEG_Z;
    let target = if fist.dot(bore) >= 0.0 { bore } else { -bore };
    let (axis, angle) = Quat::from_rotation_arc(fist, target).to_axis_angle();
    if !axis.is_finite() || !angle.is_finite() {
        return hand;
    }
    let reach = 1.0
        - smoothstep_between(
            config.align_deg - config.align_fade_deg,
            config.align_deg,
            angle.to_degrees(),
        );
    if weight * reach <= 0.0 {
        return hand;
    }
    let turn = Quat::from_axis_angle(axis, angle * weight * reach);
    let pivot = hand.grip.position;
    let turned = |p: Pose| Pose {
        position: pivot + turn * (p.position - pivot),
        orientation: (turn * p.orientation).normalize(),
    };
    CockpitHand {
        wrist: turned(hand.wrist),
        grip: turned(hand.grip),
        aim: hand.aim,
    }
}

fn shifted(hand: CockpitHand, by: Vec3) -> CockpitHand {
    let moved = |p: Pose| Pose {
        position: p.position + by,
        orientation: p.orientation,
    };
    CockpitHand {
        wrist: moved(hand.wrist),
        grip: moved(hand.grip),
        aim: moved(hand.aim),
    }
}
