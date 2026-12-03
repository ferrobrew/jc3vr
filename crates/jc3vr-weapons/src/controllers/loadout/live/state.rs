//! The live table's state behind its lock: the table, the per-hand runtime state the events fold
//! against, and the resets' and the caches' holds.

use std::time::Instant;

use jc3vr_core::published::EventLog;
use jc3vr_input::frame::Hand;

use crate::controllers::loadout::{
    binding::{Awaiting, Binding, ObjectAddress},
    event::Event,
    item::ItemKind,
    live::{
        Arrival, Expect, HeldOthers, LOG_LINES, LiveStatus, Pending, Tick, Whereabouts,
        expect::landing, hands, hands::Held, published,
    },
    projection::StoreProjection,
    reset::{CacheKind, ResetKind},
    socket::BodyLayout,
    table::{Loadout, Place},
    transition::{Release, TakeSource},
};

pub(super) struct Live {
    pub(super) table: Loadout,
    /// Whether the table runs: it starts from the slots on the first tick with the inventory on.
    pub(super) started: bool,
    /// The hand expecting the next weapon the game wields: per-hand runtime state, not a place.
    pub(super) pending: Option<Pending>,
    /// What brought each hand's weapon there, by [`Hand::index`] ([`origin`]).
    pub(super) origins: [Option<Expect>; 2],
    /// Whether the player travels fast, as of the last input tick.
    pub(super) fast: bool,
    /// The weapon the game's forced neutral state unequipped, which its hand keeps until the
    /// reconcile wields or arms it again: per-hand runtime state, not a place.
    pub(super) neutral: Option<ObjectAddress>,
    /// The weapon the last take put into a hand, since the last input tick: it is not taken for a
    /// departure on that tick, when the game's capture of the wielded weapon is still the take's
    /// predecessor.
    pub(super) took: Option<ObjectAddress>,
    /// The weapon a take displaced from the game's hands, which the game may still wield from its
    /// socket: it stays docked until the game stops wielding it or the table moves it off the
    /// socket.
    pub(super) displaced: Option<ObjectAddress>,
    /// When the last input tick ran, for the expectation's age.
    pub(super) last: Option<Instant>,
    pub(super) reset: ResetWatch,
    pub(super) mission: Hold,
    pub(super) challenge: Hold,
    pub(super) transitions: u64,
    pub(super) refusals: u64,
    pub(super) log: EventLog<String, LOG_LINES>,
}

/// A spawn reset or a load waiting for the next input tick to report the slots it left.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(super) struct ResetWatch {
    /// The reset's pre-reset event came, and its completion has not been folded yet.
    pub(super) began: bool,
    pub(super) completed: bool,
    /// When the completion was first seen, for the wait on the slots' spawns.
    pub(super) completed_at: Option<Instant>,
    /// The game respawned the player before the reset ([`respawning`]).
    pub(super) respawn: bool,
    /// The game loaded the player's save data since the last completion.
    pub(super) loaded: bool,
    /// The frontend reset the game's systems since the last completion.
    pub(super) frontend: bool,
    /// The mission manager replayed its checkpoint snapshot for this respawn.
    pub(super) checkpoint: bool,
}

impl ResetWatch {
    /// What the reset was: a load of the save data or the frontend starts the table again, the
    /// player's respawn empties the hands, and anything else (a fast travel, a challenge's start,
    /// retry, or abort) is a travel.
    pub(super) fn kind(&self) -> ResetKind {
        if self.loaded || self.frontend {
            ResetKind::Load
        } else if self.respawn {
            ResetKind::Respawn
        } else {
            ResetKind::Travel
        }
    }
}

/// A mission's or a challenge's hold of the player's weapons.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Hold {
    Idle,
    /// The weapons are taken, and the give-back is still to come.
    Taken,
    /// The give-back ran at this moment; it is folded once the slots settle.
    Restoring(Instant),
}

impl Live {
    pub(super) fn restore_ready(&self) -> bool {
        self.started
            && !(self.reset.began || self.reset.completed)
            && !matches!(self.mission, Hold::Restoring(_))
            && !matches!(self.challenge, Hold::Restoring(_))
    }

