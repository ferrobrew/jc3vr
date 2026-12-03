//! The player's and the game's moves of items: what each takes, what it does to the table, and
//! why it can be refused. Pure.
//!
//! Every transition either applies whole and returns what changed, each change with its cause for
//! the log, or is refused with a [`TransitionError`] and leaves the table as it was. None moves an
//! item the player did not move, except where the game's word on ownership decides (a give, a
//! removal) or a weapon was lost rather than dropped ([`Loadout::lose`]).

mod outcome;
mod request;

use jc3vr_body::controllers::grab::socket::Socket;
use jc3vr_input::frame::Hand;

pub(crate) use crate::controllers::loadout::transition::outcome::TransitionError;
pub use crate::controllers::loadout::transition::{
    outcome::{Cause, Change, Transition},
    request::{
        Delivery, Give, GiveSource, LostWhy, Release, Removal, RemovalWhy, Restored, Take,
        TakeSource,
    },
};
use crate::controllers::loadout::{
    binding::{Binding, ObjectAddress},
    item::{ItemId, ItemKind},
    table::{Departure, Docked, Item, Loadout, Lying, Place},
};

impl Loadout {
    /// Take an object into `take.hand`: a new item, or a known weapon lying in the world picked up
    /// again. The other hand is never touched.
    pub fn take(&mut self, take: Take) -> Result<Vec<Transition>, TransitionError> {
        self.require_empty(take.hand)?;
        let cause = Cause::Take(take.source);
        let found = self.locate(take.object);
        if let Some(found) = found {
            if !matches!(found.spot, Spot::World(_)) {
                return Err(found.already());
            }
            if found.kind != take.kind {
                return Err(TransitionError::KindMismatch {
                    item: found.id,
                    known: found.kind,
                    taken: take.kind,
                });
            }
        }
        if !take.source.admits(take.kind) {
            return Err(TransitionError::SourceMismatch {
                source: take.source,
                kind: take.kind,
            });
        }
        let (item, from) = match found {
            Some(found) => {
                let (item, from) = self.remove_at(found)?;
                (item, Some(from))
            }
            None => (
                Item {
                    id: self.allocate(),
                    kind: take.kind,
                    binding: Binding::Live(take.object),
                },
                None,
            ),
        };
        Ok(vec![self.put_in_hand(item, take.hand, from, cause)])
    }

    /// Dock what `hand` holds on `socket`.
    pub fn dock(&mut self, hand: Hand, socket: Socket) -> Result<Vec<Transition>, TransitionError> {
        let held = self.held(hand).ok_or(TransitionError::HandEmpty(hand))?;
        self.require_native_item(held.id)?;
        if !self.body.has(socket) {
            return Err(TransitionError::SocketAbsent(socket));
        }
        self.require_free(socket)?;
        let item = self.hands[hand.index()]
            .take()
            .ok_or(TransitionError::HandEmpty(hand))?;
        match Docked::new(item, socket) {
            Ok(docked) => {
                let transition = change(
                    &docked.item,
                    Some(Place::Hand(hand)),
                    Place::Socket(socket),
                    Cause::Dock,
                );
                self.sockets[socket.index()] = Some(docked);
                Ok(vec![transition])
            }
            Err(item) => {
                let kind = item.kind;
                self.hands[hand.index()] = Some(item);
                Err(TransitionError::DoesNotFit { socket, kind })
            }
        }
    }

    /// Draw what is docked on `socket` into `hand`.
    pub fn draw(&mut self, socket: Socket, hand: Hand) -> Result<Vec<Transition>, TransitionError> {
        self.require_empty(hand)?;
        let item = self.sockets[socket.index()]
            .as_ref()
            .ok_or(TransitionError::SocketEmpty(socket))?
            .item
            .id;
        self.require_native_item(item)?;
        let docked = self.sockets[socket.index()]
            .take()
            .ok_or(TransitionError::SocketEmpty(socket))?;
        Ok(vec![self.put_in_hand(
            docked.item,
            hand,
            Some(Place::Socket(socket)),
            Cause::Draw,
        )])
    }

    /// Hand what `from` holds to the other hand, which must be empty.
    pub fn hand_over(&mut self, from: Hand) -> Result<Vec<Transition>, TransitionError> {
        let to = from.other();
        let held = self.held(from).ok_or(TransitionError::HandEmpty(from))?;
        self.require_native_item(held.id)?;
        self.require_empty(to)?;
        let item = self.hands[from.index()]
            .take()
            .ok_or(TransitionError::HandEmpty(from))?;
        Ok(vec![self.put_in_hand(
            item,
            to,
            Some(Place::Hand(from)),
            Cause::HandOver,
        )])
    }

