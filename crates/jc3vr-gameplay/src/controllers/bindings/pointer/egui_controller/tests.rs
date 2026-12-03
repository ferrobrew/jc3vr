use std::sync::Arc;

use jc3vr_body::controllers::intent::config::BindingsConfig;
use jc3vr_input::{
    frame::ActionSetKind,
    semantic::{ActionKind, SemanticSet, vocabulary::GlobalAction},
};
use jc3vr_view::vr::input::semantic::{SCHEMA_VERSION, history::Publication};
use tracking_format::input::{
    ClockDomain, GroupOrder, InputGroup, InputRecord, InputRoute, InputStamp, RouteSample,
    SourceQuery, ValueBits,
};

use super::*;
use crate::controllers::bindings::policy_a::runtime::{Runtime, TickInput};

const INSIDE: Option<PanelHit> = Some(PanelHit {
    uv: (0.25, 0.75),
    inside: true,
    distance: 2.0,
});

const SLOP: ClickSlop = ClickSlop {
    radius: 0.03,
    aspect: 4.0 / 3.0,
};

const OTHER_INSIDE: Option<PanelHit> = Some(PanelHit {
    uv: (0.8, 0.1),
    inside: true,
    distance: 2.5,
});

fn level(down: bool) -> TriggerSample {
    TriggerSample {
        level: down,
        pressed: false,
        released: false,
    }
}

fn hand(hit: Option<PanelHit>, trigger: bool) -> HandSample {
    HandSample {
        hit,
        trigger: level(trigger),
        trigger_value: if trigger { 1.0 } else { 0.0 },
        ..Default::default()
    }
}

fn step(
    state: &mut EguiControllerState,
    left: HandSample,
    right: HandSample,
) -> (Hand, ControllerUpdate) {
    let (hand, update, _) = state.step(&[left, right], Hand::Right, SLOP, 0.0, Instant::now());
    (hand, update)
}

#[test]
fn the_dominant_hand_points_first_and_clicks_after_a_release() {
    let mut state = EguiControllerState::new();
    let (h, u) = step(&mut state, hand(None, false), hand(INSIDE, false));
    assert_eq!((h, u.uv, u.buttons), (Hand::Right, Some((0.25, 0.75)), 0));
    let (_, u) = step(&mut state, hand(None, false), hand(INSIDE, true));
    assert_eq!(u.buttons, 1);
    let (_, u) = step(&mut state, hand(None, false), hand(INSIDE, false));
    assert_eq!(u.buttons, 0);
}

#[test]
fn a_trigger_held_as_the_pointer_starts_does_not_click() {
    let mut state = EguiControllerState::new();
    let (_, u) = step(&mut state, hand(None, false), hand(INSIDE, true));
    assert_eq!(u.buttons, 0);
    let (_, u) = step(&mut state, hand(None, false), hand(INSIDE, true));
    assert_eq!(u.buttons, 0);
    step(&mut state, hand(None, false), hand(INSIDE, false));
    let (_, u) = step(&mut state, hand(None, false), hand(INSIDE, true));
    assert_eq!(u.buttons, 1);
}

#[test]
fn the_other_hands_pull_takes_the_pointer_without_clicking() {
    let mut state = EguiControllerState::new();
    step(&mut state, hand(OTHER_INSIDE, false), hand(INSIDE, false));
    let (h, u) = step(&mut state, hand(OTHER_INSIDE, true), hand(INSIDE, false));
    assert_eq!((h, u.uv, u.buttons), (Hand::Left, Some((0.8, 0.1)), 0));
    step(&mut state, hand(OTHER_INSIDE, false), hand(INSIDE, false));
    let (h, u) = step(&mut state, hand(OTHER_INSIDE, true), hand(INSIDE, false));
    assert_eq!((h, u.buttons), (Hand::Left, 1));
}

#[test]
fn the_pointer_follows_the_only_hand_on_the_panel() {
    let mut state = EguiControllerState::new();
    step(&mut state, hand(None, false), hand(INSIDE, false));
    let (h, _) = step(&mut state, hand(OTHER_INSIDE, false), hand(None, false));
    assert_eq!(h, Hand::Left);
    let (h, _) = step(&mut state, hand(OTHER_INSIDE, false), hand(INSIDE, false));
    assert_eq!(h, Hand::Left, "with both on the panel the pointer stays");
}

