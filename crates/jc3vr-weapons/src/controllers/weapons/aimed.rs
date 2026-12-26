//! Which guns in the hands are being aimed, for what is drawn around the eye.
//!
//! A gun is aimed while it is sighted along (the gun hand near the eye, pointing where the head
//! looks: [`sighting`], for a gun of any kind) or while the aim-down-sights pose has raised it (its
//! sights on the eye, its stock in the shoulder, or its scope on the eye:
//! [`AdsStatus::raised`](crate::controllers::weapons::ads::AdsStatus::raised), for a long gun).
//!
//! The near-eye stipple is held back on an aimed gun, so its sights and stock stay solid where they
//! sit against the face. [`solidity`] is how far, which the character hook reads for each weapon it
//! publishes (`jc3vr_body::hooks::character::carried`). It eases in and out over
//! [`AimedTuning::solid_ease_s`], a gun leaving the hand included, so nothing pops.
//!
//! The hands on that gun stay solid with it, the one holding it and the one at its foregrip. They
//! are one model with the arms, the shoulders, and the collar, which come nearest the eye when a
//! stock is shouldered and are to fade, so [`tick`] publishes where the hands are and the stipple is
//! held back around those places alone ([`player_draw::publish_solid_hands`]).

use std::time::Instant;

use glam::{Quat, Vec3};
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_body::controllers::hands::{ActiveHands, late};
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::Hand;
use jc3vr_view::{
    hooks::graphics_engine::player_draw::{self, SolidHand},
    hud::render_camera_pose,
    stereo::dispatch,
};
use parking_lot::Mutex;
use serde::Deserialize;

use crate::controllers::weapons::{ads, foregrip, handling_tuning::HANDLING};

/// When a gun in the hand counts as aimed, and how fast it turns solid for it.
///
/// The `aimed` section of the handling tuning ([`HANDLING`]).
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AimedTuning {
    /// How near the eye the gun hand's grip is when the gun is raised to sight along it.
    pub(crate) sight_reach_m: f32,
    /// How far off the gaze the gun may point and still be sighted along.
    pub(crate) sight_cone_deg: f32,
    /// How long an aimed gun takes to turn solid near the eyes, and to turn see-through again.
    ///
    /// The time the near-eye stipple's hold-back takes from none to all of it.
    pub(crate) solid_ease_s: f32,
}

/// Whether a gun is raised to the eye to sight along it: the gun hand's `grip` within the tuning's
/// `aimed.sight_reach_m` of the `eye`, and the hand's aim `aim_forward` within
/// `aimed.sight_cone_deg` of the `gaze`.
pub fn sighting(grip: Vec3, aim_forward: Vec3, eye: Vec3, gaze: Vec3) -> bool {
    let (Some(aim), Some(gaze)) = (aim_forward.try_normalize(), gaze.try_normalize()) else {
        return false;
    };
    let tuning = &HANDLING.get().aimed;
    grip.distance(eye) <= tuning.sight_reach_m
        && aim.dot(gaze) >= tuning.sight_cone_deg.to_radians().cos()
}

/// Publish the hands on an aimed gun for the near-eye stipple, once per rendered frame, from where
/// they were just drawn.
pub fn tick(eye: usize) {
    if !dispatch::first_ui_eye(eye) {
        return;
    }
    let solid = STATE.lock().hands;
    let camera = render_camera_pose().filter(|_| solid != [0.0; 2]);
    player_draw::publish_solid_hands(camera.map_or_else(Default::default, |camera| {
        let drawn = late::drawn_hands(jc3vr_view::hooks::camera::last_dtf());
        Hand::BOTH.map(|hand| {
            drawn[hand.index()].map_or_else(SolidHand::default, |at| SolidHand {
                from_camera: from_camera(camera, at.grip.position),
                solid: solid[hand.index()],
            })
        })
    }));
}

/// The world position `at` from `camera`, along its axes: right, up, and ahead.
fn from_camera((position, orientation): (Vec3, Quat), at: Vec3) -> Vec3 {
    let local = orientation.inverse() * (at - position);
    Vec3::new(local.x, local.y, -local.z)
}

/// Note the gun in each hand, by [`Hand::index`], and ease the solidity of each and of the hands on
/// it toward whether it is aimed. Called each input tick of the weapon handling, after the sights
/// have observed the guns.
pub(crate) fn observe(guns: [Option<GamePtr<WeaponBase>>; 2], active: &ActiveHands) {
    let raised = ads::status().raised;
    let gaze = active.head.orientation * Vec3::NEG_Z;
    let aimed = Hand::BOTH.map(|hand| {
        guns[hand.index()].filter(|_| {
            raised == Some(hand)
                || active.hands[hand.index()].is_some_and(|held| {
                    sighting(
                        held.grip.position,
                        held.aim.orientation * Vec3::NEG_Z,
                        active.head.position,
                        gaze,
                    )
                })
        })
    });
    let brace = foregrip::engaged_hold().map(|hold| (hold.holder.other(), hold.weapon));
    STATE.lock().step(
        aimed,
        hands_on(aimed, brace),
        Instant::now(),
        HANDLING.get().aimed.solid_ease_s,
    );
}

/// Whether each hand is on an aimed gun, by [`Hand::index`]: the hands the `aimed` guns are in, and
/// the one that `brace` has at a gun's foregrip.
fn hands_on(
    aimed: [Option<GamePtr<WeaponBase>>; 2],
    brace: Option<(Hand, GamePtr<WeaponBase>)>,
) -> [bool; 2] {
    Hand::BOTH.map(|hand| {
        aimed[hand.index()].is_some()
            || brace.is_some_and(|(at, gun)| at == hand && aimed.contains(&Some(gun)))
    })
}

