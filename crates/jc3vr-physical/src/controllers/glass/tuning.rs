//! Breaking glass's tuning, read from the shipped `data/hands/glass.toml` ([`GLASS`]): how strikes on
//! glass are measured and what they do, and how long a pane's strikes are remembered.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// Breaking glass's tuning file.
    pub static GLASS: GlassTuning = "hands/glass.toml";
}

/// How hands and guns swung into windows crack and shatter the glass.
///
/// Breaking glass's tuning file's root. Lengths are metres, speeds world metres per second, and
/// times seconds; damage is in the game's damage-point strength.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlassTuning {
    /// How fast a swing must be to damage glass and how much damage it does.
    pub strike: StrikeTuning,
    /// How long a window remembers the strikes it has taken.
    pub panes: PanesTuning,
}

impl Data for GlassTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.strike.validate()?;
        self.panes.validate()
    }
}

/// How fast a swing must be to damage glass and how much damage it does.
///
/// How strikes on glass are measured and what they do (see [`crate::controllers::glass::strike`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrikeTuning {
    /// The slowest strike that damages glass, metres per second: a deliberate punch, faster than a
    /// reach. Slower, a hand meets the window and stops at it.
    ///
    /// Speeds are world metres per second, measured from the player's own swing at its fastest
    /// within [`peak_window_s`](Self::peak_window_s).
    pub min_speed_mps: f32,
    /// How far back a swing's fastest moment may be for it to strike at that speed, seconds: an arm
    /// slows before it reaches what it punches, and in VR nothing stops it instead.
    pub(crate) peak_window_s: f32,
    /// The strike speed that does the most damage, metres per second; faster strikes do no more.
    ///
    /// At and past it a strike does [`max_damage`](Self::max_damage).
    pub full_speed_mps: f32,
    /// The damage the slowest strike that counts does to the glass, on the same scale as the cracks
    /// a bullet leaves.
    ///
    /// In the game's damage-point strength (the strength a bullet adds is on
    /// `MetaWindow::AddWindowDamagePoint`).
    pub(crate) min_damage: f32,
    /// The damage the fastest strike does to the glass, on the same scale as the slowest.
    ///
    /// The damage of a strike at [`full_speed_mps`](Self::full_speed_mps).
    pub(crate) max_damage: f32,
    /// One strike at this speed or faster brings the whole pane down.
    pub(crate) shatter_speed_mps: f32,
    /// How much damage in total brings a window down.
    ///
    /// The total of its damage points, each counted up to one, plus what blows on a point already
    /// at full strength added past it.
    pub(crate) shatter_total: f32,
    /// How long a striker waits before it strikes again, seconds, so that one swing strikes once.
    pub cooldown_s: f32,
    /// How far past the palm its sweep reaches, metres.
    pub(crate) palm_lead_m: f32,
    /// How far past the muzzle a gun's sweep reaches, metres.
    pub(crate) tip_lead_m: f32,
    /// How far ahead of the hand a pistol's muzzle is taken to be for its sweep, metres.
    ///
    /// For a gun without measured geometry, ahead of the hand's aim pose.
    pub(crate) pistol_reach_m: f32,
    /// The longest gap between two readings of a swinging hand or gun that still counts as one
    /// swing, seconds.
    pub(crate) max_gap_s: f32,
}

/// How long a window remembers the strikes it has taken.
///
/// The panes whose strikes are remembered, for the damage their point lists could not take.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PanesTuning {
    /// How long a pane's strikes are remembered after its last, seconds.
    pub(crate) memory_s: f32,
    /// The most panes whose strikes are remembered at once; the oldest is forgotten past it.
    pub max_records: usize,
}

/// The fastest any strike speed may be set to, world metres per second.
const MAX_SPEED_MPS: f32 = 1000.0;

impl StrikeTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("strike.min_speed_mps", self.min_speed_mps, MAX_SPEED_MPS)?;
        range(
            "strike.full_speed_mps",
            self.full_speed_mps,
            self.min_speed_mps,
            MAX_SPEED_MPS,
        )?;
        nonnegative("strike.peak_window_s", self.peak_window_s, 1.0)?;
        nonnegative("strike.min_damage", self.min_damage, 100.0)?;
        positive("strike.max_damage", self.max_damage, 100.0)?;
        positive(
            "strike.shatter_speed_mps",
            self.shatter_speed_mps,
            MAX_SPEED_MPS,
        )?;
        positive("strike.shatter_total", self.shatter_total, 1000.0)?;
        nonnegative("strike.cooldown_s", self.cooldown_s, 60.0)?;
        nonnegative("strike.palm_lead_m", self.palm_lead_m, 10.0)?;
        nonnegative("strike.tip_lead_m", self.tip_lead_m, 10.0)?;
        nonnegative("strike.pistol_reach_m", self.pistol_reach_m, 10.0)?;
        positive("strike.max_gap_s", self.max_gap_s, 60.0)
    }
}

impl PanesTuning {
    fn validate(&self) -> Result<(), Invalid> {
        nonnegative("panes.memory_s", self.memory_s, 86_400.0)?;
        if !(1..=4096).contains(&self.max_records) {
            return Err(Invalid(format!(
                "panes.max_records must be in [1, 4096], got {}",
                self.max_records
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(GLASS.get().validate(), Ok(()));
    }
}
