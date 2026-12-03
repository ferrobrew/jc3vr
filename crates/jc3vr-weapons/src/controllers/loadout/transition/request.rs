//! What a transition takes: the take, the give, the release, the loss, the restore, and the
//! removal, each with where it comes from or why.

use jc3vr_body::controllers::grab::socket::Socket;
use jc3vr_input::frame::Hand;

use crate::controllers::loadout::{
    binding::ObjectAddress,
    item::{ItemId, ItemKind, WeaponType},
    table::Departure,
};

/// A take into a hand.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Take {
    pub hand: Hand,
    pub object: ObjectAddress,
    pub kind: ItemKind,
    pub source: TakeSource,
}

/// Where a take comes from.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum TakeSource {
    /// Off the ground: a weapon, or a prop.
    World,
    /// Off a rack that hands its own weapon over.
    Rack,
    /// A rack's copy, spawned for a rack with unlimited stock.
    RackCopy,
    /// Out of a locker.
    Locker,
    /// Out of a living character's hands, or off its body.
    Character,
    /// A mission's give, taken by the hand it was offered to.
    Give,
    /// From a pouch: a grenade or a C4 charge.
    Pouch,
    /// A live grenade caught out of the air.
    Catch,
}

impl TakeSource {
    #[cfg(test)]
    pub const ALL: [TakeSource; 8] = [
        TakeSource::World,
        TakeSource::Rack,
        TakeSource::RackCopy,
        TakeSource::Locker,
        TakeSource::Character,
        TakeSource::Give,
        TakeSource::Pouch,
        TakeSource::Catch,
    ];

    /// Whether a take from here can bring an item of `kind`.
    pub const fn admits(self, kind: ItemKind) -> bool {
        match self {
            TakeSource::World => matches!(kind, ItemKind::Weapon(_) | ItemKind::Prop),
            TakeSource::Rack
            | TakeSource::RackCopy
            | TakeSource::Locker
            | TakeSource::Character
            | TakeSource::Give => matches!(kind, ItemKind::Weapon(_)),
            TakeSource::Pouch => matches!(kind, ItemKind::Grenade | ItemKind::Charge),
            TakeSource::Catch => matches!(kind, ItemKind::Grenade),
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            TakeSource::World => "taken off the ground",
            TakeSource::Rack => "taken off a rack",
            TakeSource::RackCopy => "a rack's copy taken",
            TakeSource::Locker => "taken out of a locker",
            TakeSource::Character => "taken from a character's hands",
            TakeSource::Give => "a mission's give taken",
            TakeSource::Pouch => "taken from a pouch",
            TakeSource::Catch => "caught",
        }
    }
}

/// How a taken weapon reached the hand: a hand that closed on it at its source, or the grapple's
/// snatch, which pulled it in on the line. The source and the delivery are independent: any source
/// a hand takes from, the snatch takes from too.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// Within the hand's reach: it slides from its source into the hand.
    Local,
    /// Beyond it: the grapple's snatch pulls it in on the line, and the hand catches it.
    Remote,
}

impl Delivery {
    pub const fn label(self) -> &'static str {
        match self {
            Delivery::Local => "in reach",
            Delivery::Remote => "snatched with the grapple",
        }
    }
}

/// How a hand let go.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Release {
    /// At an ordinary pace.
    Dropped,
    /// While the player travelled fast.
    AtSpeed,
}

impl Release {
    #[cfg(test)]
    pub const ALL: [Release; 2] = [Release::Dropped, Release::AtSpeed];

    pub(super) const fn departure(self) -> Departure {
        match self {
            Release::Dropped => Departure::Dropped,
            Release::AtSpeed => Departure::AtSpeed,
        }
    }
}

/// Why a weapon in the world counts as lost.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LostWhy {
    /// It fell through the terrain or below the world's floor, or sank out of reach in water.
    OutOfWorld,
    /// It was let go of at speed and the player has left it behind.
    LeftBehind,
}

impl LostWhy {
    #[cfg(test)]
    pub const ALL: [LostWhy; 2] = [LostWhy::OutOfWorld, LostWhy::LeftBehind];

    pub const fn label(self) -> &'static str {
        match self {
            LostWhy::OutOfWorld => "lost out of the world",
            LostWhy::LeftBehind => "left behind at speed",
        }
    }
}

/// A weapon the game gives the player.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Give {
    pub object: ObjectAddress,
    pub weapon: WeaponType,
    pub source: GiveSource,
}

/// What gives a weapon.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum GiveSource {
    /// A give the game's respawn table delivers whose caller is not told apart: a mission's, a
    /// challenge's, the graph script's, an event's, or a reward.
    Game,
    /// The copy a rack with unlimited stock gives the game's own pickup.
    RackCopy,
}

impl GiveSource {
    #[cfg(test)]
    pub const ALL: [GiveSource; 2] = [GiveSource::Game, GiveSource::RackCopy];

    pub const fn label(self) -> &'static str {
        match self {
            GiveSource::Game => "the game's give",
            GiveSource::RackCopy => "a rack's copy",
        }
    }
}

/// A weapon the mod spawned to stand for one the player has: one of the sidecar's weapons after a
/// load, or the second pistol of a pair split in two. It comes onto the body where it was
/// recorded, since the hands come back empty after a load.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Restored {
    pub object: ObjectAddress,
    pub weapon: WeaponType,
    /// Where the weapon was, or goes.
    pub socket: Socket,
}

/// What a game-side removal takes.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Removal {
    /// The item bound to this object.
    Object(ObjectAddress),
    /// This item, bound or not.
    #[cfg_attr(not(test), allow(dead_code))]
    Item(ItemId),
    /// Every weapon on the body, the hands' included. The weapons lying in the world stay: the game
    /// takes what the player holds, not what lies near them.
    AllWeapons,
}

/// Why the game takes an item away.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum RemovalWhy {
    /// A mission took the player's weapons.
    Mission,
    /// A challenge took the player's weapons.
    Challenge,
    /// The object is gone: despawned, or a grenade or charge spent.
    Gone,
    /// It lay unpinned and far from the player, so it was left to the game.
    Forgotten,
    /// Another character took it.
    TakenByOther,
}

impl RemovalWhy {
    #[cfg(test)]
    pub const ALL: [RemovalWhy; 5] = [
        RemovalWhy::Mission,
        RemovalWhy::Challenge,
        RemovalWhy::Gone,
        RemovalWhy::Forgotten,
        RemovalWhy::TakenByOther,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            RemovalWhy::Mission => "a mission took it",
            RemovalWhy::Challenge => "a challenge took it",
            RemovalWhy::Gone => "the object is gone",
            RemovalWhy::Forgotten => "left to the game",
            RemovalWhy::TakenByOther => "another character took it",
        }
    }
}
