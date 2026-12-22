//! What the `MAIN` solve made of the IK body's targets, read at the end of the pose-finalization
//! pass: the step the solve ran at, and how far the solved hips and ankles stand from the targets
//! the IK body queued. The feet the stick gait's stepper plants are measured apart from the standing
//! body's: each stands for a third of a second, too short for the standing body's own warning, so
//! the gait counts their misses in its summary.
//!
//! The pass's step does not outlive the solve ([`HumanIK::ResetSolveStep`]), and the post-solve
//! target lists no longer hold a target its supplier stopped queuing ([`HumanIK::ClearTargets`]),
//! so the pre-solve hook latches the actual step just before the solve ([`latch_solve_step`]) for
//! the check and the recording event after it.

use std::time::Duration;

use body_rig::math::Side;
use glam::Vec3;
use jc3gi::{
    animation::ik::{HumanIK, SolveStep},
    character::character::{Character, Joint},
};
use jc3vr_core::published::Stamp;
use jc3vr_view::recorder::{events, events::EventKind};
use tracking_format::event::{EstimateSample, IkBodySample, IkFootSample, IkWeightsSample, Label};

use crate::controllers::{
    body::{
        estimator,
        ik_body::{
            STATE,
            gate::{FootLabel, GateTick, IkStatus},
            tuning::IK_BODY,
        },
    },
    telemetry::report,
};

/// A pass's solve step, as the solver holds it: a raw [`SolveStep`] value, read from the pass
/// without assuming it is one of the enum's.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct PassStep(i32);

impl PassStep {
    pub const UNDEFINED: Self = Self(SolveStep::UNDEFINED as i32);

    /// The step `raw` names.
    pub const fn from_raw(raw: i32) -> Self {
        Self(raw)
    }

    /// The readout's and the log's name for the step.
    pub fn label(self) -> &'static str {
        match self.0 {
            v if v == SolveStep::UNDEFINED as i32 => "undefined",
            v if v == SolveStep::SPINE_ONLY as i32 => "spine",
            v if v == SolveStep::SPINE_HEAD_ONLY as i32 => "spine and head",
            v if v == SolveStep::RIGHT_ARM as i32 => "right arm",
            v if v == SolveStep::LEFT_ARM as i32 => "left arm",
            v if v == SolveStep::ARMS as i32 => "arms",
            v if v == SolveStep::SPINE_HEAD_LOWER_BODY as i32 => "spine, head, and lower body",
            v if v == SolveStep::UPPER_BODY as i32 => "upper body",
            v if v == SolveStep::FULL_BODY_NO_PULL as i32 => "full body without pull",
            v if v == SolveStep::FULL_BODY as i32 => "full body",
            _ => "unknown",
        }
    }

    /// Whether the solve at this step moves the lower body: whether its solver mask holds the bits
    /// [`SolveStep::SPINE_HEAD_LOWER_BODY`]'s adds over [`SolveStep::SPINE_HEAD_ONLY`]'s.
    pub fn solves_legs(self) -> bool {
        let legs = HumanIK::HIK_SOLVING_STEP_SPINE_HEAD_LOWER_BODY
            & !HumanIK::HIK_SOLVING_STEP_SPINE_HEAD_ONLY;
        self.mask() & legs == legs
    }

    /// The Autodesk solver mask [`HumanIK::Solve`] sets for the step: none for one it sets none
    /// for.
    fn mask(self) -> i32 {
        match self.0 {
            v if v == SolveStep::SPINE_ONLY as i32 => HumanIK::HIK_SOLVING_STEP_SPINE_ONLY,
            v if v == SolveStep::SPINE_HEAD_ONLY as i32 => {
                HumanIK::HIK_SOLVING_STEP_SPINE_HEAD_ONLY
            }
            v if v == SolveStep::RIGHT_ARM as i32 => HumanIK::HIK_SOLVING_STEP_RIGHT_ARM,
            v if v == SolveStep::LEFT_ARM as i32 => HumanIK::HIK_SOLVING_STEP_LEFT_ARM,
            v if v == SolveStep::ARMS as i32 => HumanIK::HIK_SOLVING_STEP_ARMS,
            v if v == SolveStep::SPINE_HEAD_LOWER_BODY as i32 => {
                HumanIK::HIK_SOLVING_STEP_SPINE_HEAD_LOWER_BODY
            }
            v if v == SolveStep::UPPER_BODY as i32 => HumanIK::HIK_SOLVING_STEP_UPPER_BODY,
            v if v == SolveStep::FULL_BODY_NO_PULL as i32 => {
                HumanIK::HIK_SOLVING_STEP_FULL_BODY_NO_PULL
            }
            v if v == SolveStep::FULL_BODY as i32 => HumanIK::HIK_SOLVING_STEP_FULL_BODY,
            _ => 0,
        }
    }
}

