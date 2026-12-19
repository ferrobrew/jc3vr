//! Flagging a measured sample, merging flagged samples into episodes, and an episode's severity.

use crate::body_scan::{ScanConfig, measure::Measure};

/// Which signals flag a sample.
#[derive(Debug, Copy, Clone, Default, PartialEq, Eq)]
pub(crate) struct Flags {
    /// The eye's clearance is under [`ScanConfig::clip_m`], with at least
    /// [`ScanConfig::clip_view_share`] of the view looking through the body's inside.
    pub(crate) clip: bool,
    /// The obscured share is at least [`ScanConfig::obscure_share`].
    pub(crate) obscure: bool,
    /// The eye is at least [`ScanConfig::detach_m`] from the drawn head's eyes.
    pub(crate) detached: bool,
    /// The eye sits at the collar, within [`ScanConfig::collar_m`] of the upper torso's joints,
    /// with the camera facing at least [`ScanConfig::head_angle_deg`] away from the drawn head.
    pub(crate) through_head: bool,
}

impl Flags {
    pub(crate) fn of(measure: &Measure, config: &ScanConfig) -> Self {
        Self {
            clip: measure
                .clearance_m
                .is_some_and(|clearance| clearance < config.clip_m)
                && measure.inside >= config.clip_view_share,
            obscure: measure.obscured >= config.obscure_share,
            detached: measure
                .head_eye_m
                .is_some_and(|distance| distance >= config.detach_m),
            through_head: measure
                .upper_torso_m
                .is_some_and(|distance| distance <= config.collar_m)
                && measure
                    .head_angle_deg
                    .is_some_and(|angle| angle >= config.head_angle_deg),
        }
    }
}

/// How deep past the clipping threshold counts as one more unit of intensity, metres.
pub(crate) const CLIP_UNIT_M: f32 = 0.05;

/// How much of the view past the obscuring threshold counts as one more unit of intensity.
pub(crate) const OBSCURE_UNIT: f32 = 0.25;

/// The shortest duration an episode's severity is taken over, seconds: about one sample, so that a
/// single flagged sample still ranks by its intensity.
pub(crate) const MIN_DURATION_S: f64 = 1.0 / 60.0;

/// How much farther from the drawn head's eyes counts as one more unit of intensity, metres.
pub(crate) const DETACH_UNIT_M: f32 = 0.25;

/// How far from the drawn head's eyes the detached intensity stops growing, metres: a drawn body
/// stretched past the recording's range puts the eye tens of metres from it, which says no more
/// than two metres do and would bury every other episode.
pub(crate) const DETACH_CAP_M: f32 = 2.0;

/// How many more degrees of the camera's facing from the drawn head's count as one more unit of
/// intensity.
pub(crate) const HEAD_ANGLE_UNIT_DEG: f32 = 10.0;

/// A sample's intensity: one at a threshold, rising by one for each [`CLIP_UNIT_M`] deeper,
/// [`OBSCURE_UNIT`] more of the view, [`DETACH_UNIT_M`] farther from the drawn head's eyes, or
/// [`HEAD_ANGLE_UNIT_DEG`] more away from the drawn head's facing, the greatest of the flagged
/// signals; zero unflagged.
pub(crate) fn intensity(measure: &Measure, flags: Flags, config: &ScanConfig) -> f32 {
    let clip = match (flags.clip, measure.clearance_m) {
        (true, Some(clearance)) => 1.0 + (config.clip_m - clearance) / CLIP_UNIT_M,
        _ => 0.0,
    };
    let obscure = if flags.obscure {
        1.0 + (measure.obscured - config.obscure_share) / OBSCURE_UNIT
    } else {
        0.0
    };
    let detached = match (flags.detached, measure.head_eye_m) {
        (true, Some(distance)) => {
            1.0 + (distance.min(DETACH_CAP_M) - config.detach_m) / DETACH_UNIT_M
        }
        _ => 0.0,
    };
    let through_head = match (flags.through_head, measure.head_angle_deg) {
        (true, Some(angle)) => 1.0 + (angle - config.head_angle_deg) / HEAD_ANGLE_UNIT_DEG,
        _ => 0.0,
    };
    clip.max(obscure).max(detached).max(through_head)
}

/// An episode's severity, to sort by: its peak intensity times the square root of its duration in
/// seconds (at least [`MIN_DURATION_S`]), so that a long episode outranks a blip of the same depth
/// without a seven-second ragdoll burying every short clip.
pub(crate) fn severity(peak_intensity: f32, duration_s: f64) -> f32 {
    peak_intensity * duration_s.max(MIN_DURATION_S).sqrt() as f32
}

