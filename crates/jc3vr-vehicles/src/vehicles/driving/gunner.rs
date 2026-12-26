//! The hand's aim for a driver who sits in the turret he aims.
//!
//! The turret turns the player, and his hand with it. A gun that simply turned to where the hand points
//! would never get there: the hand would point as far aside as before, and the turret would spin. So the
//! hand sets how fast the turret turns. The farther the point it aims at is from where the gun points,
//! the faster the gun comes round, and it slows as the point comes before it. A player who keeps
//! pointing at a thing brings the gun onto it. A hand that points far off to a side, up, or down is not
//! aiming, and the gun stays where it is, so a resting hand turns nothing.
//!
//! The gun's height needs none of this: the turret does not tip the player, so it goes straight to the
//! hand's.

use body_rig::math::angle::{direction, wrap, yaw_of};
use glam::Vec3;

use crate::vehicles::tuning::GunnerTuning;

/// Where the hand has the gun point, from one tick to the next.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Gunner {
    /// The vehicle's address, which only tells it from another.
    vehicle: usize,
    /// The yaw the gun is sent to, in the hull, radians.
    yaw: f32,
    /// How far off the point it aims at is, along the ground, metres.
    reach: f32,
    /// How far above the gun's mount that point is, metres.
    rise: f32,
    /// Whether the hand aimed on the last tick.
    aimed: bool,
}

/// The gun and the hand on one tick, in the hull's space.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Aim {
    /// The vehicle's address, which only tells it from another.
    pub(super) vehicle: usize,
    /// Where the gun is mounted.
    pub(super) mount: Vec3,
    /// The turret's yaw, radians.
    pub(super) turret_yaw: f32,
    /// The point the hand aims at, or `None` when it does something else.
    pub(super) point: Option<Vec3>,
    /// How long the tick is, seconds, or `None` for the first after a pause.
    pub(super) dt: Option<f32>,
}

