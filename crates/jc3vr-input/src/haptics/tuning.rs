//! The haptics' tuning: the primitives' shapes, the mixer's rules, and the primitive and strength
//! of every source's cue.
//!
//! The values are the file `data/haptics/cues.toml` holds (`docs/mod/tuning.md`).
//! This crate depends on no layer crate, so it declares the types and takes the values as
//! arguments: the view crate, which runs the haptic output, owns the file, loads and checks it
//! (`jc3vr_view::tuning::HAPTICS`), and the sources and the frame loop read it from there.

use std::{
    collections::HashMap,
    fmt::{Debug, Write},
    hash::Hash,
};

use serde::Deserialize;

use crate::haptics::{
    cues::{Cue, Event, Length, Sustain},
    mixer::MixTuning,
    vocabulary::{Primitive, Shape, Vocabulary},
};

/// What each haptic cue feels like: the basic pulses, how they mix, and which pulse each event in
/// the game plays. Amplitudes, strengths, and shares are between 0 and 1, durations seconds, and
/// frequencies hertz.
///
/// The haptics tuning file's root. A primitive is named `Tick`, `Click`, `Bump`, `Thud`, `Buzz`,
/// `Hum`, or `Tension`; a one-off cue's length is `Normal` or `Long`.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HapticsTuning {
    /// The basic pulses every cue is built from: Tick, Click, Bump, Thud, and Buzz play once, Hum
    /// and Tension last while their source does.
    pub vocabulary: Vocabulary,
    /// How cues that arrive together are combined.
    pub mix: MixTuning,
    /// How many times longer than its pulse a cue of Long length plays.
    ///
    /// The multiple of its primitive's duration a [`Length::Long`] cue plays.
    pub long_factor: f32,
    /// Which pulse each one-off event plays, how strongly, and for how long. The pulse is Tick,
    /// Click, Bump, Thud, or Buzz, and the length Normal or Long.
    pub events: EventCues,
    /// Which pulse each lasting source plays, and how strongly at its fullest. The pulse is Hum or
    /// Tension.
    pub sustains: SustainCues,
}

impl HapticsTuning {
    /// The cue `event` plays.
    pub fn event(&self, event: Event) -> Cue {
        let spec = self.events.get(event);
        Cue {
            primitive: spec.primitive,
            strength: spec.strength,
            category: event.category(),
            length: spec.length,
        }
    }

    /// The cue `source` plays at a level of one.
    pub fn sustain(&self, source: Sustain) -> Cue {
        let spec = self.sustains.get(source);
        Cue {
            primitive: spec.primitive,
            strength: spec.strength,
            category: source.category(),
            length: Length::Normal,
        }
    }

    /// The shape of `primitive`.
    pub fn shape(&self, primitive: Primitive) -> &Shape {
        self.vocabulary.shape(primitive)
    }

    /// How many times its primitive's duration a cue of `length` plays.
    pub fn duration_factor(&self, length: Length) -> f32 {
        match length {
            Length::Normal => 1.0,
            Length::Long => self.long_factor,
        }
    }
}

/// The pulse a one-off event plays, how strongly, and for how long.
///
/// A one-off source's cue, as the file gives it.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventCue {
    /// The pulse played: Tick, Click, Bump, Thud, or Buzz.
    ///
    /// A one-off primitive.
    pub primitive: Primitive,
    /// Where between the pulse's softest and fullest the cue sits at its strongest, from 0 to 1.
    ///
    /// Where in the primitive's range the cue sits at full scale.
    pub strength: f32,
    /// Normal plays the pulse once; Long plays it several times longer, for an event far bigger
    /// than the hand.
    pub length: Length,
}

/// The pulse a lasting source plays, and how strongly at its fullest.
///
/// A sustained source's cue, as the file gives it.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SustainCue {
    /// The pulse played: Hum or Tension.
    ///
    /// A sustained primitive.
    pub primitive: Primitive,
    /// Where between the pulse's softest and fullest the cue sits at the source's fullest, from 0
    /// to 1.
    ///
    /// Where in the primitive's range the cue sits at a level of one.
    pub strength: f32,
}

/// Which pulse each one-off event plays.
///
/// Every one-off source's cue: a table keyed by the event's name in the file, which must name each
/// event once.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "HashMap<Event, EventCue>")]
pub struct EventCues([EventCue; Event::COUNT]);

impl EventCues {
    pub fn get(&self, event: Event) -> &EventCue {
        &self.0[event as usize]
    }
}

impl TryFrom<HashMap<Event, EventCue>> for EventCues {
    type Error = String;

    fn try_from(mut cues: HashMap<Event, EventCue>) -> Result<Self, Self::Error> {
        let table = complete(&Event::ALL, &mut cues, "events")?;
        Ok(Self(table))
    }
}

/// Which pulse each lasting source plays.
///
/// Every sustained source's cue: a table keyed by the source's name in the file, which must name
/// each source once.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(try_from = "HashMap<Sustain, SustainCue>")]
pub struct SustainCues([SustainCue; Sustain::COUNT]);

impl SustainCues {
    pub fn get(&self, source: Sustain) -> &SustainCue {
        &self.0[source as usize]
    }
}

impl TryFrom<HashMap<Sustain, SustainCue>> for SustainCues {
    type Error = String;

    fn try_from(mut cues: HashMap<Sustain, SustainCue>) -> Result<Self, Self::Error> {
        let table = complete(&Sustain::ALL, &mut cues, "sustains")?;
        Ok(Self(table))
    }
}

/// A source as the file names it: `palm_touch` for [`Event::PalmTouch`].
pub fn file_key(source: &impl Debug) -> String {
    let name = format!("{source:?}");
    let mut out = String::with_capacity(name.len() + 4);
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Takes the cue of every one of `all` out of `cues`, in order, naming the ones missing. A key
/// named twice, or one that names no source, is the TOML parser's to refuse.
fn complete<K, V, const N: usize>(
    all: &[K; N],
    cues: &mut HashMap<K, V>,
    table: &str,
) -> Result<[V; N], String>
where
    K: Copy + Eq + Hash + Debug,
{
    let mut missing = String::new();
    let mut found = Vec::with_capacity(N);
    for key in all {
        match cues.remove(key) {
            Some(cue) => found.push(cue),
            None => {
                let separator = if missing.is_empty() { "" } else { ", " };
                let _ = write!(missing, "{separator}{}", file_key(key));
            }
        }
    }
    if !missing.is_empty() {
        return Err(format!("{table}: missing the cue of {missing}"));
    }
    found
        .try_into()
        .map_err(|_| format!("{table}: the table does not hold every source"))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::LazyLock;

    use super::*;

    /// The tuning the repository ships, parsed from the view crate's file, which this crate's tests
    /// read without the view crate's loader.
    pub(crate) fn shipped() -> &'static HapticsTuning {
        static SHIPPED: LazyLock<HapticsTuning> = LazyLock::new(|| {
            toml::from_str(include_str!("../../../../data/haptics/cues.toml"))
                .unwrap_or_else(|error| panic!("haptics.toml: {error}"))
        });
        &SHIPPED
    }

    #[test]
    fn a_table_missing_a_source_names_it() {
        let text = include_str!("../../../../data/haptics/cues.toml")
            .replace("\npalm_touch = ", "\n# palm_touch = ");
        let error = toml::from_str::<HapticsTuning>(&text).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("events: missing the cue of palm_touch"),
            "{error}"
        );
    }
}
