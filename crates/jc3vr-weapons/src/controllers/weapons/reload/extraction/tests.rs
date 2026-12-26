use glam::Quat;
use jc3vr_body::controllers::grab::{Mark, MarkAt, resolve::resolve};
use test_case::test_case;

use super::*;
use crate::{
    controllers::weapons::reload::{extraction::pull::CancelReason, tuning::RELOAD},
    test_support::ptr_at,
};

fn config() -> &'static ExtractionTuning {
    &RELOAD.get().extraction
}

fn sample(holder: Hand, outward_m: f32) -> Sample {
    Sample {
        id: MagazineId {
            weapon: ptr_at(1),
            gun: 0,
            holder,
        },
        expected: serial::Identity::test(),
        frame: Pose::IDENTITY,
        outward: Vec3::NEG_Y,
        grip: Vec3::NEG_Y * outward_m,
        in_zone: false,
        world_scale: 1.0,
    }
}

fn step(pull: &mut Pull, sample: Option<Sample>, claimed: bool, held: bool) -> Step {
    pull.step(sample, claimed, held, 0.01, config())
}

fn freed(step: Step) -> bool {
    matches!(step, Step::Completed(_))
}

fn cancelled(step: Step) -> Option<CancelReason> {
    match step {
        Step::Cancelled(cancelled) => Some(cancelled.reason),
        _ => None,
    }
}

/// A sample whose hand has come `along_m` down the well's axis (the sample's -Y) and `across_m`
/// toward the muzzle (the sample's +Z), from the grab at the magazine.
fn moved(holder: Hand, along_m: f32, across_m: f32) -> Sample {
    let mut moved = sample(holder, along_m);
    moved.grip.z = across_m;
    moved
}

#[test_case(Hand::Left; "left gun")]
#[test_case(Hand::Right; "right gun")]
fn only_a_claim_then_a_full_pull_extracts(holder: Hand) {
    let mut pull = Pull::new();
    assert_eq!(
        step(&mut pull, Some(sample(holder, 0.0)), false, true),
        Step::Idle
    );
    assert_eq!(pull.hand(), None);
    assert_eq!(
        step(&mut pull, Some(sample(holder, 0.0)), true, true),
        Step::Idle
    );
    assert_eq!(pull.hand(), Some(holder.other()));
    assert!(matches!(
        step(
            &mut pull,
            Some(sample(holder, config().pull_m * 0.9)),
            false,
            true
        ),
        Step::Pulling(_)
    ));
    assert!(freed(step(
        &mut pull,
        Some(sample(holder, config().pull_m)),
        false,
        true
    )));
    assert_eq!(pull.hand(), None);
    assert_eq!(
        step(
            &mut pull,
            Some(sample(holder, config().pull_m)),
            false,
            true
        ),
        Step::Idle
    );
}

#[test]
fn returning_to_the_magazine_and_releasing_does_not_extract() {
    let mut pull = Pull::new();
    step(&mut pull, Some(sample(Hand::Right, 0.0)), true, true);
    step(
        &mut pull,
        Some(sample(Hand::Right, config().pull_m * 0.5)),
        false,
        true,
    );
    assert!(!freed(step(
        &mut pull,
        Some(sample(Hand::Right, 0.0)),
        false,
        true
    )));
    let released = step(&mut pull, Some(sample(Hand::Right, 0.0)), false, false);
    assert_eq!(cancelled(released), Some(CancelReason::Released));
    assert_eq!(pull.hand(), None);
    assert_eq!(
        step(
            &mut pull,
            Some(sample(Hand::Right, config().pull_m)),
            false,
            true
        ),
        Step::Idle
    );
}

#[test]
fn the_pull_follows_the_rotating_and_translating_gun_not_world_motion() {
    let mut pull = Pull::new();
    step(&mut pull, Some(sample(Hand::Right, 0.0)), true, true);
    let rotation = Quat::from_rotation_z(0.8);
    let position = Vec3::new(1.0, 2.0, -3.0);
    let mut moved = sample(Hand::Right, 0.0);
    moved.frame = Pose {
        position,
        orientation: rotation,
    };
    moved.outward = rotation * Vec3::NEG_Y;
    moved.grip = position;
    assert!(!freed(step(&mut pull, Some(moved), false, true)));
    moved.grip += moved.outward * (config().pull_m + 0.001);
    assert!(freed(step(&mut pull, Some(moved), false, true)));
}

