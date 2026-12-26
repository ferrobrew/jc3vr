use glam::{Mat4, Quat};
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::{
    body::rig::frames::Frames,
    grab::{Mark, MarkAt, PickupKind, RemoteKind, Tier, resolve},
    held::guns::HeftClass,
};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_view::controllers::cockpit::CockpitTransform;

use super::*;
use crate::{controllers::weapons::engine::Wielded, test_support::ptr_at};

#[test]
fn holster_intent_blocks_incidental_but_not_deliberate_transfer() {
    assert!(!handover_blocked(false, false, true, true));
    assert!(!handover_blocked(false, false, false, false));
    assert!(handover_blocked(false, false, false, true));
    for closed in [false, true] {
        for near in [false, true] {
            assert!(handover_blocked(true, false, closed, near));
            assert!(handover_blocked(false, true, closed, near));
        }
    }
}

fn target(kind: TargetKind, a: Vec3, b: Vec3) -> WorldTarget {
    WorldTarget {
        kind,
        weapon: ptr_at(0x1000),
        slot: WeaponSlot::E_SLOT_TWO_HANDED,
        points: [a, b],
        gun: Pose::IDENTITY,
        models: ModelSet::EMPTY,
    }
}

#[test]
fn a_grab_takes_the_nearest_gun_within_reach() {
    let rifle = target(
        TargetKind::Held {
            character: ptr_at(1),
        },
        Vec3::ZERO,
        Vec3::new(0.0, 0.0, -0.6),
    );
    let pistol = target(
        TargetKind::Held {
            character: ptr_at(2),
        },
        Vec3::new(0.5, 0.0, 0.0),
        Vec3::new(0.55, 0.0, 0.0),
    );
    let targets = [rifle, pistol];
    let at_barrel = Vec3::new(0.05, 0.0, -0.5);
    assert_eq!(chosen(&targets, at_barrel, 0.12), Some(rifle));
    assert_eq!(
        chosen(&targets, Vec3::new(0.45, 0.0, 0.0), 0.12),
        Some(pistol)
    );
    assert_eq!(chosen(&targets, Vec3::new(0.25, 0.5, 0.0), 0.12), None);
    assert_eq!(chosen(&[], at_barrel, 0.12), None);
}

#[test]
fn each_free_hand_is_offered_the_point_of_the_gun_nearest_it() {
    let rifle = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::new(0.0, 0.0, -0.6),
    );
    let points = [
        Some(Vec3::new(0.1, 0.0, -0.4)),
        Some(Vec3::new(-0.05, 0.0, 0.3)),
    ];
    let both = candidates(&[rifle], 0.1, [true; 2], points);
    assert_eq!(both.len(), 2);
    assert!(both.iter().all(|c| c.volume == GrabVolume::WorldWeapon));
    // The left hand beside the barrel is offered the barrel beside it, the right hand behind the
    // stock the stock's end.
    assert!(both[0].centre.distance(Vec3::new(0.0, 0.0, -0.4)) < 1e-6);
    assert_eq!(both[0].hand, Some(Hand::Left));
    assert!(both[1].centre.distance(Vec3::ZERO) < 1e-6);
    let left = candidates(&[rifle], 0.1, [true, false], points);
    assert_eq!(left.len(), 1);
    assert!(candidates(&[rifle], 0.1, [false; 2], points).is_empty());
    assert!(candidates(&[rifle], 0.1, [true; 2], [None; 2]).is_empty());
}

fn resolved_index(candidates: &[Candidate], point: Vec3) -> Option<usize> {
    let targets: Vec<_> = candidates
        .iter()
        .map(|c| c.target(Mark::ring(MarkAt::Cockpit(c.centre), 0.06)))
        .collect();
    resolve::resolve(&targets, [Some(point), None])[Hand::Left.index()]
        .chosen
        .map(|r| r.index)
}

