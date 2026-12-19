//! The recording read as the scan needs it: the camera samples with the state around each, and the
//! `Final` pose passes each is placed against.
//!
//! The eye is the active camera's tick pose (`CameraState::current`), and the body is the latest
//! `Final` pass at or before the controller state that carries it: within a frame the pose pass
//! runs in the tick's update and the controller state is read after the render update, so the two
//! are the same tick. The rendered camera (`ViewState::rendered_camera`) is not used for the eye.
//! It is the camera interpolated to the render's sub-tick time, behind the tick by part of a tick
//! and, against the passes around it, by about 40 ms in all: interpolating the character's
//! transform to the rendered camera's time still puts the eye 20 to 30 cm behind the head bone at a
//! run and half a metre at 37 m/s, where the video shows the view ahead of the body; the tick pose
//! holds the eye 10 to 15 cm ahead of the head bone at every speed (`docs/mod/testing/rerun.md`,
//! "Scanning for the body in the view").

use tracking_format::{
    Recording,
    event::{EventKind, PoseStage},
    model::Pose,
};

use crate::state_names;

/// The state around a camera sample, as the report names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct Context {
    /// The mode detector's result.
    pub mode: String,
    pub traversal: Option<String>,
    /// How the view follows the body, from version 9.
    pub follow: Option<String>,
    /// The body's animation rule state, from the latest `body_state` event.
    pub rule_state: Option<String>,
    /// The procedural body's hand-over case, from the same event.
    pub case: Option<String>,
}

/// One camera sample: the eye's world pose and the state around it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CameraSample {
    pub(crate) time_s: f64,
    pub(crate) eye: Pose,
    pub(crate) context: Context,
}

/// Why a controller state gave no measured sample.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Skipped {
    /// The active camera was unreadable, or, in a recording that holds the rendered camera, no
    /// camera drew the frame.
    pub no_camera: usize,
    /// The loading view head-tracked the render camera.
    pub loading_view: usize,
    /// The mode detector said UI: a menu or the map, with the game's camera behind it.
    pub ui: usize,
    /// No `Final` pose pass recent enough to place the body.
    pub no_pose: usize,
    /// The pass holds neither the hips nor the neck's base: the drawn body stretched past the
    /// recording's range for bone positions, as the firm ragdoll once stretched it to a camera
    /// metres away, or a skeleton without them.
    pub no_bones: usize,
}

/// The camera samples of a recording, in time order, with the controller states skipped.
pub(crate) struct Cameras {
    pub(crate) samples: Vec<CameraSample>,
    pub(crate) skipped: Skipped,
}

impl Cameras {
    pub(crate) fn new(recording: &Recording) -> Self {
        // From version 9 a frame that drew no camera has no rendered camera; before it, the active
        // camera's presence is all there is.
        let rendered = recording.events.iter().any(|event| {
            matches!(&event.kind, EventKind::ControllerState(state)
                if state.view.as_ref().is_some_and(|view| view.rendered_camera.is_some()))
        });
        let mut samples: Vec<CameraSample> = Vec::new();
        let mut skipped = Skipped::default();
        let mut body: Option<(String, String)> = None;
        for event in &recording.events {
            match &event.kind {
                EventKind::BodyState(state) => {
                    body = Some((state_names::rule_label(state), state.case.to_string()));
                }
                EventKind::ControllerState(state) => {
                    let view = state.view.as_ref();
                    let camera = view.and_then(|view| view.camera.as_ref());
                    let drew = !rendered || view.is_some_and(|view| view.rendered_camera.is_some());
                    let (Some(camera), true) = (camera, drew) else {
                        skipped.no_camera += 1;
                        continue;
                    };
                    if view.is_some_and(|view| view.loading_view) {
                        skipped.loading_view += 1;
                        continue;
                    }
                    if state.mode == UI_MODE {
                        skipped.ui += 1;
                        continue;
                    }
                    let time_s = event.time_ns as f64 / 1.0e9;
                    if samples.last().is_some_and(|last| last.time_s > time_s) {
                        continue;
                    }
                    samples.push(CameraSample {
                        time_s,
                        eye: camera.current,
                        context: Context {
                            mode: state.mode.to_string(),
                            traversal: state.traversal.as_deref().map(str::to_owned),
                            follow: view
                                .and_then(|view| view.follow.as_ref())
                                .map(|follow| follow.mode.to_string()),
                            rule_state: body.as_ref().map(|(rule, _)| rule.clone()),
                            case: body.as_ref().map(|(_, case)| case.clone()),
                        },
                    });
                }
                _ => {}
            }
        }
        Self { samples, skipped }
    }
}

