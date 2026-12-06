//! Session recording: the video recorder and a tracking recording started and stopped as one, under
//! one stamp, so a long play session is captured whole and its two halves share one folder
//! (`recordings/<stamp>/`). Both stamp their frames with the OpenXR predicted display time, which is
//! what lines them up afterwards.
//!
//! The take-marker action ([`mark`]) belongs with it: a marker lands in both recordings while they
//! run, and every marker, whichever route takes it, also saves the lookback when no tracking
//! recording runs ([`markers::mark`]).

use jc3vr_view::recorder as tracking;
use parking_lot::Mutex;

use crate::{
    director::{markers, teleport},
    recorder,
};

/// The pair's state for the debug UI.
#[derive(Debug, Clone)]
pub struct SessionStatus {
    pub video: bool,
    pub tracking: bool,
    /// The stamp of the current or last session recording.
    pub stamp: Option<String>,
    /// Why the tracking recording did not start or stopped early, if it did.
    pub tracking_error: Option<String>,
    /// Why the video half is not running, if it failed.
    pub video_error: Option<String>,
}

/// Start both recorders under a fresh stamp, or stop both when either runs. Any thread.
pub fn toggle() {
    let mut autostart = AUTOSTART.lock();
    autostart.cancel();
    if autostart.tracking_stamp.is_some() || recorder::is_recording() || tracking::is_recording() {
        autostart.tracking_stamp = None;
        recorder::stop();
        tracking::request_stop();
        tracing::info!("recorder: session recording: stopping");
    } else {
        start(&mut autostart);
    }
}

/// Start a pending session and its tracking half when available. Game thread, once per frame.
pub fn autostart_tick() {
    let mut autostart = AUTOSTART.lock();
    if autostart.ready(recorder::is_recording() || tracking::is_recording()) {
        start(&mut autostart);
    }
    if let Some(stamp) = autostart.take_tracking(teleport::player_transform) {
        tracking::request_start_stamped(stamp);
    }
}

fn start(autostart: &mut Autostart) {
    let stamp = jc3vr_core::session::stamp();
    *STAMP.lock() = Some(stamp.clone());
    recorder::start_stamped(&stamp);
    autostart.tracking_stamp = Some(stamp.clone());
    tracing::info!("recorder: session recording: starting as {stamp}");
}

struct Autostart {
    pending: bool,
    tracking_stamp: Option<String>,
}

impl Autostart {
    const fn new() -> Self {
        Self {
            pending: cfg!(feature = "auto-recording"),
            tracking_stamp: None,
        }
    }

    fn cancel(&mut self) {
        self.pending = false;
    }

    fn take_tracking(
        &mut self,
        player_transform: impl FnOnce() -> Option<[f32; 16]>,
    ) -> Option<String> {
        if self.tracking_stamp.is_some() && player_transform().is_some() {
            self.tracking_stamp.take()
        } else {
            None
        }
    }

    fn ready(&mut self, recording: bool) -> bool {
        if !self.pending {
            return false;
        }
        self.cancel();
        !recording
    }
}

/// Drop an unlabelled take marker. Any thread.
pub fn mark() {
    markers::mark("");
}

/// The pair's state, without collecting completed writers.
pub fn status() -> SessionStatus {
    let recorder_status = recorder::status();
    SessionStatus {
        video: recorder_status.recording,
        tracking: tracking::is_recording(),
        stamp: STAMP.lock().clone(),
        tracking_error: tracking::peek_status().error,
        video_error: recorder_status.error,
    }
}

static AUTOSTART: Mutex<Autostart> = Mutex::new(Autostart::new());
static STAMP: Mutex<Option<String>> = Mutex::new(None);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_pending_matches_feature() {
        let mut autostart = Autostart::new();
        assert_eq!(autostart.ready(false), cfg!(feature = "auto-recording"));
        assert!(!autostart.ready(false));
    }

    #[test]
    fn autostart_starts_once_even_after_recording_stops() {
        let mut autostart = Autostart {
            pending: true,
            tracking_stamp: None,
        };
        assert!(autostart.ready(false));
        assert!(!autostart.ready(false));
    }

    #[test]
    fn autostart_is_cancelled_by_manual_control_or_existing_recording() {
        let mut autostart = Autostart {
            pending: true,
            tracking_stamp: None,
        };
        autostart.cancel();
        assert!(!autostart.ready(false));

        let mut autostart = Autostart {
            pending: true,
            tracking_stamp: None,
        };
        assert!(!autostart.ready(true));
        assert!(!autostart.ready(false));
    }

    #[test]
    fn tracking_waits_for_player_and_keeps_the_video_stamp() {
        let mut state = Autostart::new();
        state.cancel();
        state.tracking_stamp = Some("take".into());
        assert!(!state.ready(false));
        assert_eq!(state.take_tracking(|| None), None);
        assert_eq!(state.take_tracking(|| Some([0.0; 16])), Some("take".into()));
        assert_eq!(state.take_tracking(|| panic!("no pending tracking")), None);
    }
}
