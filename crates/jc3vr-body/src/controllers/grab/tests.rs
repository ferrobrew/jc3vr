use glam::{Quat, Vec3};
use jc3vr_view::controllers::{
    cockpit::CockpitTransform,
    overlay::primitive::{Anchor, Primitive},
};

use super::{
    latch::{GripLatch, LatchTick},
    markers::{self, MarkerFrame, colour},
    resolve::{Lost, choose, dock_target, losers, nearest_within, resolve},
    *,
};
use crate::controllers::{
    grab::{socket::Socket, tuning::GRAB},
    intent::controls::ButtonControl,
};

fn sphere(volume: GrabVolume, x: f32, radius: f32, hand: Option<Hand>) -> GripTarget {
    GripTarget::sphere(
        volume,
        hand,
        Vec3::new(x, 0.0, 0.0),
        radius,
        Mark::ring(MarkAt::Cockpit(Vec3::new(x, 0.0, 0.0)), 0.05),
    )
}

/// A marker frame with no turn.
fn test_frame() -> MarkerFrame {
    MarkerFrame {
        xf: CockpitTransform {
            head_world: Vec3::new(10.0, 2.0, -5.0),
            head_cockpit: Vec3::new(0.0, 1.7, 0.0),
            body: Quat::IDENTITY,
            world_scale: 1.0,
        },
        drawn: [None; 2],
    }
}

fn at(x: f32) -> Option<Vec3> {
    Some(Vec3::new(x, 0.0, 0.0))
}

/// What `hand` at `x` would take among `targets`.
fn takes(targets: &[GripTarget], hand: Hand, x: f32) -> Option<GrabVolume> {
    let mut points = [None; 2];
    points[hand.index()] = at(x);
    resolve(targets, points)[hand.index()]
        .chosen
        .map(|c| c.volume)
}

const HIP: GrabVolume = GrabVolume::Socket(Socket::Hip(Hand::Right));

#[test]
fn a_point_outside_every_reach_takes_nothing() {
    let t = [sphere(GrabVolume::Foregrip, 0.0, 0.1, None)];
    assert_eq!(takes(&t, Hand::Left, 0.2), None);
    assert_eq!(takes(&t, Hand::Left, f32::NAN), None);
    assert_eq!(resolve(&t, [None; 2])[0].chosen, None, "an untracked hand");
}

#[test]
fn the_nearest_grab_point_wins_whatever_its_reach() {
    // A large socket reach and a small pouch beside it: the hand takes whichever grab point it is
    // nearer, not the one it is deepest in.
    let t = [
        sphere(HIP, 0.0, 0.3, None),
        sphere(GrabVolume::GrenadePouch, 0.15, 0.1, None),
    ];
    assert_eq!(takes(&t, Hand::Right, 0.09), Some(GrabVolume::GrenadePouch));
    assert_eq!(takes(&t, Hand::Right, 0.07), Some(HIP));
}

#[test]
fn a_target_for_one_hand_ignores_the_other() {
    let t = [sphere(GrabVolume::Foregrip, 0.0, 0.1, Some(Hand::Left))];
    assert_eq!(takes(&t, Hand::Right, 0.0), None);
    assert_eq!(takes(&t, Hand::Left, 0.0), Some(GrabVolume::Foregrip));
}

#[test]
fn a_degenerate_reach_holds_nothing() {
    let t = [
        sphere(GrabVolume::Foregrip, 0.0, 0.0, None),
        sphere(GrabVolume::Handle, 0.0, f32::NAN, None),
    ];
    assert_eq!(takes(&t, Hand::Left, 0.0), None);
}

#[test]
fn a_fallback_is_taken_only_when_no_target_is_in_reach() {
    let climb = GripTarget::measured(
        GrabVolume::Climb,
        Hand::Left,
        0.0,
        Mark::ring(MarkAt::World(Vec3::ZERO), 0.05),
    );
    let prop = GripTarget::measured(
        GrabVolume::Pickup(PickupKind::Prop),
        Hand::Left,
        0.12,
        Mark::ring(MarkAt::World(Vec3::X), 0.05),
    );
    assert_eq!(climb.tier, Tier::Fallback);
    assert_eq!(
        takes(&[climb, prop], Hand::Left, 0.0),
        Some(GrabVolume::Pickup(PickupKind::Prop))
    );
    assert_eq!(takes(&[climb], Hand::Left, 0.0), Some(GrabVolume::Climb));
    // A pouch's reach margin ranks as a fallback too.
    let margin = sphere(GrabVolume::GrenadePouch, 0.0, 0.2, None).ranked(Tier::Fallback);
    let hip = sphere(HIP, 0.15, 0.2, None);
    assert_eq!(takes(&[margin, hip], Hand::Right, 0.0), Some(HIP));
}

