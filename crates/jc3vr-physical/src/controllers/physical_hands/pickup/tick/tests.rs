use body_rig::math::constants::GRAVITY_MPS2;
use glam::Quat;
use jc3gi::{
    physics::PhysicsGameObject,
    vehicle::vehicle::{DoorSlot, Vehicle},
};
use jc3vr_body::controllers::{
    clock::TimeScale,
    grab::world_reach::{CharacterTarget, DoorTarget, Reach},
    physics::{
        release::{Load, ReleaseSource},
        rigid::BodyPose,
        tuning::PHYSICS,
    },
};
use jc3vr_core::{game_ptr::GamePtr, published::Stamp};
use jc3vr_input::frame::Pose;
use tracking_format::event::WorldMotion;

use super::*;
use crate::controllers::physical_hands::{
    carry_collision::{Assembly, Subject},
    characters::tuning::CHARACTERS,
    doors::tuning::DOORS,
    grasp,
    grasp::{Grip, GripTarget, TearRule},
    hold::HoldTuning,
    pickup::{
        PICKUP,
        tick::letting_go::{can_throw, release_velocities},
    },
};

struct FakeBodies {
    body: bodies::BodyState,
    calls: Vec<&'static str>,
    driven: Option<Velocities>,
    /// What every release reads, wherever it is let go.
    released: ReleaseMotion,
}

impl BodyEngine for FakeBodies {
    fn read(
        &mut self,
        _: u32,
        _: GamePtr<PhysicsGameObject>,
    ) -> Result<bodies::BodyState, PhysicsError> {
        self.calls.push("read");
        Ok(self.body)
    }
    fn release_joints(&mut self, _: &Held) {
        self.calls.push("unjoin");
    }
    fn drive(&mut self, _: &Held, velocities: Velocities) -> Result<(), PhysicsError> {
        assert_eq!(self.calls.last(), Some(&"unjoin"));
        self.calls.push("drive");
        self.driven = Some(velocities);
        Ok(())
    }
    fn release(&mut self, _: Hand, _: Load, _: Vec3, _: f64) -> ReleaseMotion {
        self.calls.push("release");
        self.released
    }
}

fn body() -> bodies::BodyState {
    bodies::BodyState {
        pose: BodyPose {
            centre: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        },
        velocities: Velocities {
            linear: Vec3::ZERO,
            angular: Vec3::ZERO,
        },
        mass_kg: Some(5.0),
        inverse_inertia: Vec3::ONE,
    }
}

fn palm() -> PalmMotion {
    PalmMotion {
        pose: Pose {
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        },
        velocity: Vec3::ZERO,
        angular_velocity: Vec3::ZERO,
    }
}

fn held(joined: bool, kind: HeldKind) -> Held {
    Held {
        object: GamePtr::new(100 as *const _).unwrap(),
        body: 7,
        grip: Grip::of(palm().pose, body().pose, Vec3::ZERO),
        mass_kg: 5.0,
        ragdoll: (kind == HeldKind::Ragdoll).then(|| GamePtr::new(100 as *const _).unwrap()),
        joined,
        kind,
    }
}

fn inputs(join: bool) -> TickInputs {
    TickInputs {
        palms: [Some(palm()); 2],
        space: None,
        joints: JointInputs {
            join: [join; 2],
            ..Default::default()
        },
        strength: HandStrength::current(),
        dt: 1.0 / 30.0,
        time_scale: 1.0,
        unlatch_pull_m: 0.1,
        latch_slip_m: 0.6,
        tearing: DOORS.get().tearing,
        world_scale: 1.0,
        carrier_velocity: None,
        carrier_pose: None,
    }
}

fn run(state: &mut PickupState, join: bool, fake: &mut FakeBodies) -> TickOutcome {
    state.input_at = Some(Stamp::now());
    unsafe { tick_with(state, inputs(join), PICKUP.get(), fake) }
}

#[test]
fn the_player_coming_down_on_a_held_object_lets_go_of_it_in_both_hands() {
    let door = held(false, HeldKind::Door);
    let mut state = PickupState::new();
    state.held = [Some(door), Some(door)];
    let other = Held {
        object: GamePtr::new(door.object.as_ptr().wrapping_byte_add(1)).unwrap(),
        ..door
    };
    // Another object a hand holds is left alone.
    let mut kept = PickupState::new();
    kept.held = [Some(other), None];
    let mut outcome = TickOutcome::default();
    let landing = Landing {
        subject: Subject {
            body: door.body,
            owner: door.object,
            assembly: Assembly::Body,
        },
    };
    release_landed(&mut kept, landing, &mut outcome);
    assert!(kept.held[0].is_some());
    assert_eq!(outcome.released, [false; 2]);
    release_landed(&mut state, landing, &mut outcome);
    assert_eq!(state.held, [None; 2]);
    assert_eq!(outcome.released, [true; 2]);
    assert_eq!(outcome.losses, [Some(HoldLoss::UnderFoot); 2]);
    assert_eq!(outcome.lost, 1);
    assert!(
        outcome
            .error
            .as_deref()
            .is_some_and(|why| why.contains("came down"))
    );
}

