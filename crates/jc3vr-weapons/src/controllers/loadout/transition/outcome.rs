//! What a transition records, each change with its cause for the log, and why one can be refused.

use std::fmt;

use jc3vr_body::controllers::grab::socket::Socket;
use jc3vr_input::frame::Hand;

use crate::controllers::loadout::{
    binding::{Awaiting, Binding, ObjectAddress},
    item::{ItemId, ItemKind},
    reset::{CacheKind, ResetKind},
    table::{Departure, Place},
    transition::request::{GiveSource, LostWhy, Release, RemovalWhy, TakeSource},
};

/// Why an item moved, for the log.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Cause {
    Take(TakeSource),
    Dock,
    Draw,
    HandOver,
    LetGo(Release),
    Lost(LostWhy),
    Given(GiveSource),
    /// A restored item's object was spawned.
    Spawned,
    Removed(RemovalWhy),
    /// The game let go of it.
    Dropped,
    /// The mod spawned it to stand for one the player has.
    Restored,
    /// The spawn reset is about to replace the slots' weapons.
    ResetBegan,
    Reset(ResetKind),
    Restore(CacheKind),
}

impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Cause::Take(source) => f.write_str(source.label()),
            Cause::Dock => f.write_str("docked"),
            Cause::Draw => f.write_str("drawn"),
            Cause::HandOver => f.write_str("handed over"),
            Cause::LetGo(Release::Dropped) => f.write_str("let go of"),
            Cause::LetGo(Release::AtSpeed) => f.write_str("let go of at speed"),
            Cause::Lost(why) => f.write_str(why.label()),
            Cause::Given(source) => f.write_str(source.label()),
            Cause::Spawned => f.write_str("spawned again"),
            Cause::Removed(why) => f.write_str(why.label()),
            Cause::Dropped => f.write_str("the game dropped it"),
            Cause::Restored => f.write_str("restored onto the body"),
            Cause::ResetBegan => f.write_str("the spawn reset began"),
            Cause::Reset(kind) => write!(f, "the spawn reset ({})", kind.label()),
            Cause::Restore(kind) => write!(f, "the {} restored", kind.label()),
        }
    }
}

/// What a transition did to one item.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Change {
    Entered {
        to: Place,
    },
    Moved {
        from: Place,
        to: Place,
    },
    Left {
        from: Place,
    },
    /// The item is bound to a new object.
    Bound {
        object: ObjectAddress,
    },
    /// The item lost its object and waits for another.
    Unbound {
        awaiting: Awaiting,
    },
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Change::Entered { to } => write!(f, "is in {to}"),
            Change::Moved { from, to } => write!(f, "moved from {from} to {to}"),
            Change::Left { from } => write!(f, "left the table from {from}"),
            Change::Bound { object } => write!(f, "is bound to object {object}"),
            Change::Unbound { awaiting } => write!(f, "is {}", Binding::Awaiting(*awaiting)),
        }
    }
}

/// One change to the table, with its cause.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct Transition {
    pub item: ItemId,
    pub kind: ItemKind,
    pub change: Change,
    pub cause: Cause,
}

impl fmt::Display for Transition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "loadout: {} ({}) {}: {}",
            self.item, self.kind, self.change, self.cause
        )
    }
}

/// Why a transition was refused. The table is as it was.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum TransitionError {
    NoRestoreSocket,
    HandEmpty(Hand),
    HandOccupied {
        hand: Hand,
        item: ItemId,
    },
    SocketEmpty(Socket),
    SocketOccupied {
        socket: Socket,
        item: ItemId,
    },
    /// The body has no such socket in its layout.
    SocketAbsent(Socket),
    /// The socket does not take an item of this kind: too big, or no weapon at all.
    DoesNotFit {
        socket: Socket,
        kind: ItemKind,
    },
    /// A take from `source` cannot bring an item of `kind`.
    SourceMismatch {
        source: TakeSource,
        kind: ItemKind,
    },
    /// The object is already an item of the table's, here.
    AlreadyInTable {
        item: ItemId,
        place: Place,
    },
    /// The object taken is a known item of another kind.
    KindMismatch {
        item: ItemId,
        known: ItemKind,
        taken: ItemKind,
    },
    UnknownObject(ObjectAddress),
    UnknownItem(ItemId),
    /// Actor-free items move and retire only through their checked views.
    SafeItemRequiresCheckedMove(ItemId),
    /// A lost weapon must be lying in the world.
    NotInWorld {
        item: ItemId,
        place: Place,
    },
    /// The weapon was dropped, not lost: the player chose to leave it.
    NotLost {
        item: ItemId,
        departure: Departure,
    },
    /// The item waits for no spawn.
    NotAwaiting(ItemId),
    /// Two of the game's slots were reported for one slot or one object.
    DuplicateSlotObject(ObjectAddress),
    /// No snapshot of this kind was taken.
    NoCache(CacheKind),
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransitionError::NoRestoreSocket => {
                f.write_str("loadout: no compatible restore socket is available")
            }
            TransitionError::HandEmpty(hand) => {
                write!(f, "loadout: the {} hand holds nothing", hand.label())
            }
            TransitionError::HandOccupied { hand, item } => {
                write!(f, "loadout: the {} hand already holds {item}", hand.label())
            }
            TransitionError::SocketEmpty(socket) => {
                write!(f, "loadout: nothing is docked on {socket}")
            }
            TransitionError::SocketOccupied { socket, item } => {
                write!(f, "loadout: {item} is already docked on {socket}")
            }
            TransitionError::SocketAbsent(socket) => {
                write!(f, "loadout: the body has no socket at {socket}")
            }
            TransitionError::DoesNotFit { socket, kind } => {
                write!(f, "loadout: {socket} does not take {kind}")
            }
            TransitionError::SourceMismatch { source, kind } => {
                write!(f, "loadout: {kind} cannot be {}", source.label())
            }
            TransitionError::AlreadyInTable { item, place } => {
                write!(f, "loadout: the object is already {item}, in {place}")
            }
            TransitionError::KindMismatch { item, known, taken } => {
                write!(f, "loadout: the object is {item}, {known}, not {taken}")
            }
            TransitionError::UnknownObject(object) => {
                write!(f, "loadout: no item is bound to object {object}")
            }
            TransitionError::UnknownItem(item) => write!(f, "loadout: no item {item}"),
            TransitionError::SafeItemRequiresCheckedMove(item) => {
                write!(f, "loadout: {item} requires a checked safe-item move")
            }
            TransitionError::NotInWorld { item, place } => {
                write!(f, "loadout: {item} is in {place}, not lying in the world")
            }
            TransitionError::NotLost { item, departure } => write!(
                f,
                "loadout: {item} was {departure}, so it stays where the player left it"
            ),
            TransitionError::NotAwaiting(item) => {
                write!(f, "loadout: {item} waits for no spawn")
            }
            TransitionError::DuplicateSlotObject(object) => write!(
                f,
                "loadout: object {object}, or its slot, was reported twice among the game's slots"
            ),
            TransitionError::NoCache(kind) => {
                write!(f, "loadout: no {} was taken", kind.label())
            }
        }
    }
}

impl std::error::Error for TransitionError {}
