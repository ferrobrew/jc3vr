use body_rig::stick_gait::GaitTuning;
use glam::{Vec2, Vec3};

use crate::gait_eval::{
    measure::{Measures, quantile},
    samples::Sample,
    synthetic, windows,
};

/// A sample at `time_s`, on foot or not, with the stick at `stick` and the head still.
fn sample(time_s: f64, on_foot: bool, stick: f32) -> Sample {
    Sample {
        time_s,
        root: Vec3::new(time_s as f32 * stick, 0.0, 0.0),
        facing: 0.0,
        head: Some(0.0),
        ankles: [Vec3::new(-0.1, 0.08, 0.0), Vec3::new(0.1, 0.08, 0.0)],
        hips: None,
        stick: Vec2::new(stick, 0.0),
        on_foot,
        head_cockpit: Some(Vec3::new(0.0, 1.7, 0.0)),
    }
}

#[test]
fn a_stick_stretch_is_one_window_replayed_with_its_lead_in_and_tail() {
    // On foot throughout at 40 poses a second: standing for a second, the stick pushed for two,
    // standing for two.
    let samples: Vec<Sample> = (0..200)
        .map(|i| {
            let time = f64::from(i) / 40.0;
            let stick = if (1.0..3.0).contains(&time) { 2.0 } else { 0.0 };
            sample(time, true, stick)
        })
        .collect();
    let found = windows::find(&samples, 0.75, 1.0);
    assert_eq!(found.len(), 1);
    let window = found[0];
    let at = |i: usize| samples[i].time_s;
    assert!((at(window.start) - 1.0).abs() < 0.03);
    assert!((at(window.end) - 2.975).abs() < 0.03);
    assert!((at(window.start) - at(window.from) - 0.75).abs() < 0.03);
    assert!((at(window.to) - at(window.end) - 1.0).abs() < 0.03);
}

#[test]
fn a_short_push_or_one_off_foot_is_no_window() {
    let short: Vec<Sample> = (0..200)
        .map(|i| {
            let time = f64::from(i) / 40.0;
            sample(
                time,
                true,
                if (1.0..2.0).contains(&time) { 2.0 } else { 0.0 },
            )
        })
        .collect();
    assert!(windows::find(&short, 0.75, 1.0).is_empty());
    let airborne: Vec<Sample> = (0..200)
        .map(|i| sample(f64::from(i) / 40.0, false, 2.0))
        .collect();
    assert!(windows::find(&airborne, 0.75, 1.0).is_empty());
}

#[test]
fn the_synthetic_skate_follows_the_angle_and_the_proposal_plants_the_walk() {
    let tuning = GaitTuning::new();
    let cases = synthetic::cases(&tuning);
    for case in cases.iter().filter(|case| case.speed < tuning.walk_to_mps) {
        let all = case.measures.overall();
        let today = quantile(&all.lower_today, 0.5).unwrap();
        // The forward clip's planted foot slides at the body's speed times twice the sine of half
        // the angle between the travel and the legs.
        let skate = 2.0 * (case.travel_deg.to_radians() / 2.0).sin();
        assert!(
            (today - skate).abs() < 0.05,
            "{} degrees at {} m/s: today {today} against {skate}",
            case.travel_deg,
            case.speed
        );
        let proposed = quantile(&all.lower_proposed, 0.5).unwrap();
        assert!(
            proposed < 0.02,
            "{} degrees at {} m/s: proposed {proposed}",
            case.travel_deg,
            case.speed
        );
    }
}

#[test]
fn quantiles_skip_what_is_not_a_number() {
    assert_eq!(quantile(&[], 0.5), None);
    assert_eq!(quantile(&[3.0, f32::NAN, 1.0, 2.0], 0.5), Some(2.0));
    assert_eq!(quantile(&[3.0, 1.0, 2.0], 1.0), Some(3.0));
    let empty = Measures::default().overall();
    assert_eq!(empty.seconds, 0.0);
}
