//! The scan's reports: Markdown for reading, JSON with the same content for scripts, and a CSV of
//! every measured sample for tuning.

use std::{
    io::{self, Write},
    path::Path,
};

use serde::Serialize;

use crate::body_scan::{BodyScan, Episode, SampleRow, measure::NEAR_PLANE_M};

/// Write `scan` of the recording at `source` as Markdown: the counts by mode and by rule state,
/// then the episodes, the most severe first.
pub fn write_markdown(scan: &BodyScan, source: &Path, out: &mut impl Write) -> io::Result<()> {
    let config = &scan.config;
    writeln!(out, "# Body scan of {}\n", source.display())?;
    let kinds = |name: &str| {
        scan.episodes
            .iter()
            .filter(|episode| episode.kind.name() == name)
            .count()
    };
    writeln!(
        out,
        "{} camera samples measured, each the active camera's tick pose against the `Final` pose \
         pass of the same tick; skipped {} without a camera, {} in the loading view, {} in UI \
         mode, {} without a recent pose pass, and {} whose pass holds no torso (a drawn body \
         stretched past the recording's range). {} flagged ({:.2}%), in {} episodes: {} clip, {} \
         obscure, and {} both.\n",
        scan.measured,
        scan.skipped.no_camera,
        scan.skipped.loading_view,
        scan.skipped.ui,
        scan.skipped.no_pose,
        scan.skipped.no_bones,
        scan.flagged,
        percent(scan.flagged, scan.measured),
        scan.episodes.len(),
        kinds("clip"),
        kinds("obscure"),
        kinds("both"),
    )?;
    writeln!(
        out,
        "A sample clips when the eye's clearance from the torso, a leg, or an upper arm is under \
         {:+.3} m (negative inside) and at least {:.0}% of a {} by {} ray grid across the central {:.0} by {:.0} degrees of \
         the view looks through the body's inside (a ray that starts inside, or enters within the \
         {:.2} m near plane, and goes on through {:.2} m or more of it). It is obscured when at \
         least {:.0}% of the grid first meets the torso or a leg within {:.2} m and sees its \
         inside, points no more than {:.0} degrees below the horizon, meets it within {:.2} m of \
         the eye, or meets the torso's back (a surface facing within {:.0} degrees of straight \
         back): looking down at one's own chest and legs does none of these. The eye in the neck \
         ignores the capsules that reach into it. Flagged samples up to {:.2} s apart are one \
         episode.\n",
        config.clip_m,
        config.clip_view_share * 100.0,
        config.ray_columns,
        config.ray_rows,
        2.0 * config.ray_half_width_deg,
        2.0 * config.ray_half_height_deg,
        NEAR_PLANE_M,
        config.inside_view_m,
        config.obscure_share * 100.0,
        config.ray_range_m,
        config.horizon_band_deg,
        config.near_hit_m,
        config.back_facing_deg,
        config.merge_gap_s,
    )?;
    writeln!(out, "## By mode\n")?;
    writeln!(out, "| Mode | Samples | Flagged | Flagged % | Episodes |")?;
    writeln!(out, "|---|---|---|---|---|")?;
    for mode in &scan.modes {
        writeln!(
            out,
            "| {} | {} | {} | {:.2} | {} |",
            mode.mode,
            mode.samples,
            mode.flagged,
            percent(mode.flagged, mode.samples),
            mode.episodes
        )?;
    }
    writeln!(out, "\n## By rule state\n")?;
    writeln!(
        out,
        "The rule state at each episode's worst sample.\n\n| Rule state | Episodes | Clip | Obscure \
         | Both | Seconds |"
    )?;
    writeln!(out, "|---|---|---|---|---|---|")?;
    for state in &scan.rule_states {
        writeln!(
            out,
            "| {} | {} | {} | {} | {} | {:.2} |",
            state.rule_state, state.episodes, state.clip, state.obscure, state.both, state.seconds
        )?;
    }
    writeln!(out, "\n## Episodes, the most severe first\n")?;
    writeln!(
        out,
        "Times are seconds on the recording's clock (Rerun's `t`). The video column is the stream \
         frame the video shows at the worst sample, as `locate.py` finds it, with its time in the \
         video. Pitches are degrees at the worst sample: the body's is positive face down, the \
         camera's positive up; \"cam over body\" is the camera's pitch from the chest's facing \
         (zero when it looks where the chest faces), and \"cam over head\" the camera's less the \
         drawn head's.\n"
    )?;
    writeln!(
        out,
        "| # | Start t | End t | Seconds | Kind | Severity | Worst t | Video s (frame) | Least \
         clearance m | Segment | Peak obscured | By | Body pitch | Camera pitch | Cam over body | \
         Cam over head | Mode | Traversal | Follow | Rule state | Case |"
    )?;
    writeln!(
        out,
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"
    )?;
    for (index, episode) in scan.episodes.iter().enumerate() {
        write_episode(out, index + 1, episode)?;
    }
    Ok(())
}

