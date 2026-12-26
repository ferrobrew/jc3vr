//! Scoped weapons: `docs/mod/input/hands-and-aiming.md` ("Scopes").
//!
//! - [`suppress`]: the game's precision aim (its camera zoom, its sniper overlay, and its hiding of
//!   the character) refused under the controller scheme;
//! - [`lens`]: the lens's geometry: the eyepiece on the sight line, what each eye sees of it, the
//!   sighting eye, and the magnification;
//! - the render layer's `controllers::scope::renderer`: the D3D11 pipeline that copies the eyes'
//!   images and draws the lens;
//! - the render layer's `controllers::scope::mask`: the parts of the lens the scene covers;
//! - the render layer's `controllers::scope::pass`: the capture, the mask, and the draw, which read
//!   the frame's lens this module plans through the view layer's [`lens_frame`].
//!
//! The lens is drawn as a disc at the scope's eyepiece, for each eye that is behind it and within
//! [`LensTuning::show_distance_m`](lens::LensTuning::show_distance_m) of it, whichever way the gun is
//! held. Its picture is a view of the world of its own, drawn from ahead of the gun ([`view`]), and one
//! serves both eyes. An eye that misses the scope's light sees black glass.
//!
//! While there is no such view (the views are off, or one could not be drawn), the lens magnifies a
//! rendered eye image: the region around the sight line's projection is about the scope's view,
//! correct in parallax at the aim point, though as coarse as the eye's image and with the player's
//! hand and gun in it. The image is the eye's own, but for the eye at the scope, whose own has the
//! scope's housing in front of that region: it gets the other eye's, which the scope does not block
//! (the render layer's `pass::source_eye`).
//!
//! The frame runs in five steps at the end of `RenderEngine::PostDraw`, beside the world-space
//! overlay (gameplay's dispatch ticks run [`tick`] after the overlay's):
//!
//! 1. [`tick`], once per frame on the first eye, outside the engine's context lock: the scoped
//!    weapon, its sight line anchored to the holding wrist, the lens placed from the render-time
//!    wrist, and what each eye sees of it, handed to the pass through [`lens_frame::set_frame`];
//! 2. the pass's `capture`, every dispatch, before the overlay draws: the dispatch's eye images
//!    copied while either eye sees some of the picture and the lens has no view to show;
//! 3. the pass's `mask`, for each eye, while the eyes' depth still holds the scene;
//! 4. the scope's view, once per frame, after the eyes' other layers;
//! 5. the pass's `draw`, for each eye, over everything else but what the mask says is before the lens.
//!    The layers the mod draws are not in the mask, so a lens at arm's length covers one nearer than it.
//!
//! Whether an eye is at the scope ([`lens_frame::sighted`]) is a narrower question than whether the
//! lens shows: it takes an eye as close as a shouldered gun's, seeing some of the picture.
//!
//! The scoped weapons are identified on the input tick ([`input_tick`]) by their class, the sniper
//! class, which is what the game gives its scoped rifles: the gun in either hand, the wielded weapon
//! or one armed beside it. There is one lens, so with a scoped gun in each hand the lens is the one
//! raised to the eye ([`chosen`]): a scope an eye is at, then one an eye sees the picture of, then the
//! one whose eyepiece is nearest an eye.

pub mod lens;
#[cfg(test)]
mod shader_model;
pub mod suppress;
pub mod view;

use glam::{Mat4, Vec3};
use jc3gi::equipment::weapon::{WeaponBase, WeaponClass};
use jc3vr_body::{
    controllers::{
        aim,
        aim::{
            AimStatus, HandSource,
            gun::HeldWeapon,
            sights::{self, SightSource},
        },
        hands::late,
        scheme,
    },
    tuning::Millis,
};
use jc3vr_core::{
    game_ptr::GamePtr,
    published::{Published, Stage, Window},
};
use jc3vr_input::frame::{Hand, Pose};
use jc3vr_view::controllers::lens_frame::{self, LensFrame, LensSource, LensView};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;
use serde::Deserialize;

use crate::controllers::weapons::{
    handling_tuning::HANDLING,
    scope::lens::{Lens, LensTuning, SightAnchor},
};

/// How a scope's lens shows its zoomed view.
///
/// The `scope` section of the handling tuning ([`HANDLING`]).
#[derive(Debug, Copy, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeTuning {
    /// How long the scoped gun is remembered without an update. Past it no lens is drawn.
    ///
    /// The input tick runs at the simulation rate while the bindings inject, so an older
    /// identification belongs to a menu or the gamepad scheme.
    pub(crate) scoped_ms: Millis,
    /// How large the scope's lens is, how much it zooms, and when it shows.
    pub lens: LensTuning,
}