    /// Let go of what `hand` holds: a weapon stays where it falls, kept near the player; anything
    /// else leaves the table.
    pub fn let_go(
        &mut self,
        hand: Hand,
        release: Release,
    ) -> Result<Vec<Transition>, TransitionError> {
        let held = self.held(hand).ok_or(TransitionError::HandEmpty(hand))?;
        self.require_native_item(held.id)?;
        let item = self.hands[hand.index()]
            .take()
            .ok_or(TransitionError::HandEmpty(hand))?;
        let from = Place::Hand(hand);
        let cause = Cause::LetGo(release);
        Ok(vec![match Lying::new(item, release.departure()) {
            Ok(lying) => {
                let transition = change(
                    &lying.item,
                    Some(from),
                    Place::World(lying.departure),
                    cause,
                );
                self.world.push(lying);
                transition
            }
            Err(item) => left(&item, from, cause),
        }])
    }

    /// The weapon bound to `object`, lying in the world, is lost rather than dropped: it returns to
    /// the first free socket that fits it, or, with none free, to the player's feet. A weapon the
    /// player dropped at an ordinary pace is never left behind, only lost out of the world.
    pub fn lose(
        &mut self,
        object: ObjectAddress,
        why: LostWhy,
    ) -> Result<Vec<Transition>, TransitionError> {
        let found = self
            .locate(object)
            .ok_or(TransitionError::UnknownObject(object))?;
        let Place::World(departure) = found.place else {
            return Err(TransitionError::NotInWorld {
                item: found.id,
                place: found.place,
            });
        };
        if why == LostWhy::LeftBehind && departure != Departure::AtSpeed {
            return Err(TransitionError::NotLost {
                item: found.id,
                departure,
            });
        }
        let (item, from) = self.remove_at(found)?;
        Ok(self
            .onto_body(item, Some(from), Cause::Lost(why))
            .into_iter()
            .collect())
    }

    /// The game gives a weapon: it goes to an empty hand if one is free (the dominant first),
    /// otherwise to a free socket that fits it, otherwise to the player's feet.
    pub fn give(&mut self, give: Give) -> Result<Vec<Transition>, TransitionError> {
        if let Some(found) = self.locate(give.object) {
            return Err(found.already());
        }
        let item = Item {
            id: self.allocate(),
            kind: ItemKind::Weapon(give.weapon),
            binding: Binding::Live(give.object),
        };
        Ok(self
            .give_item(item, None, Cause::Given(give.source))
            .into_iter()
            .collect())
    }

    /// A restored item's object came: bind the item waiting for it.
    pub fn spawned(
        &mut self,
        item: ItemId,
        object: ObjectAddress,
    ) -> Result<Vec<Transition>, TransitionError> {
        if let Some(found) = self.locate(object) {
            return Err(found.already());
        }
        let entry = self
            .item_mut(item)
            .ok_or(TransitionError::UnknownItem(item))?;
        if !matches!(entry.binding, Binding::Awaiting(_)) {
            return Err(TransitionError::NotAwaiting(item));
        }
        entry.binding = Binding::Live(object);
        Ok(vec![Transition {
            item,
            kind: entry.kind,
            change: Change::Bound { object },
            cause: Cause::Spawned,
        }])
    }

    /// The game let go of the item bound to `object`, wherever the table has it: a weapon lies in
    /// the world where it fell, as one the player dropped, and anything else leaves the table. One
    /// already lying in the world stays as it is.
    pub fn dropped(&mut self, object: ObjectAddress) -> Result<Vec<Transition>, TransitionError> {
        let found = self
            .locate(object)
            .ok_or(TransitionError::UnknownObject(object))?;
        if let Place::World(_) = found.place {
            return Ok(Vec::new());
        }
        let (item, from) = self.remove_at(found)?;
        Ok(vec![match Lying::new(item, Departure::Dropped) {
            Ok(lying) => {
                let transition = change(
                    &lying.item,
                    Some(from),
                    Place::World(Departure::Dropped),
                    Cause::Dropped,
                );
                self.world.push(lying);
                transition
            }
            Err(item) => left(&item, from, Cause::Dropped),
        }])
    }

    /// Bind the compatible item awaiting this recorded socket, or admit a new item to a free socket.
    pub fn restored(&mut self, restored: Restored) -> Result<Vec<Transition>, TransitionError> {
        if let Some(found) = self.locate(restored.object) {
            return Err(found.already());
        }
        let admission = self
            .admit_restore(restored)
            .map_err(|_| TransitionError::NoRestoreSocket)?;
        Ok(self
            .commit_restore(admission)
            .expect("unchanged restore admission"))
    }

