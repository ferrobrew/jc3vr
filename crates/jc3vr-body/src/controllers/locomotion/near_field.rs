//! The near-field hide and diagnostic: when the camera's eye comes inside Rico's body, the colour
//! passes collapse the neck, clavicles, upper chest, and harness with the head, and the session log
//! and the tracking recording name the joint the eye is near.
//!
//! The post-solve head override ([`crate::hooks::character::head`]) reads the torso joints from the
//! solved pose each tick and feeds their distances to the eye into [`NearField`]. The render block
//! receives the near-field collapse bone indices through
//! [`jc3vr_view::hooks::graphics_engine::player_draw::publish_near_field_bones`] and collapses them
//! only in the colour passes, keeping the full body in the shadow passes, as it does for the head.
//!
//! The diagnostic fires when the eye comes within `near_field.diagnostic_m` of a torso joint, on
//! entering that range, when the nearest joint or the body's state changes, and once per
//! `near_field.repeat_s` while it stays there. It carries the hand-over table's case and the body's
//! rule state. The hide has its own hysteresis at `near_field.hide_m` and `near_field.release_m`,
//! and the log and the recording note each time it goes on (with the joint that set it off and how
//! many of the collapse bones the skeleton has) and off (with how long it lasted).
//!
//! The same tick measures how deep the eye is inside the torso, for the blackout
//! ([`crate::controllers::locomotion::eye_in_body`]).

use std::time::Instant;

use glam::{Mat4, Vec3};
use jc3vr_core::hooks::in_gameplay;
use jc3vr_view::hooks::graphics_engine::player_draw;

use crate::{
    controllers::{
        body::procedural::{authority::Case, published_status},
        locomotion::{
            eye_in_body::{self, Measure},
            tuning::{LOCOMOTION, NearFieldTuning},
        },
        telemetry::report,
    },
    hooks::character::pose::LivePose,
};

/// A torso joint the near-field diagnostic measures the eye against.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Joint {
    Hips,
    Spine,
    Spine1,
    Spine2,
    Sternum,
    Neck,
    LeftShoulder,
    RightShoulder,
}

impl Joint {
    /// Every joint, the same set the camera-in-the-body measure uses.
    pub(crate) const ALL: [Self; 8] = [
        Self::Hips,
        Self::Spine,
        Self::Spine1,
        Self::Spine2,
        Self::Sternum,
        Self::Neck,
        Self::LeftShoulder,
        Self::RightShoulder,
    ];

    /// The joint's skeleton bone name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Hips => "Hips",
            Self::Spine => "Spine",
            Self::Spine1 => "Spine1",
            Self::Spine2 => "Spine2",
            Self::Sternum => "Sternum",
            Self::Neck => "Neck",
            Self::LeftShoulder => "LeftShoulder",
            Self::RightShoulder => "RightShoulder",
        }
    }

    /// Whether the eye coming this close hides the near-field bones: the neck, the clavicles, and
    /// the upper chest. The lower spine and the hips stay drawn.
    pub(crate) const fn hides_near_field(self) -> bool {
        matches!(
            self,
            Self::Spine2 | Self::Sternum | Self::Neck | Self::LeftShoulder | Self::RightShoulder
        )
    }
}

/// The bones the near-field hide collapses in the colour passes besides the head and face: the
/// upper torso's joints, the chest's skinning helpers, and the harness and pack.
pub(crate) const COLLAPSE_BONES: &[&str] = &[
    "Spine2",
    "Sternum",
    "Neck",
    "LeftShoulder",
    "RightShoulder",
    "df_LeftChestA01",
    "df_RightChestA01",
    "df_LeftLatA01",
    "df_RightLatA01",
    "df_LeftScapulaA01",
    "df_RightScapulaA01",
    "df_LeftTrapA01",
    "df_RightTrapA01",
    "df_LeftUnderArmA01",
    "df_RightUnderArmA01",
    "df_LeftArmFoldA01",
    "df_RightArmFoldA01",
    "sm_UprBackHarness",
    "sm_BackAttachParent",
    "sm_LeftShoulderHarnessA01",
    "sm_LeftShoulderHarnessHook",
    "sm_RightShoulderHarnessA01",
    "sm_LeftCollarA01",
    "sm_RightCollarA01",
    "sm_BackCollarA01",
    "sm_NecklaceA01",
    "sm_NecklaceA02",
    "sm_LeftFrontUprHarnessA01",
    "sm_LeftFrontLwrHarnessA01",
    "sm_LeftFrontLwrHarnessA02",
    "sm_LeftFrontLwrHarnessA03",
    "sm_RightFrontUprHarnessA01",
    "sm_RightFrontLwrHarnessA01",
    "sm_RightFrontLwrHarnessA02",
    "sm_RightFrontLwrHarnessA03",
    "sm_LwrBackHarness",
    "sm_LeftFrontLwrHarnessB01",
    "sm_RightFrontLwrHarnessB01",
    "sm_LeftBackLwrHarnessA01",
    "sm_LeftBackLwrHarnessA02",
    "sm_LeftBackLwrHarnessA03",
    "sm_RightBackLwrHarnessA01",
    "sm_RightBackLwrHarnessA02",
    "sm_RightBackLwrHarnessA03",
    "sm_LeftSideLwrHarness",
    "sm_RightSideLwrHarness",
];