#[test]
fn a_held_press_keeps_the_pointer() {
    let mut state = EguiControllerState::new();
    step(&mut state, hand(None, false), hand(INSIDE, false));
    step(&mut state, hand(None, false), hand(INSIDE, true));
    let (h, u) = step(&mut state, hand(OTHER_INSIDE, true), hand(INSIDE, true));
    assert_eq!((h, u.buttons), (Hand::Right, 1));
}

fn at(u: f32, v: f32, trigger: bool) -> HandSample {
    hand(
        Some(PanelHit {
            uv: (u, v),
            inside: true,
            distance: 2.0,
        }),
        trigger,
    )
}

#[test]
fn a_held_press_stays_at_its_origin_within_the_slop() {
    let mut state = EguiControllerState::new();
    step(&mut state, hand(None, false), at(0.5, 0.5, false));
    let (_, u) = step(&mut state, hand(None, false), at(0.5, 0.5, true));
    assert_eq!((u.uv, u.buttons), (Some((0.5, 0.5)), 1));
    // A tremor within the slop: the pointer stays put, however long the press is held.
    for (du, dv) in [(0.01, 0.0), (-0.015, 0.02), (0.02, -0.01), (0.0, 0.025)] {
        let (_, u) = step(&mut state, hand(None, false), at(0.5 + du, 0.5 + dv, true));
        assert_eq!((u.uv, u.buttons), (Some((0.5, 0.5)), 1));
    }
    // The release lands where the press began, so egui sees a click, and the pointer follows
    // the hit again from the next tick.
    let (_, u) = step(&mut state, hand(None, false), at(0.51, 0.5, false));
    assert_eq!((u.uv, u.buttons), (Some((0.5, 0.5)), 0));
    let (_, u) = step(&mut state, hand(None, false), at(0.51, 0.5, false));
    assert_eq!(u.uv, Some((0.51, 0.5)));
}

#[test]
fn a_press_that_leaves_the_slop_drags_from_the_live_hit() {
    let mut state = EguiControllerState::new();
    step(&mut state, hand(None, false), at(0.5, 0.5, false));
    step(&mut state, hand(None, false), at(0.5, 0.5, true));
    let (_, u) = step(&mut state, hand(None, false), at(0.5, 0.52, true));
    assert_eq!(u.uv, Some((0.5, 0.5)));
    // Horizontal UV counts by the panel's aspect: 0.025 of the width is 0.033 heights.
    let (_, u) = step(&mut state, hand(None, false), at(0.525, 0.5, true));
    assert_eq!(u.uv, Some((0.525, 0.5)));
    // Having left the slop, the pointer follows every small move, back toward the origin too.
    let (_, u) = step(&mut state, hand(None, false), at(0.51, 0.5, true));
    assert_eq!((u.uv, u.buttons), (Some((0.51, 0.5)), 1));
    step(&mut state, hand(None, false), at(0.51, 0.5, false));
    // The next press starts a fresh slop.
    step(&mut state, hand(None, false), at(0.2, 0.2, true));
    let (_, u) = step(&mut state, hand(None, false), at(0.21, 0.2, true));
    assert_eq!(u.uv, Some((0.2, 0.2)));
}

#[test]
fn a_bad_slop_never_holds_the_pointer() {
    for radius in [0.0, -1.0, f32::NAN] {
        let slop = ClickSlop {
            radius,
            aspect: f32::NAN,
        };
        assert!(slop.exceeded((0.5, 0.5), (0.501, 0.5)), "{radius}");
    }
}

#[test]
fn a_tap_between_ticks_clicks_once() {
    let mut state = EguiControllerState::new();
    step(&mut state, hand(None, false), hand(INSIDE, false));
    let tap = HandSample {
        hit: INSIDE,
        trigger: TriggerSample {
            level: false,
            pressed: true,
            released: true,
        },
        ..Default::default()
    };
    let (_, u) = step(&mut state, hand(None, false), tap);
    assert_eq!(u.buttons, 1);
    let (_, u) = step(&mut state, hand(None, false), hand(INSIDE, false));
    assert_eq!(u.buttons, 0);
}