    /// The game takes items away, from wherever they are, the hands included.
    pub fn remove(
        &mut self,
        target: Removal,
        why: RemovalWhy,
    ) -> Result<Vec<Transition>, TransitionError> {
        let cause = Cause::Removed(why);
        let found = match target {
            Removal::Object(object) => self
                .locate(object)
                .ok_or(TransitionError::UnknownObject(object))?,
            Removal::Item(item) => {
                self.require_native_item(item)?;
                self.locate_item(item)
                    .ok_or(TransitionError::UnknownItem(item))?
            }
            Removal::AllWeapons => {
                return Ok(self.remove_from_body(|item| item.kind.weapon().is_some(), cause));
            }
        };
        let (item, from) = self.remove_at(found)?;
        Ok(vec![left(&item, from, cause)])
    }

    /// Remove every item `matches` picks, from wherever it is.
    pub(super) fn remove_where(
        &mut self,
        matches: impl Fn(&Item) -> bool,
        cause: Cause,
    ) -> Vec<Transition> {
        let mut out = self.remove_from_body(&matches, cause);
        let (gone, kept) = std::mem::take(&mut self.world)
            .into_iter()
            .partition(|lying| matches(&lying.item));
        self.world = kept;
        for lying in gone {
            out.push(left(&lying.item, Place::World(lying.departure), cause));
        }
        let (gone, kept) = std::mem::take(&mut self.safe_world)
            .into_iter()
            .partition(|lying| matches(&lying.item));
        self.safe_world = kept;
        for lying in gone {
            out.push(left(&lying.item, Place::World(Departure::Dropped), cause));
        }
        out
    }

    /// Remove every item `matches` picks from the hands and the sockets.
    fn remove_from_body(
        &mut self,
        matches: impl Fn(&Item) -> bool,
        cause: Cause,
    ) -> Vec<Transition> {
        let mut out = Vec::new();
        for hand in Hand::BOTH {
            if self.hands[hand.index()].as_ref().is_some_and(&matches)
                && let Some(item) = self.hands[hand.index()].take()
            {
                out.push(left(&item, Place::Hand(hand), cause));
            }
        }
        for socket in Socket::ALL {
            if self.sockets[socket.index()]
                .as_ref()
                .is_some_and(|d| matches(&d.item))
                && let Some(docked) = self.sockets[socket.index()].take()
            {
                out.push(left(&docked.item, Place::Socket(socket), cause));
            }
        }
        out
    }

    /// Put `item` onto the body as a give does: an empty hand (the dominant first), else a free
    /// socket that fits it, else the player's feet.
    pub(super) fn give_item(
        &mut self,
        item: Item,
        from: Option<Place>,
        cause: Cause,
    ) -> Option<Transition> {
        let dominant = self.body.dominant();
        match Hand::first_free(dominant, |hand| self.hands[hand.index()].is_none()) {
            Some(hand) => Some(self.put_in_hand(item, hand, from, cause)),
            None => self.onto_body(item, from, cause),
        }
    }

    /// Put `item` on the first free socket that fits it, or at the player's feet with none free.
    /// An item that is no weapon leaves the table, and makes no transition when it was not in it.
    pub(super) fn onto_body(
        &mut self,
        item: Item,
        from: Option<Place>,
        cause: Cause,
    ) -> Option<Transition> {
        let free = item.kind.weapon().and_then(|weapon| {
            self.body
                .preference(weapon)
                .find(|socket| self.sockets[socket.index()].is_none())
        });
        let item = match free {
            Some(socket) => match Docked::new(item, socket) {
                Ok(docked) => {
                    let transition = change(&docked.item, from, Place::Socket(socket), cause);
                    self.sockets[socket.index()] = Some(docked);
                    return Some(transition);
                }
                Err(item) => item,
            },
            None => item,
        };
        self.at_feet(item, from, cause)
    }

    /// Put `item` at the player's feet. An item that cannot lie in the world leaves the table, and
    /// makes no transition when it was not in it.
    fn at_feet(&mut self, item: Item, from: Option<Place>, cause: Cause) -> Option<Transition> {
        match Lying::new(item, Departure::Returned) {
            Ok(lying) => {
                let transition =
                    change(&lying.item, from, Place::World(Departure::Returned), cause);
                self.world.push(lying);
                Some(transition)
            }
            Err(item) => from.map(|from| left(&item, from, cause)),
        }
    }

    /// Put `item` into `hand`, which the caller has checked is empty.
    pub(super) fn put_in_hand(
        &mut self,
        item: Item,
        hand: Hand,
        from: Option<Place>,
        cause: Cause,
    ) -> Transition {
        let transition = change(&item, from, Place::Hand(hand), cause);
        self.hands[hand.index()] = Some(item);
        transition
    }

    fn require_native_item(&self, item: ItemId) -> Result<(), TransitionError> {
        if self.safe_item(item).is_some() {
            return Err(TransitionError::SafeItemRequiresCheckedMove(item));
        }
        Ok(())
    }