#[test]
fn a_landing_releases_the_hold_of_the_body_beneath_the_feet() {
    let kept = held(false, HeldKind::Prop);
    let landed = Held {
        body: kept.body + 1,
        ..kept
    };
    let mut state = PickupState::new();
    state.held = [Some(kept), Some(landed)];
    let mut outcome = TickOutcome::default();
    let landing = Landing {
        subject: Subject {
            body: landed.body,
            owner: landed.object,
            assembly: Assembly::Component,
        },
    };
    release_landed(&mut state, landing, &mut outcome);
    assert_eq!(state.held[0], Some(kept));
    assert_eq!(state.held[1], None);
    assert_eq!(outcome.released, [false, true]);
    assert_eq!(outcome.losses, [None, Some(HoldLoss::UnderFoot)]);
    assert_eq!(outcome.lost, 1);
}

#[test]
fn each_hand_draws_its_rest_offset_from_its_own_grip() {
    let first = Grip::of(palm().pose, body().pose, Vec3::ZERO);
    let second_point = Vec3::new(0.05, 0.0, 0.0);
    let second = Grip::of(
        Pose {
            position: second_point,
            ..palm().pose
        },
        body().pose,
        second_point,
    );
    let first_held = Held {
        grip: first,
        ..held(false, HeldKind::Prop)
    };
    let second_held = Held {
        grip: second,
        ..first_held
    };
    let mut state = PickupState::new();
    state.held = [Some(first_held), Some(second_held)];
    let mut fake = FakeBodies {
        body: body(),
        calls: Vec::new(),
        driven: None,
        released: ReleaseMotion::REST,
    };
    let outcome = run(&mut state, false, &mut fake);
    let half = PHYSICAL_HANDS.get().palms.palm_half_extents_m.abs();
    let rest = &PICKUP.get().rest;
    for (k, grip) in [first, second].into_iter().enumerate() {
        let report = outcome.reports[k].unwrap();
        let expected = grip.rest_shift(body().pose, palm().pose, half, report.lag_m, rest);
        assert_eq!(outcome.rests[k], Some(expected));
    }
    assert_ne!(outcome.rests[0], outcome.rests[1]);
}

#[test]
fn a_fixture_activation_refusal_stops_before_reading_or_taking_the_body() {
    struct Fixture;
    impl BodyEngine for Fixture {
        fn loosen(&mut self, _: u32, _: GamePtr<PhysicsGameObject>) -> Result<(), PhysicsError> {
            Err(PhysicsError::Fixture)
        }
        fn read(
            &mut self,
            _: u32,
            _: GamePtr<PhysicsGameObject>,
        ) -> Result<bodies::BodyState, PhysicsError> {
            panic!("a refused fixture must not be read for acquisition");
        }
        fn release_joints(&mut self, _: &Held) {
            panic!("a refused fixture has no joint");
        }
        fn drive(&mut self, _: &Held, _: Velocities) -> Result<(), PhysicsError> {
            panic!("a refused fixture must not be driven");
        }
        fn release(&mut self, _: Hand, _: Load, _: Vec3, _: f64) -> ReleaseMotion {
            panic!("a refused fixture is never let go");
        }
    }
    let mut state = PickupState::new();
    state.input_at = Some(Stamp::now());
    state.requests[0] = Some(Request::Grab(Reach {
        object: held(false, HeldKind::Prop).object,
        body: 7,
        point: Vec3::ZERO,
        distance: 0.0,
        normal: Vec3::Y,
        kind: TargetKind::Prop { mass_kg: 5.0 },
    }));
    let outcome = unsafe { tick_with(&mut state, inputs(false), PICKUP.get(), &mut Fixture) };
    assert!(state.held.iter().all(Option::is_none));
    assert!(!outcome.taken[0]);
    assert!(outcome.refused[0].is_some());
    assert_eq!(outcome.error, Some(PhysicsError::Fixture.to_string()));
}

#[test]
fn a_second_holder_inherits_carry_or_a_preserved_joint_in_the_production_tick() {
    for joined in [false, true] {
        let mut state = PickupState::new();
        state.held[0] = Some(held(joined, HeldKind::Prop));
        state.requests[1] = Some(Request::Grab(Reach {
            object: held(joined, HeldKind::Prop).object,
            body: 7,
            point: Vec3::ZERO,
            distance: 0.0,
            normal: Vec3::Y,
            kind: TargetKind::Prop { mass_kg: 5.0 },
        }));
        let mut fake = FakeBodies {
            body: body(),
            calls: Vec::new(),
            driven: None,
            released: ReleaseMotion::REST,
        };
        let outcome = run(&mut state, true, &mut fake);
        assert_eq!(state.held.map(|h| h.unwrap().joined), [joined; 2]);
        assert_eq!(outcome.joints.map(|j| j.is_some()), [joined; 2]);
        assert!(
            outcome
                .reports
                .iter()
                .flatten()
                .all(|r| r.shared && r.joined == joined)
        );
        assert_eq!(
            fake.calls.iter().filter(|&&c| c == "drive").count(),
            usize::from(!joined)
        );
    }
}

#[test]
fn a_door_hangs_on_its_hinge_as_a_ragdoll_on_its_constraints() {
    // A joined hold of what hangs on constraints of its own is pulled softly, within a slack per
    // step; a door's hinge is one, so a re-grabbed open door does not snap between two places.
    for kind in [HeldKind::Door, HeldKind::Articulated, HeldKind::Ragdoll] {
        assert!(kind.hangs_on_constraints(), "{kind:?}");
    }
    assert!(!HeldKind::Prop.hangs_on_constraints());
}

