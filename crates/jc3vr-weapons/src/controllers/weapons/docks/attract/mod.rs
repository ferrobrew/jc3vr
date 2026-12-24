//! The sockets' attraction: a weapon let go of near a free socket that takes it, though outside the
//! socket's own reach, travels into the socket rather than falling. Pure.
//!
//! A socket's reach ([`crate::controllers::weapons::volumes::SocketTuning`]) is tight, so that a grab
//! between two sockets takes the nearer one. Putting a weapon back needs less precision than that:
//! the back's sockets are behind the head, out of sight, and a seated player's chair stands
//! between the hand and the shoulder blade. Each free socket that takes the weapon a hand holds
//! therefore has a wider attraction around its centre ([`AttractionTuning`]), which only a release
//! consults, after the socket's own reach has found nothing.
//!
//! The attraction is limited on two sides, so that a weapon dropped on purpose still falls:
//!
//! - a socket on the back or a hip attracts only a hand that is not out in front of the body (a
//!   weapon let go of in front of the chest or the belly is being dropped);
//! - a hand moving fast at the release is throwing the weapon, which the attraction never catches.
//!
//! The weapon then travels from the hand into the socket over a time set by the distance
//! ([`travel_s`]), along the dock's own slide.
//!
//! A taken socket attracts too, for a swap ([`swap_attractors`]): the weapon docked there falls
//! clear and the released one docks in its place, so a weapon put away over a full shoulder or on
//! a full hip never just falls.
//!
//! A hand holding a weapon that comes into a socket's attraction feels one tick ([`ZoneWatch`]),
//! which says that letting go there docks it: the back's sockets cannot be seen, so the hand finds
//! them by feel. The tick does not repeat while the hand stays, and comes again only once the hand
//! has left the attraction by a margin, so a hand resting on its edge does not buzz. A hand that gets
//! its weapon where it already is in an attraction, as a draw does, came into nothing and feels only
//! the draw's click.

use glam::Vec3;
use jc3vr_body::controllers::grab::{Candidate, GrabVolume};
use jc3vr_input::frame::Hand;
use serde::Deserialize;

use crate::controllers::{
    loadout::Socket,
    weapons::{docks::SocketUse, volumes::BodyFrame},
};

/// How near, how fast, and where a let-go gun is drawn into a holster.
///
/// How far each kind of socket attracts a released weapon, where the hand must be, and how fast it
/// may move.
#[derive(Debug, Copy, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttractionTuning {
    /// How near a shoulder holster a gun must be let go of to be drawn into it. Covers a hand opened
    /// over the shoulder, beside the head, or behind it.
    ///
    /// That is about a forearm's length from the point behind the shoulder blade a long gun's grip
    /// sits at, measured from the sockets' centres. The sockets are out of sight, so the hand finds
    /// them by the body alone.
    pub(crate) shoulder_m: f32,
    /// How near a hip holster a pistol must be let go of to be drawn into it. Anywhere beside the
    /// thigh, but short of the side of the chest, where letting go drops it.
    ///
    /// It is well beyond the hip sockets' reach.
    pub(crate) hip_m: f32,
    /// How far in front of the shoulders a hand may let go for a gun to go onto the back: about as
    /// far forward as the ear.
    ///
    /// Measured from the line through the shoulder joints.
    pub(crate) back_front_m: f32,
    /// How far below the shoulders a hand may let go for a gun to go onto the back. A hand down by
    /// the thigh never puts a gun on the back.
    ///
    /// Measured from the line through the shoulder joints: a hand putting a gun away over the
    /// shoulder is up by the shoulder, and one down by the thigh is not, however fast it moves.
    pub(crate) back_floor_m: f32,
    /// How far in front of the hips a hand may let go for a pistol to go into a hip holster: the
    /// front of the thigh, short of a hand held out over the belly.
    ///
    /// Measured from the line through the hip joints. The player's own hips sit a few centimetres ahead of the character's
    /// relative to the hands, so a hand on the player's thigh is further forward on the
    /// character's.
    pub(crate) hip_front_m: f32,
    /// The fastest the hand may move when letting go for a gun to go onto the back, at the player's
    /// scale. A gun swung back over the shoulder leaves the hand at up to about 4 m/s.
    ///
    /// The front limit, not the speed, keeps a throw (released in front of the body) out of the
    /// back.
    pub(crate) back_max_speed_mps: f32,
    /// The fastest the hand may move when letting go for a pistol to go into a hip holster, at the
    /// player's scale. A hand bringing a pistol down onto the hip moves at up to about 3 m/s, and a
    /// throw is faster.
    pub(crate) hip_max_speed_mps: f32,
    /// How far back before letting go the hand's speed is checked, seconds. The fastest moment
    /// counts, as a throw slows before the fingers open.
    pub(crate) speed_window_s: f32,
    /// How fast a gun drawn to a holster travels into it on average.
    pub(crate) travel_mps: f32,
    /// The longest a gun's travel into a holster takes.
    pub(crate) max_travel_s: f32,
    /// How far a hand must go past a holster's reach to leave it before coming back counts again.
    ///
    /// The margin applies past both the socket's attraction and its front limit, and coming back
    /// into it ticks again.
    pub(crate) exit_margin_m: f32,
}

