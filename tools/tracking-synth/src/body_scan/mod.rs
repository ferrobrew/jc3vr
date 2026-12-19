//! `scan-body`: a recording scanned for the camera clipping into Rico's body and for his body
//! obscuring the view. See `docs/mod/testing/rerun.md` ("Scanning for the body in the view").
//!
//! Each camera sample (the active camera's tick pose, once per controller state) is placed against
//! the `Final` pose pass of the same tick ([`series`]), Rico's body built as capsules along its bones
//! ([`body`]), and measured ([`measure`]) for:
//!
//! - the eye's clearance: its least distance from the surface of a torso, leg, or upper-arm capsule,
//!   negative inside, with the nearest segment, and the share of a ray grid across the central view
//!   that looks through the body's inside;
//! - the obscured share: how much of that grid first meets the torso or the legs where looking at
//!   one's own body is not ordinary: inside it, near or above the horizon, very close to the eye, or
//!   on the torso's back;
//! - the body's pitch, the camera's, and the drawn head's, so a fix that lets the camera ride the
//!   body's pitch can be sized.
//!
//! The camera lives in the neck by design, with the head and neck not drawn around it, so an eye in
//! the neck ignores the capsules that reach into it. A sample past either threshold is flagged, and
//! flagged samples merge into episodes across short gaps ([`episodes`]); the report ([`report`])
//! lists them by severity, each with its worst sample's state and, when the take has its frame map,
//! the stream frame the video shows then.

mod body;
mod episodes;
mod geometry;
mod measure;
mod report;
mod series;

use std::cmp::Reverse;

use glam::Vec3;
use serde::Serialize;
use tracking_format::Recording;

pub use crate::body_scan::{
    body::Region,
    measure::Obscurer,
    report::{write_json, write_markdown, write_samples},
    series::{Context, Skipped},
};
use crate::{
    body_scan::{
        episodes::Flags,
        measure::{Measure, RayGrid},
        series::{Cameras, PoseSeries},
    },
    stream_map::{GameClock, ImageTimes, ShownAt, StreamMap},
};

/// The scan's thresholds and the ray grid's shape. [`Default`] gives the values the scan was
/// validated with (`docs/mod/testing/rerun.md`, "Scanning for the body in the view").
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScanConfig {
    /// The clearance under which the eye counts as clipping into the body, metres, when at least
    /// `clip_view_share` of the ray grid looks through the body's inside.
    pub clip_m: f32,
    /// The share of the ray grid that must look through the body's inside for the eye inside it
    /// to count as clipping.
    pub clip_view_share: f32,
    /// How far a ray that starts inside a capsule, or enters it within the near plane, must go on
    /// through it to see its inside, metres; a ray that leaves sooner looks straight out of the
    /// body, through a layer the near plane cuts away.
    pub inside_view_m: f32,
    /// The share of the ray grid that counts as the body obscuring the view.
    pub obscure_share: f32,
    /// The ray grid's columns and rows, evenly spread over the central view.
    pub ray_columns: usize,
    pub ray_rows: usize,
    /// How far the grid reaches either side of the camera's facing, and above and below it,
    /// degrees.
    pub ray_half_width_deg: f32,
    pub ray_half_height_deg: f32,
    /// How far a ray looks for the body, metres.
    pub ray_range_m: f32,
    /// How far below the world's horizon a ray may point and still count a hit at any range,
    /// degrees.
    pub horizon_band_deg: f32,
    /// How close to the eye a hit counts whatever the ray's direction, metres.
    pub near_hit_m: f32,
    /// How near straight back from the chest's facing the torso's surface must face for a hit on
    /// it to count whatever the ray's direction and range, degrees: the camera behind the torso.
    pub back_facing_deg: f32,
    /// The longest gap between flagged samples that one episode spans, seconds.
    pub merge_gap_s: f64,
}

/// [`ScanConfig::clip_m`]'s default: the eye inside the body. The eye just outside it, within the
/// scene's near plane (2 cm), cuts into the body only where that surface is in the view, which the
/// obscuring rays measure; on its own it flagged the upper arms and clavicles beside the eye while
/// the video showed nothing of them.
pub const CLIP_M: f32 = 0.0;

/// [`ScanConfig::clip_view_share`]'s default: a few of the grid's rays. The eye a centimetre inside
/// the collar looking up, or inside an upper arm beside the head, sees nothing of either.
pub const CLIP_VIEW_SHARE: f32 = 0.05;

/// [`ScanConfig::inside_view_m`]'s default: more than the eye's depth under the surface in the
/// clipping the reviewer saw, and more than a ray looking out of the top of the collar crosses.
pub const INSIDE_VIEW_M: f32 = 0.05;

