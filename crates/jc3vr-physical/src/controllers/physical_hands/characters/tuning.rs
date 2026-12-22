//! The tuning of what the hands do to characters and with the vehicles they ride, read from the
//! shipped `data/hands/character_grips.toml` ([`CHARACTERS`]): the grips on characters
//! ([`crate::controllers::physical_hands::characters`]), the stunt positions
//! ([`crate::controllers::physical_hands::stunt`]), and the held objects' impacts
//! ([`crate::controllers::physical_hands::impacts`]).

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
    published::Window,
};
use serde::Deserialize;

use crate::controllers::physical_hands::stunt::solve::Tuning as TrackerTuning;

jc3vr_core::data_file! {
    /// The characters' tuning file.
    pub static CHARACTERS: CharactersTuning = "hands/character_grips.toml";
}

/// How the hands grab, yank, and throw characters, hold on to vehicles in stunt positions, and hit
/// things with held objects.
///
/// The root of the characters' tuning file. Lengths are metres, masses kilograms, angles degrees,
/// times seconds or, where the key says so, milliseconds, and impulses newton seconds.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharactersTuning {
    /// How a hand grabs, yanks, topples, and drags a character, and reaches into a vehicle to
    /// pull its driver out.
    pub characters: CharacterGripTuning,
    /// How the hands hold on while standing on a vehicle or hanging from a helicopter.
    pub stunt: StuntTuning,
    /// What happens when a held object hits something: the strike, the damage, and the feedback.
    pub impacts: ImpactsTuning,
}

/// How a hand grabs, yanks, topples, and drags a character, and reaches into a vehicle to pull its
/// driver out.
///
/// See [`crate::controllers::physical_hands::characters`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterGripTuning {
    /// How far a hand gripping a character must pull away from its grab point to yank, metres of
    /// the player's hand.
    pub yank_m: f32,
    /// How hard a yank throws a hostile character, as a share of the punch that knocks a character
    /// down; one and above knocks the character down.
    ///
    /// The share is of [`HandHitsTuning::knockdown_impulse_ns`].
    ///
    /// [`HandHitsTuning::knockdown_impulse_ns`]: crate::controllers::physical_hands::physics::HandHitsTuning::knockdown_impulse_ns
    pub(crate) yank_strength: f32,
    /// How long after a yank the hand looks for the fallen character's body to hold, seconds of game
    /// time, so slow motion gives it longer.
    pub(crate) regrip_s: f32,
    /// How long a hand waits for a toppled character to go limp before trying again, seconds of game
    /// time.
    ///
    /// The hit reaction's ragdoll is under way well before this when it comes.
    pub(crate) ragdoll_retry_after_s: f32,
    /// The slowest hand that shoves a character it lets go of, metres per second.
    pub(crate) shove_min_speed_mps: f32,
    /// How hard a grip throws a standing character off their feet, as a share of the punch that
    /// knocks a character down. Just past one makes them fall where the hand holds them rather
    /// than fly off.
    pub(crate) topple_strength: f32,
    /// How much harder a hand pulls a limp character than a loose object, as a multiple of the
    /// hand's strength.
    ///
    /// The hand drags the whole body by one of its bones, and the rest hangs
    /// from that bone by the ragdoll's own constraints, so the pull must move the whole body's mass
    /// rather than the bone's. Scoped to ragdolls: every other hold keeps the hand's own strength.
    pub(crate) ragdoll_carry_strength: f32,
    /// How fast a held limp character's flailing dies down, per second. Higher makes the body
    /// hang stiller.
    pub(crate) held_ragdoll_damping_per_s: f32,
    /// How far open a vehicle's door must stand for a hand to reach in for the driver, degrees.
    pub(crate) hijack_min_open_deg: f32,
    /// How far from the palm an open vehicle door may be for the hand to reach in through it,
    /// metres of the player's hand.
    pub(crate) hijack_door_reach_m: f32,
    /// The shortest stretch of a hand's way in through a broken vehicle window that is checked for
    /// obstacles, metres.
    ///
    /// The way in through a pane the glass brought down is cast in legs; a shorter leg has no
    /// direction to cast along.
    pub(crate) min_pane_leg_m: f32,
    /// How the hands pull a held limp character as a whole: one hand drags one along the ground,
    /// and two hands lift and carry one.
    pub(crate) pull: RagdollPullTuning,
    /// How an occupant pulled out of a seat gets past the vehicle.
    pub(crate) leaving: LeavingTuning,
}

