//! The grip model's tuning, read from the shipped `data/hands/grab.toml` ([`GRAB`]): the fist's take
//! window and speed, the body slots' recall, the low reach, and the markers' sizes, opacities, and
//! colours.

use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The grip model's tuning file.
    pub static GRAB: GrabTuning = "hands/grab.toml";
}

/// How the hands pick out and take what they reach for, and how the grab markers look.
///
/// The grip model's tuning file's root. Lengths are metres at the player's scale, times seconds,
/// and speeds metres per second. Opacities, ring thicknesses, and shares are fractions from 0 to 1,
/// and colours RGB from 0 to 1.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrabTuning {
    pub reach: GrabReachTuning,
    pub markers: MarkersTuning,
    pub outline: OutlineTuning,
}

impl Data for GrabTuning {
    fn validate(&self) -> Result<(), Invalid> {
        let r = &self.reach;
        positive("reach.fist_window_s", r.fist_window_s, 5.0)?;
        positive("reach.slow_hand_mps", r.slow_hand_mps, 20.0)?;
        positive("reach.recall_s", r.recall_s, 5.0)?;
        positive("reach.low_reach_m", r.low_reach_m, 1.0)?;
        let m = &self.markers;
        positive("markers.world_size_m", m.world_size_m, 1.0)?;
        positive("markers.min_size_m", m.min_size_m, 1.0)?;
        let shares = [
            ("markers.occluded_alpha", m.occluded_alpha),
            ("markers.idle_alpha", m.idle_alpha),
            ("markers.reach_alpha", m.reach_alpha),
            ("markers.chosen_alpha", m.chosen_alpha),
            ("markers.held_alpha", m.held_alpha),
            ("markers.ring_thickness", m.ring_thickness),
            ("markers.chosen_thickness", m.chosen_thickness),
            ("markers.handle_ring_thickness", m.handle_ring_thickness),
            ("markers.button_ring_thickness", m.button_ring_thickness),
            ("markers.handle_dot_share", m.handle_dot_share),
            ("markers.no_fit_share", m.no_fit_share),
        ];
        for (name, share) in shares {
            range(name, share, 0.0, 1.0)?;
        }
        range("markers.chosen_scale", m.chosen_scale, 0.5, 4.0)?;
        let o = &self.outline;
        range("outline.reach_strength", o.reach_strength, 0.0, 1.0)?;
        range("outline.chosen_strength", o.chosen_strength, 0.0, 1.0)?;
        range("outline.wide_thickness", o.wide_thickness, 0.0, 1.0)?;
        range("outline.fine_thickness", o.fine_thickness, 0.0, 1.0)?;
        nonnegative("outline.fade_s", o.fade_s, 5.0)?;
        let c = &m.colours;
        let colours = [
            ("markers.colours.no_fit", c.no_fit),
            ("markers.colours.prop", c.prop),
            ("markers.colours.weapon", c.weapon),
            ("markers.colours.body", c.body),
            ("markers.colours.vehicle", c.vehicle),
            ("markers.colours.climb", c.climb),
            ("markers.colours.character", c.character),
            ("markers.colours.explosive", c.explosive),
        ];
        for (name, colour) in colours {
            for (i, channel) in colour.into_iter().enumerate() {
                range(&format!("{name}[{i}]"), channel, 0.0, 1.0)?;
            }
        }
        Ok(())
    }
}

/// When a closing hand takes what it reaches, and how far it reaches.
///
/// What a hand reaches and takes ([`latch`](crate::controllers::grab::latch),
/// [`tick`](crate::controllers::grab::tick), and [`resolve`](crate::controllers::grab::resolve)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrabReachTuning {
    /// How long after closing, seconds, a fist still takes what the hand comes to however fast it
    /// moves, so a hand that closes a moment early still takes the handle.
    pub(crate) fist_window_s: f32,
    /// The fastest a closed fist may move and still take what it comes to. A hand laid on a
    /// handle is slower, and a punch is far faster, so a punch does not grab.
    ///
    /// Metres per second at the player's scale.
    pub(crate) slow_hand_mps: f32,
    /// How long a hand that leaves a holster or pouch on the body can still take from it, seconds.
    pub(crate) recall_s: f32,
    /// How far below the drawn hand the real hand must be for it to pick things up off the floor
    /// from where it really is, metres. Keep it above how far the drawn hand strays in ordinary
    /// reaches.
    ///
    /// The character's crouch does not go as low as the player's, so the drawn hand of a player
    /// crouched to the floor hangs short of it; past this gap a grenade, a magazine, or a placed
    /// charge on the floor is reached from the controller's grip instead
    /// ([`reach_low`](crate::controllers::grab::resolve::reach_low)).
    pub(crate) low_reach_m: f32,
}