#[test]
fn a_gun_in_a_characters_hands_reaches_farther_than_a_racks() {
    let radii = TakeRadii {
        held: 0.4,
        rack: 0.3,
    };
    let held = target(
        TargetKind::Held {
            character: ptr_at(9),
        },
        Vec3::ZERO,
        Vec3::NEG_Z,
    );
    let rack = WorldTarget {
        kind: TargetKind::Rack { weapon: ptr_at(4) },
        weapon: ptr_at(0x2000),
        ..held
    };
    let point = Vec3::new(0.35, 0.0, -0.5);
    assert_eq!(chosen(&[rack], point, radii), None);
    assert_eq!(chosen(&[held, rack], point, radii), Some(held));
    let offered = candidates(&[held, rack], radii, [true, false], [Some(point), None]);
    assert_eq!(offered.len(), 2);
    assert_eq!(offered[0].radius, 0.4);
    assert_eq!(offered[1].radius, 0.3);
    assert_eq!(resolved_index(&offered, point), Some(0));
    // Past the held gun's reach, nothing.
    assert_eq!(chosen(&[held], Vec3::new(0.41, 0.0, -0.5), radii), None);
    // A kind with an unusable radius offers nothing, and leaves the other kind alone.
    let broken = TakeRadii {
        held: f32::NAN,
        rack: 0.3,
    };
    assert_eq!(chosen(&[held], Vec3::X * 0.1, broken), None);
    assert_eq!(
        candidates(&[held, rack], broken, [true, false], [Some(point), None]).len(),
        1
    );
}

#[test]
fn the_offer_names_the_character_whose_gun_it_is() {
    let held = target(
        TargetKind::Held {
            character: ptr_at(9),
        },
        Vec3::ZERO,
        Vec3::NEG_Z,
    );
    let rack = target(
        TargetKind::Rack { weapon: ptr_at(4) },
        Vec3::X,
        Vec3::X + Vec3::NEG_Z,
    );
    let offers = Offers::gather(
        &[held, rack],
        0.3,
        [true, true],
        [
            Some(Vec3::new(0.1, 0.0, -0.5)),
            Some(Vec3::new(0.9, 0.0, -0.5)),
        ],
    );
    assert_eq!(offers.character(Hand::Left), Some(ptr_at(9)));
    assert_eq!(offers.character(Hand::Right), None, "a rack's gun");
    let mut offers = offers;
    assert_eq!(
        offers.take(Hand::Left, Some(Vec3::new(0.1, 0.0, -0.5)), 0.3),
        Some(held)
    );
    assert_eq!(offers.character(Hand::Left), None, "a grab consumed it");
}

#[test]
fn a_holstered_gun_reaches_as_far_as_one_in_hands_and_names_its_character() {
    let radii = TakeRadii {
        held: 0.4,
        rack: 0.3,
    };
    let holstered = target(
        TargetKind::Holstered {
            character: ptr_at(7),
        },
        Vec3::ZERO,
        Vec3::NEG_Z * 0.2,
    );
    let rack = WorldTarget {
        kind: TargetKind::Rack { weapon: ptr_at(4) },
        weapon: ptr_at(0x2000),
        ..holstered
    };
    let point = Vec3::new(0.35, 0.0, -0.1);
    assert_eq!(radii.of(holstered.kind), Some(0.4));
    assert_eq!(chosen(&[rack], point, radii), None);
    assert_eq!(chosen(&[holstered, rack], point, radii), Some(holstered));
    assert_eq!(
        chosen(&[holstered], Vec3::new(0.41, 0.0, -0.1), radii),
        None
    );
    let offered = candidates(&[holstered], radii, [true, false], [Some(point), None]);
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].volume, GrabVolume::WorldWeapon);
    assert_eq!(offered[0].radius, 0.4);
    let offers = Offers::gather(&[holstered], radii, [true, true], [Some(point), None]);
    assert_eq!(offers.character(Hand::Left), Some(ptr_at(7)));
    assert_eq!(offers.character(Hand::Right), None, "no point for the hand");
}

