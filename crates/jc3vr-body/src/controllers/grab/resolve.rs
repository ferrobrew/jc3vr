//! The resolver: what each hand is within reach of among the tick's targets, and the one its grip
//! would take. Pure.

use glam::Vec3;
use jc3vr_input::frame::Hand;

use crate::controllers::grab::{
    GrabVolume, PickupKind,
    latch::GripLatch,
    target::{GripTarget, TargetReach, Tier},
    tuning::GRAB,
};

/// A target within a hand's reach: which of the tick's targets it is, what it is, how far its grab
/// point is from the hand, and how it ranks.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct Reach {
    /// Its index in the tick's targets.
    pub index: usize,
    pub volume: GrabVolume,
    /// How far the grab point is from the hand, metres at the player's scale.
    pub distance: f32,
    pub tier: Tier,
}

/// One hand's targets this tick.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Resolved {
    /// Every target the hand may take and is within reach of, in the tick's order.
    pub reaches: Vec<Reach>,
    /// The one its grip would take.
    pub chosen: Option<Reach>,
}

/// Resolve each hand among `targets`, with `grips` each hand's grip as it is drawn (by
/// [`Hand::index`], `None` for an untracked hand).
pub fn resolve(targets: &[GripTarget], grips: [Option<Vec3>; 2]) -> [Resolved; 2] {
    Hand::BOTH.map(|hand| {
        let reaches = reaches(hand, targets, grips[hand.index()]);
        let chosen = choose(reaches.iter().copied());
        Resolved { reaches, chosen }
    })
}

/// Every target of `targets` that `hand`, with its drawn grip at `grip`, may take and is within
/// reach of. A target the provider measured is within reach whenever it is offered; a hand without
/// a grip reaches only those.
#[inline]
pub fn reaches(hand: Hand, targets: &[GripTarget], grip: Option<Vec3>) -> Vec<Reach> {
    targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.for_hand(hand))
        .filter_map(|(index, t)| {
            let distance = match t.reach {
                TargetReach::Measured { distance } => distance,
                TargetReach::Sphere { centre, radius } => {
                    let point = grip?;
                    if radius.is_nan() || radius <= 0.0 || !point.is_finite() {
                        return None;
                    }
                    let distance = point.distance(centre);
                    if distance > radius {
                        return None;
                    }
                    distance
                }
            };
            (!distance.is_nan()).then_some(Reach {
                index,
                volume: t.volume,
                distance,
                tier: t.tier,
            })
        })
        .collect()
}

/// The one of `reaches` a grip takes: the nearest target, or with no target, the nearest fallback.
/// A character loses to a weapon to take within reach however much nearer the character is, so a
/// hand closing by a gun in a character's hands takes the gun rather than the character holding
/// it. A slot on the body loses the same way to a vehicle's control within reach, so a seated hand
/// reaching for a throttle by its hip takes the throttle rather than drawing the holstered gun. A
/// target worked by the palm is never taken. Of equally near ones, the first.
pub fn choose(reaches: impl IntoIterator<Item = Reach>) -> Option<Reach> {
    let takeable: Vec<Reach> = reaches
        .into_iter()
        .filter(|r| r.tier != Tier::Touch && !r.distance.is_nan())
        .collect();
    let nearest = takeable
        .iter()
        .copied()
        .min_by(|a, b| a.tier.cmp(&b.tier).then(a.distance.total_cmp(&b.distance)))?;
    let preferred: fn(GrabVolume) -> bool = if nearest.volume == CHARACTER {
        |volume| volume == GrabVolume::WorldWeapon
    } else if nearest.volume.on_body() {
        is_vehicle_control
    } else {
        return Some(nearest);
    };
    takeable
        .iter()
        .copied()
        .filter(|r| preferred(r.volume) && r.tier == nearest.tier)
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
        .or(Some(nearest))
}

/// Whether `targets` offers `hand` a vehicle's control: the hand sits at a seat's controls.
pub fn at_controls(hand: Hand, targets: &[GripTarget]) -> bool {
    targets
        .iter()
        .any(|t| t.for_hand(hand) && is_vehicle_control(t.volume))
}

