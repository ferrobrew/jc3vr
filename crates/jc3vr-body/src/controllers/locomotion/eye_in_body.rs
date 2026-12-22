//! The blackout of the headset's view while the camera's eye is inside Rico's body.
//!
//! The near-field hide ([`crate::controllers::locomotion::near_field`]) collapses the upper torso in
//! the colour passes as the eye nears it, but a body the game lays face down with its head pushed
//! into its shoulders, or a clip that folds the chest up to the face, can still put the eye deep
//! inside the torso, where the view looks out through the inside of the body. There the view
//! blacks out through the comfort fade ([`crate::controllers::roomscale::fade`]), as it does when
//! the head goes into the world's geometry.
//!
//! - [`torso_depth`] measures how deep the eye is inside the torso's capsules: from the hips along
//!   the spine to the base of the neck, the clavicles and the shoulders, and the pelvis out to the
//!   hip joints, the body scan's torso. The chest's and the abdomen's radii are the procedural
//!   body's torso keep-out; the rest are the tuning's. The collar and the clavicles are left out
//!   while the near-field hide has collapsed them: there is nothing of them left to be inside.
//! - [`Blackout`] goes dark once the eye has stayed past `eye_in_body.enter_depth_m` for
//!   `eye_in_body.dwell_s`, so a graze does not flicker the view, and clears once the eye is back
//!   within `eye_in_body.release_depth_m`. It then stays clear for `eye_in_body.clear_s`, so the
//!   eye of a tumbling body, which dips in and out, does not pulse it.
//! - [`update`] runs it on every tick the near field is measured, logs each blackout's start and
//!   end with the capsule and the depth, and publishes it for the fade ([`fade_target`]), current
//!   for `eye_in_body.stale_s` of the game's time, so a measure that stops never leaves the view
//!   dark and one that slow motion spaces out does not lapse between ticks.
//!
//! It applies wherever the game is in play in the headset, not only where the view follows Rico's
//! head: in ordinary play on foot the procedural torso keeps the chest from the eyes and the eye
//! never goes that deep, and where it does elsewhere (a grapple line's lock, a fall, the canopy) it
//! is as much inside the body as in a ragdoll.

use std::time::{Duration, Instant};

use glam::{Mat4, Vec3};
use jc3vr_core::published::{Stamp, Window};
use parking_lot::Mutex;

use crate::{
    controllers::{
        body::procedural::{authority::Case, tuning::PROCEDURAL},
        clock::TimeScale,
        locomotion::{
            config::LOCOMOTION_CONFIG,
            tuning::{EyeInBodyTuning, LOCOMOTION},
        },
        telemetry::report,
    },
    hooks::character::pose::LivePose,
};

/// What the blackout last measured, for the debug UI.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct EyeInBodyStatus {
    /// How deep the eye was inside Rico's torso, metres, positive inside, when the torso could be
    /// measured.
    pub depth_m: Option<f32>,
    /// The bone the capsule the eye was deepest in ends at.
    pub joint: Option<&'static str>,
    /// The part of the torso that capsule is.
    pub region: Option<&'static str>,
    /// Whether the view is blacked out.
    pub dark: bool,
    /// How many blackouts the session has had.
    pub blackouts: u32,
    /// When the torso was last measured.
    pub at: Option<Stamp>,
}

/// The blackout's last measure.
pub fn status() -> EyeInBodyStatus {
    STATE.lock().status
}

/// The comfort fade's target for the eye inside the body at `now`: fully dark while the view is
/// blacked out and its measure is current, clear otherwise.
///
/// # Safety
///
/// The game runs (the time scale is read).
pub(crate) unsafe fn fade_target(now: Stamp) -> f32 {
    let (status, measured) = {
        let state = STATE.lock();
        (state.status, state.time_scale)
    };
    let stale_s = LOCOMOTION.get().eye_in_body.stale_s;
    // SAFETY: the caller's.
    let window = current_for(stale_s, measured, unsafe { TimeScale::current() });
    if status.dark && window.holds(status.at, now) {
        1.0
    } else {
        0.0
    }
}

