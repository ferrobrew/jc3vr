use body_rig::math::angle::{heading, wrap};
use glam::{Quat, Vec3};

use crate::controllers::locomotion::{
    rest::RestPoints,
    ride::{RideGroup, body_pitch},
    tuning::LOCOMOTION,
    view_ride::{Ridden, RideFacts, ViewRide, ViewRideTuning},
};

const DT: f32 = 1.0 / 30.0;

/// The boost wingsuit's recovery out of a tumble. The first two ticks are the tumble's.
const BOOST_RECOVERY: &str = include_str!("traces/boost_recovery.csv");
/// A crash's ragdoll that slides to a stop on its face.
const CRASH: &str = include_str!("traces/crash.csv");
/// A death, in slow motion.
const DEATH: &str = include_str!("traces/death.csv");

/// One tick of a recorded body.
#[derive(Debug, Copy, Clone)]
struct Row {
    t: f32,
    view_yaw: f32,
    root: Quat,
    right: Vec3,
    points: RestPoints,
}

fn rows(trace: &str) -> Vec<Row> {
    trace
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let v: Vec<f32> = line
                .split(',')
                .map(|value| value.parse().expect("a number"))
                .collect();
            Row {
                t: v[0],
                view_yaw: v[1],
                root: Quat::from_xyzw(v[2], v[3], v[4], v[5]).normalize(),
                right: Vec3::new(v[6], v[7], v[8]),
                points: RestPoints {
                    hips: Vec3::new(v[9], v[10], v[11]),
                    neck: Vec3::new(v[12], v[13], v[14]),
                },
            }
        })
        .collect()
}

fn tuning() -> ViewRideTuning<'static> {
    let tuning = LOCOMOTION.get();
    ViewRideTuning {
        ride: &tuning.ride,
        rest: &tuning.rest,
        suit_recovery: &tuning.suit_recovery,
    }
}

/// Ride one recorded tick of `dt` real seconds in the `group`, and return the ride and the held
/// view's frame.
fn ride(view: &mut ViewRide, row: &Row, group: RideGroup, dt: f32) -> (Ridden, Quat) {
    let recovering = group == RideGroup::Recovery;
    view.recover(recovering, recovering, dt, tuning().suit_recovery);
    let ridden = view.step(
        RideFacts {
            group: Some(group),
            body: body_pitch(row.points.neck - row.points.hips, row.right),
            points: Some(row.points),
            root: row.root,
            view_yaw: row.view_yaw,
            dt,
        },
        tuning(),
    );
    (ridden, ridden.turn * Quat::from_rotation_y(row.view_yaw))
}

#[test]
fn the_view_comes_out_of_the_suits_recovery_along_the_flight() {
    let rows = rows(BOOST_RECOVERY);
    let recovery = LOCOMOTION.get().suit_recovery;
    let mut view = ViewRide::new();
    let mut last: Option<(Quat, f32)> = None;
    let mut over = 0.0f32;
    let mut end = None;
    for (tick, row) in rows.iter().enumerate() {
        let group = if tick < 2 {
            RideGroup::Tumble
        } else {
            RideGroup::Recovery
        };
        let (ridden, frame) = ride(&mut view, row, group, DT);
        let since = (tick as f32 - 1.0) * DT;
        if since < recovery.tumble_s + 1.5 * DT {
            over = over.max(ridden.pitch.abs().to_degrees());
        } else if let Some((last, yaw)) = last {
            // Past the tumble the view only closes on the flight: well under the tumble's own pace,
            // apart from the hard steps of its heading.
            let turned = last.angle_between(frame) - wrap(row.view_yaw - yaw).abs();
            assert!(
                turned.to_degrees() < 14.0,
                "t {}: {} degrees in a tick",
                row.t,
                turned.to_degrees()
            );
        }
        last = Some((frame, row.view_yaw));
        // The flight's view: the root's frame, turned by the view's own heading in it.
        let flight = row.root * Quat::from_rotation_y(row.view_yaw - heading(row.root));
        end = Some((ridden, frame.angle_between(flight)));
    }
    assert!(over > 150.0, "the tumble is felt at the start: {over}");
    let (ridden, off) = end.expect("a trace");
    assert!(
        off.to_degrees() < 0.5,
        "the view ends {} degrees off the flight's",
        off.to_degrees()
    );
    assert!(
        (30.0..70.0).contains(&ridden.pitch.to_degrees()),
        "the dive's pitch: {}",
        ridden.pitch.to_degrees()
    );
}

#[test]
fn a_crash_is_ridden_whole_until_it_slides_to_a_stop_and_calmly_then() {
    let tuning = tuning();
    let mut view = ViewRide::new();
    let mut calm_from = None;
    let mut last: Option<f32> = None;
    for row in rows(CRASH) {
        let (ridden, _) = ride(&mut view, &row, RideGroup::Tumble, DT);
        let speed = view.body_speed_mps().unwrap_or(f32::INFINITY);
        if calm_from.is_none() && view.at_rest() {
            assert!(speed < tuning.rest.speed_mps, "{}: {speed}", row.t);
            calm_from = Some(row.t);
        }
        if speed > tuning.rest.release_mps {
            assert_eq!(ridden.share, 1.0, "{}: thrown at {speed} m/s", row.t);
        }
        if let Some(last) = last {
            let step = wrap(ridden.pitch - last).abs();
            assert!(step <= tuning.ride.max_rate_deg_s.to_radians() * DT + 1e-3);
        }
        last = Some(ridden.pitch);
        if calm_from.is_some_and(|from| row.t > from + 0.45) {
            assert_eq!(ridden.share, tuning.ride.lying_share, "{}", row.t);
            // The body lies past prone, its head low, and the view no longer hangs over with it.
            assert!(ridden.pitch.abs().to_degrees() < 45.0, "{}", row.t);
        }
    }
    let calm_from = calm_from.expect("the body comes to rest");
    assert!((882.0..882.6).contains(&calm_from), "{calm_from}");
}

#[test]
fn a_death_in_slow_motion_comes_down_within_a_second() {
    let mut view = ViewRide::new();
    let rows = rows(DEATH);
    let killed = rows[0].t;
    for (tick, row) in rows.iter().enumerate() {
        let dt = if tick == 0 {
            DT
        } else {
            row.t - rows[tick - 1].t
        };
        let (ridden, _) = ride(&mut view, row, RideGroup::Tumble, dt);
        if row.t > killed + 1.0 {
            assert!(
                ridden.pitch.abs().to_degrees() < 45.0,
                "t {}: the body lies at {:?} and the view at {}",
                row.t,
                body_pitch(row.points.neck - row.points.hips, row.right)
                    .map(|body| body.pitch.to_degrees()),
                ridden.pitch.to_degrees()
            );
        }
    }
}

#[test]
fn an_instant_recovery_drops_the_ride_and_nothing_riding_leaves_the_view_level() {
    let mut view = ViewRide::new();
    let crash = rows(CRASH);
    for row in &crash {
        ride(&mut view, row, RideGroup::Tumble, DT);
    }
    view.cut();
    let row = crash.last().expect("a trace");
    let level = view.step(
        RideFacts {
            group: None,
            body: None,
            points: Some(row.points),
            root: row.root,
            view_yaw: row.view_yaw,
            dt: DT,
        },
        tuning(),
    );
    assert_eq!(level.pitch, 0.0);
    assert!(level.turn.angle_between(Quat::IDENTITY) < 1e-4);
    assert_eq!(level.share, 0.0);
    assert!(!view.at_rest());
}