#[test]
fn a_holstered_gun_and_the_gun_in_hands_compete_by_distance() {
    let held = target(
        TargetKind::Held {
            character: ptr_at(7),
        },
        Vec3::ZERO,
        Vec3::NEG_Z,
    );
    let holstered = WorldTarget {
        weapon: ptr_at(0x3000),
        ..target(
            TargetKind::Holstered {
                character: ptr_at(7),
            },
            Vec3::new(0.3, -0.4, 0.0),
            Vec3::new(0.3, -0.6, 0.0),
        )
    };
    let targets = [held, holstered];
    assert_eq!(
        chosen(&targets, Vec3::new(0.05, 0.0, -0.5), 0.4),
        Some(held)
    );
    assert_eq!(
        chosen(&targets, Vec3::new(0.3, -0.5, 0.05), 0.4),
        Some(holstered)
    );
    let mut offers = Offers::gather(
        &targets,
        0.4,
        [true; 2],
        [Some(Vec3::new(0.3, -0.5, 0.05)); 2],
    );
    let taken = offers.take(Hand::Left, Some(Vec3::new(0.3, -0.5, 0.05)), 0.4);
    assert_eq!(taken, Some(holstered));
    offers.acquired(holstered);
    assert_eq!(
        offers.take(Hand::Right, Some(Vec3::new(0.3, -0.5, 0.05)), 0.4),
        None,
        "the other hand cannot take the same holstered gun"
    );
}

#[test]
fn acquisition_and_completion_share_the_capsule_boundary() {
    let gun = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::NEG_Z,
    );
    let radius = HOLD.get().hold.take_radius_m;
    for (point, inside) in [
        (Vec3::new(radius - 0.001, 0.0, -0.5), true),
        (Vec3::new(radius, 0.0, -0.5), true),
        (Vec3::new(radius + 0.001, 0.0, -0.5), false),
        (Vec3::new(0.0, 0.0, radius), true),
        (Vec3::new(0.0, 0.0, radius + 0.001), false),
        (Vec3::new(0.0, 0.0, -1.0 - radius + 0.001), true),
        (Vec3::new(0.0, 0.0, -1.0 - radius - 0.001), false),
    ] {
        let offered = candidates(&[gun], radius, [true, false], [Some(point), None]);
        assert_eq!(
            resolved_index(&offered, point).is_some(),
            inside,
            "{point:?}"
        );
        assert_eq!(chosen(&[gun], point, radius).is_some(), inside, "{point:?}");
    }
}

#[test]
fn adjacent_guns_keep_nearest_and_equal_distance_ordering() {
    let a = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::NEG_Z,
    );
    let b = target(
        TargetKind::Held {
            character: ptr_at(4),
        },
        Vec3::X * 0.4,
        Vec3::X * 0.4 + Vec3::NEG_Z,
    );
    for targets in [[a, b], [b, a]] {
        for (x, expected) in [(0.19, a), (0.21, b)] {
            let point = Vec3::new(x, 0.0, -0.5);
            let offered = candidates(&targets, 0.3, [true, false], [Some(point), None]);
            let index = resolved_index(&offered, point).unwrap();
            assert_eq!(targets[index], expected);
            assert_eq!(chosen(&targets, point, 0.3), Some(expected));
        }
        let point = Vec3::new(0.2, 0.0, -0.5);
        let offered = candidates(&targets, 0.3, [true, false], [Some(point), None]);
        assert_eq!(resolved_index(&offered, point), Some(0));
        assert_eq!(chosen(&targets, point, 0.3), Some(targets[0]));
    }
}