/// How an occupant pulled out of a seat gets past the vehicle.
///
/// While a hand holds them they pass through it, until they are clear of it
/// ([`crate::controllers::physical_hands::characters::leaving`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LeavingTuning {
    /// How long after the hand lets go of an occupant still inside the vehicle they collide with it
    /// again, seconds. Too long and they sink through the floor.
    pub(crate) let_go_s: f32,
    /// The gap every part of the occupant must have from the vehicle to count as clear of it,
    /// metres.
    pub(crate) clear_m: f32,
}

/// How the hands pull a held limp character as a whole: one hand drags one along the ground, and
/// two hands lift and carry one.
///
/// See [`crate::controllers::physical_hands::characters::pull`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RagdollPullTuning {
    /// The strongest pull of one hand on a held limp character, newtons. Two hands pull twice as
    /// hard.
    ///
    /// The pull moves the whole body, so it must outpull the friction of a soldier lying on the
    /// ground, about his weight at most, with some to spare to get him moving.
    pub(crate) force_n: f32,
    /// The heaviest limp character one hand lifts clear of the ground, kilograms. Two hands lift
    /// twice as much, so below a soldier's weight one hand drags a soldier and two hands carry one.
    ///
    /// One hand still lifts the end it holds with this much, so a dragged body's shoulders rise
    /// toward the hand while its legs trail on the ground.
    pub(crate) lift_kg: f32,
    /// How briskly a held body follows the hand, as the rate it would sway at on a spring, hertz.
    /// Higher follows the hand more closely and feels lighter.
    pub(crate) frequency_hz: f32,
    /// How much of that sway the pull damps: at one the body follows the hand without
    /// overshooting it, and below one it swings past.
    pub(crate) damping_ratio: f32,
    /// The share of the pull that every part of the body takes alike, by its weight, `0..=1`. The
    /// rest goes to the parts near the hands, so the held end leads and the far end trails or
    /// hangs.
    ///
    /// The whole of it on the parts near the hand would ask the ragdoll's own constraints to pass
    /// the pull on to the rest within a step, which they do not, and the body would stretch.
    pub(crate) spread: f32,
    /// How far from a hand its extra share of the pull falls to about a third, metres.
    pub(crate) falloff_m: f32,
}

/// How the hands hold on while standing on a vehicle or hanging from a helicopter.
///
/// See [`crate::controllers::physical_hands::stunt`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StuntTuning {
    /// When a mantle onto a vehicle's roof puts the player in its stunt position, and when open
    /// hands let go of a helicopter.
    pub tracker: TrackerTuning,
    /// How long the latest reading of the player's stunt position stays current, milliseconds.
    ///
    /// The reading is the last input tick's.
    pub(crate) reading_stale_after_ms: u64,
    /// How long the latest check of whether the game is moving the player stays current,
    /// milliseconds.
    ///
    /// The observation is the last input tick's.
    pub(crate) observation_stale_after_ms: u64,
    /// The longest frame counted toward a grip's timing, seconds, so that a hitch or a pause does
    /// not count as a held grip or an open one.
    pub(crate) max_tick_s: f32,
    /// The weakest controller buzz a hand hanging from a helicopter feels, as a share of the
    /// strongest, `0..=1`.
    pub(crate) min_strain: f32,
    /// The thickness of a helicopter's skid that the fingers close round, metres.
    pub(crate) skid_diameter_m: f32,
    /// The helicopter speed at which a hanging hand's controller buzz is strongest, metres per
    /// second.
    pub(crate) hold_full_speed_mps: f32,
}