#[test]
fn a_pull_that_rocks_toward_the_muzzle_inside_the_cone_frees_the_magazine() {
    // The failed attempts of the 15 December session drifted 6 to 9 cm toward the muzzle over
    // their travel; the cone takes them where a fixed band across the axis refused them.
    let cone = config().cone_deg.to_radians();
    let mut pull = Pull::new();
    step(&mut pull, Some(sample(Hand::Right, 0.0)), true, true);
    let reach = config().pull_m * 1.05;
    let inside = moved(
        Hand::Right,
        reach * (cone * 0.95).cos(),
        reach * (cone * 0.95).sin(),
    );
    assert!(freed(step(&mut pull, Some(inside), false, true)));
}

#[test]
fn a_pull_outside_the_cone_waits_until_it_comes_back_in_or_goes_too_far() {
    let cone = config().cone_deg.to_radians();
    let mut pull = Pull::new();
    step(&mut pull, Some(sample(Hand::Left, 0.0)), true, true);
    let reach = config().pull_m * 1.05;
    let outside = moved(
        Hand::Left,
        reach * (cone * 1.2).cos(),
        reach * (cone * 1.2).sin(),
    );
    let waiting = step(&mut pull, Some(outside), false, true);
    assert!(matches!(waiting, Step::Pulling(_)));
    assert_eq!(pull.hand(), Some(Hand::Right));
    // Coming back in line with the axis frees it.
    assert!(freed(step(
        &mut pull,
        Some(moved(Hand::Left, reach, 0.0)),
        false,
        true
    )));
    // Going out past the abandon distance outside the cone gives the pull up.
    let mut pull = Pull::new();
    step(&mut pull, Some(sample(Hand::Left, 0.0)), true, true);
    let far = config().abandon_m * 1.05;
    let given_up = step(
        &mut pull,
        Some(moved(
            Hand::Left,
            far * (cone * 1.2).cos(),
            far * (cone * 1.2).sin(),
        )),
        false,
        true,
    );
    assert_eq!(cancelled(given_up), Some(CancelReason::OffAxis));
    assert_eq!(pull.hand(), None);
}

#[test]
fn a_hand_pushed_back_into_the_well_gives_the_pull_up() {
    let mut pull = Pull::new();
    step(&mut pull, Some(sample(Hand::Left, 0.0)), true, true);
    let pushed = step(
        &mut pull,
        Some(sample(Hand::Left, -config().grab_radius_m * 1.5)),
        false,
        true,
    );
    assert_eq!(cancelled(pushed), Some(CancelReason::PushedBack));
    assert_eq!(pull.hand(), None);
}

#[test]
fn a_cancelled_pull_reports_the_hand_the_travel_and_the_time() {
    let mut pull = Pull::new();
    step(&mut pull, Some(sample(Hand::Left, 0.0)), true, true);
    for _ in 0..4 {
        step(&mut pull, Some(moved(Hand::Left, 0.02, 0.01)), false, true);
    }
    let Step::Cancelled(cancelled) =
        step(&mut pull, Some(moved(Hand::Left, 0.03, 0.02)), false, false)
    else {
        panic!("the open grip did not cancel the pull");
    };
    assert_eq!(cancelled.hand, Hand::Right);
    let progress = cancelled.progress.unwrap();
    assert!((progress.travel_m - 0.03).abs() < 1e-6);
    assert!((progress.sideways_m - 0.02).abs() < 1e-6);
    assert!((progress.elapsed_s - 0.05).abs() < 1e-6);
    assert!(!cancelled.reason.refused());
    assert!(CancelReason::OffAxis.refused() && CancelReason::PushedBack.refused());
}