/// Write `scan` of the recording at `source` as JSON: the same counts and episodes as the Markdown,
/// with the thresholds.
pub fn write_json(scan: &BodyScan, source: &Path, out: &mut impl Write) -> io::Result<()> {
    #[derive(Serialize)]
    struct Report<'a> {
        recording: String,
        #[serde(flatten)]
        scan: &'a BodyScan,
    }
    serde_json::to_writer_pretty(
        &mut *out,
        &Report {
            recording: source.display().to_string(),
            scan,
        },
    )
    .map_err(io::Error::other)?;
    writeln!(out)
}

/// Write every measured sample of `scan` as CSV, one row per sample.
pub fn write_samples(scan: &BodyScan, out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "t_s,mode,traversal,follow,rule_state,case,clearance_m,segment,core_angle_deg,obscured,obscured_by,\
         inside_view,body_pitch_deg,camera_pitch_deg,camera_over_body_deg,head_pitch_deg,\
         camera_over_head_deg,clip,obscure,intensity,stream_frame,video_s,eye_x,eye_y,eye_z,\
         in_neck,upper_torso_m,eye_from_head_x,eye_from_head_y,eye_from_head_z"
    )?;
    for SampleRow {
        sample,
        clip,
        obscure,
        intensity,
        eye_model,
        in_neck,
        upper_torso_m,
        eye_from_head,
    } in &scan.samples
    {
        let context = &sample.context;
        writeln!(
            out,
            "{:.4},{},{},{},{},{},{},{},{},{:.4},{},{:.4},{},{:.2},{},{},{},{},{},{:.3},{},{},{:.4},{:.4},\
             {:.4},{},{},{}",
            sample.t_s,
            context.mode,
            context.traversal.as_deref().unwrap_or(""),
            context.follow.as_deref().unwrap_or(""),
            csv_text(context.rule_state.as_deref()),
            csv_text(context.case.as_deref()),
            optional(sample.clearance_m, 4),
            sample.segment.unwrap_or(""),
            optional(sample.core_angle_deg, 1),
            sample.obscured,
            sample.obscured_by.map_or("", |obscurer| obscurer.name()),
            sample.inside_view,
            optional(sample.body_pitch_deg, 2),
            sample.camera_pitch_deg,
            optional(sample.camera_over_body_deg, 2),
            optional(sample.head_pitch_deg, 2),
            optional(sample.camera_over_head_deg, 2),
            u8::from(*clip),
            u8::from(*obscure),
            intensity,
            sample
                .video
                .map_or_else(String::new, |video| video.stream_frame.to_string()),
            sample
                .video
                .map_or_else(String::new, |video| format!("{:.3}", video.video_s)),
            eye_model.x,
            eye_model.y,
            eye_model.z,
            u8::from(*in_neck),
            optional(*upper_torso_m, 4),
            eye_from_head.map_or_else(
                || ",,".to_owned(),
                |offset| format!("{:.4},{:.4},{:.4}", offset.x, offset.y, offset.z)
            ),
        )?;
    }
    Ok(())
}

fn write_episode(out: &mut impl Write, number: usize, episode: &Episode) -> io::Result<()> {
    let worst = &episode.worst;
    let context = &worst.context;
    let degrees = |value: Option<f32>| value.map_or_else(|| "-".to_owned(), |v| format!("{v:+.0}"));
    writeln!(
        out,
        "| {number} | {:.2} | {:.2} | {:.2} | {} | {:.2} | {:.2} | {} | {} | {} | {:.0}% | {} | {} \
         | {:+.0} | {} | {} | {} | {} | {} | {} | {} |",
        episode.start_s,
        episode.end_s,
        episode.duration_s(),
        episode.kind.name(),
        episode.severity,
        worst.t_s,
        worst.video.map_or_else(
            || "-".to_owned(),
            |video| format!("{:.3} ({})", video.video_s, video.stream_frame)
        ),
        episode
            .min_clearance_m
            .map_or_else(|| "-".to_owned(), |clearance| format!("{clearance:+.3}")),
        episode.min_clearance_segment.unwrap_or("-"),
        episode.peak_obscured * 100.0,
        worst.obscured_by.map_or("-", |obscurer| obscurer.name()),
        degrees(worst.body_pitch_deg),
        worst.camera_pitch_deg,
        degrees(worst.camera_over_body_deg),
        degrees(worst.camera_over_head_deg),
        context.mode,
        context.traversal.as_deref().unwrap_or("-"),
        context.follow.as_deref().unwrap_or("-"),
        context.rule_state.as_deref().unwrap_or("-"),
        context.case.as_deref().unwrap_or("-"),
    )
}

fn percent(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 * 100.0 / whole as f64
    }
}

fn optional(value: Option<f32>, decimals: usize) -> String {
    value.map_or_else(String::new, |value| format!("{value:.decimals$}"))
}

/// A text field quoted for CSV when it holds a comma or a quote.
fn csv_text(value: Option<&str>) -> String {
    match value {
        Some(text) if text.contains([',', '"']) => format!("\"{}\"", text.replace('"', "\"\"")),
        Some(text) => text.to_owned(),
        None => String::new(),
    }
}