#[test]
fn a_remote_target_is_taken_only_when_nothing_at_all_is_in_reach() {
    let remote = GripTarget::measured(
        GrabVolume::Snatch(RemoteKind::Weapon),
        Hand::Left,
        10.0,
        Mark::ring(MarkAt::World(Vec3::NEG_Z * 10.0), 0.1),
    );
    assert_eq!(remote.tier, Tier::Remote);
    let climb = GripTarget::measured(
        GrabVolume::Climb,
        Hand::Left,
        0.0,
        Mark::ring(MarkAt::World(Vec3::ZERO), 0.05),
    );
    let crate_in_reach = GripTarget::measured(
        GrabVolume::Pickup(PickupKind::Prop),
        Hand::Left,
        0.1,
        Mark::ring(MarkAt::World(Vec3::X), 0.05),
    );
    // A reach margin, which has no marker of its own, still wins.
    let margin = sphere(GrabVolume::GrenadePouch, 0.0, 0.2, None).ranked(Tier::Fallback);
    assert_eq!(
        takes(&[remote], Hand::Left, 0.0),
        Some(GrabVolume::Snatch(RemoteKind::Weapon))
    );
    assert_eq!(
        takes(&[remote, crate_in_reach], Hand::Left, 0.0),
        Some(GrabVolume::Pickup(PickupKind::Prop))
    );
    assert_eq!(
        takes(&[remote, climb], Hand::Left, 0.0),
        Some(GrabVolume::Climb)
    );
    assert_eq!(
        takes(&[remote, margin], Hand::Left, 0.0),
        Some(GrabVolume::GrenadePouch)
    );
    let resolved = &resolve(&[remote, climb], [at(0.0), None])[0];
    let lost = losers(&resolved.reaches, resolved.chosen.unwrap());
    assert_eq!(lost[0].1, Lost::Remote);
}

#[test]
fn a_fist_never_arms_a_snatch() {
    let mut latch = GripLatch::default();
    assert_eq!(latch.step(tick(PRESS, None)), None);
    assert_eq!(
        latch.step(tick(HELD, Some(GrabVolume::Snatch(RemoteKind::Weapon)))),
        None
    );
    assert!(is_fist(latch), "a closed hand passing over a remote target");
    let mut pressed = GripLatch::default();
    assert_eq!(
        pressed.step(tick(PRESS, Some(GrabVolume::Snatch(RemoteKind::Weapon)))),
        Some(GrabVolume::Snatch(RemoteKind::Weapon)),
        "a press aimed at it arms it"
    );
}

#[test]
fn a_held_target_is_kept_over_anything_nearer() {
    let wheel = sphere(
        GrabVolume::VehicleControl(ControlKind::Wheel),
        0.5,
        0.1,
        None,
    )
    .held(Hand::Left);
    let pouch = sphere(GrabVolume::GrenadePouch, 0.0, 0.1, None);
    assert_eq!(
        takes(&[wheel, pouch], Hand::Left, 0.0),
        Some(GrabVolume::VehicleControl(ControlKind::Wheel)),
        "ties keep the first, and the holder places its held target first"
    );
    assert_eq!(
        takes(&[wheel, pouch], Hand::Right, 0.0),
        Some(GrabVolume::GrenadePouch),
        "the other hand does not reach what this one holds"
    );
}

