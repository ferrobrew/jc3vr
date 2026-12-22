//! Why the reload keeps a hand's gun from firing: the one decision behind the reload's fire hold,
//! which the weapon handling's trigger refusal names when a press fires nothing.

/// Why the reload keeps a gun from firing.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum FireHold {
    /// The gun is in the belt pouch, from the belt reload until its mouth leaves the pouch.
    BeltPouch,
    /// The gun's magazine is being ejected.
    Ejecting,
    /// The other hand is pulling the gun's magazine out.
    MagazinePulled,
    /// A round is going into the gun.
    RoundGoingIn,
    /// The gun's action is out of battery.
    ActionOpen,
    /// The revolver's cylinder is swung out.
    CylinderOpen,
    /// The gun's magazine is out, with no round in the chamber to fire.
    MagazineOut,
    /// The gun's chamber and its magazine are empty.
    Empty,
    /// The gun's chamber is empty, with rounds in its magazine for the action to chamber.
    ChamberEmpty,
}

impl FireHold {
    pub const fn label(self) -> &'static str {
        match self {
            FireHold::BeltPouch => "the gun is in the belt pouch",
            FireHold::Ejecting => "the magazine is being ejected",
            FireHold::MagazinePulled => "the other hand is pulling the magazine out",
            FireHold::RoundGoingIn => "a round is going into the gun",
            FireHold::ActionOpen => "the action is open",
            FireHold::CylinderOpen => "the cylinder is swung out",
            FireHold::MagazineOut => "the magazine is out",
            FireHold::Empty => "the chamber and the magazine are empty",
            FireHold::ChamberEmpty => "the chamber is empty, with rounds in the magazine",
        }
    }
}

/// What the reload knows of a hand's gun that decides whether it may fire.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(super) struct FireFacts {
    /// The belt reload holds the gun.
    pub belt: bool,
    /// An eject of the gun's magazine is under way.
    pub(crate) ejecting: bool,
    /// The other hand is pulling the gun's magazine out.
    pub extracting: bool,
    /// A round is caught in the gun's well with a hand still on it.
    pub(crate) inserting: bool,
    /// The gun's plan chambers a round, so its chamber decides whether it fires.
    pub(crate) chambering: bool,
    pub(crate) chamber_empty: bool,
    /// The gun's action is out of battery.
    pub(crate) out_of_battery: bool,
    /// The game's magazine-out flag.
    pub(crate) magazine_out: bool,
    /// The gun is partway through a burst: it fires, with shots of the pull's burst left.
    pub(crate) bursting: bool,
    /// The game's magazine holds no rounds.
    pub(crate) magazine_empty: bool,
    /// A revolver's cylinder is swung out, or not yet all the way shut.
    pub(crate) cylinder_open: bool,
}