/// Hold a fist at a seat's controls off the body: when `latch`, the hand's grip as the last tick
/// left it, is a fist, `targets` offers the hand a vehicle's control ([`at_controls`]), and the
/// hand's choice in `resolved` is a slot on the body, the slot is dropped for the best of the rest.
/// A fist closed by the controls missed one of them, and a holster or pouch it passes on the way
/// back would draw its weapon, which the hand then throws when it opens to take the control. A
/// press made at the slot itself still takes it. Returns the slot left alone.
pub fn seated_fist(
    hand: Hand,
    targets: &[GripTarget],
    resolved: &mut Resolved,
    latch: GripLatch,
) -> Option<Reach> {
    if !matches!(latch, GripLatch::Fist { .. }) || !at_controls(hand, targets) {
        return None;
    }
    let left = resolved.chosen.filter(|chosen| chosen.volume.on_body())?;
    resolved.chosen = choose(
        resolved
            .reaches
            .iter()
            .copied()
            .filter(|r| !r.volume.on_body()),
    );
    Some(left)
}

/// The vehicle control offered to `hand` nearest its drawn grip at `grip`, and how far the grip is
/// outside its reach, metres, negative within it: for the log of a seated press.
pub fn nearest_control(
    hand: Hand,
    targets: &[GripTarget],
    grip: Option<Vec3>,
) -> Option<(usize, f32)> {
    let grip = grip?;
    targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.for_hand(hand) && is_vehicle_control(t.volume))
        .filter_map(|(index, t)| match t.reach {
            TargetReach::Sphere { centre, radius } => {
                let outside = grip.distance(centre) - radius;
                outside.is_finite().then_some((index, outside))
            }
            TargetReach::Measured { distance } => Some((index, -distance)),
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

fn is_vehicle_control(volume: GrabVolume) -> bool {
    matches!(volume, GrabVolume::VehicleControl(_))
}

/// The body slot a hand that is in reach of nothing (or of only a remote target) takes: of
/// `recent`, the slots on the body the hand was in reach of over the last moments, most recent
/// first, the first that `targets` still offers the hand. A hand reaching for a holster or a
/// pouch often starts to pull away as the press lands, and on a force-sensing grip the press
/// lands a few frames after the fingers close, so a press just past the slot it was in still
/// takes from it. Its distance is the grip's from the target now, past its reach.
pub fn recall(
    hand: Hand,
    targets: &[GripTarget],
    grip: Option<Vec3>,
    recent: impl IntoIterator<Item = GrabVolume>,
) -> Option<Reach> {
    recent.into_iter().find_map(|volume| {
        let (index, target) = targets.iter().enumerate().find(|(_, t)| {
            t.volume == volume
                && t.volume.on_body()
                && t.for_hand(hand)
                && matches!(t.tier, Tier::Target | Tier::Fallback)
        })?;
        let distance = match target.reach {
            TargetReach::Measured { distance } => distance,
            TargetReach::Sphere { centre, .. } => grip?.distance(centre),
        };
        distance.is_finite().then_some(Reach {
            index,
            volume,
            distance,
            tier: target.tier,
        })
    })
}

/// Whether a hand whose grip would take `chosen` takes a recalled body slot instead
/// ([`recall`]): it takes nothing, or only a remote target, which ranks below anything in reach.
pub(crate) fn recalls(chosen: Option<Reach>) -> bool {
    chosen.is_none_or(|chosen| chosen.tier == Tier::Remote)
}

/// A character the physical hands' reach found.
const CHARACTER: GrabVolume = GrabVolume::Pickup(PickupKind::Character);

/// Let each hand reach the things lying on the floor among `targets` (a grenade, a magazine, or a
/// placed charge, offered to that hand alone) from its controller's grip, `controllers`, where the
/// hand as it is drawn, `drawn`, stays well above it: the character's crouch does not go as low as
/// the player's, so the drawn hand of a player crouched to the floor hangs short of it. Such a
/// target the controller's grip is within reach of, and the drawn grip is not, is offered at the
/// controller's distance. Both grips are in the cockpit frame, whose +Y is up.
pub fn reach_low(
    targets: &mut [GripTarget],
    drawn: [Option<Vec3>; 2],
    controllers: [Option<Vec3>; 2],
) {
    let low_reach_m = GRAB.get().reach.low_reach_m;
    for target in targets.iter_mut() {
        if !matches!(
            target.volume,
            GrabVolume::LiveGrenade | GrabVolume::WorldMagazine | GrabVolume::PlacedCharge
        ) {
            continue;
        }
        let (Some(hand), TargetReach::Sphere { centre, radius }) = (target.hand, target.reach)
        else {
            continue;
        };
        let (Some(drawn), Some(controller)) = (drawn[hand.index()], controllers[hand.index()])
        else {
            continue;
        };
        if drawn.y - controller.y < low_reach_m || drawn.distance(centre) <= radius {
            continue;
        }
        let distance = controller.distance(centre);
        if distance <= radius {
            target.reach = TargetReach::Measured { distance };
        }
    }
}

/// Why a reach lost to the chosen one, for the grip press's log.
#[derive(Debug, Copy, Clone, PartialEq)]
pub enum Lost {
    /// A target was in reach, and this is a fallback.
    Fallback,
    /// Something was in reach, and this is out of reach, for the grapple to snatch.
    Remote,
    /// The palm works it, not the grip.
    Touch,
    /// A character, and a weapon to take is in reach.
    Character,
    /// A slot on the body, and a vehicle's control is in reach.
    Control,
    /// A mounted gun's handle or a held grenade's pin was in reach, which ranks over every other
    /// target.
    Handle,
    /// The chosen one's grab point is nearer, by this many metres.
    Farther(f32),
}

impl Lost {
    pub fn describe(self) -> String {
        match self {
            Lost::Fallback => "a fallback, and a target is in reach".to_owned(),
            Lost::Remote => "out of reach, and something is in reach".to_owned(),
            Lost::Touch => "worked by the palm, not the grip".to_owned(),
            Lost::Character => "a character, and a weapon to take is in reach".to_owned(),
            Lost::Control => "a slot on the body, and a vehicle control is in reach".to_owned(),
            Lost::Handle => "a mounted gun's handle or a grenade's pin is in reach".to_owned(),
            Lost::Farther(by) => format!("{:.0} mm farther", by * 1000.0),
        }
    }
}

/// Each of `reaches` but `chosen`, with why it lost to it.
pub fn losers(reaches: &[Reach], chosen: Reach) -> Vec<(Reach, Lost)> {
    reaches
        .iter()
        .filter(|r| r.index != chosen.index)
        .map(|r| (*r, lost_to(*r, chosen)))
        .collect()
}

/// Why a reached candidate lost to the resolver's actual chosen candidate.
pub fn lost_to(reach: Reach, chosen: Reach) -> Lost {
    if reach.tier == Tier::Touch {
        Lost::Touch
    } else if reach.tier == Tier::Remote && chosen.tier != Tier::Remote {
        Lost::Remote
    } else if chosen.tier == Tier::Handle && reach.tier > chosen.tier {
        Lost::Handle
    } else if reach.tier > chosen.tier {
        Lost::Fallback
    } else if reach.volume == CHARACTER && chosen.volume == GrabVolume::WorldWeapon {
        Lost::Character
    } else if reach.volume.on_body()
        && is_vehicle_control(chosen.volume)
        && reach.distance < chosen.distance
    {
        Lost::Control
    } else {
        Lost::Farther(reach.distance - chosen.distance)
    }
}

/// The socket something a hand holds docks in when its grip opens: of the targets `hand`, with its
/// drawn grip at `grip`, is within reach of, the nearest that `fits` what it holds. A hand over both
/// a pouch and a socket that fits the gun docks the gun on the socket.
pub fn dock_target(
    hand: Hand,
    targets: &[GripTarget],
    grip: Option<Vec3>,
    fits: impl Fn(GrabVolume) -> bool,
) -> Option<GrabVolume> {
    reaches(hand, targets, grip)
        .into_iter()
        .filter(|r| fits(r.volume))
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
        .map(|r| r.volume)
}

/// The target `hand`, with its drawn grip at `grip`, may take that is nearest to coming within its
/// reach without being there, and how far outside its reach the hand is, metres: for the log of a
/// press that took nothing. Only a target with a reach around a grab point can be missed.
pub fn nearest_miss(
    hand: Hand,
    targets: &[GripTarget],
    grip: Option<Vec3>,
) -> Option<(usize, f32)> {
    let grip = grip?;
    targets
        .iter()
        .enumerate()
        .filter(|(_, t)| t.for_hand(hand) && t.tier != Tier::Touch)
        .filter_map(|(index, t)| match t.reach {
            TargetReach::Sphere { centre, radius } => {
                let outside = grip.distance(centre) - radius;
                (outside > 0.0 && outside.is_finite()).then_some((index, outside))
            }
            TargetReach::Measured { .. } => None,
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The item nearest `grip` whose point (`at`) lies within `radius_m` of it: the one a hand closing
/// there takes among loose things that are not grip targets of their own. A point or a distance
/// that is not finite is never within reach.
pub fn nearest_within<T: Copy>(
    items: &[T],
    at: impl Fn(&T) -> Vec3,
    grip: Vec3,
    radius_m: f32,
) -> Option<T> {
    items
        .iter()
        .map(|item| (at(item).distance(grip), item))
        .filter(|(distance, _)| distance.is_finite() && *distance <= radius_m)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, item)| *item)
}

#[cfg(test)]
mod vehicle_grip_tests {
    use super::*;
    use crate::controllers::grab::{Mark, MarkAt};

    fn on_floor(volume: GrabVolume, hand: Hand) -> GripTarget {
        let centre = Vec3::new(0.2, -1.5, -0.4);
        GripTarget::sphere(
            volume,
            Some(hand),
            centre,
            0.1,
            Mark::ring(MarkAt::Cockpit(centre), 0.06),
        )
    }

    #[test]
    fn a_crouched_reach_to_the_floor_takes_from_the_controller() {
        // The controller at the grenade on the floor; the drawn hand 0.7 m above it.
        let controller = Vec3::new(0.2, -1.47, -0.4);
        let drawn = Vec3::new(0.2, -0.8, -0.35);
        let mut targets = vec![
            on_floor(GrabVolume::LiveGrenade, Hand::Left),
            on_floor(GrabVolume::WorldMagazine, Hand::Left),
            on_floor(GrabVolume::LiveGrenade, Hand::Right),
            on_floor(GrabVolume::Climb, Hand::Left),
            on_floor(GrabVolume::PlacedCharge, Hand::Left),
        ];
        reach_low(&mut targets, [Some(drawn), None], [Some(controller), None]);
        let left = resolve(&targets, [Some(drawn), None]);
        assert_eq!(
            left[0].chosen.map(|r| r.volume),
            Some(GrabVolume::LiveGrenade)
        );
        assert!((left[0].chosen.unwrap().distance - 0.03).abs() < 1e-4);
        assert!(matches!(targets[1].reach, TargetReach::Measured { .. }));
        assert!(matches!(targets[4].reach, TargetReach::Measured { .. }));
        // The other hand's target and a target that is not a floor pickup keep their spheres.
        assert!(matches!(targets[2].reach, TargetReach::Sphere { .. }));
        assert!(matches!(targets[3].reach, TargetReach::Sphere { .. }));
    }

    #[test]
    fn a_drawn_hand_level_with_its_controller_reaches_as_drawn() {
        let controller = Vec3::new(0.2, -1.47, -0.4);
        let drawn = controller + Vec3::new(0.0, 0.05, 0.1);
        let mut targets = vec![on_floor(GrabVolume::LiveGrenade, Hand::Left)];
        let before = targets.clone();
        reach_low(&mut targets, [Some(drawn), None], [Some(controller), None]);
        assert_eq!(targets, before);
        // A controller below the drawn hand but out of reach changes nothing either.
        let mut far = before.clone();
        reach_low(
            &mut far,
            [Some(Vec3::new(0.2, -0.8, -0.4)), None],
            [Some(Vec3::new(0.6, -1.4, -0.4)), None],
        );
        assert_eq!(far, before);
    }

    #[test]
    fn only_an_explicit_foregrip_target_outranks_the_climbing_fallback() {
        let climb = Reach {
            index: 0,
            volume: GrabVolume::Climb,
            distance: 0.01,
            tier: Tier::of(GrabVolume::Climb),
        };
        assert_eq!(choose([climb]).map(|r| r.volume), Some(GrabVolume::Climb));
        let foregrip = Reach {
            index: 1,
            volume: GrabVolume::Foregrip,
            distance: 0.1,
            tier: Tier::of(GrabVolume::Foregrip),
        };
        assert_eq!(
            choose([climb, foregrip]).map(|r| r.volume),
            Some(GrabVolume::Foregrip)
        );
    }
}