#[test]
fn a_direct_world_weapon_keeps_priority_over_a_nearer_remote_offer() {
    let gun = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::NEG_Z,
    );
    let point = Vec3::new(0.2, 0.0, -0.5);
    let direct = candidates(&[gun], 0.3, [true, false], [Some(point), None])[0];
    let marker = Mark::ring(MarkAt::Cockpit(direct.centre), 0.06);
    let targets = [
        Candidate {
            volume: GrabVolume::Snatch(RemoteKind::Weapon),
            centre: point,
            ..direct
        }
        .target(marker),
        direct.target(marker),
    ];
    let selected = resolve::resolve(&targets, [Some(point), None])[0]
        .chosen
        .unwrap();
    assert_eq!(selected.index, 1);
    assert_eq!(selected.tier, Tier::Target);
}

#[test]
fn the_real_physical_weapon_pickup_keeps_direct_nearest_priority() {
    let point = Vec3::ZERO;
    let marker = Mark::ring(MarkAt::Cockpit(point), 0.06);
    let targets = [
        Candidate {
            volume: GrabVolume::WorldWeapon,
            centre: Vec3::X * 0.2,
            radius: 0.3,
            hand: Some(Hand::Left),
        }
        .target(marker),
        Candidate {
            volume: GrabVolume::Pickup(PickupKind::Weapon),
            centre: Vec3::X * 0.01,
            radius: 0.05,
            hand: Some(Hand::Left),
        }
        .target(marker),
        Candidate {
            volume: GrabVolume::Snatch(RemoteKind::Weapon),
            centre: point,
            radius: 1.0,
            hand: Some(Hand::Left),
        }
        .target(marker),
    ];
    let chosen = resolve::resolve(&targets, [Some(point), None])[0]
        .chosen
        .unwrap();
    assert_eq!(chosen.volume, GrabVolume::Pickup(PickupKind::Weapon));
    assert_eq!(chosen.tier, Tier::Target);
}

#[test]
fn completion_keeps_offered_a_when_b_becomes_nearer() {
    let a = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::ZERO,
    );
    let b = WorldTarget {
        weapon: ptr_at(4),
        ..target(
            TargetKind::Rack { weapon: ptr_at(4) },
            Vec3::X * 0.4,
            Vec3::X * 0.4,
        )
    };
    let mut offers = Offers::gather(&[a, b], 0.3, [true, false], [Some(Vec3::X * 0.1), None]);
    let moved = Vec3::X * 0.25;
    assert_eq!(chosen(&[a, b], moved, 0.3), Some(b));
    let result = complete_offer(offers.take(Hand::Left, Some(moved), 0.3), |cached| {
        assert_eq!(cached, a);
        Ok::<_, ()>(cached.weapon)
    });
    assert_eq!(result, Ok(Some(a.weapon)));
    assert_eq!(offers.take(Hand::Left, Some(moved), 0.3), None);
}

#[test]
fn completion_rejects_invalid_source_ownership_and_state_without_reselection() {
    #[derive(Debug, Copy, Clone, PartialEq)]
    enum Refusal {
        Gone,
        Ownership,
        State,
    }
    let a = target(
        TargetKind::Held {
            character: ptr_at(3),
        },
        Vec3::ZERO,
        Vec3::ZERO,
    );
    for refusal in [Refusal::Gone, Refusal::Ownership, Refusal::State] {
        let mut offers = Offers::gather(&[a], 0.3, [true, false], [Some(Vec3::ZERO), None]);
        let result = complete_offer(offers.take(Hand::Left, Some(Vec3::ZERO), 0.3), |cached| {
            assert_eq!(cached, a);
            Err::<(), _>(refusal)
        });
        assert_eq!(result, Err(refusal));
        assert_eq!(offers.take(Hand::Left, Some(Vec3::ZERO), 0.3), None);
    }
}

#[test]
fn cache_clear_and_completion_bounds_do_not_restore_slack_or_old_offers() {
    let a = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::ZERO,
    );
    for point in [Some(Vec3::X * 0.301), Some(Vec3::NAN), None] {
        let mut offers = Offers::gather(&[a], 0.3, [true, false], [Some(Vec3::ZERO), None]);
        let result = complete_offer(offers.take(Hand::Left, point, 0.3), |_| {
            panic!("an out-of-reach offer must not call the source consumer")
        });
        assert_eq!(result, Ok::<Option<()>, ()>(None));
        assert_eq!(offers.take(Hand::Left, Some(Vec3::ZERO), 0.3), None);
    }
    let mut offers = Offers::gather(&[a], 0.3, [true; 2], [Some(Vec3::ZERO); 2]);
    offers.clear();
    for hand in Hand::BOTH {
        assert_eq!(offers.take(hand, Some(Vec3::ZERO), 0.3), None);
    }
}