#[test]
fn the_secondary_button_presses_only_on_the_panel() {
    let mut state = EguiControllerState::new();
    let with_b = |hit, b| HandSample {
        hit,
        secondary: level(b),
        ..Default::default()
    };
    step(&mut state, hand(None, false), with_b(INSIDE, false));
    let (_, u) = step(&mut state, hand(None, false), with_b(INSIDE, true));
    assert_eq!(u.buttons, 2);
    step(&mut state, hand(None, false), with_b(INSIDE, false));
    let outside = Some(PanelHit {
        uv: (1.0, 0.5),
        inside: false,
        distance: 2.0,
    });
    step(&mut state, hand(None, false), with_b(outside, true));
    let (_, u) = step(&mut state, hand(None, false), with_b(INSIDE, true));
    assert_eq!(u.buttons, 0, "a press begun off the panel is not a click");
}

#[test]
fn the_stick_scrolls_only_while_pointing() {
    let mut state = EguiControllerState::new();
    let stick = |hit| HandSample {
        hit,
        stick: Vec2::new(0.0, 1.0),
        ..Default::default()
    };
    let (_, _, _) = state.step(
        &[hand(None, false), stick(INSIDE)],
        Hand::Right,
        SLOP,
        0.05,
        Instant::now(),
    );
    let (_, u, _) = state.step(
        &[hand(None, false), stick(INSIDE)],
        Hand::Right,
        SLOP,
        0.05,
        Instant::now(),
    );
    assert!(u.scroll.y > 0.0);
    let (_, u, _) = state.step(
        &[hand(None, false), stick(None)],
        Hand::Right,
        SLOP,
        0.05,
        Instant::now(),
    );
    assert_eq!(u.scroll, Vec2::ZERO);
}

#[test]
fn the_laser_reaches_the_panel_only_while_pointing() {
    let mut state = EguiControllerState::new();
    let (_, _, laser) = state.step(
        &[hand(None, false), hand(INSIDE, false)],
        Hand::Right,
        SLOP,
        0.0,
        Instant::now(),
    );
    assert_eq!(laser, Some(2.0));
    let (_, _, laser) = state.step(
        &[hand(None, false), hand(None, false)],
        Hand::Right,
        SLOP,
        0.0,
        Instant::now(),
    );
    assert_eq!(laser, None);
}

#[test]
fn scroll_has_a_deadzone_and_grows_with_deflection() {
    assert_eq!(scroll_delta(Vec2::new(0.15, -0.2), 0.1), Vec2::ZERO);
    let half = scroll_delta(Vec2::new(0.0, 0.6), 0.1);
    let full = scroll_delta(Vec2::new(0.0, 1.0), 0.1);
    assert!(half.y > 0.0 && full.y > half.y);
    assert!((full.y - POINTER.get().pointer.scroll.speed * 0.1).abs() < 1e-3);
    assert!((half.y - full.y * 0.5).abs() < 1e-3);
    assert!(scroll_delta(Vec2::new(1.0, 0.0), 0.1).x < 0.0);
}

#[test]
fn scroll_ignores_bad_input_and_caps_a_hitch() {
    assert_eq!(scroll_delta(Vec2::new(f32::NAN, 1.0), 0.0), Vec2::ZERO);
    assert_eq!(scroll_delta(Vec2::new(0.0, 1.0), f32::NAN), Vec2::ZERO);
    assert_eq!(scroll_delta(Vec2::new(f32::NAN, 0.0), 0.1), Vec2::ZERO);
    assert_eq!(
        scroll_delta(Vec2::new(0.0, 1.0), 5.0),
        scroll_delta(Vec2::new(0.0, 1.0), POINTER.get().pointer.scroll.max_dt_s)
    );
}