    pub(super) fn require_empty(&self, hand: Hand) -> Result<(), TransitionError> {
        match &self.hands[hand.index()] {
            Some(item) => Err(TransitionError::HandOccupied {
                hand,
                item: item.id,
            }),
            None => Ok(()),
        }
    }

    fn require_free(&self, socket: Socket) -> Result<(), TransitionError> {
        match &self.sockets[socket.index()] {
            Some(docked) => Err(TransitionError::SocketOccupied {
                socket,
                item: docked.item.id,
            }),
            None => Ok(()),
        }
    }

    /// Where the item bound to `object` is.
    pub(super) fn locate(&self, object: ObjectAddress) -> Option<Found> {
        self.locate_by(|item| item.binding == Binding::Live(object))
    }

    pub(super) fn locate_item(&self, id: ItemId) -> Option<Found> {
        self.locate_by(|item| item.id == id)
    }

    fn locate_by(&self, matches: impl Fn(&Item) -> bool) -> Option<Found> {
        let found = |spot, item: &Item, place| Found {
            spot,
            id: item.id,
            kind: item.kind,
            place,
        };
        for hand in Hand::BOTH {
            if let Some(item) = self.hands[hand.index()].as_ref().filter(|i| matches(i)) {
                return Some(found(Spot::Hand(hand), item, Place::Hand(hand)));
            }
        }
        for socket in Socket::ALL {
            if let Some(docked) = self.sockets[socket.index()]
                .as_ref()
                .filter(|d| matches(&d.item))
            {
                return Some(found(
                    Spot::Socket(socket),
                    &docked.item,
                    Place::Socket(socket),
                ));
            }
        }
        self.world
            .iter()
            .enumerate()
            .find(|(_, lying)| matches(&lying.item))
            .map(|(index, lying)| {
                found(
                    Spot::World(index),
                    &lying.item,
                    Place::World(lying.departure),
                )
            })
            .or_else(|| {
                self.safe_world
                    .iter()
                    .enumerate()
                    .find(|(_, lying)| matches(&lying.item))
                    .map(|(index, lying)| {
                        found(
                            Spot::SafeWorld(index),
                            &lying.item,
                            Place::World(Departure::Dropped),
                        )
                    })
            })
    }

    pub(super) fn item_mut(&mut self, id: ItemId) -> Option<&mut Item> {
        let hands = self.hands.iter_mut().flatten();
        let sockets = self.sockets.iter_mut().flatten().map(|d| &mut d.item);
        let world = self.world.iter_mut().map(|l| &mut l.item);
        let safe_world = self.safe_world.iter_mut().map(|lying| &mut lying.item);
        hands
            .chain(sockets)
            .chain(world)
            .chain(safe_world)
            .find(|item| item.id == id)
    }

    /// Take the item [`Loadout::locate`] found out of the table, with where it was.
    pub(super) fn remove_at(&mut self, found: Found) -> Result<(Item, Place), TransitionError> {
        let item = match found.spot {
            Spot::Hand(hand) => self.hands[hand.index()].take(),
            Spot::Socket(socket) => self.sockets[socket.index()].take().map(|d| d.item),
            Spot::World(index) if index < self.world.len() => Some(self.world.remove(index).item),
            Spot::World(_) => None,
            Spot::SafeWorld(index) if index < self.safe_world.len() => {
                Some(self.safe_world.remove(index).item)
            }
            Spot::SafeWorld(_) => None,
        };
        // A spot found and used under one borrow always holds its item; the error keeps a
        // misuse from panicking.
        item.map(|item| (item, found.place))
            .ok_or(TransitionError::UnknownItem(found.id))
    }
}

/// Where an item sits in the table's containers.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Spot {
    Hand(Hand),
    Socket(Socket),
    World(usize),
    SafeWorld(usize),
}

/// An item [`Loadout::locate`] found: where it sits, and what it is.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) spot: Spot,
    pub(super) id: ItemId,
    pub(super) kind: ItemKind,
    pub(super) place: Place,
}

impl Found {
    /// The refusal of an object that is already this item.
    fn already(self) -> TransitionError {
        TransitionError::AlreadyInTable {
            item: self.id,
            place: self.place,
        }
    }
}

/// The transition of `item` arriving at `to`, from `from` or from outside the table.
pub(super) fn change(item: &Item, from: Option<Place>, to: Place, cause: Cause) -> Transition {
    Transition {
        item: item.id,
        kind: item.kind,
        change: match from {
            Some(from) => Change::Moved { from, to },
            None => Change::Entered { to },
        },
        cause,
    }
}

pub(super) fn left(item: &Item, from: Place, cause: Cause) -> Transition {
    Transition {
        item: item.id,
        kind: item.kind,
        change: Change::Left { from },
        cause,
    }
}