/// Latch the `MAIN` pass's effective solve step, read just before its solve, for the check and
/// the recording event after it.
pub(crate) fn latch_solve_step(raw: i32) {
    STATE.lock().latch_step(raw);
}

/// A target the IK body queued, in model space, with the skeleton bone it moves.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct AppliedTarget {
    pub bone: u32,
    pub at: Vec3,
}

/// The targets the IK body queued on a pass, for the check after its solve.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct Applied {
    pub hips: Option<AppliedTarget>,
    pub ankles: [Option<AppliedTarget>; 2],
    /// Whether each ankle's target is a planted foot's at the standing body's full weight: the
    /// ankles the check holds to their targets.
    pub planted: [bool; 2],
    /// Whether each ankle's target is one the stick gait's stepper has planted at full weight, and
    /// how far that target stands from its hip as a share of the leg.
    pub stepped: [bool; 2],
    pub stretch: [f32; 2],
}

impl Applied {
    /// Whether the IK body asked anything of the legs or the pelvis.
    fn holds_legs(&self) -> bool {
        self.hips.is_some() || self.ankles.iter().any(Option::is_some)
    }
}

/// How the solves have met the planted ankles' targets, for one log line when a foot starts to miss
/// and one when it stops, and one when the solve starts and stops leaving out the legs.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub(crate) struct SolveCheck {
    /// Since when each planted ankle has stood off its target, and the most it has.
    off: [Option<Miss>; 2],
    /// Whether the last solve left out the legs the IK body held.
    legs_left_out: bool,
}

/// A planted ankle's stretch off its target.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Miss {
    since: Stamp,
    worst_m: f32,
    /// Whether the stretch has lasted long enough to be reported.
    reported: bool,
}

/// What a solve's check found worth a log line.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Finding {
    /// The solve left out the legs the IK body held, at `step`.
    LegsLeftOut { step: PassStep },
    /// The solve takes the legs again.
    LegsBack { step: PassStep },
    /// A planted ankle has stood `gap_m` off its target for `held`.
    Missing {
        side: Side,
        gap_m: f32,
        held: Duration,
    },
    /// A planted ankle reached its target again after a reported miss of `held`, at worst
    /// `worst_m`.
    Reached {
        side: Side,
        held: Duration,
        worst_m: f32,
    },
}

impl SolveCheck {
    pub(crate) const fn new() -> Self {
        Self {
            off: [None; 2],
            legs_left_out: false,
        }
    }

