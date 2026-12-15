//! The version 9 additions: the IK body's per-gate sample and the pre-IK pose's solve step. They
//! round-trip with their optional fields present and absent, a version 8 container reads the pose
//! without its step and refuses the new kind, and a step in a version 8 container is an error.

use glam::Vec3;

use super::{
    moments::{assert_round_trip, container},
    strip_absent_flags,
    v8::pose_sample,
};
use crate::{
    DecodeErrorKind, decode, encode_event, encode_latest_preamble,
    event::{
        EstimateSample, Event, EventKind, IkBodySample, IkFootSample, IkWeightsSample, Label,
        PoseStage,
    },
};

fn ik_body(full: bool) -> IkBodySample {
    let label = |text: &'static str| full.then_some(Label::Borrowed(text));
    IkBodySample {
        state: Label::Borrowed(if full { "idle" } else { "clip" }),
        stand_down: label("walking"),
        case: Label::Borrowed("on foot"),
        weights: IkWeightsSample {
            pelvis_position: 1.0,
            pelvis_orientation: if full { 1.0 } else { 0.5 },
            spine: 1.0,
            feet: 1.0,
            air_legs: 0.0,
        },
        source: Label::Borrowed(if full { "estimate" } else { "fallback" }),
        estimate_weight: if full { 1.0 } else { 0.0 },
        fk_pelvis: full.then_some(Vec3::new(0.1, 1.0, -0.2)),
        seeded_hips: full.then_some(Vec3::new(0.1, 1.02, -0.15)),
        hips_moved_m: 0.05,
        hips_held_deg: 2.0,
        pelvis_drop_m: 0.01,
        feet: [
            IkFootSample {
                contact: Label::Borrowed("planted"),
                planted: full,
                braced: false,
                target: full.then_some(Vec3::new(-0.1, 0.09, -0.1)),
            },
            IkFootSample {
                contact: Label::Borrowed("swinging"),
                planted: false,
                braced: full,
                target: (!full).then_some(Vec3::new(0.1, 0.12, 0.05)),
            },
        ],
        targets_queued: 8,
        hips_target: full.then_some(Vec3::new(0.1, 1.0, -0.18)),
        ankle_targets: [
            full.then_some(Vec3::new(-0.1, 0.09, -0.1)),
            (!full).then_some(Vec3::new(0.1, 0.12, 0.05)),
        ],
        solve_step: label("full body"),
        hips_gap_m: full.then_some(0.004),
        ankle_gap_m: [full.then_some(0.02), (!full).then_some(0.003)],
        estimate: full.then(|| EstimateSample {
            pelvis_yaw: 0.2,
            chest_yaw: -0.1,
            age_s: 0.03,
            readback_s: 0.001,
            stale: false,
            posture: Label::Borrowed("standing"),
        }),
        on_moving_support: full,
    }
}

#[test]
fn the_version_9_kinds_round_trip_direct_and_chunked() {
    let mut posed = pose_sample(true);
    posed.solve_step = Some(Label::Borrowed("full body"));
    let mut final_pose = pose_sample(false);
    final_pose.stage = PoseStage::Final;
    let events: Vec<Event> = [
        EventKind::IkBody(Box::new(ik_body(true))),
        EventKind::IkBody(Box::new(ik_body(false))),
        EventKind::Pose(Box::new(posed)),
        EventKind::Pose(Box::new(final_pose)),
    ]
    .into_iter()
    .map(on_grid)
    .enumerate()
    .map(|(index, kind)| Event {
        time_ns: index as u64,
        kind,
    })
    .collect();
    assert_round_trip(&events);
}

/// Encode and decode one event, so a quantised sample sits on its grid.
fn on_grid(kind: EventKind) -> EventKind {
    let record = encode_event(&Event { time_ns: 0, kind }).unwrap();
    let mut bytes = encode_latest_preamble(&super::header());
    bytes.extend(record);
    decode(&bytes).unwrap().events.remove(0).kind
}

#[test]
fn a_version_8_file_reads_a_pose_without_its_solve_step() {
    let event = Event {
        time_ns: 9,
        kind: EventKind::Pose(Box::new(pose_sample(false))),
    };
    let mut record = encode_event(&event).unwrap();
    // Version 8 ends the pose at its targets: drop the solve step's absent flag.
    strip_absent_flags(&mut record, 1);
    let decoded = decode(&container(8, &record)).unwrap();
    assert_eq!(decoded.version, 8);
    assert_eq!(
        decoded.events,
        vec![Event {
            time_ns: event.time_ns,
            kind: on_grid(event.kind),
        }]
    );
}

#[test]
fn a_version_8_file_carrying_a_solve_step_is_an_error() {
    let mut pose = pose_sample(false);
    pose.stage = PoseStage::PreIk;
    pose.solve_step = Some(Label::Borrowed("full body"));
    let event = Event {
        time_ns: 9,
        kind: EventKind::Pose(Box::new(pose)),
    };
    let record = encode_event(&event).unwrap();
    let error = decode(&container(8, &record)).unwrap_err();
    assert!(
        matches!(error.kind, DecodeErrorKind::TrailingBytes { .. }),
        "{error}"
    );
}

#[test]
fn a_version_8_container_refuses_the_ik_body_kind() {
    let kind = EventKind::IkBody(Box::new(ik_body(true)));
    let record = encode_event(&Event { time_ns: 1, kind }).unwrap();
    let code = record[1 + 4 + 8];
    let error = decode(&container(8, &record)).unwrap_err();
    assert!(
        matches!(
            error.kind,
            DecodeErrorKind::InvalidValue {
                field: "the event kind",
                value,
            } if value == u64::from(code)
        ),
        "{error}"
    );
}