/// How long a measure stays current for a blackout: `stale_s` at the game's full speed, and as much
/// longer as slow motion spaces the ticks that make it, by the slower of the time scale it was
/// `measured` at and the one the game runs at `now`.
fn current_for(stale_s: f32, measured: TimeScale, now: TimeScale) -> Window {
    let slowest = measured.get().min(now.get()).min(1.0);
    Window::new(Duration::try_from_secs_f32(stale_s / slowest).unwrap_or(Duration::ZERO))
}

/// One tick's facts for [`update`].
pub(crate) struct Measure<'a, 'p> {
    /// The solved pose, whose model space `character_world` places in the world.
    pub(crate) pose: &'a LivePose<'p>,
    pub(crate) character_world: Mat4,
    /// The camera's eye, world space.
    pub(crate) eye: Vec3,
    /// Whether the near-field hide has collapsed the upper torso in the colour passes.
    pub(crate) hidden: bool,
    /// The hand-over table's case and the body's rule state, for the log.
    pub(crate) case: Case,
    pub(crate) rule_state: Option<u32>,
    /// Whether the game is in play: out of it the view stays clear.
    pub(crate) gameplay: bool,
}

/// Measure the eye against the torso, step the blackout, log its changes, and publish it. Out of
/// gameplay, or with the switch off, the view stays clear.
///
/// # Safety
///
/// The game runs (the time scale is read).
pub(crate) unsafe fn update(measure: Measure<'_, '_>) {
    let Measure {
        pose,
        character_world,
        eye,
        hidden,
        case,
        rule_state,
        gameplay,
    } = measure;
    // SAFETY: the caller's.
    let time_scale = unsafe { TimeScale::current() };
    let enabled = gameplay && LOCOMOTION_CONFIG.query(|config| config.near_field.blackout);
    let tuning = &LOCOMOTION.get().eye_in_body;
    let radii = TorsoRadii {
        abdomen: PROCEDURAL.get().keep_out.abdomen_radius_m,
        chest: PROCEDURAL.get().keep_out.chest_radius_m,
        collar: tuning.collar_radius_m,
        clavicle: tuning.clavicle_radius_m,
        pelvis: tuning.pelvis_radius_m,
    };
    let depth = torso_depth(&torso_points(pose, character_world), eye, &radii, hidden);
    let step = {
        let mut state = STATE.lock();
        state.time_scale = time_scale;
        let step = state
            .blackout
            .step(depth.filter(|_| enabled), Instant::now(), tuning);
        if matches!(step.transition, Some(Transition::On { .. })) {
            state.status.blackouts = state.status.blackouts.saturating_add(1);
        }
        state.status = EyeInBodyStatus {
            depth_m: depth.map(|depth| depth.depth_m),
            joint: depth.map(|depth| depth.capsule.child.name()),
            region: depth.map(|depth| depth.capsule.region.label()),
            dark: step.dark,
            at: Some(Stamp::now()),
            ..state.status
        };
        step
    };
    if let Some(transition) = step.transition {
        report_transition(transition, case, rule_state);
    }
}

/// A bone the torso's capsules run between.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum TorsoBone {
    Hips,
    Spine,
    Spine1,
    Spine2,
    Sternum,
    Neck,
    LeftShoulder,
    LeftArm,
    RightShoulder,
    RightArm,
    LeftUpLeg,
    RightUpLeg,
}

