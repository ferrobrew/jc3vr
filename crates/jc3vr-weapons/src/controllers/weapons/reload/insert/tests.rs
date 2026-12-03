use super::*;

#[test]
fn launcher_release_assistance_covers_every_held_capture_angle() {
    let config = config().launcher_capture();
    for degrees in [0.0_f32, 50.0, 70.0, 80.0, 84.9] {
        for local in [Vec3::Y * -0.15, Vec3::X * 0.15, Vec3::ZERO] {
            let axis = Quat::from_rotation_z(degrees.to_radians()) * Vec3::Y;
            let float = Float::start(local, axis, &config).unwrap();
            assert!(float.top().is_finite());
            assert!(float.axis().is_finite());
        }
    }
}

#[test]
fn release_assistance_rejects_wrong_depth_and_a_side_entry_past_the_mouth() {
    for config in [config(), config().launcher_capture()] {
        for local in [
            Vec3::Y * (config.seat_depth_m + 0.001),
            Vec3::new(config.capture_radius_m * 1.1, 0.001, 0.0),
        ] {
            assert!(Float::start(local, Vec3::Y, &config).is_none());
        }
        let mut insertion = Insertion::new();
        insertion.stage = InsertStage::Captured {
            elapsed_s: 0.1,
            depth_m: 0.0,
        };
        let released = InsertInputs {
            grip_held: false,
            ..inputs(false, WELL.mouth + Vec3::Y, Vec3::ZERO)
        };
        assert_eq!(
            insertion.step(released, &config),
            Some(InsertEvent::Dropped)
        );
        assert_eq!(insertion.seated, 0);
    }
}

#[test]
fn a_float_cannot_seat_after_another_magazine_fills_the_well() {
    let mut insertion = Insertion::new();
    take(&mut insertion);
    let released = InsertInputs {
        grip_held: false,
        ..inputs(false, WELL.mouth - Vec3::Y * 0.1, Vec3::ZERO)
    };
    assert_eq!(
        insertion.step(released, &config()),
        Some(InsertEvent::Captured)
    );
    let occupied = InsertInputs {
        occupied: true,
        dt: 1.0,
        ..released
    };
    assert_eq!(
        insertion.step(occupied, &config()),
        Some(InsertEvent::Dropped)
    );
    assert_eq!(insertion.seated, 0);
}

#[test]
fn retained_magazines_keep_the_grip_beyond_pouch_and_world_lifetimes() {
    let config = config();
    for source in [InsertionSource::Pouch, InsertionSource::RetainedMagazine] {
        let mut insertion = Insertion::new();
        let mut sample = inputs(true, WELL.mouth - Vec3::Y, Vec3::ZERO);
        insertion.step_with_source(sample, source, &config);
        sample.taken = false;
        sample.dt = config.timeout_s + config.loose.keep_s + 1.0;
        let event = insertion.step_with_source(sample, source, &config);
        match source {
            InsertionSource::Pouch => assert_eq!(event, Some(InsertEvent::Dropped)),
            InsertionSource::RetainedMagazine => {
                assert_eq!(event, None);
                assert!(insertion.holding());
                sample.grip_held = false;
                assert_eq!(
                    insertion.step_with_source(sample, source, &config),
                    Some(InsertEvent::Dropped)
                );
                sample.taken = true;
                sample.grip_held = true;
                insertion.step_with_source(sample, source, &config);
                sample.taken = false;
                sample.held = None;
                assert_eq!(
                    insertion.step_with_source(sample, source, &config),
                    Some(InsertEvent::Dropped)
                );
            }
        }
    }
}

fn config() -> Reload {
    Reload::shipped()
}

const WELL: Well = Well {
    mouth: Vec3::new(0.2, -0.3, -0.4),
    axis: Vec3::Y,
};

fn inputs(taken: bool, top: Vec3, velocity: Vec3) -> InsertInputs {
    InsertInputs {
        taken,
        grip_held: true,
        held: Some(Held {
            top,
            axis: Vec3::Y,
            velocity,
        }),
        well: Some(WELL),
        occupied: false,
        dt: 0.02,
    }
}

fn take(i: &mut Insertion) {
    assert_eq!(
        i.step(
            InsertInputs {
                held: None,
                ..inputs(true, Vec3::ZERO, Vec3::ZERO)
            },
            &config()
        ),
        Some(InsertEvent::Taken)
    );
}

