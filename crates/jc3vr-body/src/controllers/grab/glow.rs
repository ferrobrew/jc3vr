//! The glow round what a hand can take: the engine's own outline round the thing's models
//! ([`jc3vr_view::outline`]), in its kind's colour ([`colour`]), in place of a ring floating on it.
//!
//! It shows while a hand is within reach of the thing, faintly, and brighter on the one a squeeze would
//! take, and goes once a hand holds it. It comes and goes over [`OutlineTuning::fade_s`]. A target whose
//! provider names no models, such as an empty holster, a pouch, or a surface to climb, keeps its ring
//! ([`markers`](crate::controllers::grab::markers)), and so does a door, whose ring says where its handle
//! is.

use jc3vr_core::published::{Stamp, Window};
use jc3vr_view::outline::{self, Outline, Reach};
use parking_lot::Mutex;

use crate::{
    controllers::grab::{
        GripTarget, Resolved,
        markers::{colour, state_of},
        tuning::{GRAB, OutlineTuning},
    },
    tuning::FRESHNESS,
};

/// Outline the models of `targets`, resolved for the hands as `resolved` says. Once an input tick.
pub fn submit(targets: &[GripTarget], resolved: &[Resolved; 2]) {
    let tuning = &GRAB.get().outline;
    let now = Stamp::now();
    let mut state = STATE.lock();
    let dt_s = state
        .at
        .map_or(0.0, |at| now.saturating_duration_since(at).as_secs_f32());
    state.at = Some(now);
    step(
        &mut state.glows,
        wanted(targets, resolved, tuning),
        dt_s,
        tuning,
    );
    let stale = Window::new(FRESHNESS.get().hands.grab_markers_ms.duration());
    outline::set(outlines(&state.glows, tuning), stale);
}

/// Take the outlines down.
pub fn clear() {
    *STATE.lock() = State::NEW;
    outline::clear();
}

/// Whether `target`'s ring gives way to its glow: it names its models, and nothing else about it needs
/// pointing at.
pub(super) fn replaces_ring(target: &GripTarget) -> bool {
    !target.models.is_empty() && !target.volume.has_handle()
}

/// One model's glow.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Glow {
    model: usize,
    reach: Reach,
    colour: [f32; 3],
    /// How bright it is now, from 0 to 1.
    strength: f32,
}

struct State {
    glows: Vec<Glow>,
    at: Option<Stamp>,
}

impl State {
    const NEW: Self = Self {
        glows: Vec::new(),
        at: None,
    };
}

/// The glows the hands call for, each at its full strength. A model both hands reach takes the stronger.
fn wanted(targets: &[GripTarget], resolved: &[Resolved; 2], tuning: &OutlineTuning) -> Vec<Glow> {
    let mut wanted: Vec<Glow> = Vec::new();
    for (index, target) in targets.iter().enumerate() {
        let state = state_of(index, target, resolved);
        let strength = match (state.held, state.chosen, state.reacher) {
            (true, _, _) | (_, false, None) => continue,
            (_, true, _) => tuning.chosen_strength,
            (_, false, Some(_)) => tuning.reach_strength,
        };
        for (model, reach) in target.models.iter() {
            match wanted.iter_mut().find(|glow| glow.model == model) {
                Some(glow) if glow.strength >= strength => {}
                Some(glow) => glow.strength = strength,
                None => wanted.push(Glow {
                    model,
                    reach,
                    colour: colour(target.category()),
                    strength,
                }),
            }
        }
    }
    wanted
}

/// Move `glows` toward `wanted` by a tick of `dt_s` seconds: one no longer wanted fades out where it is,
/// and is dropped once dark.
fn step(glows: &mut Vec<Glow>, wanted: Vec<Glow>, dt_s: f32, tuning: &OutlineTuning) {
    let full = tuning.chosen_strength.max(tuning.reach_strength);
    let most = if tuning.fade_s > 0.0 && full > 0.0 {
        full * dt_s / tuning.fade_s
    } else {
        1.0
    };
    let toward = |from: f32, to: f32| from + (to - from).clamp(-most, most);
    for glow in glows.iter_mut() {
        let to = wanted
            .iter()
            .find(|wanted| wanted.model == glow.model)
            .inspect(|wanted| glow.colour = wanted.colour)
            .map_or(0.0, |wanted| wanted.strength);
        glow.strength = toward(glow.strength, to);
    }
    glows.retain(|glow| glow.strength > 0.0);
    for new in wanted {
        if !glows.iter().any(|glow| glow.model == new.model) {
            let strength = toward(0.0, new.strength);
            glows.push(Glow { strength, ..new });
        }
    }
    glows.retain(|glow| glow.strength > 0.0);
}