/// [`ScanConfig::obscure_share`]'s default: about a seventh of the central view. The body pitched
/// or swung up into the view filled half of it or more in the cases the reviewer reported, and
/// ordinary play on foot reached it only in moments the video showed the body in the way.
pub const OBSCURE_SHARE: f32 = 0.15;

/// [`ScanConfig::ray_columns`]' and [`ScanConfig::ray_rows`]' defaults.
pub const RAY_COLUMNS: usize = 9;
pub const RAY_ROWS: usize = 7;

/// [`ScanConfig::ray_half_width_deg`]'s and [`ScanConfig::ray_half_height_deg`]'s defaults: the
/// middle of the headset's view, where the body in the way is hard to ignore.
pub const RAY_HALF_WIDTH_DEG: f32 = 35.0;
pub const RAY_HALF_HEIGHT_DEG: f32 = 25.0;

/// [`ScanConfig::ray_range_m`]'s default: the body's own reach from the eye to the knees.
pub const RAY_RANGE_M: f32 = 1.0;

/// [`ScanConfig::horizon_band_deg`]'s default: a little below the horizon, where the eye-line
/// lies. Looking down at one's own chest and legs puts them 30 degrees or more below it.
pub const HORIZON_BAND_DEG: f32 = 15.0;

/// [`ScanConfig::near_hit_m`]'s default: closer than the chest is to the eye looking down at it
/// (the eye is 10 to 15 cm ahead of the head bone at every speed).
pub const NEAR_HIT_M: f32 = 0.1;

/// [`ScanConfig::back_facing_deg`]'s default. From in front of the torso its back cannot be seen,
/// so a ray that meets it means the camera is behind the body.
pub const BACK_FACING_DEG: f32 = 45.0;

/// [`ScanConfig::merge_gap_s`]'s default: a few frames, so that one tumble or reel is one episode
/// while the separate moments of a ragdoll and its get-up stay apart.
pub const MERGE_GAP_S: f64 = 0.3;

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            clip_m: CLIP_M,
            clip_view_share: CLIP_VIEW_SHARE,
            inside_view_m: INSIDE_VIEW_M,
            obscure_share: OBSCURE_SHARE,
            ray_columns: RAY_COLUMNS,
            ray_rows: RAY_ROWS,
            ray_half_width_deg: RAY_HALF_WIDTH_DEG,
            ray_half_height_deg: RAY_HALF_HEIGHT_DEG,
            ray_range_m: RAY_RANGE_M,
            horizon_band_deg: HORIZON_BAND_DEG,
            near_hit_m: NEAR_HIT_M,
            back_facing_deg: BACK_FACING_DEG,
            merge_gap_s: MERGE_GAP_S,
        }
    }
}

/// The scan's result.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BodyScan {
    pub config: ScanConfig,
    /// The camera samples measured.
    pub measured: usize,
    /// The controller states that gave no measured sample, by reason.
    pub skipped: Skipped,
    /// The measured samples flagged.
    pub flagged: usize,
    /// The samples, flagged samples, and episodes of each mode, the most samples first.
    pub modes: Vec<ModeCount>,
    /// The episodes of each rule state, the most first.
    pub rule_states: Vec<RuleStateCount>,
    /// The episodes, the most severe first.
    pub episodes: Vec<Episode>,
    /// Every measured sample, for `--samples`.
    #[serde(skip)]
    pub samples: Vec<SampleRow>,
}

/// One mode's share of the scan.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModeCount {
    pub mode: String,
    pub samples: usize,
    pub flagged: usize,
    pub episodes: usize,
}

/// One rule state's episodes, by the rule state at each episode's worst sample.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleStateCount {
    pub rule_state: String,
    pub episodes: usize,
    pub clip: usize,
    pub obscure: usize,
    pub both: usize,
    /// The episodes' total duration, seconds.
    pub seconds: f64,
}

/// What flagged an episode's samples.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeKind {
    Clip,
    Obscure,
    Both,
}

impl EpisodeKind {
    pub fn name(self) -> &'static str {
        match self {
            EpisodeKind::Clip => "clip",
            EpisodeKind::Obscure => "obscure",
            EpisodeKind::Both => "both",
        }
    }
}