#[test]
fn a_push_at_a_well_still_holding_a_magazine_neither_catches_nor_seats() {
    let mut i = Insertion::new();
    take(&mut i);
    let up = Vec3::Y * 0.5;
    let occupied = |top: Vec3, grip_held: bool| InsertInputs {
        occupied: true,
        grip_held,
        ..inputs(false, top, up)
    };
    // The first push at the occupied well is refused, once.
    assert_eq!(
        i.step(occupied(WELL.mouth - Vec3::Y * 0.02, true), &config()),
        Some(InsertEvent::Refused)
    );
    for depth in [0.01, 0.03, 0.06] {
        assert_eq!(
            i.step(occupied(WELL.mouth + Vec3::Y * depth, true), &config()),
            None
        );
        assert!(
            matches!(i.stage, InsertStage::Holding { .. }),
            "{:?}",
            i.stage
        );
    }
    // Let go at the mouth: no float in, the round drops.
    assert_eq!(
        i.step(occupied(WELL.mouth, false), &config()),
        Some(InsertEvent::Dropped)
    );
    assert_eq!(i.seated, 0);
}

#[test]
fn a_fast_push_into_an_occupied_well_knocks_and_a_slow_one_is_refused() {
    let occupied = |top: Vec3| InsertInputs {
        occupied: true,
        ..inputs(false, top, Vec3::ZERO)
    };
    // Loading pushes sit below the threshold, and strikes above it.
    for (speed, knocks) in [(0.4, false), (0.6, false), (0.9, true), (2.5, true)] {
        let mut i = Insertion::new();
        take(&mut i);
        let start = WELL.mouth - Vec3::Y * (config().capture_radius_m + 0.001);
        assert_eq!(i.step(occupied(start), &config()), None);
        let top = start + Vec3::Y * speed * 0.02;
        let event = i.step(occupied(top), &config());
        match event {
            Some(InsertEvent::Pushed { speed_mps }) if knocks => {
                assert!((speed_mps - speed).abs() < 1e-3, "{speed_mps} {speed}");
            }
            Some(InsertEvent::Refused) if !knocks => {}
            other => panic!("{speed} m/s gave {other:?}"),
        }
        // Either is once per approach.
        assert_eq!(i.step(occupied(top + Vec3::Y * 0.01), &config()), None);
    }
}

#[test]
fn a_round_caught_as_the_well_fills_is_released_back_into_the_hand() {
    let mut i = Insertion::new();
    take(&mut i);
    let up = Vec3::Y * 0.5;
    assert_eq!(
        i.step(inputs(false, WELL.mouth - Vec3::Y * 0.02, up), &config()),
        Some(InsertEvent::Captured)
    );
    let occupied = InsertInputs {
        occupied: true,
        ..inputs(false, WELL.mouth + Vec3::Y * 0.01, up)
    };
    assert_eq!(i.step(occupied, &config()), Some(InsertEvent::Released));
    assert!(matches!(i.stage, InsertStage::Holding { .. }));
}

#[test]
fn an_upward_push_into_the_well_catches_then_seats() {
    let mut i = Insertion::new();
    take(&mut i);
    let up = Vec3::Y * 0.5;
    assert_eq!(
        i.step(inputs(false, WELL.mouth - Vec3::Y * 0.02, up), &config()),
        Some(InsertEvent::Captured)
    );
    assert_eq!(
        i.step(inputs(false, WELL.mouth + Vec3::Y * 0.01, up), &config()),
        None
    );
    assert_eq!(
        i.step(inputs(false, WELL.mouth + Vec3::Y * 0.03, up), &config()),
        Some(InsertEvent::Seated)
    );
    assert_eq!(i.stage, InsertStage::Idle);
    assert_eq!((i.taken, i.seated, i.dropped), (1, 1, 0));
}

#[test]
fn a_round_moving_away_or_crossways_does_not_catch() {
    let mut i = Insertion::new();
    take(&mut i);
    let near = WELL.mouth - Vec3::Y * 0.02;
    assert_eq!(i.step(inputs(false, near, -Vec3::Y), &config()), None);
    let crossways = InsertInputs {
        held: Some(Held {
            top: near,
            axis: Vec3::X,
            velocity: Vec3::Y,
        }),
        ..inputs(false, near, Vec3::Y)
    };
    assert_eq!(i.step(crossways, &config()), None);
    assert!(matches!(i.stage, InsertStage::Holding { .. }));
}

