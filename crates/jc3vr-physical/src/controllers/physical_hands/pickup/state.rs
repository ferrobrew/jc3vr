//! The pickups' state across ticks: each hand's hold, the grip it keeps on what it cannot simply
//! carry, and what the input tick last asked of it.

use glam::Vec3;
use jc3gi::{character::character::Character, physics::PhysicsGameObject};
use jc3vr_body::controllers::{
    fingers::grip::GripSource,
    grab::{
        PickupKind,
        world_reach::{Reach, TargetKind},
    },
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use jc3vr_input::{
    frame::{Hand, Pose},
    motion,
};

use crate::controllers::physical_hands::{
    carry_collision::{Assembly, Subject},
    characters::{Regrip, Seize},
    doors::{Latch, tearing::TearGrip},
    grasp::{Grip, Strain},
    grip_sources,
    pickup::{
        diagnostics,
        diagnostics::{ConsumerResult, RequestKey, scan::Scan},
    },
};

/// The pickups' state across ticks.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PickupState {
    /// Each hand's hold. A hold is set, replaced, or ended through [`Self::set_held`] or
    /// [`Self::take_held`], which end its strain with it.
    pub(crate) held: [Option<Held>; 2],
    /// The display time each hand took what it holds, from which its throw reads the hand's
    /// history ([`jc3vr_body::controllers::physics::release::at`]).
    pub(crate) held_since: [f64; 2],
    /// Each hand's grip on a latched door, before the latch gives.
    pub(crate) latches: [Option<Latch>; 2],
    pub(crate) doors: [Option<TearGrip>; 2],
    /// Each hand's grip on a character.
    pub(crate) seizes: [Option<Seize>; 2],
    /// Each hand waiting to take hold of a character it threw off their feet.
    pub(crate) regrips: [Option<Regrip>; 2],
    /// The hands that yanked a seated character, for the input tick to click the vehicle entry.
    pub(crate) hijack_clicks: [bool; 2],
    pub(crate) requests: [Option<Request>; 2],
    /// The accepted local request whose hold the simulation still observes.
    pub(crate) evidence_holds: [Option<RequestKey>; 2],
    pub(crate) scans: [Scan; 2],
    /// When the input tick last acted on the grips.
    pub(crate) input_at: Option<Stamp>,
    /// The player character's world velocity at the last tick, from which a carried object takes
    /// on the character's change of velocity.
    pub(crate) carrier_velocity: Option<Vec3>,
    pub(crate) carrier_pose: Option<Pose>,
    pub(crate) carrier_angular: Vec3,
    /// How far each hand's hold strains from it, for the body it was measured on.
    pub(crate) strains: [Option<HeldStrain>; 2],
    /// How hard each hand pulled what it holds at the last tick, for the body it was measured on.
    pub(crate) pulls: [Option<HeldPull>; 2],
}

impl PickupState {
    pub(crate) const fn new() -> Self {
        Self {
            held: [None; 2],
            held_since: [f64::NEG_INFINITY; 2],
            latches: [None; 2],
            doors: [None; 2],
            seizes: [None; 2],
            regrips: [None; 2],
            hijack_clicks: [false; 2],
            requests: [None; 2],
            evidence_holds: [None; 2],
            scans: [Scan::new(); 2],
            input_at: None,
            carrier_velocity: None,
            carrier_pose: None,
            carrier_angular: Vec3::ZERO,
            strains: [None; 2],
            pulls: [None; 2],
        }
    }

    /// Set, replace, or end the hold of the hand at `index`, and with it the hand's strain: a new
    /// hold of the same body starts fresh rather than inheriting a caught hold's stuck time.
    pub(crate) fn set_held(&mut self, index: usize, held: Option<Held>) {
        if held.is_some_and(|new| self.held[index].is_none_or(|old| !old.same(&new))) {
            self.held_since[index] = motion::latest_time().unwrap_or(f64::NEG_INFINITY);
        }
        self.held[index] = held;
        self.strains[index] = None;
        self.pulls[index] = None;
    }

    /// End the hold of the hand at `index`, and with it the hand's strain ([`Self::set_held`]).
    pub(crate) fn take_held(&mut self, index: usize) -> Option<Held> {
        self.strains[index] = None;
        self.pulls[index] = None;
        self.held[index].take()
    }