#[test]
fn only_one_hand_completes_the_same_finite_rack_offer() {
    let a = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::ZERO,
    );
    let mut offers = Offers::gather(&[a], 0.3, [true; 2], [Some(Vec3::ZERO); 2]);
    let taken = offers.take(Hand::Left, Some(Vec3::ZERO), 0.3).unwrap();
    assert_eq!(
        complete_offer(Some(taken), |_| Ok::<_, ()>(())),
        Ok(Some(()))
    );
    offers.acquired(taken);
    assert_eq!(offers.take(Hand::Right, Some(Vec3::ZERO), 0.3), None);
}

#[test]
fn completing_one_rack_member_preserves_the_neighbours_offer() {
    let first = target(
        TargetKind::RackMember {
            weapon: ptr_at(3),
            generation: 1,
            member: 0,
        },
        Vec3::ZERO,
        Vec3::ZERO,
    );
    let second = WorldTarget {
        kind: TargetKind::RackMember {
            weapon: ptr_at(3),
            generation: 1,
            member: 1,
        },
        ..first
    };
    let mut offers = Offers::gather(&[first], 0.3, [true; 2], [Some(Vec3::ZERO); 2]);
    offers.hands[Hand::Right.index()] = Some(second);
    offers.acquired(first);
    assert_eq!(offers.take(Hand::Left, Some(Vec3::ZERO), 0.3), None);
    assert_eq!(
        offers.take(Hand::Right, Some(Vec3::ZERO), 0.3),
        Some(second)
    );
}

#[test]
fn unusable_targets_and_radii_offer_nothing() {
    let valid = target(
        TargetKind::Rack { weapon: ptr_at(3) },
        Vec3::ZERO,
        Vec3::NEG_Z,
    );
    let invalid = target(
        TargetKind::Rack { weapon: ptr_at(4) },
        Vec3::NAN,
        Vec3::ZERO,
    );
    let points = [Some(Vec3::ZERO), None];
    for radius in [0.0, -0.1, f32::NAN, f32::INFINITY] {
        assert!(candidates(&[valid], radius, [true; 2], points).is_empty());
        assert_eq!(chosen(&[valid], Vec3::ZERO, radius), None);
    }
    assert!(candidates(&[invalid], 0.3, [true; 2], points).is_empty());
    assert_eq!(chosen(&[invalid], Vec3::ZERO, 0.3), None);
    assert!(candidates(&[valid], 0.3, [true; 2], [Some(Vec3::NAN), None]).is_empty());
}

fn handover(point: Vec3) -> Handover {
    Handover {
        holder: Hand::Right,
        grip: Vec3::ZERO,
        radius: HOLD.get().hold.handle_radius_m,
        free: [true, false],
        points: [Some(point), Some(Vec3::ZERO)],
        contact: None,
    }
}

#[test]
fn transfer_reach_includes_its_boundary_but_not_the_foregrip() {
    let radius = HOLD.get().hold.handle_radius_m;
    for (distance, inside) in [
        (radius - 0.001, true),
        (radius, true),
        (radius + 0.001, false),
    ] {
        let point = Vec3::X * distance;
        let offer = handover_candidate(handover(point)).unwrap();
        assert_eq!(offer.volume, GrabVolume::Handle);
        assert_eq!(resolved_index(&[offer], point).is_some(), inside);
    }
    let grip = handover_candidate(Handover {
        contact: Some(GunRegion::Grip),
        ..handover(Vec3::ZERO)
    });
    assert!(grip.is_some());
    for region in [
        GunRegion::Stock,
        GunRegion::Magazine,
        GunRegion::Action,
        GunRegion::Handguard,
        GunRegion::Barrel,
    ] {
        assert!(
            handover_candidate(Handover {
                contact: Some(region),
                ..handover(Vec3::ZERO)
            })
            .is_none()
        );
    }
}