impl StuntTuning {
    /// [`reading_stale_after_ms`](Self::reading_stale_after_ms) as a freshness window.
    pub(crate) fn reading_stale_after(&self) -> Window {
        Window::from_millis(self.reading_stale_after_ms)
    }

    /// [`observation_stale_after_ms`](Self::observation_stale_after_ms) as a freshness window.
    pub(crate) fn observation_stale_after(&self) -> Window {
        Window::from_millis(self.observation_stale_after_ms)
    }
}

/// What happens when a held object hits something: the strike, the damage, and the feedback.
///
/// See [`crate::controllers::physical_hands::impacts`].
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImpactsTuning {
    /// How long the record of what each hand holds, and a hit waiting to be handled, stay current,
    /// milliseconds.
    ///
    /// These are the holders the pickup published and the contacts queued for delivery.
    pub stale_after_ms: u64,
    /// How long a held object's hit keeps holding it back from following the hand, milliseconds.
    pub(crate) contact_freshness_ms: u64,
    /// The most hits waiting to be handled at once; more are dropped.
    pub(crate) max_queued: usize,
    /// The most recent hits remembered for holding back a held object; the oldest goes first.
    pub(crate) max_recent_contacts: usize,
    /// The most hits remembered as handed to the game's own impact handling; the oldest goes
    /// first.
    pub(crate) max_native_hits: usize,
    /// The most recent pairs of struck objects remembered so that one hit does not strike twice;
    /// the oldest goes first.
    pub(crate) max_struck_pairs: usize,
    /// The most hits whose objects are kept alive until they are handled; more are ignored.
    pub(crate) max_retained: usize,
    /// How hard a deliberate swing of a held object strikes what it hits.
    pub strike: StrikeTuning,
    /// How much damage a held object's strike deals to what it hits.
    pub(crate) object_damage: ObjectDamageTuning,
    /// How strongly the controller buzzes and the game sounds when a held object touches
    /// something.
    pub feedback: FeedbackTuning,
}

impl ImpactsTuning {
    /// [`stale_after_ms`](Self::stale_after_ms) as a freshness window.
    pub fn stale_after(&self) -> Window {
        Window::from_millis(self.stale_after_ms)
    }

    /// [`contact_freshness_ms`](Self::contact_freshness_ms) as a freshness window.
    pub(crate) fn contact_freshness(&self) -> Window {
        Window::from_millis(self.contact_freshness_ms)
    }
}

/// How hard a deliberate swing of a held object strikes what it hits.
///
/// An intentional strike with a held object: the bounded momentum it deals.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrikeTuning {
    /// The slowest a held object may hit something and still strike it, metres per second.
    ///
    /// The speed is the contact point's closing speed on the target, by its own motion and
    /// relative to the target's.
    pub min_speed_mps: f32,
    /// The lightest a held object counts as when it strikes, kilograms.
    pub(crate) min_mass_kg: f32,
    /// The heaviest a held object counts as when it strikes, kilograms.
    pub(crate) max_mass_kg: f32,
    /// The fastest a strike counts as, metres per second.
    pub max_speed_mps: f32,
    /// The strongest strike, newton seconds.
    pub(crate) max_impulse_ns: f32,
    /// The weakest strike dealt, newton seconds.
    pub(crate) min_impulse_ns: f32,
    /// How long the same two objects cannot strike each other again, seconds.
    pub(crate) repeat_s: f64,
}

/// How much damage a held object's strike deals to what it hits.
///
/// The game's own impact damage a strike deals.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ObjectDamageTuning {
    /// The weakest strike that deals damage, newton seconds.
    pub(crate) min_impulse_ns: f32,
    /// The health points dealt per newton second.
    pub(crate) health_per_ns: f32,
    /// The most health points one strike deals.
    pub max_health: f32,
}