    /// The strain of `hand`'s hold of `held`, fresh for a hold it was not measured on.
    pub(crate) fn strain(&self, hand: Hand, held: &Held) -> Strain {
        self.strains[hand.index()]
            .filter(|s| s.object == held.object && s.body == held.body)
            .map_or_else(Strain::default, |s| s.strain)
    }

    pub(crate) fn set_strain(&mut self, hand: Hand, held: &Held, strain: Strain) {
        self.strains[hand.index()] = Some(HeldStrain {
            object: held.object,
            body: held.body,
            strain,
        });
    }

    /// The share of its strength `hand` pulled `held` with at the last tick, `0..=1`; all of it
    /// for a hold whose pull was not measured, which its strain then judges by its lag alone.
    pub(crate) fn pull_share(&self, hand: Hand, held: &Held) -> f32 {
        self.pulls[hand.index()]
            .filter(|p| p.object == held.object && p.body == held.body)
            .map_or(1.0, |p| p.share)
    }

    /// Note that `hand` pulled `held` with `share` of its strength this tick.
    pub(crate) fn set_pull_share(&mut self, hand: Hand, held: &Held, share: f32) {
        self.pulls[hand.index()] = share.is_finite().then_some(HeldPull {
            object: held.object,
            body: held.body,
            share: share.clamp(0.0, 1.0),
        });
    }

    /// The kind of a hold of `body` of `object`, and whether it joins: a second hand on a body the
    /// other hand holds takes the first hold's, so that the two never disagree; otherwise `kind`,
    /// joined as [`HeldKind::joined`] allows `joined`.
    pub(crate) fn body_mode(
        &self,
        object: GamePtr<PhysicsGameObject>,
        body: u32,
        kind: HeldKind,
        joined: bool,
    ) -> (HeldKind, bool) {
        self.held
            .iter()
            .flatten()
            .find(|h| h.object == object && h.body == body)
            .map_or((kind, kind.joined(joined)), |h| (h.kind, h.joined))
    }

    /// Turn every hold of `body` of `object` into a carried door hold, so that the pull a latch
    /// hands over as it gives goes on through the carry rather than a joint.
    pub(crate) fn carry_body(&mut self, object: GamePtr<PhysicsGameObject>, body: u32) {
        for holder in self
            .held
            .iter_mut()
            .flatten()
            .filter(|h| h.object == object && h.body == body)
        {
            holder.joined = false;
            holder.kind = HeldKind::Door;
        }
    }

    /// What `hand`'s grip holds, for a recorded release: what it is, and the held object and its
    /// body when the hold names one.
    pub(crate) fn grip_subject(&self, hand: Hand) -> Option<GripSubject> {
        let i = hand.index();
        if let Some(held) = self.held[i] {
            return Some(GripSubject {
                held: held.kind.label(),
                object: Some(held.object.address()),
                body: Some(held.body),
            });
        }
        let held = if self.latches[i].is_some() {
            "a latched door"
        } else if self.doors[i].is_some() {
            "a door being torn off"
        } else if self.seizes[i].is_some() {
            "a character"
        } else if self.regrips[i].is_some() {
            "a character thrown off their feet"
        } else {
            return None;
        };
        Some(GripSubject {
            held,
            object: None,
            body: None,
        })
    }

    pub(crate) fn holding(&self, hand: Hand) -> bool {
        self.held[hand.index()].is_some()
    }

    /// Whether the hand owns a grip or has a grab waiting for the simulation tick.
    pub(crate) fn has_interaction(&self, hand: Hand) -> bool {
        let Self {
            held,
            held_since: _,
            latches,
            doors,
            seizes,
            regrips,
            requests,
            hijack_clicks: _,
            evidence_holds: _,
            scans: _,
            input_at: _,
            carrier_velocity: _,
            carrier_pose: _,
            carrier_angular: _,
            strains: _,
            pulls: _,
        } = self;
        let i = hand.index();
        held[i].is_some()
            || latches[i].is_some()
            || doors[i].is_some()
            || seizes[i].is_some()
            || regrips[i].is_some()
            || match requests[i] {
                Some(Request::Grab(_) | Request::ObservedGrab(_)) => true,
                Some(Request::Release) | None => false,
            }
    }

    /// What kind of target the object `hand` holds is, when it holds one.
    pub(crate) fn held_kind(&self, hand: Hand) -> Option<PickupKind> {
        self.held[hand.index()].map(|held| match held.kind {
            HeldKind::Prop => PickupKind::Prop,
            HeldKind::Articulated => PickupKind::Hinged,
            HeldKind::Door => PickupKind::Door,
            HeldKind::Ragdoll => PickupKind::Character,
        })
    }