#[test]
fn a_gun_in_reach_is_taken_before_the_character_holding_it() {
    const CHARACTER: GrabVolume = GrabVolume::Pickup(PickupKind::Character);
    let mark = Mark::ring(MarkAt::Cockpit(Vec3::ZERO), 0.05);
    // The hand is on the character's chest, the gun a little farther, still within its reach.
    let character = GripTarget::measured(CHARACTER, Hand::Right, 0.05, mark);
    let gun = sphere(GrabVolume::WorldWeapon, 0.26, 0.4, Some(Hand::Right));
    assert_eq!(
        takes(&[character, gun], Hand::Right, 0.0),
        Some(GrabVolume::WorldWeapon)
    );
    assert_eq!(
        takes(&[gun, character], Hand::Right, 0.0),
        Some(GrabVolume::WorldWeapon),
        "whatever the order"
    );
    let resolved = &resolve(&[character, gun], [None, at(0.0)])[1];
    let lost = losers(&resolved.reaches, resolved.chosen.unwrap());
    assert_eq!(lost[0].1, Lost::Character);
    // With the gun out of reach, the hand takes the character.
    assert_eq!(takes(&[character, gun], Hand::Right, -0.2), Some(CHARACTER));
    // The gun outranks only the character: a nearer prop is still taken first.
    let prop = sphere(GrabVolume::Pickup(PickupKind::Prop), 0.02, 0.1, None);
    assert_eq!(
        takes(&[prop, gun], Hand::Right, 0.0),
        Some(GrabVolume::Pickup(PickupKind::Prop))
    );
}

#[test]
fn a_target_worked_by_the_palm_is_never_taken() {
    let horn = sphere(GrabVolume::CockpitButton(Button::Horn), 0.0, 0.1, None);
    let resolved = resolve(&[horn], [at(0.0), None]);
    assert_eq!(
        resolved[0].reaches.len(),
        1,
        "it is in reach, for its marker"
    );
    assert_eq!(resolved[0].chosen, None);
}

#[test]
fn the_losers_say_why_they_lost() {
    let t = [
        sphere(GrabVolume::GrenadePouch, 0.04, 0.2, None),
        sphere(HIP, 0.1, 0.2, None),
        sphere(GrabVolume::Climb, 0.0, 0.2, None),
        sphere(GrabVolume::CockpitButton(Button::Nitrous), 0.0, 0.2, None),
    ];
    let resolved = &resolve(&t, [at(0.0), None])[0];
    let chosen = resolved.chosen.unwrap();
    assert_eq!(chosen.volume, GrabVolume::GrenadePouch);
    let lost = losers(&resolved.reaches, chosen);
    assert_eq!(lost.len(), 3);
    match lost[0].1 {
        Lost::Farther(by) => assert!((by - 0.06).abs() < 1e-6),
        other => panic!("{other:?}"),
    }
    assert_eq!(lost[1].1, Lost::Fallback);
    assert_eq!(lost[2].1, Lost::Touch);
    assert_eq!(choose([]), None);
}

#[test]
fn a_release_docks_in_the_nearest_socket_that_fits() {
    let socket = GrabVolume::Socket(Socket::Shoulder(Hand::Right));
    let t = [
        sphere(GrabVolume::MagazinePouch, 0.0, 0.1, None),
        sphere(socket, 0.08, 0.2, None),
        sphere(HIP, 0.12, 0.2, None),
    ];
    let fits_rifle = |v: GrabVolume| v == socket || v == HIP;
    assert_eq!(
        dock_target(Hand::Right, &t, at(0.0), fits_rifle),
        Some(socket),
        "the pouch is nearer, but a rifle does not fit it"
    );
    assert_eq!(
        dock_target(Hand::Right, &t, at(0.13), fits_rifle),
        Some(HIP)
    );
    assert_eq!(
        dock_target(Hand::Right, &t, at(1.0), fits_rifle),
        None,
        "out of every reach, the hand lets go"
    );
    assert_eq!(dock_target(Hand::Right, &t, at(0.0), |_| false), None);
}

