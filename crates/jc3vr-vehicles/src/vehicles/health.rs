//! The occupied vehicle's incapacitation, logged where it starts.
//!
//! A vehicle that explodes, is destroyed, or is hit by an EMP is incapacitated
//! ([`Vehicle::m_Incapacitated`]), which nothing else in the log or the recording marks. The line
//! names the vehicle's type and how long the player had been in it, so that a vehicle which fails
//! shortly after a seat locks reads as one.
//!
//! [`Vehicle::m_Incapacitated`]: jc3gi::vehicle::vehicle::Vehicle::m_Incapacitated

use std::time::Instant;

use parking_lot::Mutex;

use crate::vehicles::entry::{VehicleEntry, VehicleEntryIdentity};

/// Note this tick's vehicle, `None` outside one, and log the tick the vehicle became
/// incapacitated, or was repaired.
pub(super) fn observe(entry: Option<&VehicleEntry>) {
    let now = entry.map(|entry| (entry.identity, entry.incapacitated()));
    let mut seen = SEEN.lock();
    let previous = seen.take();
    let since = match (previous, now) {
        (Some(p), Some((identity, _))) if p.identity == identity => p.since,
        _ => Instant::now(),
    };
    *seen = now.map(|(identity, incapacitated)| Seen {
        identity,
        incapacitated,
        since,
    });
    let Some(entry) = entry else {
        return;
    };
    let Some(edge) = edge(previous.map(|p| (p.identity, p.incapacitated)), now) else {
        return;
    };
    let seconds_in = since.elapsed().as_secs_f32();
    match edge {
        Edge::Incapacitated => tracing::info!(
            target: "controllers",
            type_hash = format_args!("{:#010x}", entry.type_hash()),
            seconds_in,
            "vehicles: the occupied vehicle was incapacitated (destroyed, exploded, or hit by an EMP)"
        ),
        Edge::Repaired => tracing::info!(
            target: "controllers",
            type_hash = format_args!("{:#010x}", entry.type_hash()),
            "vehicles: the occupied vehicle was repaired"
        ),
    }
}

/// How the incapacitated flag changed between two ticks.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Edge {
    Incapacitated,
    Repaired,
}

/// The edge between the previous tick's vehicle and this tick's, each with its incapacitated flag.
/// A different vehicle, or the first tick in one, is no edge: its flag is a fresh reading.
fn edge(
    previous: Option<(VehicleEntryIdentity, bool)>,
    now: Option<(VehicleEntryIdentity, bool)>,
) -> Option<Edge> {
    match (previous, now) {
        (Some((a, was)), Some((b, is))) if a == b => match (was, is) {
            (false, true) => Some(Edge::Incapacitated),
            (true, false) => Some(Edge::Repaired),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Debug, Copy, Clone)]
struct Seen {
    identity: VehicleEntryIdentity,
    incapacitated: bool,
    /// When the player was first seen in this vehicle.
    since: Instant,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    fn vehicle(id: usize) -> VehicleEntryIdentity {
        VehicleEntryIdentity::fixture(id, id + 1)
    }

    #[test]
    fn a_flag_that_rises_in_the_same_vehicle_is_an_incapacitation() {
        assert_eq!(
            edge(Some((vehicle(1), false)), Some((vehicle(1), true))),
            Some(Edge::Incapacitated)
        );
        assert_eq!(
            edge(Some((vehicle(1), true)), Some((vehicle(1), false))),
            Some(Edge::Repaired)
        );
        assert_eq!(
            edge(Some((vehicle(1), true)), Some((vehicle(1), true))),
            None
        );
    }

    #[test]
    fn a_new_vehicle_or_a_first_tick_is_a_reading_not_an_edge() {
        assert_eq!(edge(None, Some((vehicle(1), true))), None);
        assert_eq!(
            edge(Some((vehicle(1), false)), Some((vehicle(2), true))),
            None
        );
        assert_eq!(edge(Some((vehicle(1), false)), None), None);
    }
}