    pub(super) const fn new() -> Live {
        Live {
            table: Loadout::new(BodyLayout::full(Hand::Right)),
            started: false,
            pending: None,
            origins: [None; 2],
            fast: false,
            neutral: None,
            took: None,
            displaced: None,
            last: None,
            reset: ResetWatch {
                began: false,
                completed: false,
                completed_at: None,
                respawn: false,
                loaded: false,
                frontend: false,
                checkpoint: false,
            },
            mission: Hold::Idle,
            challenge: Hold::Idle,
            transitions: 0,
            refusals: 0,
            log: EventLog::new(),
        }
    }

    pub(super) fn held_by(&self, cache: CacheKind) -> Hold {
        match cache {
            CacheKind::Mission => self.mission,
            CacheKind::Challenge => self.challenge,
            CacheKind::Checkpoint => Hold::Idle,
        }
    }

    pub(super) fn hold_mut(&mut self, cache: CacheKind) -> &mut Hold {
        match cache {
            CacheKind::Challenge => &mut self.challenge,
            CacheKind::Mission | CacheKind::Checkpoint => &mut self.mission,
        }
    }

    /// Fold `event`, logging what it did or why it was refused. Returns, for a store or a cache,
    /// the slots and the sidecar the game should be given.
    pub(super) fn fold(&mut self, event: Event) -> Option<StoreProjection> {
        match self.table.fold(event) {
            Ok(folded) => {
                for transition in &folded.transitions {
                    tracing::info!(target: "controllers", "{transition}");
                    self.push(transition.to_string());
                }
                self.transitions += folded.transitions.len() as u64;
                folded.store
            }
            Err(error) => {
                tracing::info!(target: "controllers", %error, "loadout: an event was refused");
                self.refusals += 1;
                self.push(format!("refused: {error}"));
                None
            }
        }
    }

    /// The game's moves of the hands' weapons the table has not seen yet: first each weapon in a
    /// hand of the table's that the game no longer wields and that is not armed there (the game
    /// holstered or dropped it on its own), then the wielded weapon landing in a hand when the table
    /// has it in none. A weapon a take displaced from the game's hands stays docked while the game
    /// still wields it from its socket. Returns the wielded weapon's arrival.
    pub(super) fn hand_moves(&mut self, tick: &Tick) -> Option<Arrival> {
        let took = self.took.take();
        let wielded = tick.wielded.map(|h| h.object);
        self.displaced = self.displaced.filter(|&object| {
            Some(object) == wielded && matches!(self.place_of(object), Some(Place::Socket(_)))
        });
        // The forced neutral state's weapon is kept until it is wielded or armed again, or no hand
        // holds it.
        self.neutral = self.neutral.filter(|&object| {
            Some(object) != wielded
                && !tick.armed.contains(&Some(object))
                && self.hand_holding(object).is_some()
        });
        for hand in Hand::BOTH {
            let Some(object) = self
                .table
                .held(hand)
                .filter(|item| item.kind.weapon().is_some())
                .and_then(|item| item.binding.address())
            else {
                continue;
            };
            if Some(object) == wielded
                || Some(object) == took
                || tick.armed.contains(&Some(object))
                || Some(object) == self.neutral
            {
                continue;
            }
            let Some(whereabouts) = whereabouts(tick, object) else {
                continue;
            };
            if let Some(event) = hands::departure(&self.table, hand, object, whereabouts) {
                let event = self.at_pace(event);
                self.fold(event);
            }
        }
        let held = tick.wielded?;
        // A weapon the game still wields from a socket after a take is the one the take displaced:
        // it stays docked rather than coming off its socket into the free hand.
        if self.displaced == Some(held.object) {
            tracing::debug!(
                target: "controllers",
                "loadout: the weapon the game still wields stays on its socket; a take displaced it"
            );
            return None;
        }
        self.land(held)
    }

    /// The hands' props, grenades, and charges as the physical hands and the throws have them: a
    /// hand that let go of one, or whose grenade went off, leaves it, and one that took one takes
    /// it ([`hands::other_departure`], [`hands::other_arrival`]).
    pub(super) fn sync_others(&mut self, others: &HeldOthers) {
        for hand in Hand::BOTH {
            let wanted = others.hands[hand.index()];
            let thrown = others.thrown[hand.index()];
            if let Some(event) = hands::other_departure(&self.table, hand, wanted, thrown) {
                self.fold(event);
            }
            if let Some(event) = hands::other_arrival(&self.table, hand, wanted) {
                self.fold(event);
            }
        }
    }

