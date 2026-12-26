use super::*;
use crate::{controllers::weapons::handling_tuning::HANDLING, test_support::ptr_at};

const DT: f32 = 1.0 / 30.0;

fn pose(position: Vec3) -> Pose {
    Pose {
        position,
        orientation: Quat::IDENTITY,
    }
}

fn hand(position: Vec3) -> CockpitHand {
    CockpitHand {
        wrist: pose(position),
        grip: pose(position),
        aim: pose(position),
    }
}

/// A rifle whose barrel runs along the wrist's -Z with the foregrip 0.4 m out along it.
const RIFLE: GripGeometry = GripGeometry {
    foregrip: Vec3::new(0.0, 0.0, -0.4),
    barrel: Vec3::NEG_Z,
    sight: Vec3::new(0.0, 0.08, 0.0),
    muzzle: Vec3::new(0.0, 0.05, -0.7),
    native: true,
    gun: Pose::IDENTITY,
};

#[test]
fn a_pump_slides_the_foregrip_back_along_the_barrel() {
    let slid = slid_foregrip(&RIFLE, 0.08);
    assert!((slid - Vec3::new(0.0, 0.0, -0.32)).length() < 1e-6);
    assert_eq!(slid_foregrip(&RIFLE, 0.0), RIFLE.foregrip);
}

/// The shipped tuning with the blend off and the hands seated by the hand alone, the plain
/// pose: the off-hand's grip on the foregrip with its rotation kept, the holding hand only
/// turned.
fn config() -> ForegripTuning {
    ForegripTuning {
        blend_s: 0.0,
        gun_share: 0.0,
        align_deg: 0.0,
        palm_gap_m: 0.0,
        ..HANDLING.get().foregrip
    }
}

fn held(geometry: GripGeometry, region: GunRegion, weight: f32) -> Hold {
    Hold {
        holder: Hand::Right,
        weapon: ptr_at(0x1000),
        geometry,
        region,
        engaged: true,
        weight,
    }
}

fn rifle_hold(weight: f32) -> Hold {
    held(RIFLE, GunRegion::Handguard, weight)
}

fn inputs(off: Vec3, grab: bool) -> Inputs {
    let mut hands = [None; 2];
    hands[Hand::Right.index()] = Some(hand(Vec3::ZERO));
    hands[Hand::Left.index()] = Some(hand(off));
    Inputs {
        active: true,
        hands,
        weapon: Some(TwoHandedWeapon {
            holder: Hand::Right,
            native: ptr_at(0x1000),
            geometry: Some(RIFLE),
            region: GunRegion::Handguard,
        }),
        grab_pressed: grab,
        grip_held: true,
        slide: None,
        support_broke: false,
    }
}

fn close(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-4
}

#[test]
fn the_barrel_turns_onto_the_line_between_the_hands() {
    let off = Vec3::new(0.3, 0.0, -0.3);
    let pose = two_hand(hand(Vec3::ZERO), hand(off), &rifle_hold(1.0), &config()).unwrap();
    let barrel = pose.holder.wrist.orientation * RIFLE.barrel;
    assert!(close(barrel, off.normalize()));
    // The holding hand turns about its grip, which stays put.
    assert!(close(pose.holder.grip.position, Vec3::ZERO));
    // The off-hand lands on the foregrip, along the line, keeping its rotation.
    assert!(close(pose.off.grip.position, off.normalize() * 0.4));
    assert_eq!(pose.off.grip.orientation, Quat::IDENTITY);
}

#[test]
fn half_weight_turns_half_way() {
    let angle = 60f32.to_radians();
    let off = Vec3::new(angle.sin(), 0.0, -angle.cos()) * 0.4;
    let pose = two_hand(hand(Vec3::ZERO), hand(off), &rifle_hold(0.5), &config()).unwrap();
    let barrel = pose.holder.wrist.orientation * RIFLE.barrel;
    let turned = barrel.angle_between(Vec3::NEG_Z).to_degrees();
    assert!((turned - 30.0).abs() < 0.1, "{turned}");
}

#[test]
fn hands_too_close_stop_steering_but_still_reach_the_selected_contact() {
    let off = Vec3::new(0.01, 0.0, -0.01);
    let pose = two_hand(hand(Vec3::ZERO), hand(off), &rifle_hold(1.0), &config()).unwrap();
    assert_eq!(pose.holder, hand(Vec3::ZERO));
    assert!(close(pose.off.grip.position, RIFLE.foregrip));
    assert_eq!(pose.turn.span_fade, 0.0);
}