/// One of every kind of target, each from the provider that places it.
fn every_kind() -> Vec<GrabVolume> {
    let mut out = vec![
        HIP,
        GrabVolume::Foregrip,
        GrabVolume::Handle,
        GrabVolume::GrenadePin,
        GrabVolume::GrenadePouch,
        GrabVolume::GrenadeLocker,
        GrabVolume::MagazinePouch,
        GrabVolume::WeaponAction,
        GrabVolume::InsertedMagazine,
        GrabVolume::MagazineWell,
        GrabVolume::C4Pouch,
        GrabVolume::ChargeSurface,
        GrabVolume::PlacedCharge,
        GrabVolume::VehicleControl(ControlKind::Wheel),
        GrabVolume::CockpitButton(Button::Horn),
        GrabVolume::ParachuteHandle(Hand::Left),
        GrabVolume::Ripcord,
        GrabVolume::MountedHandle(Hand::Right),
        GrabVolume::Climb,
        GrabVolume::StuntHold,
        GrabVolume::WorldWeapon,
        GrabVolume::LiveGrenade,
        GrabVolume::WorldMagazine,
        GrabVolume::Snatch(RemoteKind::Weapon),
        GrabVolume::Snatch(RemoteKind::Object),
        GrabVolume::Snatch(RemoteKind::Door),
        GrabVolume::GrappleLine,
    ];
    out.extend(
        [
            PickupKind::Prop,
            PickupKind::Hinged,
            PickupKind::Weapon,
            PickupKind::Door,
            PickupKind::Character,
        ]
        .map(GrabVolume::Pickup),
    );
    // Adding a kind breaks this match until it is listed above.
    for volume in &out {
        match volume {
            GrabVolume::Socket(_)
            | GrabVolume::Foregrip
            | GrabVolume::Handle
            | GrabVolume::GrenadePin
            | GrabVolume::GrenadePouch
            | GrabVolume::GrenadeLocker
            | GrabVolume::MagazinePouch
            | GrabVolume::WeaponAction
            | GrabVolume::InsertedMagazine
            | GrabVolume::MagazineWell
            | GrabVolume::C4Pouch
            | GrabVolume::ChargeSurface
            | GrabVolume::PlacedCharge
            | GrabVolume::VehicleControl(_)
            | GrabVolume::CockpitButton(_)
            | GrabVolume::ParachuteHandle(_)
            | GrabVolume::Ripcord
            | GrabVolume::MountedHandle(_)
            | GrabVolume::Pickup(_)
            | GrabVolume::Climb
            | GrabVolume::StuntHold
            | GrabVolume::WorldWeapon
            | GrabVolume::LiveGrenade
            | GrabVolume::WorldMagazine
            | GrabVolume::Snatch(_)
            | GrabVolume::GrappleLine => {}
        }
    }
    out
}

#[test]
fn every_kind_of_target_goes_through_the_resolver_and_the_renderer() {
    for volume in every_kind() {
        let target = GripTarget::sphere(
            volume,
            None,
            Vec3::ZERO,
            0.1,
            Mark::ring(MarkAt::Cockpit(Vec3::ZERO), 0.05),
        );
        let resolved = resolve(&[target], [at(0.01), None]);
        assert_eq!(resolved[0].reaches.len(), 1, "{volume:?} is in reach");
        match target.tier {
            Tier::Touch => assert_eq!(resolved[0].chosen, None, "{volume:?}"),
            Tier::Handle | Tier::Target | Tier::Fallback | Tier::Remote => assert_eq!(
                resolved[0].chosen.map(|c| c.volume),
                Some(volume),
                "{volume:?} is taken"
            ),
        }
        let prims = markers::primitives(&[target], &resolved, &test_frame(), |_| true);
        assert!(!prims.is_empty(), "{volume:?} is drawn");
        let [r, g, b] = colour(volume.category());
        for prim in prims {
            let Primitive::Sprite { color, at, .. } = prim else {
                panic!("{volume:?} draws a sprite");
            };
            assert_eq!(
                &color[..3],
                &[r, g, b],
                "{volume:?} takes its kind's colour"
            );
            assert!(matches!(at, Anchor::Head(_)), "{volume:?} rides the head");
        }
        // Every kind names the subsystem that acts on it.
        let _ = volume.consumer();
    }
}

#[test]
fn every_kind_has_its_own_colour() {
    for (i, a) in Category::ALL.iter().enumerate() {
        for b in &Category::ALL[i + 1..] {
            assert_ne!(colour(*a), colour(*b), "{a:?} and {b:?}");
        }
    }
}