/// One episode: a run of flagged samples.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Episode {
    /// The first and last flagged sample's time, seconds on the recording's clock (Rerun's `t`).
    pub start_s: f64,
    pub end_s: f64,
    pub kind: EpisodeKind,
    /// The worst sample's intensity times the square root of the episode's duration in seconds,
    /// to sort by: one at a threshold, rising by one for each 5 cm deeper or quarter more of the
    /// view obscured.
    pub severity: f32,
    /// The flagged samples.
    pub flagged: usize,
    /// The least clearance over the episode's samples, metres, and the segment it was to.
    pub min_clearance_m: Option<f32>,
    pub min_clearance_segment: Option<&'static str>,
    /// The greatest obscured share over the episode's samples.
    pub peak_obscured: f32,
    /// The sample with the greatest intensity.
    pub worst: Sample,
}

impl Episode {
    pub fn duration_s(&self) -> f64 {
        self.end_s - self.start_s
    }
}

/// One measured sample, as the report gives it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sample {
    pub t_s: f64,
    pub clearance_m: Option<f32>,
    pub segment: Option<&'static str>,
    /// The angle between the camera's facing and the direction to the nearest point of that
    /// segment's axis, degrees: under 90 the eye looks into the body there.
    pub core_angle_deg: Option<f32>,
    pub obscured: f32,
    pub obscured_by: Option<Obscurer>,
    /// The share of the ray grid that looks through the inside of a torso, leg, or upper-arm
    /// capsule.
    pub inside_view: f32,
    /// The body's pitch: the spine's tilt from the world's up in the body's own sagittal plane,
    /// degrees, positive face down.
    pub body_pitch_deg: Option<f32>,
    /// The camera's pitch over the horizon, degrees, positive up.
    pub camera_pitch_deg: f32,
    /// The camera's pitch from the chest's facing (the camera's pitch plus the body's), degrees.
    pub camera_over_body_deg: Option<f32>,
    /// The drawn head bone's pitch over the horizon, degrees, positive up.
    pub head_pitch_deg: Option<f32>,
    /// The camera's pitch less the drawn head's, degrees.
    pub camera_over_head_deg: Option<f32>,
    pub context: Context,
    /// What the video shows at the sample, when the take has its frame map.
    pub video: Option<ShownAt>,
}

/// One measured sample for `--samples`, with its flags.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleRow {
    pub sample: Sample,
    pub clip: bool,
    pub obscure: bool,
    pub intensity: f32,
    /// The eye in the character's model space (+Y up, Rico facing -Z), metres.
    pub eye_model: Vec3,
    /// Whether the eye is in the neck, where the capsules around it do not count.
    pub in_neck: bool,
    /// The eye's distance from the nearest of the upper torso's joints (the spine's top, the
    /// sternum, the neck's base, and the clavicles), metres.
    pub upper_torso_m: Option<f32>,
    /// The eye less the drawn head bone, in model space, metres.
    pub eye_from_head: Option<Vec3>,
}

/// Scan `recording` with `config`; `map` is the take's stream map, when it has one, for the video's
/// time of each episode's worst sample.
pub fn scan(recording: &Recording, map: Option<&StreamMap>, config: &ScanConfig) -> BodyScan {
    let Cameras {
        samples: cameras,
        mut skipped,
    } = Cameras::new(recording);
    let poses = PoseSeries::new(recording);
    let grid = RayGrid::new(config);
    let images = map.map(|map| ImageTimes::new(map, &GameClock::new(&recording.frames)));
    let mut rows: Vec<SampleRow> = Vec::with_capacity(cameras.len());
    for camera in cameras {
        let Some(pass) = poses.at(camera.time_s) else {
            skipped.no_pose += 1;
            continue;
        };
        if !body::has_torso(pass.bones) {
            skipped.no_bones += 1;
            continue;
        }
        let measure = measure::measure(&camera.eye, pass, &grid, config);
        let flags = Flags::of(&measure, config);
        rows.push(SampleRow {
            sample: sample(camera.time_s, &measure, camera.context, images.as_ref()),
            clip: flags.clip,
            obscure: flags.obscure,
            intensity: episodes::intensity(&measure, flags, config),
            eye_model: measure.eye_model,
            in_neck: measure.in_neck,
            upper_torso_m: measure.upper_torso_m,
            eye_from_head: measure.eye_from_head,
        });
    }
    let times: Vec<f64> = rows.iter().map(|row| row.sample.t_s).collect();
    let flagged: Vec<bool> = rows.iter().map(|row| row.clip || row.obscure).collect();
    let mut found: Vec<Episode> = episodes::runs(&times, &flagged, config.merge_gap_s)
        .into_iter()
        .map(|(first, last)| episode(&rows[first..=last]))
        .collect();
    found.sort_by(|a, b| b.severity.total_cmp(&a.severity));
    BodyScan {
        config: config.clone(),
        measured: rows.len(),
        skipped,
        flagged: flagged.iter().filter(|flagged| **flagged).count(),
        modes: mode_counts(&rows, &found),
        rule_states: rule_state_counts(&found),
        episodes: found,
        samples: rows,
    }
}

