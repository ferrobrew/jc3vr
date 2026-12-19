//! A replayed stretch as a Rerun recording: the root, the facing, the travel, the head, and the
//! proposed legs, with today's ankles and legs (the forward clip as drawn) beside the proposed
//! ankles and a two-bone sketch of the proposed legs, and the gait's turn, twist, and holder as
//! scalars and log lines.
//!
//! Everything is logged on the `recording` timeline, seconds on the recording's clock, as
//! `export-rerun` logs, in the game's world with Y up less an origin at the stretch's first root.

use std::{fmt, path::Path};

use body_rig::{
    math::{
        Side,
        angle::{direction, right},
        two_bone::middle_joint,
    },
    stick_gait::{Handover, Holder},
};
use glam::{Quat, Vec3};
use rerun::{
    Arrows3D, Color, LineStrips3D, Points3D, RecordingStream, RecordingStreamBuilder, Rgba32,
    Scalars, TextDocument, TextLog, ViewCoordinates,
};

use crate::gait_eval::{GaitEval, measure::Row};

/// Why the export failed.
#[derive(Debug)]
pub enum ExportError {
    /// No replayed frame lies in the stretch.
    EmptyRange { from_s: f64, to_s: f64 },
    /// Rerun refused to open the output or to log.
    Rerun(rerun::RecordingStreamError),
    /// The output could not be flushed to disk.
    Flush(rerun::sink::SinkFlushError),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "gait-eval: the Rerun export: ")?;
        match self {
            ExportError::EmptyRange { from_s, to_s } => write!(
                f,
                "no stick window's replay lies between t {from_s:.2} and {to_s:.2}"
            ),
            ExportError::Rerun(error) => write!(f, "{error}"),
            ExportError::Flush(error) => write!(f, "could not flush the output: {error}"),
        }
    }
}

impl std::error::Error for ExportError {}

impl From<rerun::RecordingStreamError> for ExportError {
    fn from(error: rerun::RecordingStreamError) -> Self {
        ExportError::Rerun(error)
    }
}

/// Write the replayed frames from `from_s` to `to_s` to `out`.
pub fn export(eval: &GaitEval, from_s: f64, to_s: f64, out: &Path) -> Result<(), ExportError> {
    let rows: Vec<&Row> = eval
        .replays
        .iter()
        .flat_map(|replay| &replay.rows)
        .filter(|row| (from_s..=to_s).contains(&row.time_s))
        .collect();
    let Some(first) = rows.first() else {
        return Err(ExportError::EmptyRange { from_s, to_s });
    };
    let origin = first.root.round();
    let rec = RecordingStreamBuilder::new(APPLICATION_ID)
        .recording_name(format!("stick gait {from_s:.1}-{to_s:.1} s"))
        .save(out)?;
    rec.log_static("world", &ViewCoordinates::RIGHT_HAND_Y_UP())?;
    rec.log_static(
        "about",
        &TextDocument::from_markdown(format!(
            "# The stick gait, t {from_s:.2} to {to_s:.2}\n\n\
             `world` is the game's world, Y up, less the origin ({:.0}, {:.0}, {:.0}).\n\n\
             - Red: today's ankles and legs, the forward clip as drawn.\n\
             - Green: the proposed ankles and a two-bone sketch of the proposed legs.\n\
             - Arrows: the facing (grey), the proposed legs (green), the travel (yellow), and the \
             head (blue).\n\
             - `gait/*`: the travel and the legs' turn from the facing, the twist and the neck's \
             share, degrees, and how many feet the stepper holds.\n",
            origin.x, origin.y, origin.z
        )),
    )?;
    let mut last_holder = None;
    for row in rows {
        log_row(&rec, row, origin, &mut last_holder)?;
    }
    rec.flush_blocking().map_err(ExportError::Flush)
}

const APPLICATION_ID: &str = "jc3vr_stick_gait";
const TIMELINE: &str = "recording";

const TODAY: Color = Color(Rgba32::from_rgb(230, 70, 60));
const PROPOSED: Color = Color(Rgba32::from_rgb(70, 210, 90));
const FACING: Color = Color(Rgba32::from_rgb(170, 170, 170));
const TRAVEL: Color = Color(Rgba32::from_rgb(240, 210, 60));
const HEAD: Color = Color(Rgba32::from_rgb(80, 140, 255));