#[test]
fn latch_handoff_tear_and_regrab_keep_one_body_mode_in_the_production_tick() {
    for initially_joined in [false, true] {
        let mut state = PickupState::new();
        let original = held(initially_joined, HeldKind::Door);
        state.held = [Some(original); 2];
        if !initially_joined {
            state.carry_body(original.object, original.body);
        }
        tearing::apply(
            &mut state,
            &original,
            doors::tearing::TearResult::Detached,
            &mut TickOutcome::default(),
        );
        state.held[1] = None;
        state.requests[1] = Some(Request::Grab(Reach {
            object: original.object,
            body: original.body,
            point: Vec3::ZERO,
            distance: 0.0,
            normal: Vec3::Y,
            kind: TargetKind::Prop { mass_kg: 5.0 },
        }));
        let mut fake = FakeBodies {
            body: body(),
            calls: Vec::new(),
            driven: None,
            released: ReleaseMotion::REST,
        };
        let outcome = run(&mut state, true, &mut fake);
        assert_eq!(state.held.map(|h| h.unwrap().joined), [initially_joined; 2]);
        assert_eq!(outcome.joints.map(|j| j.is_some()), [initially_joined; 2]);
        assert_eq!(
            fake.calls.iter().filter(|&&c| c == "drive").count(),
            usize::from(!initially_joined)
        );
    }
    let mut state = PickupState::new();
    state.held = [
        Some(held(true, HeldKind::Prop)),
        Some(held(false, HeldKind::Prop)),
    ];
    let mut fake = FakeBodies {
        body: body(),
        calls: Vec::new(),
        driven: None,
        released: ReleaseMotion::REST,
    };
    let outcome = run(&mut state, true, &mut fake);
    assert_eq!(state.held.map(|h| h.unwrap().joined), [false; 2]);
    assert_eq!(outcome.joints, [None; 2]);
    assert_eq!(fake.calls.iter().filter(|&&c| c == "drive").count(), 1);
    assert!(outcome.reports.iter().flatten().all(|r| r.shared));
}

#[test]
fn carrier_transport_never_moves_attached_or_latched_world_constraints() {
    for kind in [HeldKind::Door, HeldKind::Articulated] {
        assert!(!kind.carrier_transport(false, true));
        assert!(!kind.carrier_transport(true, true));
    }
    for kind in [HeldKind::Prop, HeldKind::Ragdoll] {
        assert!(kind.carrier_transport(false, true));
        assert!(!kind.carrier_transport(true, true));
        assert!(!kind.carrier_transport(false, false));
    }
}

#[test]
fn collision_publication_keeps_character_assembly_after_a_seize() {
    let mut state = PickupState::new();
    let held = held(false, HeldKind::Ragdoll);
    state.held[0] = Some(held);
    let subject = state.collision_subjects()[0].unwrap();
    assert_eq!(subject.assembly, Assembly::Character);
    assert_eq!(subject.owner, held.object);
    state.held[0] = None;
    state.seizes[0] = Some(Seize {
        target: CharacterTarget {
            character: GamePtr::new(held.object.as_ptr().cast()).unwrap(),
            body: held.body,
            seated: None,
            ragdoll: false,
            hostile: false,
            mass_kg: held.mass_kg,
        },
        grab: Vec3::ZERO,
        bone: None,
        in_palm: Vec3::ZERO,
    });
    assert_eq!(state.collision_subjects()[0], Some(subject));
    state.regrips[0] = Some(Regrip::new(state.seizes[0].take().unwrap()));
    assert_eq!(state.collision_subjects()[0], Some(subject));
    state.regrips[0] = None;
    assert_eq!(state.collision_subjects(), [None; 2]);
}

#[test]
fn collision_publication_covers_a_latched_door_without_carrying_the_vehicle() {
    let mut state = PickupState::new();
    let vehicle = GamePtr::<Vehicle>::new(100 as *const _).unwrap();
    state.latches[0] = Some(Latch {
        door: DoorTarget {
            vehicle,
            vehicle_body: Some(7),
            part_index: 2,
            slot: DoorSlot::FRONT_LEFT,
            latched: true,
            outward: Vec3::X,
        },
        vehicle_body: 7,
        grab: Vec3::ZERO,
        outward: Vec3::X,
        palm: palm().pose,
        opening_at: None,
    });
    let subject = state.collision_subjects()[0].unwrap();
    assert_eq!(subject.body, 7);
    assert_eq!(subject.owner, vehicle.physics_object());
    assert_eq!(subject.assembly, Assembly::Body);
    assert_eq!(state.props(), [None; 2]);
}

