//! The cockpit table: `data/vehicles/cockpits.toml`, the measured grips in each seat of the merged
//! aircraft cockpits ([`COCKPITS`]), which
//! [`cockpit_asset`](crate::vehicles::driving::physical::native::cockpit_asset) reads. A seat is
//! keyed by its cockpit part's name and its seat number, which is also how a capture from the hands
//! finds the seat to save into ([`crate::vehicles::driving::physical::calibration`]).

use std::collections::HashSet;

use glam::Vec3;
use jc3vr_body::controllers::grab::cockpit::ControlKind;
use jc3vr_core::{config::Invalid, data::Data};
use serde::Deserialize;

use crate::vehicles::driving::physical::native::{CockpitAsset, YokeAsset};

/// Where the controls sit in each aircraft's cockpit, measured from the aircraft's own model where
/// it has them and placed by hand where it does not.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CockpitFile {
    /// One seat of one cockpit.
    pub cockpit: Vec<CockpitEntry>,
}

/// One seat of one cockpit.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CockpitEntry {
    /// The name of the aircraft's body part that holds the cockpit.
    pub part: String,
    /// Which seat this is: 0 for the left seat, or for the only seat, and 1 for the right seat.
    pub seat: u8,
    /// What the seat's pitch and roll control is: a cyclic, a flight stick, or a yoke.
    pub stick_kind: ControlKind,
    /// Where the hand takes the stick, or the middle of the yoke's wheel, in the body part's own
    /// space, in metres.
    pub stick_grip: Vec3,
    /// The control wheel, for a seat whose pitch and roll control is a yoke.
    pub yoke: Option<YokeAsset>,
    /// The seat's second control, when the model has one in reach.
    pub lever: Option<LeverEntry>,
}

/// The seat's second control.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeverEntry {
    /// Whether the lever is a collective or a throttle.
    pub kind: ControlKind,
    /// Where the hand takes the lever, in the body part's own space, in metres.
    pub grip: Vec3,
}

impl CockpitEntry {
    /// The seat's controls as the fit uses them.
    pub(crate) fn asset(&self) -> CockpitAsset {
        CockpitAsset {
            yoke: self.yoke,
            seat: self.seat,
            stick_kind: self.stick_kind,
            stick_grip: self.stick_grip,
            lever: self.lever.as_ref().map(|lever| (lever.kind, lever.grip)),
        }
    }

    fn validate(&self) -> Result<(), Invalid> {
        let at = |key: &str| format!("cockpit {} seat {}: {key}", self.part, self.seat);
        if self.seat > 1 {
            return Err(Invalid(format!("{} must be 0 or 1", at("seat"))));
        }
        let stick = matches!(
            self.stick_kind,
            ControlKind::Cyclic | ControlKind::FlightStick | ControlKind::Yoke
        );
        if !stick {
            return Err(Invalid(format!(
                "{} must be a cyclic, a flight stick, or a yoke",
                at("stick_kind")
            )));
        }
        match (self.stick_kind, &self.yoke) {
            (ControlKind::Yoke, Some(yoke)) if yoke.hub != self.stick_grip => {
                return Err(Invalid(format!(
                    "{} must be the yoke's hub",
                    at("stick_grip")
                )));
            }
            (ControlKind::Yoke, None) => {
                return Err(Invalid(format!("{} is missing for a yoke", at("yoke"))));
            }
            (kind, Some(_)) if kind != ControlKind::Yoke => {
                return Err(Invalid(format!("{} is only for a yoke", at("yoke"))));
            }
            _ => {}
        }
        if let Some(lever) = &self.lever
            && !matches!(lever.kind, ControlKind::Collective | ControlKind::Throttle)
        {
            return Err(Invalid(format!(
                "{} must be a collective or a throttle",
                at("lever.kind")
            )));
        }
        Ok(())
    }
}

impl Data for CockpitFile {
    fn validate(&self) -> Result<(), Invalid> {
        let mut seen = HashSet::new();
        for entry in &self.cockpit {
            entry.validate()?;
            if !seen.insert((entry.part.as_str(), entry.seat)) {
                return Err(Invalid(format!(
                    "cockpit {} seat {} repeats",
                    entry.part, entry.seat
                )));
            }
        }
        Ok(())
    }
}

jc3vr_core::data_file! {
    /// The cockpit table, one entry per seat.
    pub static COCKPITS: CockpitFile = "vehicles/cockpits.toml";
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<CockpitFile, toml::de::Error> {
        toml::from_str(text)
    }

    const SEAT: &str = "[[cockpit]]\npart = \"test_body\"\nseat = 0\nstick_kind = \"cyclic\"\n\
                        stick_grip = [0.0, 1.0, -1.0]\n";

    #[test]
    fn the_shipped_table_is_valid_and_covers_the_five_cockpits() {
        let file = COCKPITS.get();
        file.validate().unwrap();
        let mut parts: Vec<&str> = file.cockpit.iter().map(|e| e.part.as_str()).collect();
        parts.dedup();
        assert_eq!(
            parts,
            [
                "utility_body",
                "heavytroop_body",
                "privatepropeller_body",
                "fighterjet_body",
                "fighterbomber_body"
            ]
        );
    }

    #[test]
    fn a_seat_reads_its_optional_controls() {
        let text =
            format!("{SEAT}\n[cockpit.lever]\nkind = \"collective\"\ngrip = [0.1, 0.2, 0.3]\n");
        let file = parse(&text).unwrap();
        file.validate().unwrap();
        let asset = file.cockpit[0].asset();
        assert_eq!(
            asset.lever,
            Some((ControlKind::Collective, Vec3::new(0.1, 0.2, 0.3)))
        );
        assert_eq!(asset.yoke, None);
    }

    #[test]
    fn a_seat_repeated_or_inconsistent_is_invalid() {
        let repeated = parse(&format!("{SEAT}\n{SEAT}")).unwrap();
        assert!(repeated.validate().unwrap_err().0.contains("repeats"));
        let lever = format!("{SEAT}\n[cockpit.lever]\nkind = \"cyclic\"\ngrip = [0, 0, 0]\n");
        assert!(parse(&lever).unwrap().validate().is_err());
        let yoke = SEAT.replace("cyclic", "yoke");
        assert!(parse(&yoke).unwrap().validate().is_err());
        let seat = SEAT.replace("seat = 0", "seat = 2");
        assert!(parse(&seat).unwrap().validate().is_err());
    }

    #[test]
    fn an_unknown_key_is_refused() {
        let text = format!("{SEAT}extra = 1\n");
        assert!(parse(&text).is_err());
    }
}