#[test]
fn the_pose_fades_out_as_the_hands_close_in() {
    let c = config();
    let span = c.min_span_m * 1.5;
    let off = Vec3::new(span, 0.0, 0.0);
    let pose = two_hand(hand(Vec3::ZERO), hand(off), &rifle_hold(1.0), &c).unwrap();
    assert!((pose.turn.span_fade - 0.5).abs() < 1e-5);
    let barrel = pose.holder.wrist.orientation * RIFLE.barrel;
    let turned = barrel.angle_between(Vec3::NEG_Z).to_degrees();
    assert!((turned - c.max_turn_deg * 0.5).abs() < 0.1, "{turned}");
    assert_eq!(span_fade(c.min_span_m * 0.9, c.min_span_m), 0.0);
    assert_eq!(span_fade(c.min_span_m * 2.0, c.min_span_m), 1.0);
}

#[test]
fn an_off_hand_behind_the_holding_hand_cannot_spin_the_weapon_round() {
    let c = config();
    let off = Vec3::new(0.02, 0.0, 0.25);
    let pose = two_hand(hand(Vec3::ZERO), hand(off), &rifle_hold(1.0), &c).unwrap();
    assert!(pose.turn.limited);
    let barrel = pose.holder.wrist.orientation * RIFLE.barrel;
    let turned = barrel.angle_between(Vec3::NEG_Z).to_degrees();
    assert!(turned <= c.max_turn_deg + 0.01, "{turned}");
    // The weapon still points away from the player, and the hold lets go.
    assert!(barrel.z < 0.0);
    let (hold, _) = step(None, &inputs(Vec3::new(0.0, 0.0, -0.4), true), DT, &c);
    let (_, t) = step(hold, &inputs(off, false), DT, &c);
    assert_eq!(t, Some(Transition::Released(Release::MovedAway)));
}

#[test]
fn an_off_axis_foregrip_keeps_the_barrel_where_the_hands_hold_it() {
    // A foregrip below the barrel: an off-hand on it turns nothing, though the line between
    // the hands runs below the barrel.
    let geometry = GripGeometry {
        foregrip: Vec3::new(0.0, -0.06, -0.35),
        barrel: Vec3::NEG_Z,
        sight: Vec3::new(0.0, 0.08, 0.0),
        muzzle: Vec3::new(0.0, 0.05, -0.7),
        native: true,
        gun: Pose::IDENTITY,
    };
    let pose = two_hand(
        hand(Vec3::ZERO),
        hand(geometry.foregrip),
        &held(geometry, GunRegion::Handguard, 1.0),
        &config(),
    )
    .unwrap();
    let barrel = pose.holder.wrist.orientation * geometry.barrel;
    assert!(close(barrel, Vec3::NEG_Z));
    assert!(close(pose.off.grip.position, geometry.foregrip));
}

#[test]
fn the_turn_keeps_the_holding_hand_roll() {
    // A hand rolled onto its side keeps the roll: the turn has no component about the line.
    let rolled = CockpitHand {
        wrist: Pose {
            position: Vec3::ZERO,
            orientation: Quat::from_rotation_z(0.7),
        },
        ..hand(Vec3::ZERO)
    };
    let off = Vec3::new(0.0, 0.2, -0.35);
    let pose = two_hand(rolled, hand(off), &rifle_hold(1.0), &config()).unwrap();
    let line = off.normalize();
    let turn = pose.holder.wrist.orientation * rolled.wrist.orientation.inverse();
    let (axis, angle) = turn.to_axis_angle();
    assert!(angle > 0.1);
    assert!(axis.dot(line).abs() < 1e-4);
}

#[test]
fn a_held_grip_holds_and_letting_go_releases() {
    let config = config();
    let near = Vec3::new(0.0, 0.0, -0.4);
    let held = |grab, grip_held| Inputs {
        grip_held,
        ..inputs(near, grab)
    };
    let (hold, t) = step(None, &held(true, true), DT, &config);
    assert_eq!(t, Some(Transition::Grabbed));
    // Held, the hold stays, and a press while held (a re-squeeze) does not let go.
    let (hold, t) = step(hold, &held(false, true), DT, &config);
    assert_eq!(t, None);
    let (hold, t) = step(hold, &held(true, true), DT, &config);
    assert_eq!(t, None);
    assert!(hold.unwrap().engaged);
    // Opening the hand lets go.
    let (gone, t) = step(hold, &held(false, false), DT, &config);
    assert_eq!(t, Some(Transition::Released(Release::GripLetGo)));
    assert_eq!(gone, None);
    // A grip that is not held never keeps a hold, and a grab needs a press.
    let (none, t) = step(None, &held(false, true), DT, &config);
    assert_eq!((none, t), (None, None));
}