impl Gunner {
    /// The gunner after a tick of `aim`, and the point in the hull's space that the gun is to aim at.
    pub(super) fn step(last: Option<Self>, aim: Aim, tuning: &GunnerTuning) -> (Self, Vec3) {
        let mut gunner = last
            .filter(|last| last.vehicle == aim.vehicle)
            .unwrap_or(Self {
                vehicle: aim.vehicle,
                yaw: aim.turret_yaw,
                reach: tuning.level_reach_m,
                rise: 0.0,
                aimed: false,
            });
        let aimed = aim.point.map(|point| point - aim.mount).and_then(|line| {
            let reach = line.x.hypot(line.z);
            let height = line.y.atan2(reach).to_degrees();
            let off = wrap(yaw_of(line)? - aim.turret_yaw);
            let aims = off.to_degrees().abs() <= tuning.cone_yaw_deg
                && (-tuning.cone_down_deg..=tuning.cone_up_deg).contains(&height);
            aims.then_some((off, reach, line.y))
        });
        // The gun stops where it is when the hand stops aiming, and starts from there after a pause.
        if aim.dt.is_none() || gunner.aimed && aimed.is_none() {
            gunner.yaw = aim.turret_yaw;
        }
        gunner.aimed = aimed.is_some();
        if let Some((off, reach, rise)) = aimed {
            let past = (off.abs() - tuning.still_deg.to_radians()).max(0.0);
            let turn = past * tuning.follow_per_s * aim.dt.unwrap_or(0.0);
            // A turret slower than the hand asks is not sent past the point, nor left turns behind.
            let lead = off.abs().min(tuning.lead_deg.to_radians());
            let ahead = wrap(gunner.yaw - aim.turret_yaw) + turn.copysign(off);
            gunner.yaw = wrap(aim.turret_yaw + ahead.clamp(-lead, lead));
            (gunner.reach, gunner.rise) = (reach, rise);
        }
        let point = aim.mount + direction(gunner.yaw) * gunner.reach + Vec3::Y * gunner.rise;
        (gunner, point)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::tuning::VEHICLES;

    const DT: f32 = 1.0 / 30.0;
    const MOUNT: Vec3 = Vec3::new(0.0, 2.0, 1.0);

    /// Where the turret's yaw ends after `seconds`, for a turret that goes where it is sent, when the
    /// point the hand aims at is `point` of the turret's yaw.
    fn turned(seconds: f32, point: impl Fn(f32) -> Vec3) -> (f32, Vec3) {
        turned_at(f32::INFINITY, seconds, point).0
    }

    /// [`turned`] for a turret that turns no faster than `speed` radians per second, with the farthest
    /// yaw it reached on the way.
    fn turned_at(speed: f32, seconds: f32, point: impl Fn(f32) -> Vec3) -> ((f32, Vec3), f32) {
        let tuning = &VEHICLES.get().gunner;
        let (mut yaw, mut farthest, mut gunner, mut target) = (0.0_f32, 0.0_f32, None, Vec3::ZERO);
        for _ in 0..(seconds / DT) as usize {
            let (next, sent) = Gunner::step(
                gunner,
                Aim {
                    vehicle: 1,
                    mount: MOUNT,
                    turret_yaw: yaw,
                    point: Some(point(yaw)),
                    dt: Some(DT),
                },
                tuning,
            );
            let step = wrap(yaw_of(sent - MOUNT).unwrap() - yaw);
            yaw += step.clamp(-speed * DT, speed * DT);
            farthest = farthest.max(yaw);
            (gunner, target) = (Some(next), sent);
        }
        ((yaw, target), farthest)
    }

    fn at(yaw_deg: f32, height_deg: f32) -> Vec3 {
        let level = direction(yaw_deg.to_radians());
        MOUNT + (level + Vec3::Y * height_deg.to_radians().tan()) * 100.0
    }

    #[test]
    fn a_hand_that_keeps_pointing_at_a_thing_brings_the_gun_onto_it() {
        let thing = at(25.0, 3.0);
        let (yaw, sent) = turned(6.0, |_| thing);
        let still = VEHICLES.get().gunner.still_deg;
        assert!((yaw.to_degrees() - 25.0).abs() < still + 0.2, "{yaw}");
        assert!((sent.y - thing.y).abs() < 1e-3);
    }

    #[test]
    fn a_slow_turret_comes_onto_the_thing_without_passing_it() {
        for speed_deg in [5.0_f32, 15.0, 20.0, 60.0] {
            let ((yaw, _), farthest) = turned_at(speed_deg.to_radians(), 12.0, |_| at(25.0, 0.0));
            let still = VEHICLES.get().gunner.still_deg;
            assert!(
                (yaw.to_degrees() - 25.0).abs() < still + 0.2,
                "{speed_deg}: {yaw}"
            );
            assert!(farthest.to_degrees() < 25.05, "{speed_deg}: {farthest}");
        }
    }

    #[test]
    fn a_hand_held_aside_turns_the_turret_steadily_and_a_wider_one_faster() {
        let held = |deg: f32| turned(1.0, |yaw| at(yaw.to_degrees() + deg, 0.0)).0;
        assert!(held(5.0) > 0.0);
        assert!(held(20.0) > held(5.0) * 2.0);
        assert!(held(-20.0) < 0.0);
    }

    #[test]
    fn a_hand_at_rest_or_dead_ahead_turns_nothing() {
        for (yaw_deg, height_deg) in [(90.0, 0.0), (15.0, -50.0), (15.0, 80.0), (0.1, 0.0)] {
            let (yaw, _) = turned(3.0, |yaw| at(yaw.to_degrees() + yaw_deg, height_deg));
            assert_eq!(yaw, 0.0, "{yaw_deg} {height_deg}");
        }
    }

    #[test]
    fn a_hand_that_lets_go_leaves_the_gun_at_its_height() {
        let tuning = &VEHICLES.get().gunner;
        let aim = |point| Aim {
            vehicle: 1,
            mount: MOUNT,
            turret_yaw: 0.0,
            point,
            dt: Some(DT),
        };
        let (gunner, raised) = Gunner::step(None, aim(Some(at(0.0, 8.0))), tuning);
        for other in [Some(at(0.0, -60.0)), None] {
            let (_, held) = Gunner::step(Some(gunner), aim(other), tuning);
            assert!(raised.abs_diff_eq(held, 1e-3), "{raised} {held}");
        }
    }

    #[test]
    fn a_gun_on_its_way_stops_where_it_is_when_the_hand_lets_go_and_after_a_pause() {
        let tuning = &VEHICLES.get().gunner;
        let aim = |turret_yaw, point, dt| Aim {
            vehicle: 1,
            mount: MOUNT,
            turret_yaw,
            point,
            dt,
        };
        let aside = Some(at(40.0, 0.0));
        let mut gunner = None;
        for _ in 0..10 {
            gunner = Some(Gunner::step(gunner, aim(0.0, aside, Some(DT)), tuning).0);
        }
        assert!(gunner.unwrap().yaw > 0.1);
        let (dropped, _) = Gunner::step(gunner, aim(0.05, None, Some(DT)), tuning);
        assert!((dropped.yaw - 0.05).abs() < 1e-5);
        let (later, _) = Gunner::step(Some(dropped), aim(0.06, None, Some(DT)), tuning);
        assert_eq!(later.yaw, dropped.yaw, "the gun is held, not let creep");
        let (resumed, _) = Gunner::step(gunner, aim(0.07, aside, None), tuning);
        assert!((resumed.yaw - 0.07).abs() < 1e-5);
    }

    #[test]
    fn another_vehicles_gun_starts_where_it_points() {
        let tuning = &VEHICLES.get().gunner;
        let mut aim = Aim {
            vehicle: 1,
            mount: MOUNT,
            turret_yaw: 1.0,
            point: Some(at(90.0, -60.0)),
            dt: Some(DT),
        };
        let (gunner, _) = Gunner::step(None, aim, tuning);
        (aim.vehicle, aim.turret_yaw) = (2, -1.0);
        let (next, _) = Gunner::step(Some(gunner), aim, tuning);
        assert!((next.yaw + 1.0).abs() < 1e-5);
    }
}