impl TorsoBone {
    pub(crate) const COUNT: usize = 12;

    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Hips,
        Self::Spine,
        Self::Spine1,
        Self::Spine2,
        Self::Sternum,
        Self::Neck,
        Self::LeftShoulder,
        Self::LeftArm,
        Self::RightShoulder,
        Self::RightArm,
        Self::LeftUpLeg,
        Self::RightUpLeg,
    ];

    /// The bone's skeleton name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Hips => "Hips",
            Self::Spine => "Spine",
            Self::Spine1 => "Spine1",
            Self::Spine2 => "Spine2",
            Self::Sternum => "Sternum",
            Self::Neck => "Neck",
            Self::LeftShoulder => "LeftShoulder",
            Self::LeftArm => "LeftArm",
            Self::RightShoulder => "RightShoulder",
            Self::RightArm => "RightArm",
            Self::LeftUpLeg => "LeftUpLeg",
            Self::RightUpLeg => "RightUpLeg",
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// The part of the torso a capsule is, which sets its radius.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Region {
    Abdomen,
    LowerChest,
    Chest,
    Collar,
    Clavicle,
    Shoulder,
    Hip,
}

impl Region {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Abdomen => "abdomen",
            Self::LowerChest => "lower chest",
            Self::Chest => "chest",
            Self::Collar => "collar",
            Self::Clavicle => "clavicle",
            Self::Shoulder => "shoulder",
            Self::Hip => "hip",
        }
    }

    /// Whether the near-field hide collapses the region whole: both of its capsules' bones, and the
    /// skin between them, go to the neck. A shoulder's outer bone keeps its skin, and the chest's
    /// lower edge is the abdomen's.
    const fn collapses(self) -> bool {
        matches!(self, Self::Collar | Self::Clavicle)
    }

    fn radius(self, radii: &TorsoRadii) -> f32 {
        match self {
            Self::Abdomen | Self::LowerChest => radii.abdomen,
            Self::Chest => radii.chest,
            Self::Collar => radii.collar,
            Self::Clavicle | Self::Shoulder => radii.clavicle,
            Self::Hip => radii.pelvis,
        }
    }
}

/// One capsule along a torso bone, from its parent's joint to its own.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) struct TorsoCapsule {
    pub(crate) parent: TorsoBone,
    pub(crate) child: TorsoBone,
    pub(crate) region: Region,
}

/// The torso's capsules: the body scan's torso region.
pub(crate) const CAPSULES: [TorsoCapsule; 11] = [
    capsule(TorsoBone::Hips, TorsoBone::Spine, Region::Abdomen),
    capsule(TorsoBone::Spine, TorsoBone::Spine1, Region::Abdomen),
    capsule(TorsoBone::Spine1, TorsoBone::Spine2, Region::LowerChest),
    capsule(TorsoBone::Spine2, TorsoBone::Sternum, Region::Chest),
    capsule(TorsoBone::Sternum, TorsoBone::Neck, Region::Collar),
    capsule(
        TorsoBone::Sternum,
        TorsoBone::LeftShoulder,
        Region::Clavicle,
    ),
    capsule(
        TorsoBone::LeftShoulder,
        TorsoBone::LeftArm,
        Region::Shoulder,
    ),
    capsule(
        TorsoBone::Sternum,
        TorsoBone::RightShoulder,
        Region::Clavicle,
    ),
    capsule(
        TorsoBone::RightShoulder,
        TorsoBone::RightArm,
        Region::Shoulder,
    ),
    capsule(TorsoBone::Hips, TorsoBone::LeftUpLeg, Region::Hip),
    capsule(TorsoBone::Hips, TorsoBone::RightUpLeg, Region::Hip),
];

/// The torso's radii by region, metres.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct TorsoRadii {
    /// The abdomen's and the lower chest's.
    pub(crate) abdomen: f32,
    pub(crate) chest: f32,
    pub(crate) collar: f32,
    /// The clavicles' and the shoulders'.
    pub(crate) clavicle: f32,
    /// The pelvis's, out to each hip joint.
    pub(crate) pelvis: f32,
}

/// The torso's bones in world space, by [`TorsoBone`]; `None` where the skeleton lacks one.
pub(crate) type TorsoPoints = [Option<Vec3>; TorsoBone::COUNT];