    /// Note one solve at `now`: the step it ran at, whether the IK body held the legs, each
    /// planted ankle's gap from its target (`None` for an ankle not held planted), and the
    /// tolerance. Returns what is worth logging.
    pub(crate) fn note(
        &mut self,
        step: PassStep,
        holds_legs: bool,
        planted_gaps: [Option<f32>; 2],
        tolerance: &GapTolerance,
        now: Stamp,
    ) -> Vec<Finding> {
        let mut findings = Vec::new();
        let left_out = holds_legs && !step.solves_legs();
        if left_out != self.legs_left_out {
            self.legs_left_out = left_out;
            findings.push(if left_out {
                Finding::LegsLeftOut { step }
            } else {
                Finding::LegsBack { step }
            });
        }
        for side in Side::BOTH {
            let missing = planted_gaps[side.index()].filter(|gap| *gap > tolerance.gap_m);
            match (missing, &mut self.off[side.index()]) {
                (Some(gap), Some(miss)) => {
                    miss.worst_m = miss.worst_m.max(gap);
                    let held = now.saturating_duration_since(miss.since);
                    if !miss.reported && held >= tolerance.hold {
                        miss.reported = true;
                        findings.push(Finding::Missing {
                            side,
                            gap_m: gap,
                            held,
                        });
                    }
                }
                (Some(gap), off @ None) => {
                    *off = Some(Miss {
                        since: now,
                        worst_m: gap,
                        reported: false,
                    });
                }
                (None, off) => {
                    if let Some(miss) = off.take()
                        && miss.reported
                    {
                        findings.push(Finding::Reached {
                            side,
                            held: now.saturating_duration_since(miss.since),
                            worst_m: miss.worst_m,
                        });
                    }
                }
            }
        }
        findings
    }
}

/// How far a planted ankle may stand off its target after the solve, and for how long, before the
/// log reports it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct GapTolerance {
    pub gap_m: f32,
    pub hold: Duration,
}

/// Check the `MAIN` solve of the local player's pass against the targets the IK body queued on it,
/// publish the step and the gaps on the IK body's status, and log what the check finds. Called at
/// the end of the pass.
///
/// # Safety
///
/// `character` must be the live local character at the end of its pose-finalization pass, on the
/// thread running it.
pub(crate) unsafe fn after_solve(character: &mut Character) {
    let (applied, tick, latched_step) = {
        let mut state = STATE.lock();
        state.take_pass()
    };
    if applied.is_none() && tick.is_none() {
        return;
    }
    let step = applied.and(latched_step);
    let controller = unsafe { character.m_AnimatedModel.m_AnimationController.as_mut() };
    let mut gaps = None;
    if let (Some(targets), Some(controller)) = (applied, controller) {
        let mut gap = |target: Option<AppliedTarget>| {
            target.and_then(|target| {
                let mut joint = Joint::default();
                unsafe { controller.GetJoint(target.bone, &mut joint) };
                let gap = Vec3::from_array(joint.m_Translation.data).distance(target.at);
                gap.is_finite().then_some(gap)
            })
        };
        gaps = Some((gap(targets.hips), targets.ankles.map(&mut gap)));
    }
    let (hips, ankles) = gaps.unwrap_or((None, [None; 2]));
    let check = &IK_BODY.get().check;
    let tolerance = GapTolerance {
        gap_m: check.ankle_gap_m,
        hold: Duration::from_secs_f32(check.ankle_gap_s),
    };
    let planted_gaps = [0, 1].map(|i| ankles[i].filter(|_| applied.is_some_and(|a| a.planted[i])));
    let stepped_gaps = [0, 1].map(|i| ankles[i].filter(|_| applied.is_some_and(|a| a.stepped[i])));
    let findings = {
        let mut state = STATE.lock();
        let state = &mut *state;
        if let (Some(targets), Some(step), Some(_)) = (applied, step, gaps) {
            state.status.solve_step = Some(step);
            state.status.hips_gap_m = hips;
            state.status.ankle_gap_m = ankles;
            state
                .gait
                .note_solve(stepped_gaps, targets.stretch, check.ankle_gap_m);
            if state.in_idle {
                let episode = &mut state.episode;
                episode.worst_hips_gap_m = episode.worst_hips_gap_m.max(hips.unwrap_or(0.0));
                for gap in planted_gaps.into_iter().flatten() {
                    episode.worst_ankle_gap_m = episode.worst_ankle_gap_m.max(gap);
                }
            }
            state.check.note(
                step,
                targets.holds_legs(),
                planted_gaps,
                &tolerance,
                Stamp::now(),
            )
        } else {
            Vec::new()
        }
    };
    for finding in findings {
        log(finding);
    }
    if let Some(tick) = tick {
        let status = STATE.lock().status;
        let step = step.map(|step| step.label());
        events::note_with(|| {
            EventKind::IkBody(Box::new(sample(status, tick, applied, step, hips, ankles)))
        });
    }
}