/// How the markers on grabbable things look: their size, opacity, and ring thickness. Opacities
/// and thicknesses run from 0 to 1, and a ring's thickness is a share of its radius.
///
/// The grab markers ([`markers`](crate::controllers::grab::markers)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkersTuning {
    /// The size of the marker on something in the world, metres at the player's scale.
    pub world_size_m: f32,
    /// The smallest a marker is drawn, metres.
    pub(crate) min_size_m: f32,
    /// The opacity of a marker's part behind the world.
    pub occluded_alpha: f32,
    /// The opacity of a marker no hand is within reach of: faint, so that it shows where the target
    /// is without drawing the eye.
    pub(crate) idle_alpha: f32,
    /// The opacity of a marker a hand is within reach of.
    pub(crate) reach_alpha: f32,
    /// The opacity of the marker a squeeze would take.
    pub(crate) chosen_alpha: f32,
    /// The opacity of a marker a hand holds.
    pub(crate) held_alpha: f32,
    /// How much larger the marker a squeeze would take is drawn.
    pub(crate) chosen_scale: f32,
    /// A ring marker's thickness.
    pub ring_thickness: f32,
    /// A ring marker's thickness while chosen or held.
    pub(crate) chosen_thickness: f32,
    /// The thickness of the ring round a handle's dot while a hand reaches or holds it.
    pub handle_ring_thickness: f32,
    /// The thickness of a button's ring while a hand reaches it.
    pub(crate) button_ring_thickness: f32,
    /// The share of a handle's marker its centre dot spans.
    pub(crate) handle_dot_share: f32,
    /// How much of its size the disc spans on a place that will not take what the hand holds.
    pub(crate) no_fit_share: f32,
    /// The markers' colour for each kind of thing.
    pub colours: MarkerColours,
}

/// The glow round the edge of a thing in reach, which takes the place of its marker: a gun, an object,
/// a character, or a vehicle's door. It has the colour the marker would have.
///
/// The outlines of what a hand can take ([`glow`](crate::controllers::grab::glow)).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlineTuning {
    /// How bright the glow is on a thing within reach that a squeeze would not take, because something
    /// else is nearer, from 0 to 1. The same number looks about as bright by day and by night.
    pub(crate) reach_strength: f32,
    /// How bright the glow is on the thing a squeeze would take, from 0 to 1.
    pub(crate) chosen_strength: f32,
    /// How far the glow reaches out from a car's door or a person, from 0 to 1. It is as thick at any
    /// distance, and grows fast: 0.01 is a line a few pixels wide.
    pub(crate) wide_thickness: f32,
    /// How far the glow reaches out from a gun or an object, from 0 to 1, where 1 is the widest line the
    /// game draws round one.
    pub(crate) fine_thickness: f32,
    /// How long the glow takes to come up to its full brightness, or to go from it, seconds.
    pub(crate) fade_s: f32,
}

/// The markers' colours, RGB from 0 to 1: one for each kind of thing a hand can take, and one for a
/// place that does not take what the hand holds.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkerColours {
    /// A place that will not take what the hand holds, such as a magazine well that still has a
    /// round in it.
    pub no_fit: [f32; 3],
    /// A loose or hinged object.
    pub prop: [f32; 3],
    /// A weapon, or a part of the held one.
    pub weapon: [f32; 3],
    /// A holster or a pouch on the body.
    pub body: [f32; 3],
    /// A vehicle's control, button, door, or handle, or the parachute's handles.
    pub vehicle: [f32; 3],
    /// A surface to climb.
    pub climb: [f32; 3],
    /// A character.
    pub character: [f32; 3],
    /// A live grenade or a held grenade's pin.
    pub explosive: [f32; 3],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_file_loads_and_validates() {
        assert_eq!(GRAB.get().validate(), Ok(()));
    }
}