/// How deep the eye is inside the torso: the capsule it is deepest in, and the depth, metres,
/// positive inside and negative outside.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Depth {
    pub(crate) capsule: TorsoCapsule,
    pub(crate) depth_m: f32,
}

/// The eye's depth inside the torso's capsules at `points`, the deepest of them, or `None` where
/// no capsule has both of its bones or the eye is not finite. While the near-field hide has the
/// upper torso `hidden`, the regions it collapses are left out.
pub(crate) fn torso_depth(
    points: &TorsoPoints,
    eye: Vec3,
    radii: &TorsoRadii,
    hidden: bool,
) -> Option<Depth> {
    if !eye.is_finite() {
        return None;
    }
    CAPSULES
        .iter()
        .filter(|capsule| !(hidden && capsule.region.collapses()))
        .filter_map(|capsule| {
            let from = points[capsule.parent.index()].filter(|point| point.is_finite())?;
            let to = points[capsule.child.index()].filter(|point| point.is_finite())?;
            let depth_m = capsule.region.radius(radii) - segment_distance(eye, from, to);
            depth_m.is_finite().then_some(Depth {
                capsule: *capsule,
                depth_m,
            })
        })
        .max_by(|a, b| a.depth_m.total_cmp(&b.depth_m))
}

/// A change of the blackout this tick.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Transition {
    /// The view went dark: the eye had stayed past the entry depth for the dwell, and is at
    /// `depth` now.
    On { depth: Depth },
    /// The view cleared after `held_s` seconds dark. `peak` is the deepest the eye went, and
    /// `depth_m` how deep it is now, `None` when the torso could not be measured or the blackout
    /// was switched off.
    Off {
        held_s: f32,
        peak: Depth,
        depth_m: Option<f32>,
    },
}

/// What one tick of the blackout decided.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct BlackoutStep {
    /// Whether the view is dark this tick.
    pub(crate) dark: bool,
    /// The blackout's change this tick, if it changed.
    pub(crate) transition: Option<Transition>,
}

/// The blackout's dwell and hysteresis.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Blackout {
    state: BlackoutState,
    /// When the view last cleared.
    cleared: Option<Instant>,
}

#[derive(Debug, Copy, Clone, PartialEq, Default)]
enum BlackoutState {
    #[default]
    Clear,
    /// The eye has been past the entry depth since `since`, not yet for the dwell.
    Entering { since: Instant },
    /// Dark since `since`, with the deepest the eye has gone.
    Dark { since: Instant, peak: Depth },
}

impl Blackout {
    pub(crate) const fn new() -> Self {
        Self {
            state: BlackoutState::Clear,
            cleared: None,
        }
    }