#[test]
fn hand_loss_removal_identity_scale_and_mode_changes_require_a_new_claim() {
    let start = sample(Hand::Right, 0.0);
    let mut replacement = start;
    replacement.id.weapon = ptr_at(2);
    let mut gun_change = start;
    gun_change.id.gun += 1;
    let mut hand_change = start;
    hand_change.id.holder = Hand::Left;
    let mut scale_change = start;
    scale_change.world_scale = 2.0;
    let mut invalid = start;
    invalid.grip.x = f32::NAN;
    for changed in [
        None,
        Some(replacement),
        Some(gun_change),
        Some(hand_change),
        Some(scale_change),
        Some(invalid),
    ] {
        let mut pull = Pull::new();
        step(&mut pull, Some(start), true, true);
        let lost = step(&mut pull, changed, false, true);
        assert_eq!(cancelled(lost), Some(CancelReason::Lost));
        assert_eq!(pull.hand(), None);
        assert_eq!(
            step(
                &mut pull,
                Some(sample(Hand::Right, config().pull_m)),
                false,
                true
            ),
            Step::Idle
        );
    }
    let mut pull = Pull::new();
    step(&mut pull, Some(start), true, true);
    assert_eq!(pull.reset(), Some(Hand::Left));
    assert_eq!(
        step(
            &mut pull,
            Some(sample(Hand::Right, config().pull_m)),
            false,
            true
        ),
        Step::Idle
    );
}

#[test]
fn only_an_inserted_detachable_magazine_is_eligible() {
    let mut reload = Reload::shipped();
    assert!(eligible(LoadKind::Magazine, false, &reload));
    assert!(!eligible(LoadKind::Magazine, true, &reload));
    for load in [LoadKind::Shell, LoadKind::Rocket, LoadKind::Cylinder] {
        assert!(!eligible(load, false, &reload));
    }
    reload.enabled = false;
    assert!(!eligible(LoadKind::Magazine, false, &reload));
}

fn target(volume: GrabVolume, centre: Vec3) -> GripTarget {
    GripTarget::sphere(
        volume,
        Some(Hand::Left),
        centre,
        0.2,
        Mark::ring(MarkAt::Cockpit(centre), 0.02),
    )
}

#[test]
fn direct_magazine_claim_beats_overlapping_brace_transfer_and_action() {
    let mut targets = vec![
        target(GrabVolume::Handle, Vec3::ZERO),
        target(GrabVolume::Foregrip, Vec3::ZERO),
        target(GrabVolume::WeaponAction, Vec3::ZERO),
        target(GrabVolume::InsertedMagazine, Vec3::X * 0.01),
    ];
    prioritize_with(&mut targets, [Some(Vec3::ZERO), None], [None; 2]);
    assert_eq!(
        resolve(&targets, [Some(Vec3::ZERO), None])[0]
            .chosen
            .unwrap()
            .volume,
        GrabVolume::InsertedMagazine
    );
}

#[test]
fn direct_action_claim_beats_unheld_brace_and_transfer_but_preserves_existing_support() {
    for hand in Hand::BOTH {
        let targets_for = |held| {
            let mut support = target(GrabVolume::Foregrip, Vec3::ZERO);
            support.hand = Some(hand);
            if held {
                support = support.held(hand);
            }
            let mut action = target(GrabVolume::WeaponAction, Vec3::X * 0.01);
            action.hand = Some(hand);
            let mut transfer = target(GrabVolume::Handle, Vec3::ZERO);
            transfer.hand = Some(hand);
            vec![support, transfer, action]
        };
        let grips = Hand::BOTH.map(|h| (h == hand).then_some(Vec3::ZERO));
        let mut targets = targets_for(false);
        prioritize_with(&mut targets, grips, [None; 2]);
        assert_eq!(
            resolve(&targets, grips)[hand.index()]
                .chosen
                .unwrap()
                .volume,
            GrabVolume::WeaponAction
        );
        let mut targets = targets_for(true);
        prioritize_with(&mut targets, grips, [None; 2]);
        assert_eq!(
            resolve(&targets, grips)[hand.index()]
                .chosen
                .unwrap()
                .volume,
            GrabVolume::Foregrip
        );
    }
}