#[test]
fn a_nearer_foregrip_wins_over_the_transfer_sphere() {
    let point = Vec3::X * 0.1;
    let handle = handover_candidate(handover(point)).unwrap();
    let brace = Candidate {
        volume: GrabVolume::Foregrip,
        centre: point + Vec3::X * 0.01,
        radius: 0.05,
        hand: Some(Hand::Left),
    };
    assert_eq!(resolved_index(&[handle, brace], point), Some(1));
}

#[test]
fn transfer_needs_a_free_tracked_receiver_and_a_usable_radius() {
    assert!(
        handover_candidate(Handover {
            free: [false; 2],
            ..handover(Vec3::ZERO)
        })
        .is_none()
    );
    assert!(
        handover_candidate(Handover {
            points: [None; 2],
            ..handover(Vec3::ZERO)
        })
        .is_none()
    );
    for radius in [0.0, -0.1, f32::NAN, f32::INFINITY] {
        assert!(
            handover_candidate(Handover {
                radius,
                ..handover(Vec3::ZERO)
            })
            .is_none()
        );
    }
    let right = handover_candidate(Handover {
        holder: Hand::Left,
        free: [false, true],
        ..handover(Vec3::ZERO)
    })
    .unwrap();
    assert_eq!(right.hand, Some(Hand::Right));
}

fn held_pistol(address: GamePtr<WeaponBase>, holder: Hand, hands: [bool; 2]) -> HeldWeapon {
    HeldWeapon {
        native: address,
        wielded: Wielded {
            slot: WeaponSlot::E_SLOT_DUAL_WIELD,
            hands,
        },
        holder: Some(holder),
        two_handed: false,
        class: HeftClass::Sidearm,
    }
}

#[test]
fn broad_transfer_is_independent_of_region_geometry_but_respects_contact_and_foregrip() {
    let guns = [
        None,
        Some(held_pistol(ptr_at(1), Hand::Right, [false, true])),
    ];
    let policy = |contact, engaged_foregrip| HandoverPolicy {
        allowed: true,
        engaged_foregrip,
        guns,
        offer: Handover {
            contact,
            ..handover(Vec3::ZERO)
        },
    };
    // No classifier result covers missing geometry and disabled region classification.
    assert!(broad_handover_candidate(policy(None, false)).is_some());
    assert!(broad_handover_candidate(policy(Some(GunRegion::Grip), false)).is_some());
    assert!(broad_handover_candidate(policy(None, true)).is_none());
    for region in [
        GunRegion::Stock,
        GunRegion::Magazine,
        GunRegion::Action,
        GunRegion::Handguard,
        GunRegion::Barrel,
    ] {
        assert!(broad_handover_candidate(policy(Some(region), false)).is_none());
    }
    assert!(
        broad_handover_candidate(HandoverPolicy {
            allowed: false,
            ..policy(None, false)
        })
        .is_none()
    );
}