#[test]
fn a_marker_shows_as_its_target_says() {
    let frame = test_frame();
    let pouch = sphere(GrabVolume::GrenadePouch, 0.0, 0.1, None);
    let always = GripTarget {
        mark: pouch.mark.showing(Shown::Always),
        ..pouch
    };
    let never = GripTarget {
        mark: pouch.mark.showing(Shown::Never),
        ..pouch
    };
    let away = resolve(&[pouch, always, never], [at(1.0), None]);
    let alpha = |prims: Vec<Primitive>| match prims.as_slice() {
        [Primitive::Sprite { color, .. }] => Some(color[3]),
        [] => None,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        alpha(markers::primitives(&[pouch], &away, &frame, |_| true)),
        None
    );
    let idle = alpha(markers::primitives(&[always], &away, &frame, |_| true)).unwrap();
    assert_eq!(
        alpha(markers::primitives(&[never], &away, &frame, |_| true)),
        None
    );
    let near = resolve(&[always], [at(0.05), None]);
    let chosen = alpha(markers::primitives(&[always], &near, &frame, |_| true)).unwrap();
    assert!(
        chosen > idle,
        "the chosen target is brighter than an idle one"
    );
    // A marker in the world is anchored there.
    let world = GripTarget {
        mark: Mark::ring(MarkAt::World(Vec3::new(1.0, 2.0, 3.0)), 0.05),
        ..pouch
    };
    let away_world = resolve(&[world], [at(1.0), None]);
    assert!(
        markers::primitives(&[world], &away_world, &frame, |_| true).is_empty(),
        "shown only in reach"
    );
    let near_world = resolve(&[world], [at(0.0), None]);
    let prims = markers::primitives(&[world], &near_world, &frame, |_| true);
    assert!(matches!(
        prims[0],
        Primitive::Sprite {
            at: Anchor::World(_),
            ..
        }
    ));
}

/// A labelled marker's label shows only while a hand is at it, even on a marker shown always, and
/// an unlabelled marker has none.
#[test]
fn a_label_shows_while_a_hand_is_at_its_marker() {
    let frame = test_frame();
    let pouch = sphere(GrabVolume::GrenadePouch, 0.0, 0.1, None);
    let labelled = GripTarget {
        mark: pouch.mark.showing(Shown::Always).labelled("Pouch"),
        ..pouch
    };
    let away = resolve(&[labelled], [at(1.0), None]);
    assert!(markers::labels(&[labelled], &away, &frame).is_empty());
    let near = resolve(&[labelled], [at(0.05), None]);
    let labels = markers::labels(&[labelled], &near, &frame);
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].text, "Pouch");
    assert!(labels[0].clearance > 0.0);
    let near_plain = resolve(&[pouch], [at(0.05), None]);
    assert!(markers::labels(&[pouch], &near_plain, &frame).is_empty());
}

const UP: ButtonControl = ButtonControl {
    down: false,
    pressed: false,
    released: false,
};
const PRESS: ButtonControl = ButtonControl {
    down: true,
    pressed: true,
    released: false,
};
const HELD: ButtonControl = ButtonControl {
    down: true,
    pressed: false,
    released: false,
};
const TAP: ButtonControl = ButtonControl {
    down: false,
    pressed: true,
    released: true,
};

const DT: f32 = 1.0 / 30.0;

fn tick(grip: ButtonControl, target: Option<GrabVolume>) -> LatchTick {
    LatchTick {
        grip,
        closed: grip.held(),
        target,
        bound: false,
        slow: true,
        holds_line: false,
        hold_rushes: false,
        holds_gun: false,
        dt: DT,
    }
}

fn is_fist(latch: GripLatch) -> bool {
    matches!(latch, GripLatch::Fist { .. })
}

#[test]
fn a_press_in_reach_takes_the_target_once_and_holds_it() {
    let mut latch = GripLatch::default();
    assert_eq!(latch.step(tick(PRESS, Some(HIP))), Some(HIP));
    assert_eq!(latch, GripLatch::Grab(HIP));
    // Held, it keeps what it took whatever the hand passes.
    assert_eq!(latch.step(tick(HELD, Some(GrabVolume::GrenadePouch))), None);
    assert_eq!(latch.step(tick(HELD, None)), None);
    assert_eq!(latch, GripLatch::Grab(HIP));
    assert_eq!(latch.step(tick(UP, Some(HIP))), None);
    assert_eq!(latch, GripLatch::Open);
}

#[test]
fn a_grab_keeps_its_hold_while_the_hand_stays_closed_after_the_press() {
    let mut latch = GripLatch::default();
    latch.step(tick(PRESS, Some(HIP)));
    // The force sags under the press threshold with the fingers still round the handle.
    let closed = LatchTick {
        closed: true,
        ..tick(UP, None)
    };
    assert_eq!(latch.step(closed), None);
    assert_eq!(latch, GripLatch::Grab(HIP));
    assert!(latch.grabbing());
    // The fingers opening lets go.
    assert_eq!(latch.step(tick(UP, None)), None);
    assert_eq!(latch, GripLatch::Open);
    // A fist that closed on nothing does not outlast its press.
    latch.step(tick(PRESS, None));
    assert!(is_fist(latch));
    latch.step(closed);
    assert_eq!(latch, GripLatch::Open);
}

