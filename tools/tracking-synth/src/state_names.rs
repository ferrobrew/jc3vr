//! The names behind body rule-state hashes, for a recording whose `body_state` events carry a hash
//! without a name: the repository's `data/tooling/rule_state_names.toml`, read when a command runs
//! so an edit applies to the next run without a rebuild.
//!
//! The mod records a state's name when its own table knows it, so a newer recording carries the
//! names straight through. An older recording has the hash alone for any state a later table added
//! (`S_RUN_START_0` and the rest of the shipped graphs' full list); [`rule_label`] falls back to the
//! repository's table so `dump` and `export-rerun` print the names too. A hash outside the table is
//! still printed as its hex value.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use serde::Deserialize;
use tracking_format::event::BodyState;

/// The state's name for printing: the recording's own when it has one, else the table's name for
/// its hash, else the hash, else a note that none was readable.
pub(crate) fn rule_label(state: &BodyState) -> String {
    if let Some(name) = &state.rule_state_name {
        return name.to_string();
    }
    match state.rule_state {
        Some(hash) => table()
            .get(&hash)
            .cloned()
            .unwrap_or_else(|| format!("{hash:#010x}")),
        None => "no rule state".to_owned(),
    }
}

/// The table's name behind `state`'s hash when the event recorded none, for the JSON dump.
pub(crate) fn known_name(state: &BodyState) -> Option<&'static str> {
    if state.rule_state_name.is_some() {
        return None;
    }
    state
        .rule_state
        .and_then(|hash| table().get(&hash))
        .map(String::as_str)
}

/// Where the repository keeps the state-name table.
fn repository_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/tooling/rule_state_names.toml")
}

fn table() -> &'static HashMap<u32, String> {
    static TABLE: OnceLock<HashMap<u32, String>> = OnceLock::new();
    TABLE.get_or_init(|| match load_from(&repository_path()) {
        Ok(table) => table,
        Err(error) => {
            tracing::warn!("{error}");
            HashMap::new()
        }
    })
}

fn load_from(path: &Path) -> Result<HashMap<u32, String>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("state names: could not read {}: {error}", path.display()))?;
    let file: NamesFile = toml::from_str(&text)
        .map_err(|error| format!("state names: {}: {error}", path.display()))?;
    Ok(file
        .names
        .into_iter()
        .map(|name| (hashlittle(name.as_bytes()), name))
        .collect())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamesFile {
    names: Vec<String>,
}

/// Bob Jenkins' lookup3 `hashlittle` with a zero seed, the game's name hash (the same function as
/// `jc3vr_core::hash::hashlittle`, copied so this host tool does not depend on the payload's
/// crates).
fn hashlittle(data: &[u8]) -> u32 {
    let mut a = 0xdead_beef_u32.wrapping_add(data.len() as u32);
    let (mut b, mut c) = (a, a);
    let mut rest = data;
    while rest.len() > 12 {
        a = a.wrapping_add(word(rest, 0));
        b = b.wrapping_add(word(rest, 4));
        c = c.wrapping_add(word(rest, 8));
        (a, b, c) = mix(a, b, c);
        rest = &rest[12..];
    }
    if rest.is_empty() {
        return c;
    }
    let mut tail = [0u8; 12];
    tail[..rest.len()].copy_from_slice(rest);
    a = a.wrapping_add(word(&tail, 0));
    b = b.wrapping_add(word(&tail, 4));
    c = c.wrapping_add(word(&tail, 8));
    finalize(a, b, c)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn mix(mut a: u32, mut b: u32, mut c: u32) -> (u32, u32, u32) {
    a = a.wrapping_sub(c);
    a ^= c.rotate_left(4);
    c = c.wrapping_add(b);
    b = b.wrapping_sub(a);
    b ^= a.rotate_left(6);
    a = a.wrapping_add(c);
    c = c.wrapping_sub(b);
    c ^= b.rotate_left(8);
    b = b.wrapping_add(a);
    a = a.wrapping_sub(c);
    a ^= c.rotate_left(16);
    c = c.wrapping_add(b);
    b = b.wrapping_sub(a);
    b ^= a.rotate_left(19);
    a = a.wrapping_add(c);
    c = c.wrapping_sub(b);
    c ^= b.rotate_left(4);
    b = b.wrapping_add(a);
    (a, b, c)
}

fn finalize(mut a: u32, mut b: u32, mut c: u32) -> u32 {
    c ^= b;
    c = c.wrapping_sub(b.rotate_left(14));
    a ^= c;
    a = a.wrapping_sub(c.rotate_left(11));
    b ^= a;
    b = b.wrapping_sub(a.rotate_left(25));
    c ^= b;
    c = c.wrapping_sub(b.rotate_left(16));
    a ^= c;
    a = a.wrapping_sub(c.rotate_left(4));
    b ^= a;
    b = b.wrapping_sub(a.rotate_left(14));
    c ^= b;
    c.wrapping_sub(b.rotate_left(24))
}

#[cfg(test)]
mod tests {
    use tracking_format::event::Label;

    use super::*;

    fn state(rule_state: Option<u32>, name: Option<&'static str>) -> BodyState {
        BodyState {
            rule_state,
            rule_state_name: name.map(Label::Borrowed),
            case: Label::Borrowed("on foot"),
            repeat: false,
        }
    }

    #[test]
    fn the_hash_matches_the_reference_vectors() {
        assert_eq!(hashlittle(b""), 0xdead_beef);
        assert_eq!(hashlittle(b"Four score and seven years ago"), 0x1777_0551);
        assert_eq!(hashlittle(b"S_RUN_START_0"), 0xb18f_474e);
    }

    #[test]
    fn the_table_names_the_shipped_state_hashes() {
        let table = load_from(&repository_path()).expect("the repository table reads");
        for (name, hash) in [
            ("S_RUN_START_0", 0xb18f_474e),
            ("S_FLICK_0", 0xdaf0_5f4e),
            ("S_LAND_IDLE_90L", 0x893a_aabb),
            ("S_LAND_IDLE_90R", 0xce4e_7ca6),
            ("S_LAND_IDLE_180R", 0x4920_917c),
            ("S_WALK_START_0_NON_COMBAT", 0xcf31_4942),
            ("S_GRAPPLE_REEL_TO_LAND_SLIDE_0", 0x016c_75a1),
            ("S_GRAPPLE_REEL_TO_LAND_RUN_0", 0x792f_ad8b),
            ("S_EXIT_CONTEXT_ACTION", 0xdc6c_68c5),
            ("S_LOOP_CONTEXT_ACTION_WITH_OFFSET", 0x84de_24e8),
        ] {
            assert_eq!(hashlittle(name.as_bytes()), hash, "{name}");
            assert_eq!(table.get(&hash).map(String::as_str), Some(name));
        }
    }

    #[test]
    fn the_label_keeps_the_recorded_name_and_decodes_a_missing_one() {
        let recorded = state(Some(0x0000_0001), Some("S_RECORDED"));
        assert_eq!(rule_label(&recorded), "S_RECORDED");
        assert_eq!(known_name(&recorded), None);

        let decoded = state(Some(0xb18f_474e), None);
        assert_eq!(rule_label(&decoded), "S_RUN_START_0");
        assert_eq!(known_name(&decoded), Some("S_RUN_START_0"));

        let unknown = state(Some(0xabcd_0123), None);
        assert_eq!(rule_label(&unknown), "0xabcd0123");
        assert_eq!(known_name(&unknown), None);

        assert_eq!(rule_label(&state(None, None)), "no rule state");
    }
}