/// Build the IK body's recording event from the gate's status and snapshot, the targets it
/// applied, the solve's step and gaps, and the latest estimate.
fn sample(
    status: IkStatus,
    tick: GateTick,
    applied: Option<Applied>,
    step: Option<&'static str>,
    hips_gap_m: Option<f32>,
    ankle_gap_m: [Option<f32>; 2],
) -> IkBodySample {
    let estimate = estimator::latest().map(|estimate| EstimateSample {
        pelvis_yaw: estimate.pelvis_yaw,
        chest_yaw: estimate.chest_yaw,
        age_s: estimate.age.as_secs_f32(),
        readback_s: estimate.readback.as_secs_f32(),
        stale: estimate.stale(),
        posture: Label::Borrowed(estimate.posture.label()),
    });
    let feet = [0, 1].map(|i| {
        let contact = match status.feet[i] {
            FootLabel::None => "none",
            FootLabel::Planted => "planted",
            FootLabel::Swinging => "swinging",
            FootLabel::Unsupported => "unsupported",
        };
        IkFootSample {
            contact: Label::Borrowed(contact),
            planted: applied.is_some_and(|a| a.planted[i]),
            braced: status.braced[i],
            target: tick.feet[i],
        }
    });
    IkBodySample {
        state: Label::Borrowed(status.state.label()),
        stand_down: status
            .stand_down
            .map(|reason| Label::Borrowed(reason.label())),
        case: Label::Borrowed(status.case.label()),
        weights: IkWeightsSample {
            pelvis_position: status.weights.pelvis_position,
            pelvis_orientation: status.weights.pelvis_orientation,
            spine: status.weights.spine,
            feet: status.weights.feet,
            air_legs: status.weights.air_legs,
        },
        source: Label::Borrowed(status.source.label()),
        estimate_weight: tick.estimate_weight,
        fk_pelvis: tick.fk_pelvis,
        seeded_hips: tick.seeded_hips,
        hips_moved_m: status.hips_moved_m,
        hips_held_deg: status.hips_held_deg,
        pelvis_drop_m: status.pelvis_drop_m,
        feet,
        targets_queued: u32::try_from(status.targets_queued).unwrap_or(u32::MAX),
        hips_target: applied.and_then(|a| a.hips).map(|target| target.at),
        ankle_targets: [0, 1].map(|i| applied.and_then(|a| a.ankles[i]).map(|t| t.at)),
        solve_step: step.map(Label::Borrowed),
        hips_gap_m,
        ankle_gap_m,
        estimate,
        on_moving_support: status.on_moving_support,
    }
}