/// Where a hand must not be for a socket to attract it: further than `max_m` along `forward` from
/// `origin`, or further than `floor_m` below it along `up`, all in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct FrontLimit {
    pub origin: Vec3,
    /// The body's forward, unit length.
    pub forward: Vec3,
    pub max_m: f32,
    /// The body's up, unit length.
    pub up: Vec3,
    /// Infinite for a socket that attracts a hand however low it is.
    pub floor_m: f32,
}

impl FrontLimit {
    fn allows(&self, point: Vec3) -> bool {
        self.allows_within(point, 0.0)
    }

    fn allows_within(&self, point: Vec3, margin: f32) -> bool {
        let offset = point - self.origin;
        offset.dot(self.forward) <= self.max_m + margin
            && offset.dot(self.up) >= -(self.floor_m + margin)
    }
}

/// One free socket's attraction for one hand, in the cockpit frame.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Attractor {
    pub socket: Socket,
    pub hand: Hand,
    /// Where the weapon's grip goes on the socket: the centre of the socket's own volume.
    pub centre: Vec3,
    /// The centre in the world.
    pub world: Vec3,
    /// How far from the centre the socket attracts, metres.
    pub radius: f32,
    pub front: Option<FrontLimit>,
    /// Whether the socket is taken, so that a weapon it draws in swaps for the one docked there
    /// ([`swap_attractors`]).
    pub swap: bool,
}

/// The socket a release is attracted to.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Attraction {
    pub socket: Socket,
    /// How far the hand's grip is from where the weapon's grip goes, metres.
    pub distance: f32,
    /// Where the weapon's grip goes, in the world.
    pub toward: Vec3,
    /// Whether the socket is taken, and the weapon docked there falls clear for this one.
    pub swap: bool,
}