/// How strongly the controller buzzes and the game sounds when a held object touches something.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedbackTuning {
    /// The slowest a held object may touch something and still give feedback, metres per second.
    pub min_speed_mps: f32,
    /// The fastest a touch counts as, metres per second.
    pub max_speed_mps: f32,
    /// The lightest a held object counts as for feedback, kilograms.
    pub(crate) min_mass_kg: f32,
    /// The heaviest a held object counts as for feedback, kilograms.
    pub(crate) max_mass_kg: f32,
    /// The momentum that gives the strongest feedback, newton seconds. Lower makes light touches
    /// stronger.
    pub(crate) full_momentum_ns: f32,
    /// The weakest feedback given, as a share of the strongest, `0..=1`.
    pub min_share: f32,
    /// The shortest time between two feedbacks of one hand, seconds.
    pub(crate) repeat_s: f64,
}

impl Data for CharactersTuning {
    fn validate(&self) -> Result<(), Invalid> {
        self.characters.validate()?;
        self.stunt.validate()?;
        self.impacts.validate()
    }
}

impl CharacterGripTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("characters.yank_m", self.yank_m, 5.0)?;
        nonnegative("characters.yank_strength", self.yank_strength, 100.0)?;
        nonnegative("characters.regrip_s", self.regrip_s, 60.0)?;
        nonnegative(
            "characters.ragdoll_retry_after_s",
            self.ragdoll_retry_after_s,
            60.0,
        )?;
        nonnegative(
            "characters.shove_min_speed_mps",
            self.shove_min_speed_mps,
            100.0,
        )?;
        nonnegative("characters.topple_strength", self.topple_strength, 100.0)?;
        positive("characters.min_pane_leg_m", self.min_pane_leg_m, 1.0)?;
        nonnegative(
            "characters.ragdoll_carry_strength",
            self.ragdoll_carry_strength,
            100.0,
        )?;
        nonnegative(
            "characters.held_ragdoll_damping_per_s",
            self.held_ragdoll_damping_per_s,
            1000.0,
        )?;
        range(
            "characters.hijack_min_open_deg",
            self.hijack_min_open_deg,
            0.0,
            180.0,
        )?;
        nonnegative(
            "characters.hijack_door_reach_m",
            self.hijack_door_reach_m,
            10.0,
        )?;
        self.pull.validate()?;
        nonnegative("characters.leaving.let_go_s", self.leaving.let_go_s, 10.0)?;
        nonnegative("characters.leaving.clear_m", self.leaving.clear_m, 5.0)
    }
}

impl RagdollPullTuning {
    fn validate(&self) -> Result<(), Invalid> {
        positive("characters.pull.force_n", self.force_n, 100_000.0)?;
        nonnegative("characters.pull.lift_kg", self.lift_kg, 10_000.0)?;
        positive("characters.pull.frequency_hz", self.frequency_hz, 20.0)?;
        range(
            "characters.pull.damping_ratio",
            self.damping_ratio,
            0.0,
            4.0,
        )?;
        range("characters.pull.spread", self.spread, 0.0, 1.0)?;
        positive("characters.pull.falloff_m", self.falloff_m, 10.0)
    }
}

impl StuntTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let tracker = &self.tracker;
        nonnegative("stunt.tracker.roof_offer_m", tracker.roof_offer_m, 10.0)?;
        nonnegative(
            "stunt.tracker.release_grace_s",
            tracker.release_grace_s,
            10.0,
        )?;
        nonnegative("stunt.tracker.retry_s", tracker.retry_s, 60.0)?;
        nonnegative(
            "stunt.tracker.let_go_timeout_s",
            tracker.let_go_timeout_s,
            60.0,
        )?;
        milliseconds("stunt.reading_stale_after_ms", self.reading_stale_after_ms)?;
        milliseconds(
            "stunt.observation_stale_after_ms",
            self.observation_stale_after_ms,
        )?;
        positive("stunt.max_tick_s", self.max_tick_s, 10.0)?;
        range("stunt.min_strain", self.min_strain, 0.0, 1.0)?;
        positive("stunt.skid_diameter_m", self.skid_diameter_m, 1.0)?;
        positive(
            "stunt.hold_full_speed_mps",
            self.hold_full_speed_mps,
            1000.0,
        )
    }
}