#[test]
fn held_support_wins_and_a_missed_magazine_does_not_steal_support() {
    let support = target(GrabVolume::Foregrip, Vec3::ZERO).held(Hand::Left);
    let mut targets = vec![support, target(GrabVolume::InsertedMagazine, Vec3::ZERO)];
    prioritize_with(&mut targets, [Some(Vec3::ZERO), None], [None; 2]);
    assert_eq!(targets.len(), 2);
    let mut targets = vec![
        target(GrabVolume::Foregrip, Vec3::ZERO),
        target(GrabVolume::InsertedMagazine, Vec3::X),
    ];
    prioritize_with(&mut targets, [Some(Vec3::ZERO), None], [None; 2]);
    assert_eq!(targets.len(), 2);
    assert_eq!(
        resolve(&targets, [Some(Vec3::ZERO), None])[0]
            .chosen
            .unwrap()
            .volume,
        GrabVolume::Foregrip
    );
}

/// A pistol held in the right hand, its well at the bottom of its grip: the magazine zone under it.
fn pistol_zone() -> MagazineZone {
    MagazineZone::under(Vec3::ZERO, Vec3::Y, 1.0).unwrap()
}

#[test]
fn a_hand_under_the_well_takes_the_magazine_not_the_gun() {
    // The handover's reach around the grip above takes in the magazine's base, and the magazine's
    // own sphere is out of reach of a hand a little lower on it.
    let grip = Vec3::new(0.0, -0.1, 0.0);
    let mut targets = vec![
        target(GrabVolume::Handle, Vec3::new(0.0, 0.05, 0.0)),
        GripTarget::sphere(
            GrabVolume::InsertedMagazine,
            Some(Hand::Left),
            Vec3::new(0.0, -0.03, 0.0),
            0.05,
            Mark::ring(MarkAt::Cockpit(Vec3::ZERO), 0.02),
        ),
    ];
    let views = prioritize_with(
        &mut targets,
        [Some(grip), None],
        [None, Some(pistol_zone())],
    );
    assert!(views[Hand::Right.index()].unwrap().at_magazine);
    assert!(targets.iter().all(|t| t.volume != GrabVolume::Handle));
    assert_eq!(
        resolve(&targets, [Some(grip), None])[0]
            .chosen
            .unwrap()
            .volume,
        GrabVolume::InsertedMagazine
    );
}

#[test]
fn a_hand_under_the_well_is_not_handed_the_gun_without_a_magazine_target() {
    let grip = Vec3::new(0.0, -0.05, 0.0);
    let mut targets = vec![target(GrabVolume::Handle, Vec3::new(0.0, 0.05, 0.0))];
    prioritize_with(
        &mut targets,
        [Some(grip), None],
        [None, Some(pistol_zone())],
    );
    assert!(resolve(&targets, [Some(grip), None])[0].chosen.is_none());
}

#[test]
fn a_hand_on_the_grip_above_the_well_is_handed_the_gun() {
    let grip = Vec3::new(0.0, 0.05, 0.0);
    let mut targets = vec![target(GrabVolume::Handle, Vec3::new(0.0, 0.05, 0.0))];
    let views = prioritize_with(
        &mut targets,
        [Some(grip), None],
        [None, Some(pistol_zone())],
    );
    let view = views[Hand::Right.index()].unwrap();
    assert!(!view.at_magazine);
    assert_eq!(view.handover.map(|(_, radius)| radius), Some(0.2));
    assert_eq!(
        resolve(&targets, [Some(grip), None])[0]
            .chosen
            .unwrap()
            .volume,
        GrabVolume::Handle
    );
}

#[test]
fn a_claim_anywhere_in_the_zone_acquires_the_pull() {
    let mut pull = Pull::new();
    // Well outside the magazine's grab radius, but in its zone.
    let far = Sample {
        in_zone: true,
        ..sample(Hand::Right, config().grab_radius_m * 2.0)
    };
    step(&mut pull, Some(far), true, true);
    assert_eq!(pull.hand(), Some(Hand::Left));
    let mut pull = Pull::new();
    let outside = sample(Hand::Right, config().grab_radius_m * 2.0);
    step(&mut pull, Some(outside), true, true);
    assert_eq!(pull.hand(), None);
}