#[test]
fn a_carried_object_the_hands_can_lift_takes_on_the_characters_jump() {
    // The character leaves the ground at 7 m/s, and the palms rise with it.
    let jump = Vec3::new(0.0, 7.0, 0.0);
    let rising_palm = PalmMotion {
        velocity: jump,
        ..palm()
    };
    let driven_rise = |mass_kg: f32, share: f32| {
        let mut state = PickupState::new();
        state.held = [Some(Held {
            mass_kg,
            ..held(false, HeldKind::Prop)
        }); 2];
        let mut fake = FakeBodies {
            body: bodies::BodyState {
                mass_kg: Some(mass_kg),
                ..body()
            },
            calls: Vec::new(),
            driven: None,
            released: ReleaseMotion::REST,
        };
        let config = PickupTuning {
            carrier_motion_share: share,
            ..*PICKUP.get()
        };
        for carrier in [Vec3::ZERO, jump] {
            state.input_at = Some(Stamp::now());
            let inputs = TickInputs {
                palms: [Some(rising_palm); 2],
                carrier_velocity: Some(carrier),
                strength: HandStrength {
                    force_n: 350.0,
                    torque_nm: 30.0,
                    lever_force_n: 100.0,
                },
                ..inputs(false)
            };
            let outcome = unsafe { tick_with(&mut state, inputs, &config, &mut fake) };
            assert_eq!(state.held.map(|h| h.is_some()), [true; 2], "{outcome:?}");
        }
        fake.driven.unwrap().linear.y
    };
    // A tyre's weight is within the two hands' lift, so it rises with the character.
    assert!((driven_rise(30.0, 1.0) - jump.y).abs() < 0.5);
    // Without the carrier's motion the hands' strength alone gets it well short of the jump.
    assert!(driven_rise(30.0, 0.0) < jump.y * 0.5);
    // What the hands cannot lift is not carried along: it stays a snag.
    assert!(driven_rise(100.0, 1.0) < jump.y * 0.5);
}

#[test]
fn a_ragdolls_body_is_held_as_the_whole_ragdolls_weight() {
    let target = |ragdoll: bool, mass_kg: f32| {
        TargetKind::Character(CharacterTarget {
            character: GamePtr::new(32 as *const _).unwrap(),
            body: 7,
            seated: None,
            ragdoll,
            hostile: false,
            mass_kg,
        })
    };
    assert_eq!(held_mass(&target(true, 72.0), 6.0), 72.0);
    // A ragdoll whose total could not be read is never lighter than the body held.
    assert_eq!(held_mass(&target(true, 0.0), 6.0), 6.0);
    assert_eq!(held_mass(&target(true, f32::NAN), 6.0), 6.0);
    assert_eq!(held_mass(&target(false, 72.0), 6.0), 6.0);
    assert_eq!(held_mass(&TargetKind::Prop { mass_kg: 6.0 }, 6.0), 6.0);
}

#[test]
fn a_ragdolls_joint_carries_the_bone_it_holds_and_the_body_hangs_from_it() {
    let ragdoll = Held {
        mass_kg: 100.0,
        ..held(true, HeldKind::Ragdoll)
    };
    assert_eq!(joined_mass_kg(&ragdoll, Some(6.0), 1, 1), 6.0);
    // Two hands on the same bone share it; a hand on another bone of the body does not.
    assert_eq!(joined_mass_kg(&ragdoll, Some(6.0), 2, 2), 3.0);
    assert_eq!(joined_mass_kg(&ragdoll, Some(6.0), 1, 2), 6.0);
    // A bone whose mass cannot be read leaves the hand driving its own mass, never the body's.
    assert_eq!(joined_mass_kg(&ragdoll, None, 1, 1), 0.0);
    assert_eq!(joined_mass_kg(&ragdoll, Some(f32::NAN), 1, 1), 0.0);
    // Any other object's mass is shared across its whole assembly.
    let prop = Held {
        mass_kg: 30.0,
        ..held(true, HeldKind::Prop)
    };
    assert_eq!(joined_mass_kg(&prop, Some(30.0), 1, 2), 15.0);
}

/// The ticks a one-handed hold of `held` lasts, up to `limit`, with the hand `lag` from the grab
/// point and the body moving at `velocity`.
fn ticks_held(held: Held, lag: Vec3, velocity: Vec3, limit: usize) -> (usize, TickOutcome) {
    let mut state = PickupState::new();
    state.held[0] = Some(held);
    let mut fake = FakeBodies {
        body: bodies::BodyState {
            velocities: Velocities {
                linear: velocity,
                angular: Vec3::ZERO,
            },
            mass_kg: Some(held.mass_kg),
            ..body()
        },
        calls: Vec::new(),
        driven: None,
        released: ReleaseMotion::REST,
    };
    let moved = PalmMotion {
        pose: Pose {
            position: lag,
            ..palm().pose
        },
        ..palm()
    };
    let mut last = TickOutcome::default();
    for tick in 0..limit {
        state.input_at = Some(Stamp::now());
        let inputs = TickInputs {
            palms: [Some(moved), None],
            ..inputs(held.joined)
        };
        last = unsafe { tick_with(&mut state, inputs, PICKUP.get(), &mut fake) };
        if state.held[0].is_none() {
            return (tick, last);
        }
    }
    (limit, last)
}