#[test]
fn a_fist_takes_what_the_hand_comes_to() {
    let mut latch = GripLatch::default();
    assert_eq!(latch.step(tick(PRESS, None)), None);
    assert!(is_fist(latch));
    assert_eq!(latch.step(tick(HELD, None)), None);
    let handle = GrabVolume::VehicleControl(ControlKind::Wheel);
    assert_eq!(latch.step(tick(HELD, Some(handle))), Some(handle));
    assert_eq!(latch, GripLatch::Grab(handle));
}

#[test]
fn a_fist_on_a_gun_takes_nothing_until_the_hand_opens() {
    let armed = |grip, target| LatchTick {
        holds_gun: true,
        ..tick(grip, target)
    };
    let mut latch = GripLatch::default();
    // A gun came into a hand closed on nothing; the hand then passes a free holster, slowly.
    latch.step(tick(PRESS, None));
    assert_eq!(latch.step(armed(HELD, Some(HIP))), None);
    for _ in 0..30 {
        assert_eq!(latch.step(armed(HELD, Some(HIP))), None);
    }
    assert!(is_fist(latch));
    // Opened and closed on the holster, the hand means it.
    latch.step(armed(UP, Some(HIP)));
    assert_eq!(latch.step(armed(PRESS, Some(HIP))), Some(HIP));
}

#[test]
fn a_fist_kept_closed_and_swung_fast_takes_nothing_it_strikes() {
    let mut latch = GripLatch::default();
    latch.step(tick(PRESS, None));
    // Closed for longer than the window, with nothing in reach.
    for _ in 0..10 {
        latch.step(tick(HELD, None));
    }
    let character = GrabVolume::Pickup(PickupKind::Character);
    let swing = LatchTick {
        slow: false,
        holds_line: false,
        ..tick(HELD, Some(character))
    };
    assert_eq!(latch.step(swing), None);
    assert!(is_fist(latch));
    // Slowed down on it, the fist takes it.
    assert_eq!(latch.step(tick(HELD, Some(character))), Some(character));
}

#[test]
fn a_hand_that_closes_just_before_it_arrives_takes_what_it_arrives_at() {
    let mut latch = GripLatch::default();
    latch.step(tick(PRESS, None));
    let handle = GrabVolume::ParachuteHandle(Hand::Left);
    // Still moving fast, but within the window after closing.
    let arriving = LatchTick {
        slow: false,
        holds_line: false,
        ..tick(HELD, Some(handle))
    };
    assert_eq!(latch.step(arriving), Some(handle));
    assert!(GRAB.get().reach.fist_window_s >= 2.0 * DT);
}

/// A ledge that rushes past on the grapple's line is caught by a hand that closes as it comes to it, and
/// not by one closed since long before, which catches it once it passes slowly. What is not to climb the
/// closed hand takes as ever.
#[test]
fn only_a_hand_that_just_closed_catches_a_hold_that_rushes_past() {
    let climb = Some(GrabVolume::Climb);
    let rushing = |grip, target| LatchTick {
        hold_rushes: true,
        ..tick(grip, target)
    };
    let mut latch = GripLatch::default();
    latch.step(rushing(PRESS, None));
    assert_eq!(
        latch.step(rushing(HELD, climb)),
        climb,
        "closed just before"
    );
    let mut latch = GripLatch::default();
    latch.step(rushing(PRESS, None));
    for _ in 0..30 {
        assert_eq!(latch.step(rushing(HELD, None)), None);
    }
    assert_eq!(latch.step(rushing(HELD, climb)), None);
    assert!(is_fist(latch));
    let mut other = latch;
    let handle = Some(GrabVolume::ParachuteHandle(Hand::Left));
    assert_eq!(other.step(rushing(HELD, handle)), handle);
    assert_eq!(latch.step(tick(HELD, climb)), climb, "pressed to it");
}