#[test]
fn sliding_along_the_barrel_holds_until_the_release_distance() {
    let config = config();
    let near = Vec3::new(0.0, 0.0, -0.4);
    let (hold, _) = step(None, &inputs(near, true), DT, &config);
    // The off-hand slides back along the line: the direction still follows it.
    let slid = Vec3::new(0.0, 0.0, -0.4 + config.release_distance_m * 0.8);
    let (hold, t) = step(hold, &inputs(slid, false), DT, &config);
    assert_eq!(t, None);
    let far = Vec3::new(0.0, 0.0, -0.4 - config.release_distance_m * 1.2);
    let (_, t) = step(hold, &inputs(far, false), DT, &config);
    assert_eq!(t, Some(Transition::Released(Release::MovedAway)));
}

#[test]
fn a_broken_physical_brace_releases_however_close_the_pose_reaches() {
    let config = config();
    let near = Vec3::new(0.0, 0.0, -0.4);
    let (hold, _) = step(None, &inputs(near, true), DT, &config);
    let broke = Inputs {
        support_broke: true,
        ..inputs(near, false)
    };
    let (hold, t) = step(hold, &broke, DT, &config);
    assert_eq!(t, Some(Transition::Released(Release::LeftTheGun)));
    assert!(!hold.is_some_and(|h| h.engaged));
    // A break reported with no hold engaged does nothing, and does not block a new grab.
    let (hold, t) = step(None, &broke, DT, &config);
    assert_eq!((hold, t), (None, None));
}

#[test]
fn an_off_hand_beside_the_gun_past_the_turn_limit_releases() {
    let config = config();
    let near = Vec3::new(0.0, 0.0, -0.4);
    let (hold, _) = step(None, &inputs(near, true), DT, &config);
    // Beside and behind the holding hand, the line between the hands asks a turn past the
    // limit, and what the limit leaves is further than the release distance.
    let beside = Vec3::new(-0.3, 0.0, 0.2);
    let (_, t) = step(hold, &inputs(beside, false), DT, &config);
    assert_eq!(t, Some(Transition::Released(Release::MovedAway)));
}

#[test]
fn a_new_weapon_or_a_lost_hand_releases() {
    let config = config();
    let near = Vec3::new(0.0, 0.0, -0.4);
    let (hold, _) = step(None, &inputs(near, true), DT, &config);

    let mut other = inputs(near, false);
    other.weapon.as_mut().unwrap().native = ptr_at(0x2000);
    assert_eq!(
        step(hold, &other, DT, &config).1,
        Some(Transition::Released(Release::WeaponGone))
    );

    let mut lost = inputs(near, false);
    lost.hands[Hand::Left.index()] = None;
    assert_eq!(
        step(hold, &lost, DT, &config).1,
        Some(Transition::Released(Release::HandsGone))
    );
}

#[test]
fn a_grab_needs_measured_geometry() {
    let mut unmeasured = inputs(Vec3::new(0.0, 0.0, -0.4), true);
    unmeasured.weapon.as_mut().unwrap().geometry = None;
    assert_eq!(step(None, &unmeasured, DT, &config()), (None, None));
}

#[test]
fn the_grip_blends_in_and_out() {
    let config = ForegripTuning {
        blend_s: 0.1,
        ..config()
    };
    let near = Vec3::new(0.0, 0.0, -0.4);
    let (hold, _) = step(None, &inputs(near, true), 0.05, &config);
    assert!((hold.unwrap().weight - 0.5).abs() < 1e-5);
    let (hold, _) = step(hold, &inputs(near, false), 0.05, &config);
    assert_eq!(hold.unwrap().weight, 1.0);
    let opened = Inputs {
        grip_held: false,
        ..inputs(near, false)
    };
    let (hold, _) = step(hold, &opened, 0.05, &config);
    let hold = hold.unwrap();
    assert!(!hold.engaged);
    assert!((hold.weight - 0.5).abs() < 1e-5);
    let (hold, _) = step(Some(hold), &inputs(near, false), 0.05, &config);
    assert_eq!(hold, None);
}