/// The scope hooks, aggregated by [`crate::controllers::weapons::hook_library`].
pub(crate) fn hook_library() -> HookLibrary {
    suppress::hook_library()
}

/// Why no lens is drawn.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LensIdle {
    /// The controllers or the lens are off.
    Disabled,
    /// The gamepad scheme is in effect, outside gameplay, or under the clean view.
    Inactive,
    /// No gun in the hands is a scoped one.
    NoScope,
    /// The scoped weapon's sight line is not aimed by a tracked hand.
    NoSightLine,
    /// No eye is behind the eyepiece and within the lens's reach of it.
    OutOfReach,
}

impl LensIdle {
    pub fn label(self) -> &'static str {
        match self {
            LensIdle::Disabled => "off",
            LensIdle::Inactive => "gamepad scheme, outside gameplay, or clean view",
            LensIdle::NoScope => "no scoped weapon",
            LensIdle::NoSightLine => "no sight line",
            LensIdle::OutOfReach => "no eye behind the eyepiece within reach",
        }
    }
}

/// The scoped weapon as the lens sees it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct ScopeReadout {
    /// The weapon type's name hash.
    pub hash: u32,
    /// The hand that holds it.
    pub hand: Hand,
    /// Where its sight correction comes from; on the fire point the sight line runs along the
    /// barrel, below the scope.
    pub sight: SightSource,
}

/// The scopes' readout for the debug UI.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ScopeStatus {
    /// The scoped weapon, when one is held.
    pub scope: Option<ScopeReadout>,
    /// The nearest eye's distance from the eyepiece, metres.
    pub eyepiece_distance_m: Option<f32>,
    /// What each eye sees of the lens, or `None` for one it is not drawn for.
    pub eyes: [Option<LensView>; 2],
    /// The eye at the scope ([`lens_frame::sighted`]).
    pub sighting: Option<usize>,
    /// Why no lens is drawn, when none is.
    pub idle: Option<LensIdle>,
    /// Where the picture the lens last showed each eye came from.
    pub drawn: [Option<LensSource>; 2],
    /// Times the lens was drawn, once for each eye, since the payload loaded.
    pub draws: u64,
    /// The last failure to build the pipeline, copy an eye, or draw.
    pub error: Option<String>,
}

/// The latest readout: the frame's plan, with what the render layer's scope pass drew.
pub fn status() -> ScopeStatus {
    let drawn = lens_frame::draw_status();
    ScopeStatus {
        drawn: drawn.drawn,
        draws: drawn.draws,
        error: drawn.error,
        ..STATUS.lock().clone()
    }
}

/// Identify the gun in each hand, by [`Hand::index`], as scoped or not. Called in the game stage,
/// on the game thread before the world update, while the bindings inject.
pub(crate) fn input_tick(guns: [Option<GamePtr<WeaponBase>>; 2]) {
    // SAFETY: each gun is a local player's weapon in a hand, read on the game thread before the
    // world update; the class is read as its raw value.
    let scoped = guns.map(|gun| {
        gun.filter(|&address| {
            let class = unsafe {
                (&raw const (*address.as_ptr()).m_Class)
                    .cast::<i32>()
                    .read()
            };
            class == WeaponClass::E_WEAPON_CLASS_SNIPER as i32
        })
    });
    SCOPED.publish(scoped);
}

/// Whether `weapon` is a scoped weapon in a hand, as the last input tick identified.
pub(crate) fn is_scoped(weapon: GamePtr<WeaponBase>) -> bool {
    SCOPED
        .latest()
        .is_some_and(|scoped| scoped.value.contains(&Some(weapon)))
}

/// Plan the frame's lens. Called once per render dispatch at the end of `RenderEngine::PostDraw`,
/// before the engine's context lock is taken; it acts only on the frame's first eye.
pub fn tick(eye: usize) {
    if !jc3vr_view::stereo::dispatch::first_ui_eye(eye) {
        return;
    }
    let enabled = scheme::enabled();
    let mut state = STATE.lock();
    let tuning = &HANDLING.get().scope;
    let plan = plan(enabled, tuning, &mut state.anchors);
    let mut status = STATUS.lock();
    status.scope = plan.scope;
    status.eyepiece_distance_m = plan.eyepiece_distance_m;
    status.eyes = plan.eyes;
    status.sighting = plan.sighting;
    status.idle = plan.idle;
    lens_frame::set_frame(LensFrame {
        hand: plan.scope.map(|scope| scope.hand),
        lens: plan.lens.map(|lens| lens::draw_of(&lens, &tuning.lens)),
        eyes: plan.eyes,
        sighting: plan.sighting,
        reach: plan.reach,
    });
}