#[test]
fn ragdoll_contacts_share_the_retained_assembly_and_join_when_the_hand_has_a_body() {
    for same_body in [false, true] {
        let mut state = PickupState::new();
        let first = Held {
            mass_kg: 75.0,
            ..held(true, HeldKind::Ragdoll)
        };
        state.held = [
            Some(first),
            Some(Held {
                body: if same_body { first.body } else { 8 },
                ..first
            }),
        ];
        let mut fake = FakeBodies {
            body: body(),
            calls: Vec::new(),
            driven: None,
            released: ReleaseMotion::REST,
        };
        assert_eq!(
            assembly_mass_share(&state.held, &first, if same_body { 2 } else { 1 }),
            if same_body { 75.0 } else { 37.5 }
        );
        let outcome = run(&mut state, true, &mut fake);
        assert!(outcome.joints.iter().all(Option::is_some));
        assert!(
            outcome
                .reports
                .iter()
                .flatten()
                .all(|report| report.joined && report.shared)
        );
        assert!(state.held.iter().flatten().all(|held| held.joined));
        assert!(outcome.losses.iter().all(Option::is_none));
        assert!(fake.driven.is_none());
        // Each joint carries the bone it holds (the fixture's 5 kg), shared by the hands on it.
        for joint in outcome.joints {
            let joint = joint.unwrap();
            assert_eq!(joint.mass_kg, if same_body { 2.5 } else { 5.0 });
        }
        state.set_held(1, None);
        assert_eq!(assembly_mass_share(&state.held, &first, 1), 75.0);
    }
}

#[test]
fn a_joined_ragdoll_hold_persists_and_keeps_its_scoped_joint() {
    let mut state = PickupState::new();
    let corpse = Held {
        mass_kg: 100.0,
        ..held(true, HeldKind::Ragdoll)
    };
    state.held = [Some(corpse); 2];
    let mut fake = FakeBodies {
        body: body(),
        calls: Vec::new(),
        driven: None,
        released: ReleaseMotion::REST,
    };
    for tick in 0..90 {
        let rise = Vec3::Y * 0.5 * tick as f32 / 90.0;
        let moving = PalmMotion {
            pose: Pose {
                position: rise,
                ..palm().pose
            },
            velocity: Vec3::Y * 0.5,
            ..palm()
        };
        state.input_at = Some(Stamp::now());
        let inputs = TickInputs {
            palms: [Some(moving); 2],
            ..inputs(true)
        };
        let outcome = unsafe { tick_with(&mut state, inputs, PICKUP.get(), &mut fake) };
        assert!(
            state.held.iter().all(Option::is_some),
            "tick {tick}: {outcome:?}"
        );
        assert!(
            outcome.losses.iter().all(Option::is_none),
            "tick {tick}: {outcome:?}"
        );
        for joint in outcome.joints {
            let joint = joint.expect("a joined ragdoll hold");
            assert_eq!(joint.mass_kg, 2.5);
            assert_eq!(
                joint.hand_force_n,
                HandStrength::current().force_n
                    * CHARACTERS.get().characters.ragdoll_carry_strength
            );
        }
    }
    assert!(fake.driven.is_none());
}

#[test]
fn a_ragdoll_carry_is_scoped_stronger_and_shares_one_assembly_between_hands() {
    let ragdoll = Held {
        mass_kg: 100.0,
        ..held(false, HeldKind::Ragdoll)
    };
    let scoped = carry_tuning(&ragdoll, &[None; 2], PICKUP.get(), HandStrength::current());
    assert_eq!(
        scoped.hand_force_n,
        HandStrength::current().force_n * CHARACTERS.get().characters.ragdoll_carry_strength
    );
    assert_eq!(
        scoped.hand_torque_nm,
        HandStrength::current().torque_nm * CHARACTERS.get().characters.ragdoll_carry_strength
    );
    for kind in [HeldKind::Prop, HeldKind::Articulated, HeldKind::Door] {
        let tuning = carry_tuning(
            &Held { kind, ..ragdoll },
            &[None; 2],
            PICKUP.get(),
            HandStrength::current(),
        );
        assert_eq!(tuning.hand_force_n, HandStrength::current().force_n);
        assert_eq!(tuning.hand_torque_nm, HandStrength::current().torque_nm);
    }
    // Two hands on different bones of one ragdoll carry half the whole body each.
    let other_bone = Held { body: 8, ..ragdoll };
    let both = [Some(ragdoll), Some(other_bone)];
    assert_eq!(assembly_hands(&both, &ragdoll, 1), 2);
    assert_eq!(assembly_mass_share(&both, &ragdoll, 1), 50.0);
    // Whether the hands lift a ragdoll is its mass against their lift, whatever the carry's
    // strength: one hand drags a soldier, two lift him, and neither lifts a heavier body.
    assert!(!lifts_count(&ragdoll, 1, &scoped));
    assert!(lifts_count(&ragdoll, 2, &scoped));
    let heavy = Held {
        mass_kg: 600.0,
        ..ragdoll
    };
    assert!(!lifts_count(&heavy, 2, &scoped));
    assert!(can_throw(&heavy, HandStrength::current()));
    assert!(!can_throw(
        &Held {
            kind: HeldKind::Prop,
            ..heavy
        },
        HandStrength::current(),
    ));
    assert!(!can_throw(
        &Held {
            mass_kg: 3_000.0,
            ..heavy
        },
        HandStrength::current(),
    ));
}

/// A release of the hand's motion `linear` and `angular` with the player's `carried` movement.
fn released(linear: Vec3, angular: Vec3, carried: Vec3) -> ReleaseMotion {
    ReleaseMotion {
        world: WorldMotion {
            linear: linear + carried,
            angular,
        },
        inherited: WorldMotion {
            linear: carried,
            angular: Vec3::ZERO,
        },
        source: ReleaseSource::TimestampedHandHistory,
        history_age_s: Some(0.0),
        time_scale: TimeScale::REAL,
    }
}