    /// Whether `hand` grips a latched door.
    pub(crate) fn latched(&self, hand: Hand) -> bool {
        self.latches[hand.index()].is_some()
    }

    /// Whether `hand` carries what it holds, rather than holding it through a joint.
    pub(crate) fn carrying(&self, hand: Hand) -> bool {
        self.held[hand.index()].is_some_and(|h| !h.joined)
    }

    /// What `hand` holds, for its finger pose: the grip's source, and the held body when the hand
    /// holds one rather than gripping a latched door or a character.
    pub(crate) fn grip(&self, hand: Hand) -> Option<(GripSource, Option<u32>)> {
        let i = hand.index();
        if let Some(held) = self.held[i] {
            return Some((held.kind.source(), Some(held.body)));
        }
        if self.latches[i].is_some() {
            return Some((grip_sources::DOOR, None));
        }
        (self.seizes[i].is_some() || self.regrips[i].is_some())
            .then_some((grip_sources::CHARACTER, None))
    }

    /// The loose object each hand carries, by [`Hand::index`]: a hold of a prop, not a grip on
    /// something hinged, a door, or a character.
    pub(crate) fn props(&self) -> [Option<GamePtr<PhysicsGameObject>>; 2] {
        self.held
            .map(|h| h.filter(|h| h.kind == HeldKind::Prop).map(|h| h.object))
    }

    pub(super) fn collision_subjects(&self) -> [Option<Subject>; 2] {
        Hand::BOTH.map(|hand| {
            let i = hand.index();
            if let Some(held) = self.held[i] {
                return Some(Subject {
                    body: held.body,
                    owner: held.object,
                    assembly: match held.kind {
                        HeldKind::Prop | HeldKind::Articulated => Assembly::Component,
                        HeldKind::Ragdoll => Assembly::Character,
                        HeldKind::Door => Assembly::Body,
                    },
                });
            }
            if let Some(latch) = self.latches[i] {
                return Some(Subject {
                    body: latch.vehicle_body,
                    owner: latch.door.vehicle.physics_object(),
                    assembly: Assembly::Body,
                });
            }
            let seize = self.seizes[i].or(self.regrips[i].map(|regrip| regrip.seize))?;
            Some(Subject {
                body: seize.target.body,
                owner: seize.target.character.physics_object(),
                assembly: Assembly::Character,
            })
        })
    }

    /// The objects the hands hold.
    pub(crate) fn held_objects(&self) -> [Option<GamePtr<PhysicsGameObject>>; 2] {
        self.held.map(|h| h.map(|h| h.object))
    }

    /// Let go of everything without throwing, and forget the requests.
    pub(crate) fn drop_all(&mut self) {
        for hand in Hand::BOTH {
            self.replace_request(hand, None, ConsumerResult::Cleared);
        }
        self.evidence_holds = [None; 2];
        self.held = [None; 2];
        self.strains = [None; 2];
        self.pulls = [None; 2];
        crate::controllers::physical_hands::impacts::publish([None; 2]);
        crate::controllers::physical_hands::carry_collision::publish([None; 2]);
        self.latches = [None; 2];
        self.doors = [None; 2];
        self.seizes = [None; 2];
        self.regrips = [None; 2];
        self.hijack_clicks = [false; 2];
        self.requests = [None; 2];
        self.carrier_velocity = None;
        self.carrier_pose = None;
        self.carrier_angular = Vec3::ZERO;
    }

    /// Replace `hand`'s request with `request`, recording a displaced observed grab in the
    /// diagnostics as `displaced`.
    pub(crate) fn replace_request(
        &mut self,
        hand: Hand,
        request: Option<Request>,
        displaced: ConsumerResult,
    ) {
        if let Some(Request::ObservedGrab(key)) = self.requests[hand.index()] {
            diagnostics::consumed(hand, key, displaced);
        }
        self.requests[hand.index()] = request;
    }
}

/// One hand's hold.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Held {
    pub(crate) object: GamePtr<PhysicsGameObject>,
    pub(crate) body: u32,
    pub(crate) grip: Grip,
    pub(crate) mass_kg: f32,
    /// The character whose ragdoll the held body belongs to.
    pub(crate) ragdoll: Option<GamePtr<Character>>,
    /// Whether the hand holds the object through a joint rather than carrying it.
    pub(crate) joined: bool,
    pub(crate) kind: HeldKind,
}