/// What the near-field diagnostic records when it fires.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Notice {
    pub joint: Joint,
    pub distance_m: f32,
    pub case: Option<Case>,
    pub rule_state: Option<u32>,
}

/// A change of the near-field hide this tick.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Transition {
    /// The hide went on: the eye came within `near_field.hide_m` of the hiding joint `joint`.
    On { joint: Joint, distance_m: f32 },
    /// The hide went off after `held_s` seconds, with the nearest hiding joint at `distance_m`
    /// (`None` when no hiding joint could be measured).
    Off {
        held_s: f32,
        distance_m: Option<f32>,
    },
}

/// What one tick of the near-field state decided.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Step {
    /// Whether the colour passes collapse the near-field bones this tick.
    pub hidden: bool,
    /// The hide's change this tick, if it changed.
    pub transition: Option<Transition>,
    /// A diagnostic to report this tick.
    pub notice: Option<Notice>,
}

/// The near-field hide's hysteresis and the diagnostic's throttle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct NearField {
    hidden: bool,
    /// When the hide last went on, while it is on.
    hidden_since: Option<Instant>,
    reported: bool,
    joint: Option<Joint>,
    case: Option<Case>,
    rule_state: Option<u32>,
    last: Option<Instant>,
}

impl NearField {
    pub(crate) const fn new() -> Self {
        Self {
            hidden: false,
            hidden_since: None,
            reported: false,
            joint: None,
            case: None,
            rule_state: None,
            last: None,
        }
    }

    /// Fold in one tick: the nearest diagnostic joint and its distance, the nearest hiding joint
    /// and its distance, the hand-over case, the rule state, and the tick's time.
    pub(crate) fn step(
        &mut self,
        nearest: Option<(Joint, f32)>,
        hiding: Option<(Joint, f32)>,
        case: Option<Case>,
        rule_state: Option<u32>,
        now: Instant,
        tuning: &NearFieldTuning,
    ) -> Step {
        let hiding = hiding.filter(|(_, d)| d.is_finite());
        let hide_distance_m = hiding.map(|(_, d)| d);
        let was = self.hidden;
        self.hidden = if was {
            hide_distance_m.is_some_and(|d| d < tuning.release_m)
        } else {
            hide_distance_m.is_some_and(|d| d <= tuning.hide_m)
        };
        let transition = match (was, self.hidden, hiding) {
            (false, true, Some((joint, distance_m))) => {
                self.hidden_since = Some(now);
                Some(Transition::On { joint, distance_m })
            }
            (true, false, _) => Some(Transition::Off {
                held_s: self.hidden_since.take().map_or(0.0, |since| {
                    now.saturating_duration_since(since).as_secs_f32()
                }),
                distance_m: hide_distance_m,
            }),
            _ => None,
        };
        let near = nearest.filter(|(_, d)| d.is_finite() && *d <= tuning.diagnostic_m);
        if near.is_none() {
            self.reported = false;
        }
        let notice = near.and_then(|(joint, distance_m)| {
            let changed = !self.reported
                || self.joint != Some(joint)
                || self.case != case
                || self.rule_state != rule_state;
            let due = self.last.is_none_or(|last| {
                now.saturating_duration_since(last).as_secs_f32() >= tuning.repeat_s
            });
            if changed || due {
                self.reported = true;
                self.joint = Some(joint);
                self.case = case;
                self.rule_state = rule_state;
                self.last = Some(now);
                Some(Notice {
                    joint,
                    distance_m,
                    case,
                    rule_state,
                })
            } else {
                None
            }
        });
        Step {
            hidden: self.hidden,
            transition,
            notice,
        }
    }
}

/// The state between ticks.
static STATE: parking_lot::Mutex<NearField> = parking_lot::Mutex::new(NearField::new());