/// The mode detector's name for UI mode.
const UI_MODE: &str = "ui";

/// One `Final` pose pass.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pass<'a> {
    pub(crate) time_s: f64,
    /// The character's model-to-world transform the pass ran under.
    pub(crate) character: Pose,
    pub(crate) bones: &'a [Option<Pose>],
}

/// The oldest the latest pass may be for a camera sample to be placed against it, seconds: a pass
/// runs every frame the game ticks, so an older one is a stall or a pause, after which the camera's
/// tick is not the pass's.
pub(crate) const MAX_POSE_AGE_S: f64 = 0.05;

/// The `Final` pose passes of a recording, in time order.
pub(crate) struct PoseSeries<'a> {
    passes: Vec<Pass<'a>>,
}

impl<'a> PoseSeries<'a> {
    pub(crate) fn new(recording: &'a Recording) -> Self {
        let mut passes: Vec<Pass<'a>> = Vec::new();
        for event in &recording.events {
            let EventKind::Pose(sample) = &event.kind else {
                continue;
            };
            if sample.stage != PoseStage::Final {
                continue;
            }
            let time_s = event.time_ns as f64 / 1.0e9;
            if passes.last().is_some_and(|last| last.time_s >= time_s) {
                continue;
            }
            passes.push(Pass {
                time_s,
                character: sample.character,
                bones: &sample.bones,
            });
        }
        Self { passes }
    }

    #[cfg(test)]
    pub(crate) fn from_passes(passes: Vec<Pass<'a>>) -> Self {
        Self { passes }
    }

    /// The pass of the tick a controller state read at `time_s` carries: the latest at or before
    /// it, when it is no older than [`MAX_POSE_AGE_S`].
    pub(crate) fn at(&self, time_s: f64) -> Option<&Pass<'a>> {
        let index = self
            .passes
            .partition_point(|pass| pass.time_s <= time_s)
            .checked_sub(1)?;
        let pass = &self.passes[index];
        (time_s - pass.time_s <= MAX_POSE_AGE_S).then_some(pass)
    }
}

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec3};

    use super::*;

    fn pass(time_s: f64, x: f32) -> Pass<'static> {
        Pass {
            time_s,
            character: Pose {
                position: Vec3::new(x, 0.0, 0.0),
                orientation: Quat::IDENTITY,
            },
            bones: &[],
        }
    }

    #[test]
    fn a_sample_takes_the_latest_pass_at_or_before_it() {
        let series = PoseSeries::from_passes(vec![pass(1.0, 0.0), pass(1.013, 0.4)]);
        // The controller state read after the second pass's tick is placed against it, not
        // against a blend: the camera's tick pose is that tick's.
        assert_eq!(series.at(1.02).unwrap().character.position.x, 0.4);
        assert_eq!(series.at(1.013).unwrap().character.position.x, 0.4);
        assert_eq!(series.at(1.012).unwrap().character.position.x, 0.0);
    }

    #[test]
    fn a_sample_after_a_stall_or_before_the_first_pass_has_no_body() {
        let series = PoseSeries::from_passes(vec![pass(1.0, 0.0), pass(1.5, 1.0)]);
        assert!(series.at(1.04).is_some());
        assert!(series.at(1.2).is_none());
        assert!(series.at(0.99).is_none());
    }
}