fn log(finding: Finding) {
    match finding {
        Finding::LegsLeftOut { step } => {
            report("ik body", None, "the solve leaves out the legs", || {
                Some(format!("the MAIN pass solved at {}", step.label()))
            });
        }
        Finding::LegsBack { step } => {
            report("ik body", None, "the solve takes the legs again", || {
                Some(format!("the MAIN pass solved at {}", step.label()))
            });
        }
        Finding::Missing { side, gap_m, held } => {
            report("ik body", None, "a planted foot misses its target", || {
                Some(format!(
                    "{} ankle {gap_m:.3} m off for {:.2} s",
                    side.label(),
                    held.as_secs_f32()
                ))
            });
        }
        Finding::Reached {
            side,
            held,
            worst_m,
        } => {
            report(
                "ik body",
                None,
                "a planted foot reaches its target again",
                || {
                    Some(format!(
                        "{} ankle after {:.2} s off, at worst {worst_m:.3} m",
                        side.label(),
                        held.as_secs_f32()
                    ))
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controllers::body::ik_body::gate::GateState;

    fn step(step: SolveStep) -> PassStep {
        PassStep(step as i32)
    }

    #[test]
    fn the_solve_step_says_which_steps_solve_the_legs() {
        assert!(!step(SolveStep::UPPER_BODY).solves_legs());
        assert!(step(SolveStep::SPINE_HEAD_LOWER_BODY).solves_legs());
        assert!(step(SolveStep::FULL_BODY_NO_PULL).solves_legs());
        assert!(step(SolveStep::FULL_BODY).solves_legs());
        assert!(!PassStep::UNDEFINED.solves_legs());
        assert_eq!(step(SolveStep::FULL_BODY).label(), "full body");
        assert_eq!(step(SolveStep::UPPER_BODY).label(), "upper body");
        assert_eq!(PassStep::from_raw(-3).label(), "unknown");
    }

    #[test]
    fn the_latched_solve_step_is_taken_once_for_the_check() {
        let mut state = GateState::new();
        state.applied = Some(Applied::default());
        state.pending_tick = Some(GateTick::default());
        state.latch_step(SolveStep::FULL_BODY as i32);
        let (applied, tick, solve_step) = state.take_pass();
        assert!(applied.is_some());
        assert!(tick.is_some());
        assert_eq!(solve_step, Some(step(SolveStep::FULL_BODY)));
        let (applied, tick, solve_step) = state.take_pass();
        assert!(applied.is_none());
        assert!(tick.is_none());
        assert_eq!(solve_step, None);
        state.latch_step(SolveStep::UPPER_BODY as i32);
        state.forget_solve();
        assert_eq!(state.take_pass().2, None);
    }

    fn tolerance() -> GapTolerance {
        GapTolerance {
            gap_m: 0.03,
            hold: Duration::from_millis(500),
        }
    }

    fn at(ms: u64) -> Stamp {
        Stamp::from_nanos(ms * 1_000_000)
    }

    #[test]
    fn a_miss_is_reported_once_it_lasts_and_again_when_it_ends() {
        let mut check = SolveCheck::new();
        let full = step(SolveStep::FULL_BODY);
        let off = [Some(0.2), Some(0.01)];
        assert!(check.note(full, true, off, &tolerance(), at(0)).is_empty());
        assert!(
            check
                .note(full, true, off, &tolerance(), at(300))
                .is_empty()
        );
        let found = check.note(full, true, [Some(0.25), None], &tolerance(), at(600));
        assert_eq!(
            found,
            [Finding::Missing {
                side: Side::Left,
                gap_m: 0.25,
                held: Duration::from_millis(600),
            }]
        );
        assert!(
            check
                .note(full, true, off, &tolerance(), at(900))
                .is_empty()
        );
        let found = check.note(full, true, [Some(0.0), None], &tolerance(), at(1000));
        assert_eq!(
            found,
            [Finding::Reached {
                side: Side::Left,
                held: Duration::from_millis(1000),
                worst_m: 0.25,
            }]
        );
        // A short miss passes unreported.
        assert!(
            check
                .note(full, true, off, &tolerance(), at(1100))
                .is_empty()
        );
        assert!(
            check
                .note(full, true, [None; 2], &tolerance(), at(1200))
                .is_empty()
        );
    }

    #[test]
    fn leaving_out_the_legs_is_reported_on_each_change() {
        let mut check = SolveCheck::new();
        let upper = step(SolveStep::UPPER_BODY);
        let full = step(SolveStep::FULL_BODY);
        assert_eq!(
            check.note(upper, true, [None; 2], &tolerance(), at(0)),
            [Finding::LegsLeftOut { step: upper }]
        );
        assert!(
            check
                .note(upper, true, [None; 2], &tolerance(), at(10))
                .is_empty()
        );
        assert_eq!(
            check.note(full, true, [None; 2], &tolerance(), at(20)),
            [Finding::LegsBack { step: full }]
        );
        // Without the IK body's legs, the hands' own step is no fault.
        assert!(
            check
                .note(upper, false, [None; 2], &tolerance(), at(30))
                .is_empty()
        );
    }
}