/// Read the torso joints from `pose`, update the near-field hide and diagnostic, publish this
/// tick's near-field collapse bones, and update the blackout of an eye inside the body.
pub(crate) fn update(
    pose: &LivePose<'_>,
    character_world: Mat4,
    eye: Vec3,
    rule_state: Option<u32>,
) {
    let nearest = measure(pose, character_world, eye);
    let case = published_status().case;
    let step = STATE.lock().step(
        nearest.any,
        nearest.hiding,
        Some(case),
        rule_state,
        Instant::now(),
        &LOCOMOTION.get().near_field,
    );
    let collapsed = publish(pose, step.hidden);
    let gameplay = in_gameplay();
    // SAFETY: the character's pose update runs in the game's own.
    unsafe {
        eye_in_body::update(Measure {
            pose,
            character_world,
            eye,
            hidden: step.hidden,
            case,
            rule_state,
            gameplay,
        });
    }
    if !gameplay {
        return;
    }
    if let Some(transition) = step.transition {
        report_transition(transition, collapsed, case, rule_state);
    }
    if let Some(notice) = step.notice {
        report(
            "near field",
            None,
            "the camera's eye is near Rico's body",
            || {
                Some(format!(
                    "joint={} distance_m={:.3} case={} rule_state={}",
                    notice.joint.name(),
                    notice.distance_m,
                    notice.case.map_or("none", Case::label),
                    notice
                        .rule_state
                        .map_or_else(|| "none".to_owned(), |state| format!("{state:#010x}")),
                ))
            },
        );
    }
}

/// Note a change of the hide in the log and the recording: what set it off, or how long it lasted,
/// with how many of the collapse bones the skeleton resolved, the case, and the rule state.
fn report_transition(
    transition: Transition,
    collapsed: usize,
    case: Case,
    rule_state: Option<u32>,
) {
    let rule_state = rule_state.map_or_else(|| "none".to_owned(), |state| format!("{state:#010x}"));
    match transition {
        Transition::On { joint, distance_m } => {
            report("near field", None, "the near-field hide is on", || {
                Some(format!(
                    "joint={} distance_m={distance_m:.3} bones={collapsed} of {} case={} \
                     rule_state={rule_state}",
                    joint.name(),
                    COLLAPSE_BONES.len(),
                    case.label(),
                ))
            });
        }
        Transition::Off { held_s, distance_m } => {
            report("near field", None, "the near-field hide is off", || {
                Some(format!(
                    "held_s={held_s:.2} distance_m={} case={} rule_state={rule_state}",
                    distance_m.map_or_else(|| "none".to_owned(), |d| format!("{d:.3}")),
                    case.label(),
                ))
            });
        }
    }
}

/// The torso joints nearest the eye, with their distances, metres.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
struct Nearest {
    /// The nearest of every joint the diagnostic measures.
    any: Option<(Joint, f32)>,
    /// The nearest of the joints that hide the near-field bones.
    hiding: Option<(Joint, f32)>,
}

/// The nearest diagnostic joint and the nearest hiding joint, both in world space, with their
/// distances from `eye`. Joints missing from the skeleton are skipped.
fn measure(pose: &LivePose<'_>, character_world: Mat4, eye: Vec3) -> Nearest {
    let mut nearest: Option<(Joint, f32)> = None;
    let mut hide: Option<(Joint, f32)> = None;
    for joint in Joint::ALL {
        let Some(index) = pose.named(joint.name().as_bytes()) else {
            continue;
        };
        let Some(joint_pose) = pose.read(index) else {
            continue;
        };
        let position = Vec3::from_array(joint_pose.m_Translation.data);
        let distance = character_world.transform_point3(position).distance(eye);
        if !distance.is_finite() {
            continue;
        }
        if nearest.is_none_or(|(_, best)| distance < best) {
            nearest = Some((joint, distance));
        }
        if joint.hides_near_field() && hide.is_none_or(|(_, best)| distance < best) {
            hide = Some((joint, distance));
        }
    }
    Nearest {
        any: nearest,
        hiding: hide,
    }
}