/// The frame's lens plan.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct Plan {
    /// The lens, while a scoped weapon is held and has a sight line.
    lens: Option<Lens>,
    /// What each eye sees of the lens, or `None` for one it is not drawn for.
    eyes: [Option<LensView>; 2],
    /// The eye at the scope.
    sighting: Option<usize>,
    scope: Option<ScopeReadout>,
    eyepiece_distance_m: Option<f32>,
    /// How far off the sight line the picture reaches for the eyes that see any, as a tangent.
    reach: Option<f32>,
    /// Why the lens is drawn for no eye, when it is for none.
    idle: Option<LensIdle>,
}

struct State {
    /// Each hand's scoped gun's sight line in its wrist's frame, and the aim update it was taken
    /// from, by [`Hand::index`].
    anchors: [Option<(u64, SightAnchor)>; 2],
}

static STATE: Mutex<State> = Mutex::new(State { anchors: [None; 2] });

static STATUS: Mutex<ScopeStatus> = Mutex::new(ScopeStatus {
    scope: None,
    eyepiece_distance_m: None,
    eyes: [None; 2],
    sighting: None,
    idle: None,
    drawn: [None; 2],
    draws: 0,
    error: None,
});

/// The gun in each hand the last input tick found scoped, by [`Hand::index`].
static SCOPED: Published<[Option<GamePtr<WeaponBase>>; 2]> = Published::new(Stage::InputGame);

/// Plan the frame's lens, re-anchoring each scoped gun's sight line to its wrist when the aim has
/// run since its anchor was taken, and taking the lens of the scope raised to the eye.
fn plan(
    enabled: bool,
    config: &ScopeTuning,
    anchors: &mut [Option<(u64, SightAnchor)>; 2],
) -> Plan {
    if !enabled {
        return idle(LensIdle::Disabled);
    }
    if !scheme::is_controllers()
        || !jc3vr_core::hooks::in_gameplay()
        || jc3vr_core::clean_view::hides_everything()
    {
        return idle(LensIdle::Inactive);
    }
    let scoped = SCOPED
        .fresh(Window::new(config.scoped_ms.duration()))
        .unwrap_or([None; 2]);
    let aim = aim::status();
    let frame = FrameInputs {
        aim: &aim,
        wrists: late::drawn_hands(jc3vr_view::hooks::camera::last_dtf())
            .map(|h| h.map(|h| h.wrist)),
        eyes: eye_positions(),
        config: &config.lens,
    };
    let plans = Hand::BOTH.map(|hand| {
        let planned = scoped[hand.index()]
            .and_then(|address| scoped_weapon(&aim, hand, address))
            .map(|weapon| plan_hand(hand, &weapon, &frame, &mut anchors[hand.index()]));
        if planned.is_none() {
            anchors[hand.index()] = None;
        }
        planned
    });
    chosen(&plans)
        .and_then(|hand| plans[hand.index()])
        .unwrap_or_else(|| idle(LensIdle::NoScope))
}

/// A plan that draws nothing, for `idle`.
fn idle(idle: LensIdle) -> Plan {
    Plan {
        idle: Some(idle),
        ..Plan::default()
    }
}

/// What every hand's lens is planned from in a frame.
struct FrameInputs<'a> {
    aim: &'a AimStatus,
    /// Each hand's wrist as drawn this frame, by [`Hand::index`].
    wrists: [Option<Pose>; 2],
    /// Both eyes' world positions.
    eyes: [Option<Vec3>; 2],
    config: &'a LensTuning,
}

/// The aim's view of the scoped `weapon` in `hand`: the wielded weapon when its first gun rides
/// that hand, or the weapon armed there.
fn scoped_weapon(aim: &AimStatus, hand: Hand, weapon: GamePtr<WeaponBase>) -> Option<HeldWeapon> {
    let wielded = aim
        .weapon
        .filter(|w| w.native == weapon && w.gun_hands.iter().flatten().next() == Some(&hand));
    wielded.or(aim.armed[hand.index()].filter(|w| w.native == weapon))
}