/// Forget the guns: the hands went inert and the weapon handling stood down.
pub(crate) fn clear() {
    *STATE.lock() = State::new();
}

/// How far the near-eye stipple is held back on `weapon`, in `[0, 1]`.
pub(crate) fn solidity(weapon: GamePtr<WeaponBase>) -> f32 {
    STATE
        .lock()
        .guns
        .iter()
        .find(|gun| gun.weapon == weapon)
        .map_or(0.0, |gun| gun.solid)
}

/// A gun that is aimed, or that was and is easing back.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Gun {
    weapon: GamePtr<WeaponBase>,
    solid: f32,
}

#[derive(Debug, Clone, PartialEq)]
struct State {
    guns: Vec<Gun>,
    /// How far the stipple is held back around each hand, in `[0, 1]`, by [`Hand::index`].
    hands: [f32; 2],
    last_step: Option<Instant>,
}

impl State {
    const fn new() -> Self {
        Self {
            guns: Vec::new(),
            hands: [0.0; 2],
            last_step: None,
        }
    }

    /// Ease each gun toward solid while it is one of `aimed` and back while it is not, and each hand
    /// likewise while it is `on` one, the whole way in `ease_s`.
    fn step(
        &mut self,
        aimed: [Option<GamePtr<WeaponBase>>; 2],
        on: [bool; 2],
        now: Instant,
        ease_s: f32,
    ) {
        let dt = self.last_step.replace(now).map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        for weapon in aimed.into_iter().flatten() {
            if !self.guns.iter().any(|gun| gun.weapon == weapon) {
                self.guns.push(Gun { weapon, solid: 0.0 });
            }
        }
        let step = if ease_s > 0.0 { dt / ease_s } else { 1.0 };
        let ease = |solid: &mut f32, held: bool| {
            *solid = (*solid + if held { step } else { -step }).clamp(0.0, 1.0);
        };
        for gun in &mut self.guns {
            ease(&mut gun.solid, aimed.contains(&Some(gun.weapon)));
        }
        for (solid, on) in self.hands.iter_mut().zip(on) {
            ease(solid, on);
        }
        self.guns
            .retain(|gun| gun.solid > 0.0 || aimed.contains(&Some(gun.weapon)));
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::test_support::ptr_at;

    #[test]
    fn a_gun_raised_along_the_gaze_is_sighted() {
        let eye = Vec3::new(0.0, 1.7, 0.0);
        let gaze = Vec3::NEG_Z;
        let raised = eye + Vec3::new(0.05, -0.08, -0.25);
        assert!(sighting(raised, Vec3::NEG_Z, eye, gaze));
        // Held at the hip, or pointed off to the side, it is not.
        let hip = eye + Vec3::new(0.2, -0.7, -0.3);
        assert!(!sighting(hip, Vec3::NEG_Z, eye, gaze));
        let aside = Vec3::new(1.0, 0.0, -1.0);
        assert!(!sighting(raised, aside, eye, gaze));
        assert!(!sighting(raised, Vec3::ZERO, eye, gaze));
    }

    /// A gun turns solid over the ease while it is aimed and back over the same time once it is not,
    /// with no step in one tick larger than the tick's share, the other hand's gun untouched, and is
    /// forgotten when it is see-through again.
    #[test]
    fn an_aimed_gun_eases_solid_and_back() {
        let (ease_s, tick) = (0.2, Duration::from_millis(20));
        let start = Instant::now();
        let mut state = State::new();
        let solid = |state: &State, weapon| {
            state
                .guns
                .iter()
                .find(|gun| gun.weapon == weapon)
                .map_or(0.0, |gun| gun.solid)
        };
        let mut last = 0.0;
        for i in 0..20 {
            state.step(
                [Some(ptr_at(7)), None],
                [true, false],
                start + tick * i,
                ease_s,
            );
            let now = solid(&state, ptr_at(7));
            assert!((0.0..=0.1 + 1e-4).contains(&(now - last)), "{last} {now}");
            last = now;
            assert_eq!(solid(&state, ptr_at(9)), 0.0);
            assert_eq!(state.hands, [now, 0.0]);
        }
        assert_eq!(last, 1.0);
        for i in 20..40 {
            state.step([None, None], [false, false], start + tick * i, ease_s);
            let now = solid(&state, ptr_at(7));
            assert!((0.0..=0.1 + 1e-4).contains(&(last - now)), "{last} {now}");
            last = now;
        }
        assert_eq!(last, 0.0);
        assert!(state.guns.is_empty());
        assert_eq!(state.hands, [0.0; 2]);
    }

    /// The hand at the foregrip is on the gun with the one holding it, and no hand is on a gun that is
    /// not aimed.
    #[test]
    fn both_hands_on_an_aimed_gun_are_on_it() {
        let gun = [None, Some(ptr_at(7))];
        let brace = Some((Hand::Left, ptr_at(7)));
        assert_eq!(hands_on(gun, None), [false, true]);
        assert_eq!(hands_on(gun, brace), [true, true]);
        assert_eq!(hands_on([None; 2], brace), [false, false]);
        assert_eq!(hands_on(gun, Some((Hand::Left, ptr_at(9)))), [false, true]);
    }

    #[test]
    fn a_hand_is_placed_along_the_cameras_axes() {
        let position = Vec3::new(10.0, 2.0, -5.0);
        // Facing +X, so that right is +Z.
        let camera = (
            position,
            Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2),
        );
        let at = from_camera(camera, position + Vec3::new(0.4, -0.1, 0.2));
        assert!(at.distance(Vec3::new(0.2, -0.1, 0.4)) < 1e-6, "{at}");
    }
}