/// The attractions of this tick's free sockets, from the sockets' candidates (`others`: the free
/// sockets for the hand holding a weapon that fits, and the ones that do not fit, which attract
/// nothing), with the body they ride, `body`, for the front limits, and `to_world` carrying a
/// cockpit point into the world. Without a body, no socket on the back or a hip attracts, since
/// nothing says where the front of the body is.
pub(crate) fn attractors(
    others: &[(Candidate, SocketUse)],
    body: Option<&BodyFrame>,
    to_world: impl Fn(Vec3) -> Vec3,
    tuning: &AttractionTuning,
) -> Vec<Attractor> {
    others
        .iter()
        .filter(|(_, usage)| *usage == SocketUse::Dock)
        .filter_map(|(candidate, _)| {
            let GrabVolume::Socket(socket) = candidate.volume else {
                return None;
            };
            let hand = candidate.hand?;
            let front = match socket {
                Socket::Shoulder(_) => {
                    let body = body?;
                    Some(FrontLimit {
                        origin: body.skeleton.chest(),
                        forward: body.chest * Vec3::NEG_Z,
                        max_m: tuning.back_front_m,
                        up: body.chest * Vec3::Y,
                        floor_m: tuning.back_floor_m,
                    })
                }
                Socket::Hip(_) => {
                    let body = body?;
                    Some(FrontLimit {
                        origin: body.skeleton.hip_centre(),
                        forward: body.pelvis * Vec3::NEG_Z,
                        max_m: tuning.hip_front_m,
                        up: body.pelvis * Vec3::Y,
                        floor_m: f32::INFINITY,
                    })
                }
            };
            let radius = radius_of(socket, tuning).max(candidate.radius);
            let world = to_world(candidate.centre);
            (candidate.centre.is_finite() && world.is_finite() && radius.is_finite()).then_some(
                Attractor {
                    socket,
                    hand,
                    centre: candidate.centre,
                    world,
                    radius,
                    front,
                    swap: false,
                },
            )
        })
        .collect()
}

/// The attractions of this tick's taken sockets that a held weapon swaps onto, from the sockets'
/// candidates (`others`): those that do not take what the hand holds (marked as no fit) and that
/// `swaps` says the hand's weapon swaps onto, attracting as a free socket of their kind does. A
/// release they draw in docks the weapon and lets the one docked there fall clear.
pub(crate) fn swap_attractors(
    others: &[(Candidate, SocketUse)],
    swaps: impl Fn(Hand, Socket) -> bool,
    body: Option<&BodyFrame>,
    to_world: impl Fn(Vec3) -> Vec3,
    tuning: &AttractionTuning,
) -> Vec<Attractor> {
    let taken: Vec<(Candidate, SocketUse)> = others
        .iter()
        .filter(|(candidate, usage)| {
            *usage == SocketUse::NoFit
                && matches!(
                    (candidate.volume, candidate.hand),
                    (GrabVolume::Socket(socket), Some(hand)) if swaps(hand, socket)
                )
        })
        .map(|(candidate, _)| (*candidate, SocketUse::Dock))
        .collect();
    attractors(&taken, body, to_world, tuning)
        .into_iter()
        .map(|attractor| Attractor {
            swap: true,
            ..attractor
        })
        .collect()
}

/// The socket a release of `hand`'s weapon with its grip at `grip`, moving at up to `speed` metres
/// per second over the speed window, is attracted to: of the attractors for `hand` that reach the
/// grip and whose front limit allows it, a free socket before a taken one that swaps, and of
/// those the one the grip is deepest inside, as a share of its radius. `None` for a throw, a grip
/// that is not finite, or no attractor.
pub(crate) fn attract(
    attractors: &[Attractor],
    hand: Hand,
    grip: Vec3,
    speed: f32,
    tuning: &AttractionTuning,
) -> Option<Attraction> {
    // A speed that is not a number is no evidence of a placing hand.
    if !grip.is_finite() || !speed.is_finite() {
        return None;
    }
    attractors
        .iter()
        .filter(|a| a.hand == hand && a.radius > 0.0)
        .filter(|a| speed <= max_speed_of(a.socket, tuning))
        .filter(|a| a.front.is_none_or(|front| front.allows(grip)))
        .filter_map(|a| {
            let distance = grip.distance(a.centre);
            (distance <= a.radius).then_some((
                distance / a.radius,
                Attraction {
                    socket: a.socket,
                    distance,
                    toward: a.world,
                    swap: a.swap,
                },
            ))
        })
        .min_by(|a, b| a.1.swap.cmp(&b.1.swap).then(a.0.total_cmp(&b.0)))
        .map(|(_, attraction)| attraction)
}