#[test]
fn a_hold_slides_along_the_handguard_and_barrel_but_not_off_them() {
    let config = config();
    let near = Vec3::new(0.0, 0.0, -0.4);
    let (hold, _) = step(None, &inputs(near, true), DT, &config);
    assert_eq!(hold.unwrap().region, GunRegion::Handguard);
    let further = Vec3::new(0.0, 0.0, -0.55);
    let slide = |point, region| Inputs {
        slide: Some((point, region)),
        ..inputs(further, false)
    };
    let (hold, t) = step(hold, &slide(further, GunRegion::Barrel), DT, &config);
    assert_eq!(t, None);
    let hold = hold.unwrap();
    assert_eq!(hold.region, GunRegion::Barrel);
    assert!(close(hold.geometry.foregrip, further));
    // A hand that slides onto the magazine keeps its hold where it was.
    let (kept, _) = step(
        Some(hold),
        &slide(Vec3::new(0.0, -0.1, -0.2), GunRegion::Magazine),
        DT,
        &config,
    );
    assert!(close(kept.unwrap().geometry.foregrip, further));
}

#[test]
fn engaged_contact_tracks_the_selected_region_for_either_holder() {
    for holder in Hand::BOTH {
        for region in [
            GunRegion::Handguard,
            GunRegion::Barrel,
            GunRegion::Magazine,
            GunRegion::Stock,
        ] {
            let geometry = GripGeometry {
                foregrip: Vec3::new(
                    -0.03,
                    -0.08,
                    if region == GunRegion::Stock {
                        0.18
                    } else {
                        -0.25
                    },
                ),
                ..RIFLE
            };
            let hold = Hold {
                holder,
                weapon: ptr_at(1),
                geometry,
                region,
                engaged: true,
                weight: 1.0,
            };
            for frame in 0..12 {
                let t = frame as f32 * 0.1;
                let rotation = Quat::from_rotation_y(t) * Quat::from_rotation_z(t * 0.3);
                let origin = Vec3::new(t, 1.3, -t * 0.4);
                let tracked = CockpitHand {
                    wrist: Pose {
                        position: origin,
                        orientation: rotation,
                    },
                    grip: Pose {
                        position: origin + rotation * Vec3::new(0.01, -0.02, -0.04),
                        orientation: rotation,
                    },
                    aim: Pose {
                        position: origin,
                        orientation: rotation,
                    },
                };
                let off = hand(origin + rotation * Vec3::new(-0.04, -0.05, -0.19));
                let posed = hold_pose(&hold, tracked, off, &config()).unwrap();
                assert!(close(
                    posed.off.grip.position,
                    foregrip_point(&posed.holder, &geometry)
                ));
                assert_eq!(posed.off.wrist.orientation, off.wrist.orientation);
            }
        }
    }
}

#[test]
fn a_hand_on_the_stock_holds_the_gun_without_steering_it() {
    let c = config();
    let stock = Vec3::new(0.0, 0.0, 0.25);
    let geometry = GripGeometry {
        foregrip: stock,
        ..RIFLE
    };
    let hold = Hold {
        holder: Hand::Right,
        weapon: ptr_at(0x1000),
        geometry,
        region: GunRegion::Stock,
        engaged: true,
        weight: 1.0,
    };
    let pose = hold_pose(&hold, hand(Vec3::ZERO), hand(Vec3::new(0.05, 0.0, 0.3)), &c).unwrap();
    assert_eq!(pose.holder.wrist.orientation, Quat::IDENTITY);
    assert!(close(pose.off.grip.position, stock));
}

/// The hand `rotation` turned, at `position`, with its wrist where the grip is.
fn turned_hand(position: Vec3, rotation: Quat) -> CockpitHand {
    let at = Pose {
        position,
        orientation: rotation,
    };
    CockpitHand {
        wrist: at,
        grip: at,
        aim: at,
    }
}

/// The shipped tuning with the fist laid along the bore and nothing else changed.
fn aligning() -> ForegripTuning {
    ForegripTuning {
        align_deg: 60.0,
        align_fade_deg: 15.0,
        ..config()
    }
}

fn fist(pose: &CockpitHand) -> Vec3 {
    pose.grip.orientation * Vec3::NEG_Z
}