/// Publish this tick's near-field collapse bones: the ones the skeleton has while `hidden`, none
/// otherwise. How many were published.
fn publish(pose: &LivePose<'_>, hidden: bool) -> usize {
    if !hidden {
        player_draw::publish_near_field_bones(&[]);
        return 0;
    }
    let mut indices = [u32::MAX; COLLAPSE_BONES.len()];
    let mut resolved = 0;
    for (slot, name) in indices.iter_mut().zip(COLLAPSE_BONES) {
        if let Some(index) = pose.named(name.as_bytes()) {
            *slot = index;
            resolved += 1;
        }
    }
    player_draw::publish_near_field_bones(&indices);
    resolved
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn tuning() -> NearFieldTuning {
        NearFieldTuning {
            hide_m: 0.12,
            release_m: 0.14,
            diagnostic_m: 0.10,
            repeat_s: 1.0,
        }
    }

    #[test]
    fn the_hide_enters_at_hide_and_leaves_at_release() {
        let mut state = NearField::new();
        let now = Instant::now();
        let tuning = tuning();
        let mut step = |distance: Option<f32>| {
            let hiding = distance.map(|d| (Joint::Neck, d));
            state.step(None, hiding, None, None, now, &tuning).hidden
        };
        assert!(!step(Some(0.13)));
        assert!(step(Some(0.12)));
        assert!(
            step(Some(0.13)),
            "the hide holds until the release distance"
        );
        assert!(!step(Some(0.14)));
        assert!(!step(Some(f32::NAN)));
        assert!(!step(None));
        // Only the upper torso's joints hide the near-field bones.
        for joint in Joint::ALL {
            let hides = joint.hides_near_field();
            assert_eq!(
                hides,
                matches!(
                    joint,
                    Joint::Spine2
                        | Joint::Sternum
                        | Joint::Neck
                        | Joint::LeftShoulder
                        | Joint::RightShoulder
                ),
                "{joint:?}"
            );
        }
    }

    #[test]
    fn the_diagnostic_reports_on_entry_change_and_repeat() {
        let mut state = NearField::new();
        let start = Instant::now();
        let tuning = tuning();
        let mut step = |nearest, case, rule_state, elapsed_ms| {
            state.step(
                nearest,
                nearest,
                case,
                rule_state,
                start + Duration::from_millis(elapsed_ms),
                &tuning,
            )
        };
        let first = step(Some((Joint::Neck, 0.06)), Some(Case::OnFoot), Some(1), 0);
        assert_eq!(first.notice.map(|notice| notice.joint), Some(Joint::Neck));
        let quiet = step(Some((Joint::Neck, 0.07)), Some(Case::OnFoot), Some(1), 100);
        assert!(quiet.notice.is_none(), "no repeat within repeat_s");
        let joint = step(
            Some((Joint::Sternum, 0.08)),
            Some(Case::OnFoot),
            Some(1),
            200,
        );
        assert_eq!(
            joint.notice.map(|notice| notice.joint),
            Some(Joint::Sternum)
        );
        let case = step(
            Some((Joint::Sternum, 0.08)),
            Some(Case::Ragdoll),
            Some(1),
            300,
        );
        assert!(case.notice.is_some(), "a case change reports");
        let rule = step(
            Some((Joint::Sternum, 0.08)),
            Some(Case::Ragdoll),
            Some(2),
            400,
        );
        assert!(rule.notice.is_some(), "a rule-state change reports");
        let repeat = step(
            Some((Joint::Sternum, 0.08)),
            Some(Case::Ragdoll),
            Some(2),
            1400,
        );
        assert!(repeat.notice.is_some(), "it repeats after repeat_s");
        let far = step(
            Some((Joint::Sternum, 0.2)),
            Some(Case::Ragdoll),
            Some(2),
            1500,
        );
        assert!(far.notice.is_none());
        let back = step(
            Some((Joint::Sternum, 0.06)),
            Some(Case::Ragdoll),
            Some(2),
            1600,
        );
        assert!(back.notice.is_some(), "leaving resets the episode");
    }

    #[test]
    fn the_hide_reports_going_on_and_off_once_each() {
        let mut state = NearField::new();
        let start = Instant::now();
        let tuning = tuning();
        let mut step = |hiding: Option<(Joint, f32)>, elapsed_ms| {
            state
                .step(
                    None,
                    hiding,
                    Some(Case::Ragdoll),
                    None,
                    start + Duration::from_millis(elapsed_ms),
                    &tuning,
                )
                .transition
        };
        assert_eq!(step(Some((Joint::Neck, 0.2)), 0), None);
        assert_eq!(
            step(Some((Joint::LeftShoulder, 0.05)), 100),
            Some(Transition::On {
                joint: Joint::LeftShoulder,
                distance_m: 0.05
            })
        );
        assert_eq!(step(Some((Joint::Neck, 0.13)), 200), None, "still on");
        assert_eq!(
            step(Some((Joint::Neck, 0.2)), 850),
            Some(Transition::Off {
                held_s: 0.75,
                distance_m: Some(0.2)
            })
        );
        assert_eq!(step(None, 900), None, "already off");
        // A joint the skeleton lacks leaves the hide off, and a hide that loses its joints goes
        // off.
        assert!(step(Some((Joint::Neck, f32::NAN)), 950).is_none());
        assert!(step(Some((Joint::Neck, 0.05)), 1000).is_some());
        assert_eq!(
            step(None, 1500),
            Some(Transition::Off {
                held_s: 0.5,
                distance_m: None
            })
        );
    }

    #[test]
    fn the_collapse_set_is_unique() {
        let mut names: Vec<&str> = COLLAPSE_BONES.to_vec();
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
        let mut joints: Vec<&str> = Joint::ALL.iter().map(|joint| joint.name()).collect();
        joints.sort_unstable();
        joints.dedup();
        assert_eq!(joints.len(), Joint::ALL.len());
    }
}