/// The left stick click held and the right B pressed, held, and let go, with both rays on the
/// panel throughout, and then a plain press of the right B.
fn chord_then_right_click(click_held: bool) -> Vec<u32> {
    let mut policy = Runtime::default();
    let mut state = EguiControllerState::new();
    let mut previous = (false, false);
    let ticks = [
        (click_held, false),
        (click_held, true),
        (click_held, true),
        (click_held, false),
        (false, false),
        (false, true),
        (false, false),
    ];
    let mut buttons = Vec::new();
    for (index, (click, b)) in [(false, false)].into_iter().chain(ticks).enumerate() {
        let mut frame = ControllerFrame {
            sequence: 0,
            display_time_ns: 0,
            published_at: Instant::now(),
            focused: true,
            action_set: ActionSetKind::Ui,
            hands: Default::default(),
        };
        let mut edges = Edges::default();
        let (left, right) = (Hand::Left.index(), Hand::Right.index());
        frame.hands[left]
            .buttons
            .set(Button::ThumbstickClick, click);
        frame.hands[right].buttons.set(Button::BClick, b);
        edges.pressed[left].set(Button::ThumbstickClick, click && !previous.0);
        edges.released[left].set(Button::ThumbstickClick, !click && previous.0);
        edges.pressed[right].set(Button::BClick, b && !previous.1);
        edges.released[right].set(Button::BClick, !b && previous.1);
        previous = (click, b);

        let sequence = index as u64 + 1;
        frame.sequence = sequence;
        let mut samples = [
            ("/user/hand/left/input/thumbstick/click", click),
            ("/user/hand/right/input/thumbstick/click", false),
            ("/user/hand/right/input/b/click", b),
            ("/user/hand/right/input/a/click", false),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (path, down))| RouteSample {
            route: InputRoute::Raw(index as u8),
            value: ValueBits::Bool(down),
            down,
            active: true,
            change: None,
            sources: SourceQuery::Paths(Arc::from([path.to_owned()])),
        })
        .collect::<Vec<_>>();
        for set in [SemanticSet::Global, SemanticSet::Menu] {
            for (action, definition) in set.actions().iter().enumerate() {
                for hand in Hand::BOTH {
                    let value = match definition.kind {
                        ActionKind::Bool => ValueBits::Bool(false),
                        ActionKind::Float => ValueBits::Float(0),
                        ActionKind::Vec2 => ValueBits::Vec2([0; 2]),
                    };
                    samples.push(RouteSample {
                        route: InputRoute::Semantic {
                            set: set.index() as u8,
                            action: action as u16,
                            hand: hand.index() as u8,
                        },
                        value,
                        active: false,
                        down: false,
                        change: None,
                        sources: SourceQuery::Paths(Arc::from([])),
                    });
                }
            }
        }
        let group = InputGroup {
            stamp: InputStamp {
                epoch: 1,
                clock: ClockDomain::Synthetic,
                time_ns: sequence * 50_000_000,
                sync: sequence,
                sequence,
            },
            order: GroupOrder::UnorderedSync,
            binding_generation: 1,
            source_generation: 1,
            action_schema: SCHEMA_VERSION,
            context: ActionSetKind::Ui as u64,
            focused: true,
            samples,
        };
        let tick = policy.step(TickInput {
            publications: vec![Publication {
                record: InputRecord::Group(group),
                observed_at: Instant::now(),
                frame_sequence: Some(sequence),
            }],
            frame: Some(&frame),
            context: (32 << 8) | ActionSetKind::Ui as u64,
            gameplay: true,
            usable: true,
            config: &BindingsConfig::new(),
            dominant: Hand::Right,
        });
        tick.filter_raw(&mut frame, &mut edges);
        let samples = Hand::BOTH.map(|hand| read_hand(&frame, &edges, hand, INSIDE));
        let (_, update, _) = state.step(&samples, Hand::Right, SLOP, 0.0, Instant::now());
        buttons.push(update.buttons);
    }
    buttons
}