#[test]
fn a_grip_bound_to_a_game_action_keeps_to_it_for_the_press() {
    let mut latch = GripLatch::default();
    let bound = |grip, target| LatchTick {
        bound: true,
        ..tick(grip, target)
    };
    assert_eq!(latch.step(bound(PRESS, None)), None);
    assert_eq!(latch, GripLatch::Default);
    assert_eq!(latch.step(bound(HELD, Some(HIP))), None);
    assert_eq!(latch, GripLatch::Default);
    // A press in reach still takes the target, bound or not.
    latch.step(bound(UP, None));
    assert_eq!(latch.step(bound(PRESS, Some(HIP))), Some(HIP));
}

#[test]
fn a_tap_between_ticks_is_a_fresh_press() {
    let mut latch = GripLatch::default();
    latch.step(tick(PRESS, Some(HIP)));
    // Released and pressed again between two ticks: the new press takes what is in reach now.
    let pouch = GrabVolume::GrenadePouch;
    assert_eq!(latch.step(tick(TAP, Some(pouch))), Some(pouch));
    assert_eq!(latch.step(tick(UP, None)), None);
    assert_eq!(latch, GripLatch::Open);
    assert!(!latch.grabbing());
}

#[test]
fn the_nearest_item_within_reach_is_taken() {
    let items = [0.15, 0.05, 0.4].map(|x| Vec3::new(x, 0.0, 0.0));
    let near = |grip: Vec3, radius: f32| nearest_within(&items, |p| *p, grip, radius);
    assert_eq!(near(Vec3::ZERO, 0.2), Some(items[1]));
    assert_eq!(near(Vec3::X, 0.2), None);
    assert_eq!(near(Vec3::NAN, 0.2), None);
    assert_eq!(near(Vec3::ZERO, f32::NAN), None);
    // The reach's edge is within it.
    assert_eq!(near(Vec3::new(0.25, 0.0, 0.0), 0.15), Some(items[0]));
    assert_eq!(
        nearest_within(&[] as &[Vec3], |p| *p, Vec3::ZERO, 0.2),
        None
    );
}

#[test]
fn a_press_just_past_a_body_slot_recalls_the_latest_one_still_offered() {
    let pouch = GrabVolume::C4Pouch;
    let t = [
        sphere(HIP, 0.0, 0.2, None),
        sphere(pouch, 1.0, 0.1, Some(Hand::Right)),
        sphere(GrabVolume::Foregrip, 2.0, 0.1, None),
    ];
    // The hand left the hip, then the pouch: the pouch, the latest, is taken, at its distance now.
    let recalled = resolve::recall(Hand::Right, &t, at(1.25), [pouch, HIP]).unwrap();
    assert_eq!((recalled.volume, recalled.index), (pouch, 1));
    assert!((recalled.distance - 0.25).abs() < 1e-5);
    // A slot no longer offered to the hand is skipped for the next.
    let recalled = resolve::recall(Hand::Left, &t, at(1.25), [pouch, HIP]).unwrap();
    assert_eq!(recalled.volume, HIP);
    // Only slots on the body are recalled, and not without a grip.
    assert_eq!(
        resolve::recall(Hand::Right, &t, at(2.2), [GrabVolume::Foregrip]),
        None
    );
    assert_eq!(resolve::recall(Hand::Right, &t, None, [HIP]), None);
    // A recall stands in for nothing in reach or a remote target only.
    let remote = Reach {
        index: 0,
        volume: GrabVolume::Snatch(RemoteKind::Weapon),
        distance: 3.0,
        tier: Tier::Remote,
    };
    assert!(resolve::recalls(None));
    assert!(resolve::recalls(Some(remote)));
    assert!(!resolve::recalls(Some(Reach {
        tier: Tier::Target,
        ..remote
    })));
}

#[test]
fn a_mounted_gun_s_handle_beats_the_gun_s_nearer_body() {
    let handle = GrabVolume::MountedHandle(Hand::Left);
    let t = [
        sphere(GrabVolume::Pickup(PickupKind::Prop), 0.0, 0.2, None),
        sphere(handle, 0.008, 0.12, Some(Hand::Left)),
    ];
    let resolved = &resolve(&t, [at(0.0), None])[0];
    let chosen = resolved.chosen.unwrap();
    assert_eq!(chosen.volume, handle);
    let lost = losers(&resolved.reaches, chosen);
    assert_eq!(lost[0].1, Lost::Handle);
}