fn sample(t_s: f64, measure: &Measure, context: Context, images: Option<&ImageTimes>) -> Sample {
    Sample {
        t_s,
        clearance_m: measure.clearance_m,
        segment: measure.nearest.map(|segment| segment.name),
        core_angle_deg: measure.core_angle_deg,
        obscured: measure.obscured,
        obscured_by: measure.obscured_by,
        inside_view: measure.inside,
        body_pitch_deg: measure.pitch.body_deg,
        camera_pitch_deg: measure.pitch.camera_deg,
        camera_over_body_deg: measure.pitch.camera_over_body_deg(),
        head_pitch_deg: measure.pitch.head_deg,
        camera_over_head_deg: measure.pitch.camera_over_head_deg(),
        context,
        video: images.and_then(|images| images.shown_at((t_s * 1.0e9).round() as i64)),
    }
}

/// The episode of a run of samples, which starts and ends with a flagged one.
fn episode(run: &[SampleRow]) -> Episode {
    let flagged = run.iter().filter(|row| row.clip || row.obscure);
    let (clip, obscure) = flagged
        .clone()
        .fold((false, false), |(clip, obscure), row| {
            (clip || row.clip, obscure || row.obscure)
        });
    let kind = match (clip, obscure) {
        (true, true) => EpisodeKind::Both,
        (true, false) => EpisodeKind::Clip,
        _ => EpisodeKind::Obscure,
    };
    let worst = flagged
        .clone()
        .max_by(|a, b| a.intensity.total_cmp(&b.intensity))
        .unwrap_or(&run[0]);
    let nearest = run
        .iter()
        .filter_map(|row| Some((row.sample.clearance_m?, row.sample.segment)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let (start_s, end_s) = (run[0].sample.t_s, run[run.len() - 1].sample.t_s);
    Episode {
        start_s,
        end_s,
        kind,
        severity: episodes::severity(worst.intensity, end_s - start_s),
        flagged: flagged.count(),
        min_clearance_m: nearest.map(|(clearance, _)| clearance),
        min_clearance_segment: nearest.and_then(|(_, segment)| segment),
        peak_obscured: run
            .iter()
            .map(|row| row.sample.obscured)
            .fold(0.0, f32::max),
        worst: worst.sample.clone(),
    }
}

fn mode_counts(rows: &[SampleRow], episodes: &[Episode]) -> Vec<ModeCount> {
    let mut modes: Vec<ModeCount> = Vec::new();
    let entry = |modes: &mut Vec<ModeCount>, mode: &str| -> usize {
        if let Some(index) = modes.iter().position(|count| count.mode == mode) {
            return index;
        }
        modes.push(ModeCount {
            mode: mode.to_owned(),
            samples: 0,
            flagged: 0,
            episodes: 0,
        });
        modes.len() - 1
    };
    for row in rows {
        let index = entry(&mut modes, &row.sample.context.mode);
        modes[index].samples += 1;
        modes[index].flagged += usize::from(row.clip || row.obscure);
    }
    for episode in episodes {
        let index = entry(&mut modes, &episode.worst.context.mode);
        modes[index].episodes += 1;
    }
    modes.sort_by_key(|count| Reverse(count.samples));
    modes
}

fn rule_state_counts(episodes: &[Episode]) -> Vec<RuleStateCount> {
    let mut counts: Vec<RuleStateCount> = Vec::new();
    for episode in episodes {
        let rule_state = episode
            .worst
            .context
            .rule_state
            .as_deref()
            .unwrap_or("no rule state");
        let index = match counts
            .iter()
            .position(|count| count.rule_state == rule_state)
        {
            Some(index) => index,
            None => {
                counts.push(RuleStateCount {
                    rule_state: rule_state.to_owned(),
                    episodes: 0,
                    clip: 0,
                    obscure: 0,
                    both: 0,
                    seconds: 0.0,
                });
                counts.len() - 1
            }
        };
        let count = &mut counts[index];
        count.episodes += 1;
        match episode.kind {
            EpisodeKind::Clip => count.clip += 1,
            EpisodeKind::Obscure => count.obscure += 1,
            EpisodeKind::Both => count.both += 1,
        }
        count.seconds += episode.duration_s();
    }
    counts.sort_by(|a, b| {
        b.episodes
            .cmp(&a.episodes)
            .then(b.seconds.total_cmp(&a.seconds))
    });
    counts
}