/// Why the reload keeps the gun `facts` describes from firing, or `None` when it may fire. A
/// handling under way (the belt, an eject, a pull, an insertion) is named before the gun's state,
/// and the gun's state from the most to the least specific: an open action, a missing magazine,
/// and then the chamber.
///
/// A gun without a chamber finishes a burst its magazine leaves partway through. The game throws
/// the Hydra's pod after the second of its five rockets, and fires the rest from the burst alone,
/// since its own ammunition check stands aside while a burst runs. Holding the gun there would end
/// the burst ([`armed::release_fire`]). A gun with a chamber has no such rounds: each of its shots
/// comes out of the magazine or the chamber, which decide it as ever.
///
/// [`armed::release_fire`]: crate::controllers::weapons::hold::armed::release_fire
pub(super) fn fire_hold(facts: &FireFacts) -> Option<FireHold> {
    let chamber_empty = facts.chambering && facts.chamber_empty;
    if facts.belt {
        Some(FireHold::BeltPouch)
    } else if facts.ejecting {
        Some(FireHold::Ejecting)
    } else if facts.extracting {
        Some(FireHold::MagazinePulled)
    } else if facts.inserting {
        Some(FireHold::RoundGoingIn)
    } else if facts.chambering && facts.out_of_battery {
        Some(FireHold::ActionOpen)
    } else if facts.cylinder_open {
        Some(FireHold::CylinderOpen)
    } else if facts.magazine_out && (chamber_empty || (!facts.chambering && !facts.bursting)) {
        Some(FireHold::MagazineOut)
    } else if chamber_empty && facts.magazine_empty {
        Some(FireHold::Empty)
    } else if chamber_empty {
        Some(FireHold::ChamberEmpty)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    const CHAMBERING: FireFacts = FireFacts {
        belt: false,
        ejecting: false,
        extracting: false,
        inserting: false,
        chambering: true,
        chamber_empty: false,
        out_of_battery: false,
        magazine_out: false,
        bursting: false,
        magazine_empty: false,
        cylinder_open: false,
    };
    const LAUNCHER: FireFacts = FireFacts {
        chambering: false,
        ..CHAMBERING
    };

    #[test]
    fn a_loaded_gun_fires() {
        assert_eq!(fire_hold(&CHAMBERING), None);
        assert_eq!(
            fire_hold(&FireFacts {
                magazine_empty: true,
                ..CHAMBERING
            }),
            None,
            "the round in the chamber fires from an empty magazine"
        );
        assert_eq!(
            fire_hold(&FireFacts {
                magazine_out: true,
                ..CHAMBERING
            }),
            None,
            "the round in the chamber fires with the magazine out"
        );
    }

    #[test_case(FireFacts { chamber_empty: true, magazine_empty: true, ..CHAMBERING }, FireHold::Empty; "dry fire on an empty magazine")]
    #[test_case(FireFacts { chamber_empty: true, ..CHAMBERING }, FireHold::ChamberEmpty; "rounds left but none chambered")]
    #[test_case(FireFacts { chamber_empty: true, magazine_empty: true, out_of_battery: true, ..CHAMBERING }, FireHold::ActionOpen; "the slide locked back on the last shot")]
    #[test_case(FireFacts { chamber_empty: true, magazine_out: true, magazine_empty: true, ..CHAMBERING }, FireHold::MagazineOut; "the magazine dropped from an empty chamber")]
    #[test_case(FireFacts { chambering: false, magazine_out: true, ..CHAMBERING }, FireHold::MagazineOut; "a gun without a chamber and its magazine out")]
    #[test_case(FireFacts { belt: true, chamber_empty: true, ..CHAMBERING }, FireHold::BeltPouch; "the belt reload before the gun's state")]
    #[test_case(FireFacts { chambering: false, cylinder_open: true, ..CHAMBERING }, FireHold::CylinderOpen; "a revolver with its cylinder out")]
    #[test_case(FireFacts { ejecting: true, magazine_out: true, ..CHAMBERING }, FireHold::Ejecting; "an eject under way")]
    #[test_case(FireFacts { extracting: true, ..CHAMBERING }, FireHold::MagazinePulled; "the other hand pulling the magazine")]
    #[test_case(FireFacts { inserting: true, chamber_empty: true, ..CHAMBERING }, FireHold::RoundGoingIn; "a round going in")]
    fn a_held_gun_names_what_holds_it(facts: FireFacts, expected: FireHold) {
        assert_eq!(fire_hold(&facts), Some(expected));
    }

    #[test]
    fn a_launcher_finishes_the_burst_its_pod_leaves_partway_through() {
        let thrown = FireFacts {
            magazine_out: true,
            bursting: true,
            ..LAUNCHER
        };
        assert_eq!(fire_hold(&thrown), None);
        assert_eq!(
            fire_hold(&FireFacts {
                bursting: false,
                ..thrown
            }),
            Some(FireHold::MagazineOut),
            "the burst over, the launcher waits for its next pod"
        );
    }

    #[test_case(FireFacts { belt: true, ..LAUNCHER }, FireHold::BeltPouch; "the belt pouch")]
    #[test_case(FireFacts { ejecting: true, ..LAUNCHER }, FireHold::Ejecting; "an eject")]
    #[test_case(FireFacts { extracting: true, ..LAUNCHER }, FireHold::MagazinePulled; "a pull")]
    #[test_case(FireFacts { inserting: true, ..LAUNCHER }, FireHold::RoundGoingIn; "a round going in")]
    fn the_players_own_handling_ends_a_launchers_burst(facts: FireFacts, expected: FireHold) {
        let facts = FireFacts {
            magazine_out: true,
            bursting: true,
            ..facts
        };
        assert_eq!(fire_hold(&facts), Some(expected));
    }

    #[test]
    fn a_burst_does_not_outlast_the_rounds_of_a_gun_with_a_chamber() {
        assert_eq!(
            fire_hold(&FireFacts {
                magazine_out: true,
                chamber_empty: true,
                bursting: true,
                ..CHAMBERING
            }),
            Some(FireHold::MagazineOut)
        );
    }

    #[test]
    fn a_gun_without_a_chamber_ignores_the_chamber_and_the_action() {
        let facts = FireFacts {
            chambering: false,
            chamber_empty: true,
            out_of_battery: true,
            magazine_empty: true,
            ..CHAMBERING
        };
        assert_eq!(fire_hold(&facts), None);
    }
}
