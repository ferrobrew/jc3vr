//! Offline tools for tracking recordings (`.jc3trk`), and synthetic recordings written from scripted
//! head and controller paths rather than recorded in a headset, so the body rig can be tested without
//! anyone wearing one. See `docs/mod/testing/recorder.md`.
//!
//! - [`track`] is a keyframed scalar eased between its keys.
//! - [`script`] describes what a synthetic player does as tracks of the body and the controllers.
//! - [`scripts`] holds the built-in scripts.
//! - [`rig`] poses a 1.8 m player's body from the tracks and reads the head and grips off it.
//! - [`inputs`] turns the controller tracks into the raw inputs and digital state of an Index
//!   controller.
//! - [`schema`] reads the payload's semantic action schema, which the semantic states index.
//! - [`synth`] samples a script into a recording, frame by frame.
//! - [`dump`] prints a recording's frames and events.
//! - [`state_names`] decodes a body rule state's hash through the repository's name table when an
//!   old recording has no name recorded.
//! - [`estimate`] runs a learned body estimator (EgoPoser) over a recording.
//! - [`rig_eval`] runs the grounded body rig over a recording.
//! - [`rerun_export`] writes a recording as a Rerun recording, with the `rerun` feature.
//! - [`stream_map`] places a take's stream frames on the recording's clock through `frame_map.jsonl`.
//! - [`view_scan`] scans a take's video for flashes and checks the camera against Rico's head.
//! - [`body_scan`] scans a recording for the camera clipping into Rico's body and for his body
//!   obscuring the view.
//! - [`gait_eval`] replays the stick gait over a recording's stick windows and over synthetic
//!   travel, against the forward clip.

pub mod body_scan;
pub mod dump;
pub mod estimate;
pub mod gait_eval;
pub mod inputs;
#[cfg(feature = "rerun")]
pub mod rerun_export;
pub mod rig;
pub mod rig_eval;
pub mod schema;
pub mod script;
pub mod scripts;
pub(crate) mod state_names;
pub mod stream_map;
pub mod synth;
pub mod track;
pub mod view_scan;

use crate::{
    schema::Schema,
    script::Script,
    synth::{Options, SynthError},
};

/// The bytes of `script`'s recording, sampled with `options` against the payload's schema.
pub fn generate(script: &Script, options: Options) -> Result<Vec<u8>, SynthError> {
    let schema = Schema::payload()?;
    Ok(synth::encode(&synth::recording(script, options, &schema)?))
}

#[cfg(test)]
mod tests;