#[test]
fn native_pairs_and_two_separate_pistols_leave_no_transfer_receiver() {
    let pair = held_pistol(ptr_at(1), Hand::Right, [true; 2]);
    let left = held_pistol(ptr_at(2), Hand::Left, [true, false]);
    let right = held_pistol(ptr_at(3), Hand::Right, [false, true]);
    for (guns, gun_hands, armed_hands) in [
        (
            engine::in_hands(Some(pair), [None; 2]),
            pair.wielded.hands,
            [false; 2],
        ),
        (
            engine::in_hands(Some(right), [Some(left), None]),
            right.wielded.hands,
            [true, false],
        ),
    ] {
        let free = Hand::BOTH.map(|hand| !gun_hands[hand.index()] && !armed_hands[hand.index()]);
        assert_eq!(engine::lone_gun(guns, free), None);
        assert!(
            broad_handover_candidate(HandoverPolicy {
                allowed: true,
                engaged_foregrip: false,
                guns,
                offer: Handover {
                    free,
                    ..handover(Vec3::ZERO)
                },
            })
            .is_none()
        );
    }
    assert!(
        broad_handover_candidate(HandoverPolicy {
            allowed: true,
            engaged_foregrip: false,
            guns: [None, Some(right)],
            offer: Handover {
                free: [false; 2],
                ..handover(Vec3::ZERO)
            },
        })
        .is_none()
    );
}

#[test]
fn a_measured_grip_follows_the_current_wrist_at_player_scale() {
    let local = Vec3::new(0.03, -0.08, 0.02);
    let placed = Pose {
        position: Vec3::new(80.0, 12.0, -30.0),
        orientation: Quat::from_rotation_y(0.8),
    };
    let current = Pose {
        position: Vec3::new(0.4, 1.2, -0.6),
        orientation: Quat::from_rotation_x(-0.6),
    };
    for scale in [0.5, 1.0, 2.0] {
        let world = placed.position + placed.orientation * (local * scale);
        let expected = current.position + current.orientation * local;
        let point = grip_on_current_wrist(world, placed, current, scale).unwrap();
        assert!(point.distance(expected) < 1e-5, "{point:?}");
    }
    for scale in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            grip_on_current_wrist(Vec3::ZERO, placed, current, scale),
            None
        );
    }
    assert_eq!(grip_on_current_wrist(Vec3::NAN, placed, current, 1.0), None);
}

#[test]
fn world_acquisition_is_invariant_under_the_cockpit_transform() {
    let point = Vec3::new(0.29, 0.0, -0.5);
    let radius = HOLD.get().hold.take_radius_m;
    for scale in [0.5, 1.0, 2.0] {
        let frames = Frames {
            cockpit: CockpitTransform {
                head_world: Vec3::new(80.0, 12.0, -30.0),
                head_cockpit: Vec3::new(0.1, 1.7, 0.2),
                body: Quat::from_rotation_y(0.8),
                world_scale: scale,
            },
            character: Mat4::IDENTITY,
        };
        let points = [Vec3::ZERO, Vec3::NEG_Z].map(|p| {
            frames
                .cockpit
                .point_to_cockpit(frames.cockpit.point_to_world(p))
        });
        let gun = target(TargetKind::Rack { weapon: ptr_at(3) }, points[0], points[1]);
        let offered = candidates(&[gun], radius, [true, false], [Some(point), None]);
        assert_eq!(resolved_index(&offered, point), Some(0));
        assert_eq!(chosen(&[gun], point, radius), Some(gun));
        let world_distance = segment_distance(
            frames.cockpit.point_to_world(point),
            frames.cockpit.point_to_world(Vec3::ZERO),
            frames.cockpit.point_to_world(Vec3::NEG_Z),
        );
        assert!((world_distance / scale - 0.29).abs() < 1e-5);
    }
}

#[test]
fn the_stagger_lands_between_the_stumble_and_the_knockdown() {
    let impulse = stagger_impulse(2.0, 100.0, 300.0).unwrap();
    let scaled = impulse * 2.0;
    assert!(scaled > 100.0 && scaled < 300.0, "{scaled}");
    // A knockdown just above the stumble caps the stagger below it.
    let close = stagger_impulse(1.0, 100.0, 105.0).unwrap();
    assert!(close > 0.0 && close < 105.0, "{close}");
    // Without a usable tuning there is no stagger.
    assert_eq!(stagger_impulse(0.0, 100.0, 300.0), None);
    assert_eq!(stagger_impulse(1.0, f32::NAN, 300.0), None);
    assert_eq!(stagger_impulse(1.0, 300.0, 100.0), None);
}