#[test]
fn pulling_a_caught_round_back_out_holds_it_again() {
    let mut i = Insertion::new();
    take(&mut i);
    i.step(inputs(false, WELL.mouth, Vec3::Y), &config());
    assert_eq!(
        i.step(
            inputs(false, WELL.mouth - Vec3::Y * 0.2, -Vec3::Y),
            &config()
        ),
        Some(InsertEvent::Released)
    );
    assert!(matches!(i.stage, InsertStage::Holding { .. }));
}

#[test]
fn letting_go_drops_unless_half_seated() {
    let mut i = Insertion::new();
    take(&mut i);
    let released = |top| InsertInputs {
        grip_held: false,
        ..inputs(false, top, Vec3::Y)
    };
    assert_eq!(
        i.step(released(Vec3::ZERO), &config()),
        Some(InsertEvent::Dropped)
    );

    take(&mut i);
    i.step(inputs(false, WELL.mouth, Vec3::Y), &config());
    i.step(
        inputs(false, WELL.mouth + Vec3::Y * 0.015, Vec3::Y),
        &config(),
    );
    assert_eq!(
        i.step(released(WELL.mouth + Vec3::Y * 0.015), &config()),
        Some(InsertEvent::Seated)
    );
}

#[test]
fn a_round_held_too_long_or_without_a_gun_is_dropped() {
    let mut i = Insertion::new();
    take(&mut i);
    let mut event = None;
    for _ in 0..1000 {
        event = i.step(inputs(false, Vec3::ZERO, Vec3::ZERO), &config());
        if event.is_some() {
            break;
        }
    }
    assert_eq!(event, Some(InsertEvent::Dropped));

    take(&mut i);
    let gone = InsertInputs {
        well: None,
        ..inputs(false, Vec3::ZERO, Vec3::ZERO)
    };
    assert_eq!(i.step(gone, &config()), Some(InsertEvent::Dropped));
}

#[test]
fn a_swept_push_catches_and_the_display_is_constrained_before_seating() {
    let mut insertion = Insertion::new();
    insertion.step(
        inputs(true, WELL.mouth - Vec3::Y * 0.12, Vec3::ZERO),
        &config(),
    );
    let pushed = inputs(false, WELL.mouth + Vec3::Y * 0.08, Vec3::ZERO);
    assert_eq!(
        insertion.step(pushed, &config()),
        Some(InsertEvent::Captured)
    );
    let shown = insertion.carried(
        Held {
            top: Vec3::splat(5.0),
            axis: Vec3::X,
            velocity: Vec3::ZERO,
        },
        Some(WELL),
    );
    assert!(shown.top.abs_diff_eq(WELL.mouth + Vec3::Y * 0.08, 1.0e-5));
    assert_eq!(shown.axis, WELL.axis);
    assert_eq!(insertion.step(pushed, &config()), Some(InsertEvent::Seated));
    assert_eq!(insertion.step(pushed, &config()), None);
    assert_eq!(insertion.seated, 1);
}

/// Let go of a round held with its top at `top` pointing along `axis`, then step until the
/// insertion settles: the events in order, and the displayed tops of a floating round.
fn let_go_at(top: Vec3, axis: Vec3) -> (Vec<InsertEvent>, Vec<Vec3>) {
    let mut i = Insertion::new();
    take(&mut i);
    let held = |grip_held| InsertInputs {
        grip_held,
        held: Some(Held {
            top,
            axis,
            velocity: Vec3::ZERO,
        }),
        ..inputs(false, top, Vec3::ZERO)
    };
    i.step(held(true), &config());
    let mut events = Vec::new();
    let mut shown = Vec::new();
    for _ in 0..50 {
        if let Some(event) = i.step(held(false), &config()) {
            events.push(event);
        }
        if i.float.is_some() {
            let round = i.carried(
                Held {
                    top: Vec3::splat(9.0),
                    axis: Vec3::X,
                    velocity: Vec3::ZERO,
                },
                Some(WELL),
            );
            shown.push(round.top);
        }
        if i.stage == InsertStage::Idle {
            break;
        }
    }
    (events, shown)
}