#[test]
fn a_thrown_object_leaves_with_the_one_release_and_the_hands_spin() {
    let held = Held {
        mass_kg: 100.0,
        ..held(false, HeldKind::Ragdoll)
    };
    let release = released(Vec3::new(1.0, 2.0, -3.0), Vec3::Y * 2.0, Vec3::X * 30.0);
    let (speed, velocities) = release_velocities(&held, &release, HandStrength::current()).unwrap();
    assert_eq!(velocities.linear, release.thrown().linear);
    assert_eq!(velocities.angular, Vec3::Y * 2.0);
    assert_eq!(speed, release.thrown().linear.length());
    // The carried 30 m/s passes; only the hand's share is held to the one cap.
    let flung = released(Vec3::NEG_Z * 100.0, Vec3::ZERO, Vec3::X * 30.0);
    let (_, velocities) = release_velocities(&held, &flung, HandStrength::current()).unwrap();
    let hand = velocities.linear - Vec3::X * 30.0;
    assert!((hand.length() - PHYSICS.get().release.max_hand_mps).abs() < 1e-3);
    // What one hand cannot lift, and a release with no motion to give, keep their velocity.
    let heavy = Held {
        mass_kg: 600.0,
        kind: HeldKind::Prop,
        ..held
    };
    assert_eq!(
        release_velocities(&heavy, &release, HandStrength::current()),
        None
    );
    assert_eq!(
        release_velocities(&held, &ReleaseMotion::REST, HandStrength::current()),
        None
    );
}

#[test]
fn a_ragdoll_joins_and_throws_where_a_prop_carries_and_leaves_with_its_joint() {
    // A ragdoll joins the hand's body, and the last hand throws it rather than leaving it with
    // the joint's velocity.
    let ragdoll = held(true, HeldKind::Ragdoll);
    assert!(ragdoll.joined);
    assert!(ragdoll.throws_on_release(false));
    assert!(!ragdoll.throws_on_release(true));
    // A prop never joins, however the hand acts, and a joined prop keeps its joint's velocity.
    assert!(!HeldKind::Prop.joined(true));
    assert!(held(false, HeldKind::Prop).throws_on_release(false));
    assert!(!held(true, HeldKind::Prop).throws_on_release(false));
    assert!(!held(true, HeldKind::Door).throws_on_release(false));
}

#[test]
fn a_joined_ragdoll_release_unjoins_and_throws_with_the_hand() {
    let mut state = PickupState::new();
    state.held[0] = Some(Held {
        mass_kg: 100.0,
        ..held(true, HeldKind::Ragdoll)
    });
    state.requests[0] = Some(Request::Release);
    let mut fake = FakeBodies {
        body: body(),
        calls: Vec::new(),
        driven: None,
        released: released(Vec3::new(0.0, 0.0, -6.0), Vec3::ZERO, Vec3::ZERO),
    };
    state.input_at = Some(Stamp::now());
    let inputs = TickInputs {
        palms: [None, None],
        ..inputs(true)
    };
    let outcome = unsafe { tick_with(&mut state, inputs, PICKUP.get(), &mut fake) };
    assert_eq!(state.held[0], None);
    assert!(outcome.released[0]);
    assert_eq!(fake.calls, ["read", "release", "unjoin", "drive"]);
    // The hand's 6 m/s swing, helped along as any deliberate throw is.
    let expected = released(Vec3::new(0.0, 0.0, -6.0), Vec3::ZERO, Vec3::ZERO)
        .thrown()
        .linear;
    assert!(expected.length() > 6.0, "{expected}");
    assert_eq!(outcome.throw, Some(expected.length()));
    let thrown = outcome.thrown[0].unwrap();
    assert!((thrown.linear - expected).length() < 1e-4);
}

#[test]
fn a_falling_anatomical_contact_converges_only_within_the_soft_hold_force_budget() {
    for dt in [1.0 / 30.0, 1.0 / 90.0, 1.0 / 240.0] {
        let mut state = PickupState::new();
        let fallen = bodies::BodyState {
            mass_kg: Some(6.0),
            ..body()
        };
        let contact = Vec3::NEG_Y * 0.5;
        state.held[0] = Some(Held {
            grip: Grip::regrip(palm().pose, fallen.pose, contact, Vec3::ZERO),
            mass_kg: 75.0,
            ..held(false, HeldKind::Ragdoll)
        });
        let mut fake = FakeBodies {
            body: fallen,
            calls: Vec::new(),
            driven: None,
            released: ReleaseMotion::REST,
        };
        state.input_at = Some(Stamp::now());
        let outcome = unsafe {
            tick_with(
                &mut state,
                TickInputs {
                    dt,
                    palms: [Some(palm()), None],
                    ..inputs(true)
                },
                PICKUP.get(),
                &mut fake,
            )
        };
        assert!(outcome.joints.iter().all(Option::is_none));
        assert_eq!(fake.body.pose, fallen.pose);
        let driven = fake.driven.unwrap();
        let impulse = (driven.linear - fallen.velocities.linear).length() * 75.0;
        let scoped = HandStrength::current().force_n
            * CHARACTERS.get().characters.ragdoll_carry_strength
            * dt;
        assert!(impulse <= scoped + 1e-3, "{impulse} > {scoped}");
        assert!(
            impulse > HandStrength::current().force_n * dt + 1e-3,
            "{impulse} not scoped"
        );
        assert!(outcome.reports[0].unwrap().lag_m > 0.4);
    }
}