/// The sketch's thigh and shin, metres, and the hips' height and half-width when the pose has
/// none.
const THIGH_M: f32 = 0.46;
const SHIN_M: f32 = 0.44;
const HIP_HEIGHT_M: f32 = 0.95;
const HIP_HALF_M: f32 = 0.1;

fn log_row(
    rec: &RecordingStream,
    row: &Row,
    origin: Vec3,
    last_holder: &mut Option<Holder>,
) -> Result<(), rerun::RecordingStreamError> {
    rec.set_duration_secs(TIMELINE, row.time_s);
    let at = |p: Vec3| (p - origin).to_array();
    let output = &row.output;
    let flat = |yaw: f32, length: f32| (direction(yaw) * length).to_array();
    let base = at(row.root + Vec3::Y * 0.02);
    rec.log("world/root", &Points3D::new([base]).with_radii([0.04]))?;
    rec.log(
        "world/facing",
        &Arrows3D::from_vectors([flat(row.facing, 0.5)])
            .with_origins([base])
            .with_colors([FACING]),
    )?;
    rec.log(
        "world/legs",
        &Arrows3D::from_vectors([flat(output.legs, 0.6)])
            .with_origins([base])
            .with_colors([PROPOSED]),
    )?;
    rec.log(
        "world/travel",
        &Arrows3D::from_vectors([[row.velocity.x * 0.25, 0.0, row.velocity.y * 0.25]])
            .with_origins([base])
            .with_colors([TRAVEL]),
    )?;
    rec.log(
        "world/head",
        &Arrows3D::from_vectors([flat(row.head, 0.4)])
            .with_origins([at(row.root + Vec3::Y * 1.6)])
            .with_colors([HEAD]),
    )?;

    rec.log(
        "world/today/ankles",
        &Points3D::new(row.today.map(at))
            .with_radii([0.035])
            .with_colors([TODAY]),
    )?;
    if let Some(hips) = row.hips {
        rec.log(
            "world/today/legs",
            &LineStrips3D::new(
                Side::BOTH.map(|side| [at(hips[side.index()]), at(row.today[side.index()])]),
            )
            .with_colors([TODAY]),
        )?;
    }

    let turned = Quat::from_rotation_y(output.clip_turn);
    let hips = match row.hips {
        Some(hips) => hips.map(|hip| row.root + turned * (hip - row.root)),
        None => Side::BOTH.map(|side| {
            let across = right(output.legs) * (side.across() * HIP_HALF_M);
            row.root + Vec3::new(across.x, HIP_HEIGHT_M, across.y)
        }),
    };
    let legs = Side::BOTH.map(|side| {
        let i = side.index();
        let knee = middle_joint(hips[i], output.ankles[i], THIGH_M, SHIN_M, output.knees[i])
            .unwrap_or((hips[i] + output.ankles[i]) * 0.5);
        [at(hips[i]), at(knee), at(output.ankles[i])]
    });
    rec.log(
        "world/proposed/ankles",
        &Points3D::new(output.ankles.map(at))
            .with_radii([0.035])
            .with_colors([PROPOSED]),
    )?;
    rec.log(
        "world/proposed/legs",
        &LineStrips3D::new(legs).with_colors([PROPOSED]),
    )?;

    for (path, value) in [
        ("gait/travel_deg", output.travel.to_degrees()),
        ("gait/clip_turn_deg", output.clip_turn.to_degrees()),
        ("gait/twist_deg", output.twist.total.to_degrees()),
        ("gait/neck_deg", output.twist.neck.to_degrees()),
        (
            "gait/stepper_feet",
            output.stepper_feet.iter().filter(|held| **held).count() as f32,
        ),
        ("gait/speed_mps", output.speed),
    ] {
        rec.log(path, &Scalars::single(f64::from(value)))?;
    }
    let holder = output.holder();
    if *last_holder != Some(holder) {
        rec.log(
            "gait/log",
            &TextLog::new(format!(
                "{} holds the feet ({} band)",
                holder.label(),
                output.band.label()
            )),
        )?;
        *last_holder = Some(holder);
    }
    if let Some(handover) = output.handover {
        let text = match handover {
            Handover::Engaged => "the stepper engages",
            Handover::Released => "the stepper releases",
        };
        rec.log("gait/log", &TextLog::new(text))?;
    }
    Ok(())
}