#[test]
fn a_round_let_go_of_near_the_well_floats_in_and_seats() {
    let top = WELL.mouth + Vec3::new(0.06, -0.08, 0.03);
    let (events, shown) = let_go_at(top, Vec3::new(0.3, 1.0, 0.0));
    assert_eq!(events, vec![InsertEvent::Captured, InsertEvent::Seated]);
    assert!(shown.len() >= 3, "the float takes a few ticks: {shown:?}");
    // It leaves from where the hand let go of it, never jumps, and never cuts through the
    // gun's side: past the mouth, it is on the axis.
    assert!(shown[0].distance(top) < 0.05);
    for pair in shown.windows(2) {
        assert!(pair[0].distance(pair[1]) < 0.05, "{pair:?}");
    }
    for p in &shown {
        let local = *p - WELL.mouth;
        if local.y > 1.0e-4 {
            assert!(
                Vec3::new(local.x, 0.0, local.z).length() < 1.0e-4,
                "{local:?}"
            );
        }
    }
}

#[test]
fn a_round_let_go_of_away_from_the_well_or_turned_from_it_drops() {
    let far = WELL.mouth + Vec3::new(0.15, -0.15, 0.0);
    assert_eq!(let_go_at(far, Vec3::Y).0, vec![InsertEvent::Dropped]);
    let near = WELL.mouth - Vec3::Y * 0.08;
    assert_eq!(let_go_at(near, Vec3::X).0, vec![InsertEvent::Dropped]);
    // Beside the gun, past the mouth.
    let beside = WELL.mouth + Vec3::new(0.04, config().capture_radius_m * 1.5 + 0.001, 0.0);
    assert_eq!(let_go_at(beside, Vec3::Y).0, vec![InsertEvent::Dropped]);
}

#[test]
fn a_floating_round_drops_when_its_gun_goes() {
    let mut i = Insertion::new();
    take(&mut i);
    let near = WELL.mouth - Vec3::Y * 0.08;
    i.step(inputs(false, near, Vec3::ZERO), &config());
    let released = InsertInputs {
        grip_held: false,
        ..inputs(false, near, Vec3::ZERO)
    };
    assert_eq!(i.step(released, &config()), Some(InsertEvent::Captured));
    assert!(i.float.is_some());
    let gone = InsertInputs {
        well: None,
        ..released
    };
    assert_eq!(i.step(gone, &config()), Some(InsertEvent::Dropped));
    assert_eq!((i.stage, i.float, i.seated), (InsertStage::Idle, None, 0));
}

#[test]
fn the_float_turns_the_round_onto_the_axis() {
    let float = Float::start(
        Vec3::new(0.0, -0.1, 0.0),
        Vec3::new(1.0, 1.0, 0.0),
        &config(),
    )
    .unwrap();
    assert!(
        float
            .axis()
            .abs_diff_eq(Vec3::new(1.0, 1.0, 0.0).normalize(), 1.0e-5)
    );
    let arrived = float.advanced(config().float.max_s);
    assert!(arrived.arrived());
    assert!(arrived.axis().abs_diff_eq(Vec3::Y, 1.0e-5));
    assert!(
        arrived
            .top()
            .abs_diff_eq(Vec3::Y * config().seat_depth_m, 1.0e-5)
    );
}

#[test]
fn lateral_escape_cannot_seat_even_after_full_depth_or_grip_release() {
    for released in [false, true] {
        let mut insertion = Insertion::new();
        take(&mut insertion);
        insertion.step(inputs(false, WELL.mouth, Vec3::Y), &config());
        let mut escaped = inputs(false, WELL.mouth + Vec3::new(0.2, 0.1, 0.0), Vec3::Y);
        escaped.grip_held = !released;
        assert_eq!(
            insertion.step(escaped, &config()),
            Some(if released {
                InsertEvent::Dropped
            } else {
                InsertEvent::Released
            }),
        );
        assert_eq!(insertion.seated, 0);
    }
}