#[test]
fn different_characters_never_share_a_ragdoll_mass_budget() {
    let first = Held {
        mass_kg: 75.0,
        ..held(false, HeldKind::Ragdoll)
    };
    let other = Held {
        ragdoll: GamePtr::new(200 as *const _),
        object: GamePtr::new(201 as *const _).unwrap(),
        body: 8,
        ..first
    };
    assert_eq!(
        assembly_mass_share(&[Some(first), Some(other)], &first, 1),
        75.0
    );
}

#[test]
fn a_ragdoll_snag_still_tears_without_disabling_world_obstruction() {
    let corpse = Held {
        mass_kg: 75.0,
        ..held(true, HeldKind::Ragdoll)
    };
    let (ticks, outcome) = ticks_held(
        corpse,
        Vec3::X * (PICKUP.get().break_distance_m + 0.1),
        Vec3::ZERO,
        90,
    );
    assert!(ticks < 30);
    assert_eq!(outcome.losses[0], Some(HoldLoss::TornAway));
    // The tear says it was caught, with what the strain measured.
    let tear = outcome.torn[0].unwrap();
    assert_eq!(tear.rule, TearRule::Caught);
    assert!(tear.lag_m > PICKUP.get().break_distance_m, "{tear:?}");
    assert!(tear.stuck_s >= PICKUP.get().stuck_s, "{tear:?}");
}

#[test]
fn one_hand_raised_over_a_soldier_it_cannot_lift_keeps_him_and_pulls_him_whole() {
    let soldier = Held {
        mass_kg: 100.0,
        ..held(true, HeldKind::Ragdoll)
    };
    // The hand is raised well over a body that stays on the ground: his sag is his weight, which
    // one hand does not lift, not a snag.
    let raised = Vec3::Y * (PICKUP.get().tear_distance_m - 0.1);
    let (ticks, outcome) = ticks_held(soldier, raised, Vec3::ZERO, 90);
    assert_eq!(ticks, 90, "{outcome:?}");
    let report = outcome.reports[0].unwrap();
    assert!(!report.liftable && report.joined);
    // The hold is offered to the pull on the whole body, with where the hand would have it.
    let pulled = outcome.ragdoll_holds[0].unwrap();
    assert_eq!(Some(pulled.character), soldier.ragdoll);
    assert_eq!(pulled.grab.hand, Hand::Left);
    assert!(
        pulled
            .grab
            .target
            .abs_diff_eq(pulled.grab.anchor + raised, 1e-4)
    );
    assert_eq!(outcome.ragdoll_holds[1], None);
    // A prop is never pulled so.
    let (_, prop) = ticks_held(held(true, HeldKind::Door), Vec3::ZERO, Vec3::ZERO, 1);
    assert_eq!(prop.ragdoll_holds, [None; 2]);
}

#[test]
fn a_heavy_object_dragging_behind_the_hand_stays_held_carried_or_joined() {
    // Too heavy for one hand to lift, past the break distance, and coming after the hand.
    let lag = Vec3::new(0.0, 0.0, -(PICKUP.get().break_distance_m + 0.2));
    for (joined, kind) in [(false, HeldKind::Prop), (true, HeldKind::Articulated)] {
        let heavy = Held {
            mass_kg: HandStrength::current().force_n * 1.2 / GRAVITY_MPS2,
            ..held(joined, kind)
        };
        let (ticks, outcome) = ticks_held(heavy, lag, lag.normalize() * 0.6, 90);
        assert_eq!(ticks, 90, "joined {joined}: {outcome:?}");
        let report = outcome.reports[0].unwrap();
        assert!(!report.liftable && report.joined == joined);
    }
}

#[test]
fn a_caught_hold_is_torn_away_the_same_way_carried_or_joined() {
    let lag = Vec3::new(PICKUP.get().break_distance_m + 0.1, 0.0, 0.0);
    let expected = (PICKUP.get().stuck_s / inputs(false).dt).ceil() as usize;
    for (joined, kind) in [(false, HeldKind::Prop), (true, HeldKind::Articulated)] {
        let (ticks, outcome) = ticks_held(held(joined, kind), lag, Vec3::ZERO, 90);
        assert!(
            ticks.abs_diff(expected) <= 1,
            "joined {joined}: {ticks} vs {expected}"
        );
        assert_eq!(outcome.losses[0], Some(HoldLoss::TornAway));
        assert_eq!(outcome.joints, [None; 2]);
    }
    // Past the tear distance it goes at once.
    let far = Vec3::new(PICKUP.get().tear_distance_m + 0.1, 0.0, 0.0);
    for (joined, kind) in [(false, HeldKind::Prop), (true, HeldKind::Articulated)] {
        let (ticks, _) = ticks_held(held(joined, kind), far, far.normalize(), 10);
        assert_eq!(ticks, 0, "joined {joined}");
    }
}