    /// Land the weapon `held` the game wields in a hand, when the table has it in none: the hand
    /// that expected it, or a free one. Nothing is folded while that hand holds something, and the
    /// expectation is kept: the weapon is left to the game's layout until the hand empties, rather
    /// than refused anew every tick.
    pub(super) fn land(&mut self, held: Held) -> Option<Arrival> {
        if self.hand_holding(held.object).is_some() {
            return None;
        }
        let free = Hand::BOTH.map(|hand| self.table.held(hand).is_none());
        let (hand, expect, used) = landing(
            self.pending,
            held.object,
            free,
            self.table.body().dominant(),
        );
        if !free[hand.index()] {
            return None;
        }
        if used {
            self.pending = None;
        }
        let source = match expect {
            Some(Expect::Take(source, _)) => source,
            Some(Expect::Draw) | None => TakeSource::Give,
        };
        let event = hands::arrival(&self.table, hand, held, source)?;
        self.fold(event);
        if self.hand_holding(held.object) != Some(hand) {
            return None;
        }
        self.origins[hand.index()] = expect;
        Some(Arrival { hand, expect })
    }

    /// `event` as at the player's pace: a let-go while the player travels fast is one at speed.
    pub(super) fn at_pace(&self, event: Event) -> Event {
        match event {
            Event::LetGo {
                hand,
                release: Release::Dropped,
            } if self.fast => Event::LetGo {
                hand,
                release: Release::AtSpeed,
            },
            other => other,
        }
    }

    /// The hand the table holds the object at `object` in.
    pub(super) fn hand_holding(&self, object: ObjectAddress) -> Option<Hand> {
        Hand::BOTH.into_iter().find(|&hand| {
            self.table
                .held(hand)
                .is_some_and(|item| item.binding == Binding::Live(object))
        })
    }

    /// Publish the hands and the places on the body for the detours, forgetting the origin of a
    /// hand that holds nothing.
    pub(super) fn publish_places(&mut self) {
        for hand in Hand::BOTH {
            let weapon = self
                .table
                .held(hand)
                .is_some_and(|item| matches!(item.kind, ItemKind::Weapon(_)));
            if !weapon {
                self.origins[hand.index()] = None;
            }
        }
        published::publish(&self.table);
    }

    /// Bind each item waiting to be spawned again to a weapon of its type the carry set kept and
    /// the table does not know: a mission's stash keeps the carried weapons' objects, which its
    /// give-back brings back.
    pub(super) fn rebind_kept(&mut self, carried: &[(ObjectAddress, u32)]) {
        let waiting: Vec<_> = self
            .table
            .items()
            .filter(|item| item.binding == Binding::Awaiting(Awaiting::Respawn))
            .filter_map(|item| Some((item.id, item.kind.weapon()?.tag_hash())))
            .collect();
        for (item, tag) in waiting {
            let kept = carried
                .iter()
                .find(|&&(object, kept_tag)| kept_tag == tag && self.place_of(object).is_none());
            if let Some(&(object, _)) = kept {
                self.fold(Event::Spawned { item, object });
            }
        }
    }

    pub(super) fn place_of(&self, object: ObjectAddress) -> Option<Place> {
        self.table
            .items()
            .find(|item| item.binding == Binding::Live(object))
            .map(|item| item.place)
    }

    pub(super) fn lies_in_world(&self, object: ObjectAddress) -> bool {
        matches!(self.place_of(object), Some(Place::World(_)))
    }

    pub(super) fn push(&mut self, line: String) {
        self.log.push(line);
    }

    /// The status to publish, without the tick's snapshot.
    pub(super) fn published(&self) -> LiveStatus {
        LiveStatus {
            snapshot: None,
            transitions: self.transitions,
            refusals: self.refusals,
            log: self.log.clone(),
        }
    }
}

/// Where `object` went when it left the hands, or `None` while the carry set keeps it off the slots.
fn whereabouts(tick: &Tick, object: ObjectAddress) -> Option<Whereabouts> {
    if tick.carried.iter().any(|&(o, _)| o == object) {
        // Off the slots the game neither wields nor holsters it: the hand keeps it, and the
        // reconcile arms it.
        None
    } else if tick.slots.iter().any(|slot| slot.object == object) {
        Some(Whereabouts::Slot)
    } else {
        Some(Whereabouts::Away)
    }
}