    /// Fold in one tick at `now`: the eye's `depth` inside the torso, `None` where it could not be
    /// measured or the blackout is off, which clears the view.
    pub(crate) fn step(
        &mut self,
        depth: Option<Depth>,
        now: Instant,
        tuning: &EyeInBodyTuning,
    ) -> BlackoutStep {
        let depth = depth.filter(|depth| depth.depth_m.is_finite());
        let deep = depth.filter(|depth| depth.depth_m >= tuning.enter_depth_m);
        let dwell = Duration::try_from_secs_f32(tuning.dwell_s).unwrap_or(Duration::ZERO);
        let clear = Duration::try_from_secs_f32(tuning.clear_s).unwrap_or(Duration::ZERO);
        // An eye that stays deep through the clear time darkens the view as it ends.
        let may_darken = self
            .cleared
            .is_none_or(|cleared| now.saturating_duration_since(cleared) >= clear);
        let (state, transition) = match (self.state, deep) {
            (BlackoutState::Clear, Some(deep)) if dwell.is_zero() && may_darken => (
                BlackoutState::Dark {
                    since: now,
                    peak: deep,
                },
                Some(Transition::On { depth: deep }),
            ),
            (BlackoutState::Clear, Some(_)) => (BlackoutState::Entering { since: now }, None),
            (BlackoutState::Entering { since }, Some(deep))
                if may_darken && now.saturating_duration_since(since) >= dwell =>
            {
                (
                    BlackoutState::Dark {
                        since: now,
                        peak: deep,
                    },
                    Some(Transition::On { depth: deep }),
                )
            }
            (BlackoutState::Entering { since }, Some(_)) => {
                (BlackoutState::Entering { since }, None)
            }
            (BlackoutState::Clear | BlackoutState::Entering { .. }, None) => {
                (BlackoutState::Clear, None)
            }
            (BlackoutState::Dark { since, peak }, _) => {
                match depth.filter(|depth| depth.depth_m >= tuning.release_depth_m) {
                    Some(depth) => (
                        BlackoutState::Dark {
                            since,
                            peak: if depth.depth_m > peak.depth_m {
                                depth
                            } else {
                                peak
                            },
                        },
                        None,
                    ),
                    None => (
                        BlackoutState::Clear,
                        Some(Transition::Off {
                            held_s: now.saturating_duration_since(since).as_secs_f32(),
                            peak,
                            depth_m: depth.map(|depth| depth.depth_m),
                        }),
                    ),
                }
            }
        };
        self.state = state;
        if matches!(transition, Some(Transition::Off { .. })) {
            self.cleared = Some(now);
        }
        BlackoutStep {
            dark: matches!(state, BlackoutState::Dark { .. }),
            transition,
        }
    }
}

struct State {
    blackout: Blackout,
    status: EyeInBodyStatus,
    /// The game's time scale at the last measure.
    time_scale: TimeScale,
}

static STATE: Mutex<State> = Mutex::new(State {
    blackout: Blackout::new(),
    status: EyeInBodyStatus {
        depth_m: None,
        joint: None,
        region: None,
        dark: false,
        blackouts: 0,
        at: None,
    },
    time_scale: TimeScale::REAL,
});

const fn capsule(parent: TorsoBone, child: TorsoBone, region: Region) -> TorsoCapsule {
    TorsoCapsule {
        parent,
        child,
        region,
    }
}

/// The torso's bones from `pose`, placed in the world by `character_world`.
fn torso_points(pose: &LivePose<'_>, character_world: Mat4) -> TorsoPoints {
    TorsoBone::ALL.map(|bone| {
        let index = pose.named(bone.name().as_bytes())?;
        let joint = pose.read(index)?;
        Some(character_world.transform_point3(Vec3::from_array(joint.m_Translation.data)))
            .filter(|point| point.is_finite())
    })
}

/// The distance from `point` to the segment from `a` to `b`.
fn segment_distance(point: Vec3, a: Vec3, b: Vec3) -> f32 {
    let along = b - a;
    let length_squared = along.length_squared();
    let t = if length_squared > f32::EPSILON {
        ((point - a).dot(along) / length_squared).clamp(0.0, 1.0)
    } else {
        0.0
    };
    point.distance(a + along * t)
}