impl ImpactsTuning {
    fn validate(&self) -> Result<(), Invalid> {
        milliseconds("impacts.stale_after_ms", self.stale_after_ms)?;
        milliseconds("impacts.contact_freshness_ms", self.contact_freshness_ms)?;
        count("impacts.max_queued", self.max_queued)?;
        count("impacts.max_recent_contacts", self.max_recent_contacts)?;
        count("impacts.max_native_hits", self.max_native_hits)?;
        count("impacts.max_struck_pairs", self.max_struck_pairs)?;
        count("impacts.max_retained", self.max_retained)?;

        let strike = &self.strike;
        nonnegative("impacts.strike.min_speed_mps", strike.min_speed_mps, 100.0)?;
        positive("impacts.strike.max_mass_kg", strike.max_mass_kg, 1.0e6)?;
        positive(
            "impacts.strike.min_mass_kg",
            strike.min_mass_kg,
            strike.max_mass_kg,
        )?;
        nonnegative("impacts.strike.max_speed_mps", strike.max_speed_mps, 1000.0)?;
        positive(
            "impacts.strike.max_impulse_ns",
            strike.max_impulse_ns,
            1.0e6,
        )?;
        nonnegative(
            "impacts.strike.min_impulse_ns",
            strike.min_impulse_ns,
            strike.max_impulse_ns,
        )?;
        seconds("impacts.strike.repeat_s", strike.repeat_s)?;

        let damage = &self.object_damage;
        nonnegative(
            "impacts.object_damage.min_impulse_ns",
            damage.min_impulse_ns,
            1.0e6,
        )?;
        nonnegative(
            "impacts.object_damage.health_per_ns",
            damage.health_per_ns,
            1000.0,
        )?;
        range(
            "impacts.object_damage.max_health",
            damage.max_health,
            1.0,
            f32::from(i16::MAX),
        )?;

        let feedback = &self.feedback;
        nonnegative(
            "impacts.feedback.max_speed_mps",
            feedback.max_speed_mps,
            1000.0,
        )?;
        nonnegative(
            "impacts.feedback.min_speed_mps",
            feedback.min_speed_mps,
            feedback.max_speed_mps,
        )?;
        positive("impacts.feedback.max_mass_kg", feedback.max_mass_kg, 1.0e6)?;
        positive(
            "impacts.feedback.min_mass_kg",
            feedback.min_mass_kg,
            feedback.max_mass_kg,
        )?;
        positive(
            "impacts.feedback.full_momentum_ns",
            feedback.full_momentum_ns,
            1.0e6,
        )?;
        range("impacts.feedback.min_share", feedback.min_share, 0.0, 1.0)?;
        seconds("impacts.feedback.repeat_s", feedback.repeat_s)
    }
}

/// The longest staleness window, milliseconds.
const MAX_MILLISECONDS: u64 = 60_000;

/// Check that the window `value` named `name` is in `1..=MAX_MILLISECONDS` milliseconds.
fn milliseconds(name: &str, value: u64) -> Result<(), Invalid> {
    if value == 0 || value > MAX_MILLISECONDS {
        return Err(Invalid(format!(
            "{name} must be in [1, {MAX_MILLISECONDS}], got {value}"
        )));
    }
    Ok(())
}

/// The largest buffer, entries.
const MAX_COUNT: usize = 4096;

/// Check that the buffer size `value` named `name` is in `1..=MAX_COUNT`.
fn count(name: &str, value: usize) -> Result<(), Invalid> {
    if value == 0 || value > MAX_COUNT {
        return Err(Invalid(format!(
            "{name} must be in [1, {MAX_COUNT}], got {value}"
        )));
    }
    Ok(())
}

/// Check that the time `value` named `name`, in seconds on the impacts' `f64` clock, is in
/// `0..=60`.
fn seconds(name: &str, value: f64) -> Result<(), Invalid> {
    if !value.is_finite() || !(0.0..=60.0).contains(&value) {
        return Err(Invalid(format!(
            "{name} must be finite and in [0, 60], got {value}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(CHARACTERS.get().validate(), Ok(()));
    }
}