const THROTTLE: GrabVolume = GrabVolume::VehicleControl(ControlKind::Throttle);
const LEFT_HIP: GrabVolume = GrabVolume::Socket(Socket::Hip(Hand::Left));

#[test]
fn a_vehicle_control_in_reach_beats_a_nearer_slot_on_the_body() {
    // Seated in the jet, the left hand reaches the throttle with the hip socket's wide reach nearer.
    let t = [
        sphere(LEFT_HIP, 0.0, 0.25, None),
        sphere(THROTTLE, 0.08, 0.1, Some(Hand::Left)),
    ];
    assert_eq!(takes(&t, Hand::Left, 0.0), Some(THROTTLE));
    let resolved = &resolve(&t, [at(0.0), None])[0];
    let lost = losers(&resolved.reaches, resolved.chosen.unwrap());
    assert_eq!(lost[0].1, Lost::Control);
    // Out of the throttle's reach, the hip is taken: a press made at the holster still draws.
    assert_eq!(takes(&t, Hand::Left, -0.1), Some(LEFT_HIP));
    // A control outranks only a slot on the body: a nearer prop is still taken first.
    let prop = sphere(GrabVolume::Pickup(PickupKind::Prop), 0.01, 0.1, None);
    assert_eq!(
        takes(&[prop, t[1]], Hand::Left, 0.0),
        Some(GrabVolume::Pickup(PickupKind::Prop))
    );
}

#[test]
fn a_fist_at_a_seat_s_controls_leaves_the_body_alone() {
    let t = [
        sphere(LEFT_HIP, 0.0, 0.25, None),
        sphere(THROTTLE, 0.4, 0.1, Some(Hand::Left)),
    ];
    let fist = GripLatch::Fist {
        closed_s: 0.1,
        line: false,
    };
    // The fist that missed the throttle comes back past the hip: the hip is left alone.
    let mut resolved = resolve(&t, [at(0.0), None]);
    assert_eq!(resolved[0].chosen.map(|c| c.volume), Some(LEFT_HIP));
    let left = resolve::seated_fist(Hand::Left, &t, &mut resolved[0], fist);
    assert_eq!(left.map(|r| r.volume), Some(LEFT_HIP));
    assert_eq!(resolved[0].chosen, None);
    // Laid on the throttle, it takes it.
    let mut resolved = resolve(&t, [at(0.35), None]);
    assert_eq!(
        resolve::seated_fist(Hand::Left, &t, &mut resolved[0], fist),
        None
    );
    assert_eq!(resolved[0].chosen.map(|c| c.volume), Some(THROTTLE));
    // A press at the hip, an open hand, and a fist with no controls offered take the hip.
    for (targets, latch) in [(&t[..], GripLatch::Open), (&t[..1], fist)] {
        let mut resolved = resolve(targets, [at(0.0), None]);
        assert_eq!(
            resolve::seated_fist(Hand::Left, targets, &mut resolved[0], latch),
            None
        );
        assert_eq!(resolved[0].chosen.map(|c| c.volume), Some(LEFT_HIP));
    }
    // The other hand's controls do not hold this hand's fist.
    let right_stick = sphere(
        GrabVolume::VehicleControl(ControlKind::FlightStick),
        0.4,
        0.1,
        Some(Hand::Right),
    );
    let targets = [t[0], right_stick];
    let mut resolved = resolve(&targets, [at(0.0), None]);
    assert_eq!(
        resolve::seated_fist(Hand::Left, &targets, &mut resolved[0], fist),
        None
    );
}

#[test]
fn a_seated_press_names_the_nearest_control() {
    let t = [
        sphere(THROTTLE, 0.3, 0.1, Some(Hand::Left)),
        sphere(
            GrabVolume::VehicleControl(ControlKind::Yoke),
            0.6,
            0.1,
            Some(Hand::Left),
        ),
    ];
    let (index, outside) = resolve::nearest_control(Hand::Left, &t, at(0.0)).unwrap();
    assert_eq!(index, 0);
    assert!((outside - 0.2).abs() < 1e-6);
    let (_, inside) = resolve::nearest_control(Hand::Left, &t, at(0.28)).unwrap();
    assert!(inside < 0.0);
    assert_eq!(resolve::nearest_control(Hand::Right, &t, at(0.0)), None);
}