/// Note a change of the blackout in the log and the recording: the capsule the eye is in and how
/// deep at the start, and how long it lasted and the deepest it went at the end, with the case and
/// the rule state.
fn report_transition(transition: Transition, case: Case, rule_state: Option<u32>) {
    let rule_state = rule_state.map_or_else(|| "none".to_owned(), |state| format!("{state:#010x}"));
    match transition {
        Transition::On { depth } => {
            report(
                "near field",
                None,
                "the view blacks out: the camera's eye is inside Rico's body",
                || {
                    Some(format!(
                        "joint={} region={} depth_m={:.3} case={} rule_state={rule_state}",
                        depth.capsule.child.name(),
                        depth.capsule.region.label(),
                        depth.depth_m,
                        case.label(),
                    ))
                },
            );
        }
        Transition::Off {
            held_s,
            peak,
            depth_m,
        } => {
            report("near field", None, "the view's blackout ends", || {
                Some(format!(
                    "seconds={held_s:.2} peak_depth_m={:.3} joint={} region={} depth_m={} \
                     case={} rule_state={rule_state}",
                    peak.depth_m,
                    peak.capsule.child.name(),
                    peak.capsule.region.label(),
                    depth_m.map_or_else(|| "none".to_owned(), |d| format!("{d:.3}")),
                    case.label(),
                ))
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RADII: TorsoRadii = TorsoRadii {
        abdomen: 0.13,
        chest: 0.14,
        collar: 0.09,
        clavicle: 0.07,
        pelvis: 0.12,
    };

    fn tuning() -> EyeInBodyTuning {
        EyeInBodyTuning {
            enter_depth_m: 0.03,
            release_depth_m: 0.01,
            dwell_s: 0.1,
            clear_s: 1.0,
            collar_radius_m: 0.09,
            clavicle_radius_m: 0.07,
            pelvis_radius_m: 0.12,
            stale_s: 0.25,
        }
    }

    /// An upright torso standing at the origin, facing -Z.
    fn upright() -> TorsoPoints {
        let mut points = [None; TorsoBone::COUNT];
        for (bone, point) in [
            (TorsoBone::Hips, Vec3::new(0.0, 1.0, 0.0)),
            (TorsoBone::Spine, Vec3::new(0.0, 1.1, 0.0)),
            (TorsoBone::Spine1, Vec3::new(0.0, 1.2, 0.0)),
            (TorsoBone::Spine2, Vec3::new(0.0, 1.3, 0.0)),
            (TorsoBone::Sternum, Vec3::new(0.0, 1.4, 0.0)),
            (TorsoBone::Neck, Vec3::new(0.0, 1.53, 0.0)),
            (TorsoBone::LeftShoulder, Vec3::new(-0.15, 1.45, 0.0)),
            (TorsoBone::LeftArm, Vec3::new(-0.2, 1.42, 0.0)),
            (TorsoBone::RightShoulder, Vec3::new(0.15, 1.45, 0.0)),
            (TorsoBone::RightArm, Vec3::new(0.2, 1.42, 0.0)),
            (TorsoBone::LeftUpLeg, Vec3::new(-0.1, 0.95, 0.0)),
            (TorsoBone::RightUpLeg, Vec3::new(0.1, 0.95, 0.0)),
        ] {
            points[bone.index()] = Some(point);
        }
        points
    }

    fn depth(depth_m: f32) -> Option<Depth> {
        Some(Depth {
            capsule: CAPSULES[3],
            depth_m,
        })
    }

    #[test]
    fn the_eyes_of_an_upright_body_are_outside_its_torso() {
        // The neck model hangs the eyes 7.5 cm up and 8.5 cm forward of a head 1.61 m up.
        let eyes = Vec3::new(0.0, 1.685, -0.085);
        let depth = torso_depth(&upright(), eyes, &RADII, false).unwrap();
        assert!(depth.depth_m < -0.05, "{depth:?}");
        assert_eq!(depth.capsule.region, Region::Collar);
    }

    #[test]
    fn an_eye_in_the_chest_is_as_deep_as_the_chest_is_wide_about_it() {
        let depth = torso_depth(&upright(), Vec3::new(0.0, 1.35, -0.06), &RADII, false).unwrap();
        assert_eq!(depth.capsule.region, Region::Chest);
        assert_eq!(depth.capsule.child, TorsoBone::Sternum);
        assert!((depth.depth_m - 0.08).abs() < 1e-5, "{depth:?}");
        // On the spine's line the eye is a whole radius in.
        let centre = torso_depth(&upright(), Vec3::new(0.0, 1.35, 0.0), &RADII, false).unwrap();
        assert!((centre.depth_m - 0.14).abs() < 1e-5);
    }

    #[test]
    fn missing_bones_drop_their_capsules_and_a_bad_eye_measures_nothing() {
        let mut points = upright();
        points[TorsoBone::Sternum.index()] = None;
        let depth = torso_depth(&points, Vec3::new(0.0, 1.35, -0.06), &RADII, false).unwrap();
        assert_ne!(depth.capsule.child, TorsoBone::Sternum);
        assert_ne!(depth.capsule.parent, TorsoBone::Sternum);
        assert!(torso_depth(&upright(), Vec3::NAN, &RADII, false).is_none());
        assert!(torso_depth(&[None; TorsoBone::COUNT], Vec3::ZERO, &RADII, false).is_none());
    }

    #[test]
    fn a_collar_the_hide_has_collapsed_holds_no_eye_and_the_chest_still_does() {
        // In the collar, 11 cm above the sternum.
        let collar = Vec3::new(0.0, 1.51, -0.03);
        let drawn = torso_depth(&upright(), collar, &RADII, false).unwrap();
        assert_eq!(drawn.capsule.region, Region::Collar);
        assert!(drawn.depth_m >= tuning().enter_depth_m, "{drawn:?}");
        let hidden = torso_depth(&upright(), collar, &RADII, true).unwrap();
        assert!(!hidden.capsule.region.collapses(), "{hidden:?}");
        assert!(hidden.depth_m < tuning().enter_depth_m, "{hidden:?}");
        // An eye in the chest is as deep in it whatever the hide does with the collar.
        let chest = Vec3::new(0.0, 1.35, -0.06);
        assert_eq!(
            torso_depth(&upright(), chest, &RADII, true),
            torso_depth(&upright(), chest, &RADII, false)
        );
    }

    #[test]
    fn the_capsules_name_each_bone_once_and_join_the_torso() {
        let mut names: Vec<&str> = TorsoBone::ALL.iter().map(|bone| bone.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), TorsoBone::COUNT);
        for (index, bone) in TorsoBone::ALL.iter().enumerate() {
            assert_eq!(bone.index(), index);
        }
        // Every bone ends or starts a capsule.
        for bone in TorsoBone::ALL {
            assert!(
                CAPSULES
                    .iter()
                    .any(|capsule| capsule.parent == bone || capsule.child == bone),
                "{bone:?}"
            );
        }
    }

    #[test]
    fn the_view_goes_dark_after_the_dwell_and_clears_past_the_release() {
        let tuning = tuning();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut blackout = Blackout::new();
        assert!(!blackout.step(depth(0.05), at(0), &tuning).dark);
        assert!(!blackout.step(depth(0.05), at(60), &tuning).dark);
        let on = blackout.step(depth(0.06), at(110), &tuning);
        assert!(on.dark);
        assert!(matches!(on.transition, Some(Transition::On { depth }) if depth.depth_m == 0.06));
        // Between the release and the entry it stays dark, and keeps the deepest.
        let held = blackout.step(depth(0.02), at(200), &tuning);
        assert!(held.dark && held.transition.is_none());
        blackout.step(depth(0.09), at(300), &tuning);
        let off = blackout.step(depth(0.005), at(400), &tuning);
        assert!(!off.dark);
        match off.transition {
            Some(Transition::Off {
                held_s,
                peak,
                depth_m,
            }) => {
                assert!((held_s - 0.29).abs() < 1e-3, "{held_s}");
                assert_eq!(peak.depth_m, 0.09);
                assert_eq!(depth_m, Some(0.005));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_graze_shorter_than_the_dwell_never_darkens() {
        let tuning = tuning();
        let start = Instant::now();
        let mut blackout = Blackout::new();
        for (ms, depth_m) in [(0, 0.05), (40, 0.07), (80, 0.02), (120, 0.05), (160, -0.1)] {
            let step = blackout.step(depth(depth_m), start + Duration::from_millis(ms), &tuning);
            assert!(!step.dark && step.transition.is_none(), "{ms}");
        }
    }

    /// The blackouts of an eye whose depth at each time `at` gives, over `seconds` with ticks `dt`
    /// apart: when each began, seconds.
    fn blackouts(at: impl Fn(f32) -> f32, seconds: f32, dt: f32) -> Vec<f32> {
        let tuning = tuning();
        let start = Instant::now();
        let mut blackout = Blackout::new();
        let mut began = vec![];
        for tick in 0..(seconds / dt).round() as u32 {
            let t = tick as f32 * dt;
            let step = blackout.step(depth(at(t)), start + Duration::from_secs_f32(t), &tuning);
            if matches!(step.transition, Some(Transition::On { .. })) {
                began.push(t);
            }
        }
        began
    }

    #[test]
    fn an_eye_that_dips_in_and_out_of_a_tumbling_body_does_not_pulse_the_view() {
        // Four dips a second, each longer than the dwell, as a tumble's eye makes.
        let dips = |t: f32| {
            if t.fract() * 4.0 % 1.0 < 0.7 {
                0.05
            } else {
                0.0
            }
        };
        let began = blackouts(dips, 4.0, 1.0 / 30.0);
        assert!(began.len() <= 4, "{began:?}");
        assert!(
            began.windows(2).all(|w| w[1] - w[0] >= tuning().clear_s),
            "{began:?}"
        );
        // An eye that goes in as the view clears and stays is dark once the clear time is over.
        let stays = |t: f32| if (0.4..0.5).contains(&t) { 0.0 } else { 0.05 };
        let began = blackouts(stays, 3.0, 1.0 / 30.0);
        assert_eq!(began.len(), 2, "{began:?}");
        assert!((began[1] - 1.4).abs() < 0.1, "{began:?}");
    }

    #[test]
    fn in_slow_motion_a_blackout_holds_from_tick_to_tick() {
        // A death runs at a tenth of the game's speed, and its ticks come a third of a second apart.
        let slow = TimeScale::new(0.1);
        let tick = Duration::from_secs_f32(1.0 / 3.0);
        let stale_s = LOCOMOTION.get().eye_in_body.stale_s;
        let at = Stamp::from_nanos(5_000_000_000);
        let next = at + tick;
        assert!(current_for(stale_s, slow, slow).holds(at, next));
        // Into the slow motion and out of it, whichever side the measure was made on.
        assert!(current_for(stale_s, TimeScale::REAL, slow).holds(at, next));
        assert!(current_for(stale_s, slow, TimeScale::REAL).holds(at, next));
        // At full speed the same gap is a measure that stopped, and faster than it no shorter.
        assert!(!current_for(stale_s, TimeScale::REAL, TimeScale::REAL).holds(at, next));
        let fast = TimeScale::new(4.0);
        assert_eq!(
            current_for(stale_s, fast, fast),
            current_for(stale_s, TimeScale::REAL, TimeScale::REAL)
        );
        // The dwell takes two deep ticks, so one that grazes the body does not darken it.
        let graze = |t: f32| if (0.3..0.5).contains(&t) { 0.05 } else { -0.05 };
        assert!(blackouts(graze, 3.0, 1.0 / 3.0).is_empty());
        let stays = |t: f32| if t > 0.3 { 0.05 } else { -0.05 };
        assert_eq!(blackouts(stays, 3.0, 1.0 / 3.0).len(), 1);
    }

    #[test]
    fn a_lost_measure_or_the_switch_clears_the_view() {
        let mut tuning = tuning();
        tuning.dwell_s = 0.0;
        let now = Instant::now();
        let mut blackout = Blackout::new();
        assert!(blackout.step(depth(0.04), now, &tuning).dark);
        let off = blackout.step(None, now, &tuning);
        assert!(!off.dark);
        assert!(matches!(
            off.transition,
            Some(Transition::Off { depth_m: None, .. })
        ));
        assert!(!blackout.step(depth(f32::NAN), now, &tuning).dark);
    }
}