#[test]
fn relative_motion_accepts_a_moving_well_but_not_shared_transport() {
    let top = WELL.mouth - Vec3::Y * 0.04;
    let mut insertion = Insertion::new();
    insertion.step(inputs(true, top, Vec3::ZERO), &config());
    let mut shared = inputs(false, top + Vec3::Y, Vec3::Y * 20.0);
    shared.well = Some(Well {
        mouth: WELL.mouth + Vec3::Y,
        ..WELL
    });
    assert_eq!(insertion.step(shared, &config()), None);
    let mut entering = shared;
    entering.well.as_mut().unwrap().mouth -= Vec3::Y * 0.03;
    assert_eq!(
        insertion.step(entering, &config()),
        Some(InsertEvent::Captured)
    );
}

#[test]
fn invalid_capture_geometry_drops_without_seating() {
    let mut insertion = Insertion::new();
    take(&mut insertion);
    insertion.step(inputs(false, WELL.mouth, Vec3::Y), &config());
    let mut invalid = inputs(false, WELL.mouth + Vec3::Y, Vec3::Y);
    invalid.well.as_mut().unwrap().axis = Vec3::ZERO;
    assert_eq!(
        insertion.step(invalid, &config()),
        Some(InsertEvent::Dropped)
    );
    assert_eq!(insertion.seated, 0);
}

#[test]
fn the_held_top_is_ahead_of_the_grip() {
    let held = held_round(Vec3::ZERO, Vec3::new(0.0, 0.0, -2.0), 0.07, Vec3::ZERO).unwrap();
    assert!((held.top - Vec3::new(0.0, 0.0, -0.07)).length() < 1e-6);
    assert_eq!(held.axis, Vec3::NEG_Z);
    assert!(held_round(Vec3::ZERO, Vec3::ZERO, 0.07, Vec3::ZERO).is_none());
}

#[test]
fn a_round_from_the_free_hand_is_for_the_gun_in_the_other() {
    assert_eq!(
        loading_hand([false, true], Some(Hand::Left), Hand::Left),
        Some(Hand::Right)
    );
    assert_eq!(
        loading_hand([true, false], Some(Hand::Right), Hand::Right),
        Some(Hand::Left)
    );
}

#[test]
fn with_both_hands_full_the_dominant_hands_gun_is_loaded_first() {
    assert_eq!(
        loading_hand([true, true], None, Hand::Right),
        Some(Hand::Right)
    );
    assert_eq!(
        loading_hand([true, false], None, Hand::Right),
        Some(Hand::Left)
    );
    assert_eq!(loading_hand([false, false], None, Hand::Right), None);
}

#[test]
fn the_ready_cue_plays_once_after_its_delay() {
    let mut cue = ReadyCue::new();
    assert_eq!(cue.step(1.0), None);
    cue.arm(Hand::Right, 0.15, (2, 0.1));
    assert_eq!(cue.step(0.1), None);
    assert_eq!(cue.step(f32::NAN), None);
    assert_eq!(cue.step(0.1), Some(Hand::Right));
    // The second pulse follows after the gap, and then nothing more.
    assert_eq!(cue.step(0.05), None);
    assert_eq!(cue.step(0.06), Some(Hand::Right));
    assert_eq!(cue.step(1.0), None);
    cue.arm(Hand::Left, 0.15, (2, 0.1));
    cue.cancel();
    assert_eq!(cue.step(1.0), None);
    cue.arm(Hand::Left, 0.0, (0, 0.1));
    assert_eq!(cue.step(1.0), None);
}

#[test]
fn a_launcher_round_catches_from_farther_and_more_turned_than_a_guns() {
    let gun = config();
    let launcher = config().launcher_capture();
    // The round's top 9 cm beside the mouth and turned 65 degrees from the axis, moving in.
    let turn = Quat::from_rotation_x(65f32.to_radians());
    let sample = |config: &Reload| {
        let mut insertion = Insertion::new();
        let mut inputs = InsertInputs {
            taken: true,
            grip_held: true,
            held: Some(Held {
                top: WELL.mouth + Vec3::new(0.09, -0.01, 0.0),
                axis: turn * WELL.axis,
                velocity: WELL.axis,
            }),
            well: Some(WELL),
            occupied: false,
            dt: 0.016,
        };
        insertion.step(inputs, config);
        inputs.taken = false;
        if let Some(held) = inputs.held.as_mut() {
            held.top += WELL.axis * 0.005;
        }
        insertion.step(inputs, config)
    };
    assert_eq!(sample(&gun), None);
    assert_eq!(sample(&launcher), Some(InsertEvent::Captured));
}