fn outlines(glows: &[Glow], tuning: &OutlineTuning) -> Vec<Outline> {
    glows
        .iter()
        .map(|glow| Outline {
            model: glow.model,
            colour: glow.colour.map(|channel| channel * glow.strength),
            thickness: match glow.reach {
                Reach::Wide => tuning.wide_thickness,
                Reach::Fine => tuning.fine_thickness,
            },
        })
        .collect()
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

#[cfg(test)]
mod tests {
    use glam::Vec3;
    use jc3vr_input::frame::Hand;

    use super::*;
    use crate::controllers::grab::{
        GrabVolume, Mark, MarkAt, PickupKind, Reach as InReach, Tier, models::ModelSet,
    };

    const TUNING: OutlineTuning = OutlineTuning {
        reach_strength: 0.25,
        chosen_strength: 0.75,
        wide_thickness: 0.01,
        fine_thickness: 1.0,
        fade_s: 0.1,
    };

    fn prop(model: usize) -> GripTarget {
        GripTarget::measured(
            GrabVolume::Pickup(PickupKind::Prop),
            Hand::Right,
            0.1,
            Mark::ring(MarkAt::World(Vec3::ZERO), 0.1),
        )
        .of_models(ModelSet::of([(model, Reach::Fine)]))
    }

    /// The right hand within reach of each target, and taking the first with a squeeze.
    fn reaching(count: usize) -> [Resolved; 2] {
        let reaches: Vec<InReach> = (0..count)
            .map(|index| InReach {
                index,
                volume: GrabVolume::Pickup(PickupKind::Prop),
                distance: 0.1,
                tier: Tier::Target,
            })
            .collect();
        let chosen = reaches.first().copied();
        [Resolved::default(), Resolved { reaches, chosen }]
    }

    fn strengths(glows: &[Glow]) -> Vec<(usize, f32)> {
        glows
            .iter()
            .map(|glow| (glow.model, glow.strength))
            .collect()
    }

    #[test]
    fn what_a_squeeze_takes_glows_brightest_and_what_no_hand_reaches_not_at_all() {
        let targets = [prop(0x100), prop(0x200), prop(0x300)];
        let glows = wanted(&targets, &reaching(2), &TUNING);
        assert_eq!(strengths(&glows), [(0x100, 0.75), (0x200, 0.25)]);
    }

    #[test]
    fn a_car_and_a_gun_each_have_the_thickness_of_their_kind() {
        let glow = |model, reach| Glow {
            model,
            reach,
            colour: [1.0; 3],
            strength: 0.5,
        };
        let outlines = outlines(&[glow(1, Reach::Wide), glow(2, Reach::Fine)], &TUNING);
        assert_eq!(outlines[0].thickness, TUNING.wide_thickness);
        assert_eq!(outlines[1].thickness, TUNING.fine_thickness);
        assert_eq!(outlines[0].colour, [0.5; 3]);
    }

    #[test]
    fn a_held_thing_does_not_glow() {
        let targets = [prop(0x100).held(Hand::Right)];
        assert_eq!(wanted(&targets, &reaching(1), &TUNING), []);
    }

    #[test]
    fn a_glow_fades_in_and_out_and_is_dropped_once_dark() {
        let targets = [prop(0x100)];
        let mut glows = Vec::new();
        let mut seen = Vec::new();
        for _ in 0..3 {
            step(
                &mut glows,
                wanted(&targets, &reaching(1), &TUNING),
                0.05,
                &TUNING,
            );
            seen.push(glows[0].strength);
        }
        // Half the fade's time is half the brightness, however bright the glow is to be.
        assert_eq!(seen, [0.375, 0.75, 0.75]);
        step(&mut glows, Vec::new(), 0.05, &TUNING);
        assert_eq!(strengths(&glows), [(0x100, 0.375)]);
        step(&mut glows, Vec::new(), 0.05, &TUNING);
        assert_eq!(glows, []);
    }

    #[test]
    fn a_glow_tuned_down_to_nothing_goes() {
        let targets = [prop(0x100)];
        let none = OutlineTuning {
            reach_strength: 0.0,
            chosen_strength: 0.0,
            ..TUNING
        };
        let mut glows = wanted(&targets, &reaching(1), &TUNING);
        let dark = wanted(&targets, &reaching(1), &none);
        step(&mut glows, dark, 0.01, &none);
        assert_eq!(glows, []);
    }

    #[test]
    fn a_ring_stays_where_there_is_no_model_and_on_a_door() {
        assert!(replaces_ring(&prop(0x100)));
        let bare = GripTarget {
            models: ModelSet::EMPTY,
            ..prop(0x100)
        };
        assert!(!replaces_ring(&bare));
        let door = GripTarget {
            volume: GrabVolume::Pickup(PickupKind::Door),
            ..prop(0x100)
        };
        assert!(!replaces_ring(&door));
    }
}