/// How long a weapon attracted from `distance` metres away travels into its socket, seconds: at
/// the travel speed on average, never quicker than a dock within the socket's reach (`snap_s`),
/// and never longer than the longest travel.
pub(crate) fn travel_s(distance: f32, snap_s: f32, tuning: &AttractionTuning) -> f32 {
    let travel = distance / tuning.travel_mps.max(f32::EPSILON);
    if travel.is_finite() {
        travel.clamp(snap_s, tuning.max_travel_s.max(snap_s))
    } else {
        snap_s
    }
}

/// Which socket's attraction each hand is in, for the tick on coming into one.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub(crate) struct ZoneWatch {
    inside: [Option<Socket>; 2],
    /// Whether each hand had something to dock on the last step.
    carrying: [bool; 2],
}

impl ZoneWatch {
    pub(crate) const fn new() -> Self {
        Self {
            inside: [None; 2],
            carrying: [false; 2],
        }
    }

    /// The socket whose attraction `hand` is in, as of the last [`step`](Self::step).
    pub(crate) const fn inside(&self, hand: Hand) -> Option<Socket> {
        self.inside[hand.index()]
    }

    /// Follow `hand`, with its grip at `grip` (`None` while it has nothing to dock, or its gun is
    /// braced, or the attraction is off), among `attractors`: whether it came into a socket's
    /// attraction this tick, which plays the tick. A hand with something to dock that had nothing on
    /// the last step got it where it is, and does not tick for the attraction it is in. The hand stays in the socket it is in until it
    /// is past the attraction's radius or its front limit by the exit margin; coming into the
    /// attraction of a socket it is not already in ticks.
    pub(crate) fn step(
        &mut self,
        hand: Hand,
        attractors: &[Attractor],
        grip: Option<Vec3>,
        tuning: &AttractionTuning,
    ) -> bool {
        let carries = attractors.iter().any(|a| a.hand == hand);
        let carried = std::mem::replace(&mut self.carrying[hand.index()], carries);
        let slot = &mut self.inside[hand.index()];
        let Some(grip) = grip.filter(|g| g.is_finite()) else {
            *slot = None;
            return false;
        };
        let mine = || {
            attractors
                .iter()
                .filter(|a| a.hand == hand && a.radius > 0.0)
        };
        let margin = tuning.exit_margin_m.max(0.0);
        // As the release chooses ([`attract`]): a free socket before a taken one that swaps, and
        // of those the one the grip is deepest inside.
        let best = mine()
            .filter(|a| a.front.is_none_or(|front| front.allows(grip)))
            .filter_map(|a| {
                let distance = grip.distance(a.centre);
                (distance <= a.radius).then_some((a.swap, distance / a.radius, a.socket))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let staying = slot.and_then(|socket| {
            mine()
                .filter(|a| a.socket == socket)
                .find(|a| {
                    grip.distance(a.centre) <= a.radius + margin
                        && a.front
                            .is_none_or(|front| front.allows_within(grip, margin))
                })
                .map(|a| a.swap)
        });
        // A hand stays where it is unless it was in a swap's attraction and a free socket's now
        // takes it, as the release would.
        if let Some(swap) = staying
            && !(swap && best.is_some_and(|(best_swaps, _, _)| !best_swaps))
        {
            return false;
        }
        let entered = best.map(|(_, _, socket)| socket);
        *slot = entered;
        carried && entered.is_some()
    }
}

/// The fastest a hand may move at the release for `socket` to attract its weapon.
fn max_speed_of(socket: Socket, tuning: &AttractionTuning) -> f32 {
    match socket {
        Socket::Shoulder(_) => tuning.back_max_speed_mps,
        Socket::Hip(_) => tuning.hip_max_speed_mps,
    }
}

fn radius_of(socket: Socket, tuning: &AttractionTuning) -> f32 {
    match socket {
        Socket::Shoulder(_) => tuning.shoulder_m,
        Socket::Hip(_) => tuning.hip_m,
    }
}

#[cfg(test)]
mod tests;