#[test]
fn two_hands_on_a_joined_heavy_object_pull_as_a_carry_of_it_would() {
    // A torn-off door held at both ends, joined to both hands' bodies.
    let ends = [Vec3::new(-0.4, 0.0, 0.0), Vec3::new(0.4, 0.0, 0.0)];
    let mut state = PickupState::new();
    for (k, end) in ends.into_iter().enumerate() {
        let at = Pose {
            position: end,
            ..palm().pose
        };
        state.held[k] = Some(Held {
            grip: Grip::of(at, body().pose, end),
            mass_kg: 75.0,
            ..held(true, HeldKind::Prop)
        });
    }
    let mut fake = FakeBodies {
        body: bodies::BodyState {
            mass_kg: Some(75.0),
            ..body()
        },
        calls: Vec::new(),
        driven: None,
        released: ReleaseMotion::REST,
    };
    state.input_at = Some(Stamp::now());
    let palms = ends.map(|end| {
        Some(PalmMotion {
            pose: Pose {
                position: end,
                ..palm().pose
            },
            ..palm()
        })
    });
    let inputs = TickInputs {
        palms,
        ..inputs(true)
    };
    let outcome = unsafe { tick_with(&mut state, inputs, PICKUP.get(), &mut fake) };
    let carry = HoldTuning::carrying(
        PICKUP.get(),
        HandStrength::current(),
        75.0,
        &ends.map(|end| {
            Some(HandHold {
                anchor: end,
                target: GripTarget {
                    point: end,
                    orientation: Quat::IDENTITY,
                },
                velocity: Vec3::ZERO,
                angular_velocity: Vec3::ZERO,
            })
        }),
    );
    assert_eq!(carry.hand_force_n, HandStrength::current().force_n);
    for joint in outcome.joints {
        let joint = joint.unwrap();
        assert!(joint.shared);
        assert_eq!(joint.hand_force_n, carry.hand_force_n);
    }
    // The pull lifts it, and the report says so, as it would for the carry.
    assert!(outcome.reports.iter().flatten().all(|r| r.liftable));
    assert!(fake.calls.iter().all(|&c| c != "drive"));
}

#[test]
fn a_hold_that_ends_takes_its_strain_with_it() {
    // A caught hold builds up stuck time, then ends without a tear: a later hold of the same
    // body starts fresh rather than inheriting it.
    let lag = Vec3::new(PICKUP.get().break_distance_m + 0.1, 0.0, 0.0);
    let caught = PalmMotion {
        pose: Pose {
            position: lag,
            ..palm().pose
        },
        ..palm()
    };
    let mut fake = FakeBodies {
        body: body(),
        calls: Vec::new(),
        driven: None,
        released: ReleaseMotion::REST,
    };
    let endings: [fn(&mut PickupState) -> TickInputs; 2] = [
        // The hand stops being tracked.
        |_| TickInputs {
            palms: [None; 2],
            ..inputs(false)
        },
        // The grips stop being read.
        |state| {
            state.input_at = None;
            inputs(false)
        },
    ];
    for end in endings {
        let mut state = PickupState::new();
        state.held[0] = Some(held(false, HeldKind::Prop));
        for _ in 0..2 {
            state.input_at = Some(Stamp::now());
            let inputs = TickInputs {
                palms: [Some(caught), None],
                ..inputs(false)
            };
            unsafe { tick_with(&mut state, inputs, PICKUP.get(), &mut fake) };
        }
        assert!(state.held[0].is_some() && state.strains[0].is_some());
        state.input_at = Some(Stamp::now());
        let inputs = end(&mut state);
        unsafe { tick_with(&mut state, inputs, PICKUP.get(), &mut fake) };
        assert_eq!(state.held[0], None);
        assert_eq!(state.strains[0], None);
    }
}

#[test]
fn a_tear_judges_the_other_hand_with_the_strength_left() {
    // Two hands can lift this, one cannot. The left hand is torn away at once; the right holds it
    // up from straight above, which is a sag for one hand alone and no snag.
    let heavy = Held {
        mass_kg: HandStrength::current().force_n * 1.2 / GRAVITY_MPS2,
        ..held(false, HeldKind::Prop)
    };
    let liftable = |hands: usize| {
        heavy.mass_kg * GRAVITY_MPS2 <= HandStrength::current().force_n * hands as f32
    };
    assert!(liftable(2) && !liftable(1));
    let mut state = PickupState::new();
    state.held = [Some(heavy); 2];
    let mut fake = FakeBodies {
        body: bodies::BodyState {
            mass_kg: Some(heavy.mass_kg),
            ..body()
        },
        calls: Vec::new(),
        driven: None,
        released: ReleaseMotion::REST,
    };
    let at = |position| {
        Some(PalmMotion {
            pose: Pose {
                position,
                ..palm().pose
            },
            ..palm()
        })
    };
    state.input_at = Some(Stamp::now());
    let inputs = TickInputs {
        palms: [
            at(Vec3::new(PICKUP.get().tear_distance_m + 0.1, 0.0, 0.0)),
            at(Vec3::new(0.0, PICKUP.get().break_distance_m + 0.1, 0.0)),
        ],
        ..inputs(false)
    };
    let outcome = unsafe { tick_with(&mut state, inputs, PICKUP.get(), &mut fake) };
    assert_eq!(outcome.losses[0], Some(HoldLoss::TornAway));
    assert_eq!(state.held[1], Some(heavy));
    assert_eq!(state.strain(Hand::Right, &heavy), grasp::Strain::default());
    assert!(!outcome.reports[1].unwrap().liftable);
}