#[test]
fn a_fist_on_the_handguard_is_laid_along_the_bore_keeping_its_roll() {
    let on_the_line = Vec3::new(0.0, 0.0, -0.4);
    // A fist 40 degrees off the bore, rolled about its own axis.
    let controller = Quat::from_rotation_x(40f32.to_radians()) * Quat::from_rotation_z(0.5);
    let pose = two_hand(
        hand(Vec3::ZERO),
        turned_hand(on_the_line, controller),
        &rifle_hold(1.0),
        &aligning(),
    )
    .unwrap();
    assert!(close(fist(&pose.off), Vec3::NEG_Z));
    assert!(
        pose.off
            .grip
            .orientation
            .dot(Quat::from_rotation_z(0.5))
            .abs()
            > 1.0 - 1e-5
    );
    // The turn is about the grip, so the grip stays on the foregrip.
    assert!(close(pose.off.grip.position, RIFLE.foregrip));
    // The aim stays where the controller points.
    assert_eq!(pose.off.aim.orientation, controller);
}

#[test]
fn a_fist_pointing_back_along_the_bore_is_laid_against_it_the_short_way() {
    let on_the_line = Vec3::new(0.0, 0.0, -0.4);
    let controller = Quat::from_rotation_x(160f32.to_radians());
    let pose = two_hand(
        hand(Vec3::ZERO),
        turned_hand(on_the_line, controller),
        &rifle_hold(1.0),
        &aligning(),
    )
    .unwrap();
    assert!(close(fist(&pose.off), Vec3::Z));
}

#[test]
fn a_fist_far_off_the_bore_keeps_the_controllers_turn() {
    let on_the_line = Vec3::new(0.0, 0.0, -0.4);
    let controller = Quat::from_rotation_x(80f32.to_radians());
    let pose = two_hand(
        hand(Vec3::ZERO),
        turned_hand(on_the_line, controller),
        &rifle_hold(1.0),
        &aligning(),
    )
    .unwrap();
    assert_eq!(pose.off.grip.orientation, controller);
    // Half way through the fade, half of the swing is made.
    let c = aligning();
    let mid = c.align_deg - c.align_fade_deg * 0.5;
    let controller = Quat::from_rotation_x(mid.to_radians());
    let pose = two_hand(
        hand(Vec3::ZERO),
        turned_hand(on_the_line, controller),
        &rifle_hold(1.0),
        &c,
    )
    .unwrap();
    let left = fist(&pose.off).angle_between(Vec3::NEG_Z).to_degrees();
    assert!((left - mid * 0.5).abs() < 0.1, "{left}");
}

#[test]
fn a_hand_that_does_not_wrap_the_bore_keeps_its_turn() {
    let controller = Quat::from_rotation_x(40f32.to_radians());
    let stock = held(
        GripGeometry {
            foregrip: Vec3::new(0.0, 0.0, 0.25),
            ..RIFLE
        },
        GunRegion::Stock,
        1.0,
    );
    let pose = hold_pose(
        &stock,
        hand(Vec3::ZERO),
        turned_hand(Vec3::new(0.0, 0.0, 0.3), controller),
        &ForegripTuning {
            palm_gap_m: 0.03,
            ..aligning()
        },
    )
    .unwrap();
    assert_eq!(pose.off.grip.orientation, controller);
    assert!(close(pose.off.grip.position, stock.geometry.foregrip));
}

#[test]
fn the_gun_and_the_hand_split_the_distance_between_them() {
    // A foregrip below the barrel and an off-hand a hand's breadth off it, further out along
    // the line than the foregrip is.
    let geometry = GripGeometry {
        foregrip: Vec3::new(0.0, -0.06, -0.35),
        ..RIFLE
    };
    let hold = held(geometry, GunRegion::Handguard, 1.0);
    let off = hand(Vec3::new(0.04, -0.06, -0.45));
    let by = |share| {
        let c = ForegripTuning {
            gun_share: share,
            ..config()
        };
        two_hand(hand(Vec3::ZERO), off, &hold, &c).unwrap()
    };
    let hand_alone = by(0.0);
    let total = hand_alone.off.grip.position.distance(off.grip.position);
    assert!(total > 0.05);
    assert!(close(hand_alone.holder.grip.position, Vec3::ZERO));
    for share in [0.25, 0.5, 1.0] {
        let pose = by(share);
        // The hands end on the gun whatever the split.
        assert!(close(
            pose.off.grip.position,
            foregrip_point(&pose.holder, &geometry)
        ));
        let gun_moved = pose.holder.grip.position.distance(Vec3::ZERO);
        let hand_moved = pose.off.grip.position.distance(off.grip.position);
        assert!(
            (gun_moved - total * share).abs() < 1e-4,
            "{share}: {gun_moved}"
        );
        assert!(
            (hand_moved - total * (1.0 - share)).abs() < 1e-4,
            "{share}: {hand_moved}"
        );
        // The gun comes toward the hand.
        let toward = off.grip.position - Vec3::ZERO;
        assert!(pose.holder.grip.position.dot(toward) >= 0.0);
    }
}

