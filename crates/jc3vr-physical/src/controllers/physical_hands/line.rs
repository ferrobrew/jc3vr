//! The palms' tick while the grapple carries the player, reeling in or swinging on a locked line: the
//! hands only reach for something to climb, so that one can catch a ledge as the player comes by it.
//! They push off nothing, shove nothing, and pick up nothing, and drop what they held as the reel
//! begins. Their bodies still stop at what they meet and strike what they are swung into, as in a fall.
//!
//! A hand that takes hold ends the line: the climb holds the player from that step on
//! ([`climb`](crate::controllers::physical_hands::climb)), and the grapple lets go of the line on its
//! next tick when it finds that one did ([`climb::caught_from_line`]).

use glam::Vec3;
use jc3vr_body::controllers::{
    aim::raycast::CastOptions,
    facts, hands,
    mode::{AirborneVariant, Detection, Mode, OnFootVariant, Traversal},
    physics::local_player::LocalPlayer,
};
use jc3vr_core::published::Stamp;
use jc3vr_input::frame::Hand;
use jc3vr_view::controllers::cockpit::CockpitTransform;

use crate::controllers::physical_hands::{
    climb,
    climb::tuning::CLIMB,
    config::PHYSICAL_HANDS_CONFIG,
    palm::PalmBox,
    physics, query,
    state::{STATE, drop_everything},
    status::{HandStatus, Idle},
    tick::{free_hands, mode_acts},
    tuning::PHYSICAL_HANDS,
};

/// Whether an empty hand may reach for something to climb in the mode `detection`, which is wherever
/// the hands act ([`mode_acts`]) and while the grapple's reel carries the player on foot or falling.
/// A locked swing is a reel to the game. In the wind-up to a reel or a hang they do not, nor in a reel
/// begun in the wingsuit or under the parachute, through which the mode stays the one it began in.
pub(super) fn climb_acts(detection: Detection) -> bool {
    mode_acts(detection) || on_line(detection)
}

/// Whether the hands act only to catch a hold: the grapple carries the player.
pub(super) fn on_line(detection: Detection) -> bool {
    carried(detection, facts::lock::holds())
        && PHYSICAL_HANDS_CONFIG.query(|config| config.climb_from_line)
}

/// Whether the line carries the player, on foot or falling, in the mode `detection`. The wind-up's
/// signal outlasts the wind-up, so a line that is `locked` by then carries him too.
fn carried(detection: Detection, locked: bool) -> bool {
    matches!(
        detection.mode,
        Mode::OnFoot(OnFootVariant::Ground) | Mode::Airborne(AirborneVariant::Falling)
    ) && match detection.traversal {
        Some(Traversal::ReelingIn) => true,
        Some(Traversal::PreReel) => locked,
        _ => false,
    }
}

/// The palms' tick on the line, in place of the ordinary one.
///
/// # Safety
///
/// The game tick, outside the physics step.
pub(super) unsafe fn run(player: &LocalPlayer<'_>) {
    drop_everything(Idle::OnLine);
    let Some(active) = hands::active_hands_raw() else {
        climb::stand_down();
        return;
    };
    let xf = CockpitTransform::current(active.head.position, active.world_scale);
    let palms_tuning = &PHYSICAL_HANDS.get().palms;
    let tuning = &CLIMB.get().climb;
    let velocity = Vec3::from(player.character().m_MeasuredWorldVelocity);
    let options = CastOptions {
        material: true,
        ..CastOptions::ignoring(player, None)
    };
    let free = free_hands();
    let mut observed = climb::Observed {
        palms: [None; 2],
        tracked: [None; 2],
        reaches: [None; 2],
        passing_mps: [0.0; 2],
        pressing: [false; 2],
        body_rotation: xf.body,
    };
    let mut status = [HandStatus::default(); 2];
    for hand in Hand::BOTH {
        let i = hand.index();
        let Some(cockpit) = active.hands[i].filter(|_| free[i] && physics::drives(hand)) else {
            continue;
        };
        let tracked = PalmBox::from_wrist(
            xf.pose_to_world(cockpit.wrist),
            active.world_scale,
            palms_tuning,
        );
        let palm = physics::body_pose(hand).map_or(tracked, |(centre, orientation)| PalmBox {
            centre,
            orientation,
            half_extents: tracked.half_extents,
        });
        let rig = PalmBox::from_wrist(cockpit.wrist, 1.0, palms_tuning).centre;
        observed.palms[i] = Some(xf.offset_to_world(rig));
        observed.tracked[i] = Some(tracked.centre);
        observed.pressing[i] = physics::pressing(hand);
        // SAFETY: the caller's contract.
        let reach = unsafe {
            climb::reach(
                &palm,
                climb::ClimbReach {
                    world: tuning.reach_m * active.world_scale,
                    moving: tuning.vehicle_reach_m * active.world_scale,
                },
                &mut |from, to| query::cast_solid(from, to, &options).ok().flatten(),
            )
        };
        let passing = reach.and_then(|hold| {
            // SAFETY: as above; the hold was found just now.
            let frame = unsafe { climb::engine::body_frame(hold.body) }?;
            let passing_mps = velocity.distance(frame.point_velocity(hold.point));
            // A speed that is not a number passes nothing.
            (passing_mps <= tuning.line_max_speed_mps).then_some((hold, passing_mps))
        });
        observed.reaches[i] = passing.map(|(hold, _)| hold);
        observed.passing_mps[i] = passing.map_or(0.0, |(_, mps)| mps);
        status[i] = HandStatus {
            palm: Some(tracked),
            ..HandStatus::default()
        };
    }
    {
        let mut state = STATE.lock();
        state.status.hands = status;
        state.at = Some(Stamp::now());
    }
    climb::observe(observed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detection(mode: Mode, traversal: Option<Traversal>) -> Detection {
        Detection {
            mode,
            traversal,
            ..Detection::default()
        }
    }

    #[test]
    fn a_reel_on_foot_or_falling_leaves_the_hands_only_the_climb() {
        for mode in [
            Mode::OnFoot(OnFootVariant::Ground),
            Mode::Airborne(AirborneVariant::Falling),
        ] {
            let free = detection(mode, None);
            assert!(climb_acts(free) && !on_line(free));
            let reeling = detection(mode, Some(Traversal::ReelingIn));
            assert!(climb_acts(reeling) && on_line(reeling) && !mode_acts(reeling));
            for traversal in [Traversal::PreReel, Traversal::PreHang, Traversal::ReeledIn] {
                assert!(!climb_acts(detection(mode, Some(traversal))));
            }
            assert!(carried(detection(mode, Some(Traversal::PreReel)), true));
            assert!(!carried(detection(mode, Some(Traversal::ReeledIn)), true));
        }
        for mode in [
            Mode::OnFoot(OnFootVariant::Swimming),
            Mode::Airborne(AirborneVariant::Wingsuit),
            Mode::Airborne(AirborneVariant::Parachute),
        ] {
            assert!(!climb_acts(detection(mode, Some(Traversal::ReelingIn))));
        }
    }
}
