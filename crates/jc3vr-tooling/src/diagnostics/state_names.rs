//! The names behind the body rule states' hashes that the mod knows, so that a recorded state reads
//! as its name rather than as a hash.
//!
//! The game identifies a rule state by the hash of its name; the release binary holds only the
//! hashes. The names here are the ones the mod's own code and the engine documents cite, from the
//! shipped animation graphs, so a state outside them is recorded by its hash alone.
//! `tools/anim_graph` decodes the graphs for every state's name.

use jc3vr_body::controllers::roomscale::seat::PHASE_STATES;
use jc3vr_core::{data::Data, hash::hashlittle};
use jc3vr_vehicles::vehicles::wingsuit::take_off::TAKE_OFF_STATES;
use serde::Deserialize;

/// The name of the rule state whose name hash is `hash`, when the mod knows it. The names are
/// hashed on each call, since a state is looked up only when it changes and the file's names can
/// be edited while the game runs.
pub(super) fn name(hash: u32) -> Option<&'static str> {
    known_names().find(|name| hashlittle(name.as_bytes()) == hash)
}

/// Every known name: the seat phases' and the take-off's, and the others the mod cites.
fn known_names() -> impl Iterator<Item = &'static str> {
    PHASE_STATES
        .iter()
        .flat_map(|(_, names)| names.iter().copied())
        .chain(TAKE_OFF_STATES)
        .chain(NAMES.get().names.iter().map(String::as_str))
}

/// Names of Rico's animation states, so a recording shows a state by its name rather than by a
/// number.
///
/// The game identifies a rule state only by the hash of its name; these are the names the mod
/// knows beyond the ones its code already names. A state outside them is recorded by its hash.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamesFile {
    /// The animation state names, sorted and without repeats.
    names: Vec<String>,
}

impl Data for NamesFile {}

jc3vr_core::data_file! {
    /// The other known rule state names, sorted.
    pub static NAMES: NamesFile = "tooling/rule_state_names.toml";
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_names_are_sorted_unique_state_names() {
        assert!(NAMES.get().names.windows(2).all(|pair| pair[0] < pair[1]));
        let names: Vec<&str> = known_names().collect();
        assert!(names.iter().all(|name| name.starts_with("S_")));
        assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
        let hashes: HashSet<u32> = names
            .iter()
            .map(|name| hashlittle(name.as_bytes()))
            .collect();
        assert_eq!(hashes.len(), names.len());
    }
}