#[test]
fn drained_direct_trigger_tap_never_reaches_either_pointer_reader() {
    let make_group = |sequence, down| {
        let mut samples = [
            "/user/hand/left/input/thumbstick/click",
            "/user/hand/right/input/thumbstick/click",
            "/user/hand/right/input/b/click",
            "/user/hand/right/input/a/click",
        ]
        .into_iter()
        .enumerate()
        .map(|(index, path)| RouteSample {
            route: InputRoute::Raw(index as u8),
            value: ValueBits::Bool(false),
            down: false,
            active: true,
            change: None,
            sources: SourceQuery::Paths(Arc::from([path.to_owned()])),
        })
        .collect::<Vec<_>>();
        for set in [SemanticSet::Global, SemanticSet::Menu] {
            for (action, definition) in set.actions().iter().enumerate() {
                for hand in Hand::BOTH {
                    let direct = set == SemanticSet::Global
                        && action == GlobalAction::RecenterView.id().index()
                        && hand == Hand::Right;
                    let value = match definition.kind {
                        ActionKind::Bool => ValueBits::Bool(direct && down),
                        ActionKind::Float => ValueBits::Float(0),
                        ActionKind::Vec2 => ValueBits::Vec2([0; 2]),
                    };
                    samples.push(RouteSample {
                        route: InputRoute::Semantic {
                            set: set.index() as u8,
                            action: action as u16,
                            hand: hand.index() as u8,
                        },
                        value,
                        active: direct,
                        down: direct && down,
                        change: None,
                        sources: SourceQuery::Paths(if direct {
                            Arc::from(["/user/hand/right/input/trigger/click".to_owned()])
                        } else {
                            Arc::from([])
                        }),
                    });
                }
            }
        }
        InputGroup {
            stamp: InputStamp {
                epoch: 1,
                clock: ClockDomain::Synthetic,
                time_ns: sequence * 1_000_000,
                sync: sequence,
                sequence,
            },
            order: GroupOrder::UnorderedSync,
            binding_generation: 1,
            source_generation: 1,
            action_schema: SCHEMA_VERSION,
            context: ActionSetKind::Ui as u64,
            focused: true,
            samples,
        }
    };
    let mut policy = Runtime::default();
    let mut frame = ControllerFrame {
        sequence: 1,
        display_time_ns: 0,
        published_at: Instant::now(),
        focused: true,
        action_set: ActionSetKind::Ui,
        hands: Default::default(),
    };
    let neutral = Publication {
        record: InputRecord::Group(make_group(1, false)),
        observed_at: Instant::now(),
        frame_sequence: Some(1),
    };
    policy.step(TickInput {
        publications: vec![neutral],
        frame: Some(&frame),
        context: 5,
        gameplay: true,
        usable: true,
        config: &BindingsConfig::new(),
        dominant: Hand::Right,
    });
    frame.sequence = 4;
    let publications = [(2, true), (3, false), (4, false)]
        .into_iter()
        .map(|(sequence, down)| Publication {
            record: InputRecord::Group(make_group(sequence, down)),
            observed_at: Instant::now(),
            frame_sequence: Some(sequence),
        })
        .collect();
    let tick = policy.step(TickInput {
        publications,
        frame: Some(&frame),
        context: 5,
        gameplay: true,
        usable: true,
        config: &BindingsConfig::new(),
        dominant: Hand::Right,
    });
    assert_eq!(tick.commands.len(), 1);
    let mut edges = Edges::default();
    edges.pressed[1].set(Button::TriggerPress, true);
    edges.released[1].set(Button::TriggerPress, true);
    assert!(
        read_hand(&frame, &edges, Hand::Right, INSIDE)
            .trigger
            .down(false)
    );
    tick.filter_raw(&mut frame, &mut edges);
    let native = TriggerSample {
        level: frame
            .hand(Hand::Right)
            .buttons
            .contains(Button::TriggerPress),
        pressed: edges.pressed(Hand::Right, Button::TriggerPress),
        released: edges.released(Hand::Right, Button::TriggerPress),
    };
    assert!(!native.down(false));
    let mut editor = EguiControllerState::new();
    let neutral = [hand(INSIDE, false), hand(INSIDE, false)];
    editor.step(&neutral, Hand::Right, SLOP, 0.0, Instant::now());
    let samples = Hand::BOTH.map(|hand| read_hand(&frame, &edges, hand, INSIDE));
    assert_eq!(
        editor
            .step(&samples, Hand::Right, SLOP, 0.0, Instant::now())
            .1
            .buttons,
        0
    );
}

#[test]
fn the_chord_b_never_right_clicks_on_the_panel() {
    assert_eq!(chord_then_right_click(true), [0, 0, 0, 0, 0, 0, 2, 0]);
    // Without the stick click the same press right-clicks immediately.
    assert_eq!(chord_then_right_click(false), [0, 0, 2, 2, 0, 0, 2, 0]);
}
