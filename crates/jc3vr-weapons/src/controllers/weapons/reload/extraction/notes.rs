//! What a magazine pull reports: its end in the session log and the recording, and while it is
//! under way a diagnostic event each tick, so a pull that failed can be replayed from the
//! recording alone.

use jc3vr_body::controllers::telemetry;
use jc3vr_input::frame::Hand;
use jc3vr_view::recorder::{events, events::EventKind, format::hand_to_file};
use tracking_format::event::{Diagnostic, Label};

use crate::controllers::weapons::reload::{
    extraction::{
        Sample,
        pull::{Cancelled, Progress},
    },
    insert::Well,
};

/// A pull that ended without freeing the magazine.
pub(super) fn cancelled(cancelled: &Cancelled) {
    let Cancelled {
        hand,
        reason,
        progress,
    } = *cancelled;
    telemetry::report(
        "reload",
        Some(hand),
        "the magazine pull was cancelled",
        || {
            Some(match progress {
                Some(progress) => format!("reason=\"{}\" {}", reason.label(), figures(&progress)),
                None => format!("reason=\"{}\"", reason.label()),
            })
        },
    );
}

/// A pull ended by the reload stepping down (a mode change, tracking lost, a new draw), with the
/// engine's detach still pending or not.
pub(super) fn interrupted(hand: Hand, detaching: bool) {
    telemetry::report(
        "reload",
        Some(hand),
        "the magazine pull was interrupted",
        || {
            Some(format!(
                "stage=\"{}\"",
                if detaching {
                    "the engine's detach was pending"
                } else {
                    "the hand held the magazine"
                }
            ))
        },
    );
}

/// A pull that freed the magazine.
pub(super) fn completed(progress: &Progress, hand: Hand) {
    telemetry::report("reload", Some(hand), "the magazine pull freed it", || {
        Some(figures(progress))
    });
}

/// One tick of a pull under way, for the recording only. The well is in the cockpit frame, as is
/// the grip.
pub(super) fn pulling(sample: &Sample, well: Option<Well>, progress: &Progress) {
    let hand: Hand = sample.id.holder.other();
    events::note_with(|| {
        let well = well.map_or_else(
            || "well=none".to_owned(),
            |well| format!("mouth={:.3} axis={:.3}", well.mouth, well.axis),
        );
        EventKind::Diagnostic(Box::new(Diagnostic {
            source: Label::Borrowed("reload"),
            hand: Some(hand_to_file(hand)),
            what: Label::Borrowed("magazine pull"),
            detail: Some(Label::Owned(format!(
                "{} {well} grip={:.3} outward={:.3}",
                figures(progress),
                sample.grip,
                sample.outward,
            ))),
        }))
    });
}

fn figures(progress: &Progress) -> String {
    format!(
        "travel_m={:.3} sideways_m={:.3} distance_m={:.3} angle_deg={:.0} elapsed_s={:.2}",
        progress.travel_m,
        progress.sideways_m,
        progress.distance_m,
        progress.angle_deg,
        progress.elapsed_s,
    )
}
