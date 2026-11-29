//! The height the player is seen to stand at.
//!
//! The calibrated eye height and the runtime's floor disagree by a few centimetres from session to
//! session, and near vertical a few centimetres of drop are a large lean, so the standing neck
//! height is measured rather than assumed: the height that the tuning's percentile
//! ([`HeightTuning::percentile`]) of the recent level-gaze samples lie below, seeded at the
//! calibration and held within [`HeightTuning::max_drift_m`] of it, so that half a minute crouched
//! behind cover never becomes the standing height.

/// How many samples are held: half a minute of them at the shipped
/// [`HeightTuning::sample_s`].
pub const WINDOW: usize = 240;

/// How the standing height is sampled.
#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(deny_unknown_fields)
)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct HeightTuning {
    /// How often a sample is taken, seconds.
    pub sample_s: f32,
    /// How many samples are needed before the measured height replaces the calibrated one.
    ///
    /// At most [`WINDOW`]; the samples replace the seed.
    pub min_samples: usize,
    /// The furthest the measured height may stray from the calibrated one, metres. Keeps a long
    /// crouch from becoming the standing height.
    ///
    /// The seed is the calibration.
    pub max_drift_m: f32,
    /// The share of the recent samples the standing height sits above, from 0 to 1.
    pub percentile: f32,
}

/// The standing neck height.
#[derive(Debug, Clone, PartialEq)]
pub struct StandingHeight {
    seed: f32,
    /// A ring of the latest samples, the oldest at `next` once full.
    samples: [f32; WINDOW],
    count: usize,
    next: usize,
    since_sample: f32,
    reference: f32,
}

impl StandingHeight {
    /// A measure seeded at `seed`, metres over the floor.
    pub const fn new(seed: f32) -> Self {
        Self {
            seed,
            samples: [0.0; WINDOW],
            count: 0,
            next: 0,
            since_sample: 0.0,
            reference: seed,
        }
    }

    /// The seed the measure is held near.
    pub fn seed(&self) -> f32 {
        self.seed
    }

    /// The standing neck height, metres over the floor.
    pub fn reference(&self) -> f32 {
        self.reference
    }

    /// How many samples are held.
    pub fn samples(&self) -> usize {
        self.count
    }

    /// Start over from `seed`.
    pub fn reseed(&mut self, seed: f32) {
        *self = Self::new(seed);
    }

    /// Start over from where the neck stands now, held within the drift of the current seed: a
    /// recenter, taken standing upright.
    pub fn restart_at(&mut self, height: f32, tuning: &HeightTuning) {
        let seed = self.seed;
        let height = if height.is_finite() {
            height.clamp(seed - tuning.max_drift_m, seed + tuning.max_drift_m)
        } else {
            seed
        };
        *self = Self::new(seed);
        self.reference = height;
        self.push(height);
    }

    fn push(&mut self, height: f32) {
        self.samples[self.next] = height;
        self.next = (self.next + 1) % WINDOW;
        self.count = (self.count + 1).min(WINDOW);
    }

    /// Advance by `dt` seconds with the neck at `height`, taking a sample when `sample`.
    pub fn observe(&mut self, height: f32, sample: bool, dt: f32, tuning: &HeightTuning) -> f32 {
        if dt.is_finite() && dt > 0.0 {
            self.since_sample += dt;
        }
        if sample && height.is_finite() && self.since_sample >= tuning.sample_s {
            self.since_sample = 0.0;
            self.push(height);
            if self.count >= tuning.min_samples {
                let mut sorted = self.samples;
                let sorted = &mut sorted[..self.count];
                sorted.sort_by(f32::total_cmp);
                let index = ((sorted.len() - 1) as f32 * tuning.percentile).round() as usize;
                self.reference = sorted[index].clamp(
                    self.seed - tuning.max_drift_m,
                    self.seed + tuning.max_drift_m,
                );
            }
        }
        self.reference
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tuning() -> &'static HeightTuning {
        &crate::tuning::shipped().height
    }

    #[test]
    fn it_settles_on_the_upper_samples() {
        let mut height = StandingHeight::new(1.6);
        for i in 0..400 {
            // A standing head that bobs between 1.55 and 1.57.
            let h = 1.55 + 0.02 * ((i % 10) as f32 / 9.0);
            height.observe(h, true, tuning().sample_s, tuning());
        }
        assert!(
            (height.reference() - 1.568).abs() < 0.005,
            "{}",
            height.reference()
        );
    }

    #[test]
    fn a_long_crouch_stays_within_the_drift() {
        let mut height = StandingHeight::new(1.6);
        for _ in 0..400 {
            height.observe(1.1, true, tuning().sample_s, tuning());
        }
        assert!((height.reference() - (1.6 - tuning().max_drift_m)).abs() < 1e-5);
    }

    #[test]
    fn unsampled_frames_leave_it() {
        let mut height = StandingHeight::new(1.6);
        for _ in 0..400 {
            height.observe(1.0, false, tuning().sample_s, tuning());
        }
        assert_eq!(height.reference(), 1.6);
    }

    #[test]
    fn a_restart_takes_the_current_height() {
        let mut height = StandingHeight::new(1.6);
        height.restart_at(1.55, tuning());
        assert_eq!(height.reference(), 1.55);
        height.restart_at(1.0, tuning());
        assert_eq!(height.reference(), 1.6 - tuning().max_drift_m);
    }
}