impl Held {
    pub(crate) fn same(&self, other: &Held) -> bool {
        self.object == other.object && self.body == other.body
    }

    pub(crate) fn same_assembly(&self, other: &Held) -> bool {
        self.same(other) || self.ragdoll.is_some() && self.ragdoll == other.ragdoll
    }

    /// Whether letting go throws this hold rather than leaving it with the velocity its joint gave
    /// it: the last hand lets go, and a ragdoll is thrown even when joined, since its joint would
    /// otherwise hold the body to the hand.
    pub(crate) fn throws_on_release(&self, shared: bool) -> bool {
        !shared && (!self.joined || self.kind == HeldKind::Ragdoll)
    }
}

/// A hold's [`Strain`], with the body it was measured on.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct HeldStrain {
    object: GamePtr<PhysicsGameObject>,
    body: u32,
    strain: Strain,
}

/// How hard a hand pulled what it holds, with the body it was measured on.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct HeldPull {
    object: GamePtr<PhysicsGameObject>,
    body: u32,
    /// The share of the hand's strength the pull used, `0..=1`.
    share: f32,
}

/// What a held body is to the hand, for its finger pose.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum HeldKind {
    /// A loose object.
    Prop,
    /// An object hinged to the world or another body.
    Articulated,
    /// A vehicle's door, held once open.
    Door,
    /// A body of a character's ragdoll.
    Ragdoll,
}

impl HeldKind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Prop => "a prop",
            Self::Articulated => "an articulated object",
            Self::Door => "a door",
            Self::Ragdoll => "a ragdoll",
        }
    }

    /// Whether a hold of this kind joins the hand's body to what it holds when the hand has one: a
    /// loose prop is carried rather than joined, so the hand's body never fights it; every other
    /// kind joins. A ragdoll joins by the bone the hand took, and the rest of it hangs from that
    /// bone by the ragdoll's own constraints.
    pub(crate) fn joined(self, requested: bool) -> bool {
        requested && self != Self::Prop
    }

    /// Whether what a hold of this kind holds hangs on constraints of its own, which store momentum
    /// a joined hand's drive does not see: a ragdoll's, an articulated object's, and a door's
    /// hinge. The drive pulls such a body softly, within a slack per step, and the hand is drawn at
    /// its seat on the body; pushed to close its lag in one step instead, the hand's light body
    /// overshoots past the joint each step and the joint drags it back on the next, so the hand and
    /// the held body snap between two places.
    pub(crate) const fn hangs_on_constraints(self) -> bool {
        matches!(self, Self::Ragdoll | Self::Articulated | Self::Door)
    }

    pub(crate) fn carrier_transport(self, joined: bool, liftable: bool) -> bool {
        !joined && liftable && matches!(self, Self::Prop | Self::Ragdoll)
    }

    pub(crate) fn of(kind: &TargetKind) -> Self {
        match kind {
            TargetKind::Articulated { .. } => HeldKind::Articulated,
            TargetKind::Door(_) => HeldKind::Door,
            TargetKind::Character(_) => HeldKind::Ragdoll,
            TargetKind::Prop { .. } | TargetKind::Weapon => HeldKind::Prop,
        }
    }

    const fn source(self) -> GripSource {
        match self {
            HeldKind::Prop => grip_sources::PICKUP,
            HeldKind::Articulated => grip_sources::ARTICULATED,
            HeldKind::Door => grip_sources::DOOR,
            HeldKind::Ragdoll => grip_sources::CHARACTER,
        }
    }
}

/// What a grip held, as [`PickupState::grip_subject`] names it.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct GripSubject {
    pub(crate) held: &'static str,
    /// The object's address, a value for the recording.
    pub(crate) object: Option<usize>,
    pub(crate) body: Option<u32>,
}

/// What the input tick asked of a hand.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Request {
    Grab(Reach),
    /// A local pickup with the exact input observation that queued it.
    ObservedGrab(RequestKey),
    Release,
}

impl Request {
    pub(crate) fn grab(self) -> Option<(Reach, Option<RequestKey>)> {
        match self {
            Self::Grab(reach) => Some((reach, None)),
            Self::ObservedGrab(key) => Some((key.target, Some(key))),
            Self::Release => None,
        }
    }
}