/// The episodes among samples at `times` (in time order) flagged by `flagged`: each the first and
/// last index of a run of flagged samples in which each is at most `merge_gap_s` after the flagged
/// sample before it. The unflagged samples within a run belong to it.
pub(crate) fn runs(times: &[f64], flagged: &[bool], merge_gap_s: f64) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (index, (&time, _)) in times
        .iter()
        .zip(flagged)
        .enumerate()
        .filter(|(_, (_, flagged))| **flagged)
    {
        match out.last_mut() {
            Some((_, last)) if time - times[*last] <= merge_gap_s => *last = index,
            _ => out.push((index, index)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body_scan::measure::Pitch;

    #[test]
    fn flagged_samples_merge_across_short_gaps_only() {
        let times: Vec<f64> = (0..20).map(|i| f64::from(i) * 0.05).collect();
        let mut flagged = vec![false; 20];
        for i in [2, 3, 6, 7, 13, 19] {
            flagged[i] = true;
        }
        // 3 to 6 is 0.15 s, within the gap; 7 to 13 and 13 to 19 are 0.3 s, past it.
        assert_eq!(
            runs(&times, &flagged, 0.25),
            vec![(2, 7), (13, 13), (19, 19)]
        );
        assert_eq!(runs(&times, &[false; 20], 0.25), vec![]);
        // With no gap allowed, only touching samples at the same time would merge.
        assert_eq!(runs(&times, &flagged, 0.0).len(), 6);
    }

    fn measured(clearance_m: f32, obscured: f32) -> Measure {
        Measure {
            clearance_m: Some(clearance_m),
            nearest: None,
            core_angle_deg: Some(0.0),
            obscured,
            obscured_by: None,
            inside: if clearance_m < 0.0 { 1.0 } else { 0.0 },
            pitch: Pitch {
                body_deg: None,
                camera_deg: 0.0,
                head_deg: None,
            },
            eye_model: glam::Vec3::ZERO,
            in_neck: false,
            upper_torso_m: None,
            eye_from_head: None,
            eye_in_head: None,
            head_eye_m: None,
            head_angle_deg: None,
        }
    }

    #[test]
    fn the_intensity_is_one_at_a_threshold_and_grows_past_it() {
        let config = ScanConfig::default();
        let at = |clearance, obscured| {
            let measure = measured(clearance, obscured);
            intensity(&measure, Flags::of(&measure, &config), &config)
        };
        assert_eq!(at(1.0, 0.0), 0.0);
        let clip = at(config.clip_m - CLIP_UNIT_M - 1.0e-4, 0.0);
        assert!((clip - 2.0).abs() < 1.0e-2, "{clip}");
        let obscure = at(1.0, config.obscure_share + OBSCURE_UNIT);
        assert!((obscure - 2.0).abs() < 1.0e-4, "{obscure}");
        // Both: the greater.
        let both = at(config.clip_m - 0.5 * CLIP_UNIT_M - 1.0e-4, 1.0);
        assert!(both > 3.0, "{both}");
    }

    #[test]
    fn the_detaching_and_head_signals_have_an_intensity_of_one_at_their_thresholds() {
        let config = ScanConfig::default();
        let at = |head_eye_m: f32, head_angle_deg: f32| {
            let measure = Measure {
                head_eye_m: Some(head_eye_m),
                head_angle_deg: Some(head_angle_deg),
                upper_torso_m: Some(config.collar_m),
                ..measured(1.0, 0.0)
            };
            let flags = Flags::of(&measure, &config);
            (flags, intensity(&measure, flags, &config))
        };
        let (flags, quiet) = at(config.detach_m - 0.01, config.head_angle_deg - 1.0);
        assert_eq!((flags, quiet), (Flags::default(), 0.0));
        let (flags, detached) = at(config.detach_m + DETACH_UNIT_M, 0.0);
        assert!(flags.detached && !flags.through_head);
        assert!((detached - 2.0).abs() < 1.0e-4, "{detached}");
        // A drawn body stretched far away is no more detached than two metres of it.
        let (_, far) = at(40.0, 0.0);
        let (_, capped) = at(DETACH_CAP_M, 0.0);
        assert_eq!(far, capped);
        let (flags, head) = at(0.0, config.head_angle_deg);
        assert!(flags.through_head && !flags.detached);
        assert!((head - 1.0).abs() < 1.0e-4, "{head}");
    }

    #[test]
    fn a_long_episode_outranks_a_blip_of_the_same_depth() {
        assert!(severity(2.0, 3.0) > severity(2.0, 0.1));
        assert!(severity(2.0, 0.0) > 0.0);
        assert!(severity(4.0, 0.25) > severity(1.0, 1.0));
    }
}