/// The lens of the scoped `weapon` in `hand`, re-anchoring its sight line in `anchor`.
fn plan_hand(
    hand: Hand,
    weapon: &HeldWeapon,
    frame: &FrameInputs,
    anchor: &mut Option<(u64, SightAnchor)>,
) -> Plan {
    let scope = Some(ScopeReadout {
        hash: weapon.hash,
        hand,
        sight: weapon.sight.source,
    });
    let no_sight_line = Plan {
        scope,
        ..idle(LensIdle::NoSightLine)
    };
    let Some(wrist) = frame.wrists[hand.index()] else {
        return no_sight_line;
    };
    let aim = frame.aim;
    let hand_aim = aim.hands[hand.index()].filter(|h| matches!(h.source, HandSource::Gun { .. }));
    if let Some(h) = hand_aim
        && anchor.is_none_or(|(updates, a)| updates != aim.updates || a.hand != hand)
    {
        let focus = h.ray.origin.distance(h.target);
        *anchor = Some((
            aim.updates,
            SightAnchor::new(hand, &h.ray, wrist, focus, frame.config),
        ));
    }
    let Some((_, a)) = anchor.filter(|(_, a)| a.hand == hand) else {
        return no_sight_line;
    };
    let Some(sight) = a.place(wrist) else {
        return no_sight_line;
    };
    let eyepiece = sights::table_entry(weapon.hash).and_then(|entry| entry.eyepiece);
    let lens = Lens::new(&sight, a.focus_m, eyepiece, frame.config);
    let eyes = frame
        .eyes
        .map(|eye| eye.and_then(|eye| lens.view(eye, frame.config)));
    Plan {
        lens: Some(lens),
        eyes,
        sighting: lens::sighting_eye(&eyes, frame.config),
        scope,
        eyepiece_distance_m: lens::nearest_eye_m(lens.eyepiece, frame.eyes),
        reach: eyes
            .iter()
            .flatten()
            .filter_map(|view| lens.reach(view, frame.config))
            .reduce(f32::max),
        idle: eyes
            .iter()
            .all(Option::is_none)
            .then_some(LensIdle::OutOfReach),
    }
}

/// The hand whose scope has the lens, of each hand's plan by [`Hand::index`]: the scope raised to
/// the eye. A scope an eye is at wins over one an eye sees the picture of from farther away, which wins
/// over one that is dark to both, which wins over one without a sight line. Between two alike the one
/// whose eyepiece is nearest an eye wins.
fn chosen(plans: &[Option<Plan>; 2]) -> Option<Hand> {
    let rank = |p: &Plan| {
        (
            [p.sighting.is_some(), p.reach.is_some(), p.lens.is_some()],
            -p.eyepiece_distance_m.unwrap_or(f32::INFINITY),
        )
    };
    Hand::BOTH
        .into_iter()
        .filter_map(|hand| Some((hand, plans[hand.index()]?)))
        .max_by(|(_, a), (_, b)| {
            let (a, b) = (rank(a), rank(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
        .map(|(hand, _)| hand)
}

/// Both eyes' world positions this frame: the centre camera moved by each eye's offset. `None`
/// for an eye without a VR frame's render parameters.
fn eye_positions() -> [Option<Vec3>; 2] {
    let Some((head, orientation)) = jc3vr_view::hud::render_camera_pose() else {
        return [None; 2];
    };
    let center = Mat4::from_rotation_translation(orientation, head);
    [0, 1]
        .map(|eye| jc3vr_view::vr::render_params(eye).map(|p| p.resolve(center).w_axis.truncate()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_eye(distance: f32, sighting: bool) -> Plan {
        Plan {
            lens: Some(Lens::new(
                &aim::ray::Ray::new(Vec3::ZERO, Vec3::NEG_Z).unwrap(),
                100.0,
                None,
                &HANDLING.get().scope.lens,
            )),
            sighting: sighting.then_some(0),
            reach: sighting.then_some(0.02),
            eyepiece_distance_m: Some(distance),
            ..Plan::default()
        }
    }

    #[test]
    fn the_lens_is_the_scope_raised_to_the_eye() {
        let (left, right) = (Hand::Left.index(), Hand::Right.index());
        let mut plans = [None; 2];
        assert_eq!(chosen(&plans), None);
        // A lone scope has the lens, even away from the eyes.
        plans[right] = Some(at_eye(0.4, false));
        assert_eq!(chosen(&plans), Some(Hand::Right));
        // A scope an eye is at wins over one nearer an eye but not at it.
        plans[left] = Some(at_eye(0.05, true));
        plans[right] = Some(at_eye(0.02, false));
        assert_eq!(chosen(&plans), Some(Hand::Left));
        // Two at the eyes: the nearer eyepiece.
        plans[right] = Some(at_eye(0.02, true));
        assert_eq!(chosen(&plans), Some(Hand::Right));
        // Two at arm's length: the one whose picture shows, though the dark one is nearer.
        plans[left] = Some(Plan {
            reach: Some(0.02),
            ..at_eye(0.6, false)
        });
        plans[right] = Some(at_eye(0.3, false));
        assert_eq!(chosen(&plans), Some(Hand::Left));
        // A scope without a sight line loses to one placed.
        plans[right] = Some(idle(LensIdle::NoSightLine));
        plans[left] = Some(at_eye(0.5, false));
        assert_eq!(chosen(&plans), Some(Hand::Left));
    }
}