#[test]
fn the_split_leaves_the_aim_of_the_barrel_on_the_line_between_the_hands() {
    let geometry = GripGeometry {
        foregrip: Vec3::new(0.0, 0.0, -0.4),
        ..RIFLE
    };
    let hold = held(geometry, GunRegion::Handguard, 1.0);
    let off = hand(Vec3::new(0.2, 0.05, -0.5));
    let c = ForegripTuning {
        gun_share: 0.5,
        ..config()
    };
    let pose = two_hand(hand(Vec3::ZERO), off, &hold, &c).unwrap();
    let barrel = pose.holder.wrist.orientation * geometry.barrel;
    let between = pose.off.grip.position - pose.holder.grip.position;
    assert!(close(barrel, between.normalize()));
}

#[test]
fn the_gun_follows_the_hand_in_by_the_hold_weight() {
    let geometry = GripGeometry {
        foregrip: Vec3::new(0.0, -0.06, -0.35),
        ..RIFLE
    };
    let off = hand(Vec3::new(0.04, -0.06, -0.45));
    let c = ForegripTuning {
        gun_share: 0.5,
        ..config()
    };
    let full = two_hand(
        hand(Vec3::ZERO),
        off,
        &held(geometry, GunRegion::Handguard, 1.0),
        &c,
    )
    .unwrap();
    let half = two_hand(
        hand(Vec3::ZERO),
        off,
        &held(geometry, GunRegion::Handguard, 0.5),
        &c,
    )
    .unwrap();
    assert!(half.holder.grip.position.length() < full.holder.grip.position.length());
    let none = hold_pose(
        &held(geometry, GunRegion::Handguard, 0.0),
        hand(Vec3::ZERO),
        off,
        &c,
    )
    .unwrap();
    assert_eq!(none.holder, hand(Vec3::ZERO));
    assert_eq!(none.off, off);
}

#[test]
fn the_palm_gap_sits_the_bore_out_of_the_palm() {
    let c = ForegripTuning {
        palm_gap_m: 0.03,
        ..aligning()
    };
    let on_the_line = Vec3::new(0.0, 0.0, -0.4);
    let pose = hold_pose(
        &rifle_hold(1.0),
        hand(Vec3::ZERO),
        turned_hand(on_the_line, Quat::from_rotation_x(40f32.to_radians())),
        &c,
    )
    .unwrap();
    // The left hand's palm faces +X in the grip frame, so the bore is 3 cm out of it.
    let gap = foregrip_point(&pose.holder, &RIFLE.clone()) - pose.off.grip.position;
    assert!(close(gap, Vec3::X * 0.03));
    let shift = grip_shift_in_gun(
        &rifle_hold(1.0),
        hand(Vec3::ZERO),
        turned_hand(on_the_line, Quat::from_rotation_x(40f32.to_radians())),
        &c,
    );
    assert!(close(shift, Vec3::NEG_X * 0.03));
    // No gap, no shift.
    let none = grip_shift_in_gun(
        &rifle_hold(1.0),
        hand(Vec3::ZERO),
        hand(on_the_line),
        &config(),
    );
    assert!(close(none, Vec3::ZERO));
}

#[test]
fn the_release_distance_is_the_palm_from_its_place_whatever_the_split() {
    let c = ForegripTuning {
        gun_share: 0.5,
        ..config()
    };
    let near = Vec3::new(0.0, 0.0, -0.4);
    let (hold, _) = step(None, &inputs(near, true), DT, &c);
    let inside = Vec3::new(0.0, 0.0, -0.4 - c.release_distance_m * 0.8);
    let (hold, t) = step(hold, &inputs(inside, false), DT, &c);
    assert_eq!(t, None);
    let past = Vec3::new(0.0, 0.0, -0.4 - c.release_distance_m * 1.2);
    let (_, t) = step(hold, &inputs(past, false), DT, &c);
    assert_eq!(t, Some(Transition::Released(Release::MovedAway)));
}
