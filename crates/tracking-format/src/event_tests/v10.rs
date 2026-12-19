//! The version 10 addition: the drawn arms' joints, the first continuous stream the recording holds
//! as a kind of its own. It round-trips and a version 9 container refuses it.

use glam::Vec3;

use super::moments::{assert_round_trip, container};
use crate::{
    DecodeErrorKind, decode, encode_event,
    event::{DrawnArms, Event, EventKind},
};

fn drawn_arms(sequence: u64) -> DrawnArms {
    let joint = |side: f32, index: f32| {
        Vec3::new(side * (0.2 + index * 0.1), 1.3 - index * 0.2, 0.05 * index)
    };
    DrawnArms {
        sequence,
        dtf: 0.375,
        joints: [
            [joint(-1.0, 0.0), joint(-1.0, 1.0), joint(-1.0, 2.0)],
            [joint(1.0, 0.0), joint(1.0, 1.0), joint(1.0, 2.0)],
        ],
    }
}

#[test]
fn the_drawn_arms_round_trip() {
    let events: Vec<Event> = (0..3)
        .map(|n| Event {
            time_ns: 100 * n,
            kind: EventKind::DrawnArms(Box::new(drawn_arms(1000 + n))),
        })
        .collect();
    assert_round_trip(&events);
}

#[test]
fn a_version_9_container_refuses_the_drawn_arms() {
    let record = encode_event(&Event {
        time_ns: 1,
        kind: EventKind::DrawnArms(Box::new(drawn_arms(7))),
    })
    .unwrap();
    let code = record[1 + 4 + 8];
    let error = decode(&container(9, &record)).unwrap_err();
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
