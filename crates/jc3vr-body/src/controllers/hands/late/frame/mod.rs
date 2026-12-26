//! The frame's snapshot of the late update's inputs, the correction it derives from them, and the
//! palette edit that carries the correction onto the skinning palette.

use glam::{Mat4, Vec3};
use jc3gi::character::character::Character;
use jc3vr_core::{game_ptr::GamePtr, published::Counter, render_frame::RenderFrameSlot};
use jc3vr_input::frame::{self, Hand, Pose};
use jc3vr_view::{
    controllers::cockpit::{CockpitTransform, body_of_head},
    headpose,
    hooks::camera::eye_points,
};

use crate::{
    contributions,
    controllers::{
        hands::{
            self, ActiveHands, DrawTime, ik,
            late::{
                bones::{self, Solved},
                math::{
                    MAX_SHIFT_M, MAX_TURN_RAD, bounded, correction, interpolate_attached,
                    keep_on_forearm, lerp_transform, pose_matrix, relative_metrics,
                },
            },
            pose as hand_pose,
            reach::{self, ReachTuning},
            tuning::HANDS,
        },
        presentation,
    },
};

mod edit;

#[cfg(test)]
mod tests;

pub use edit::{PaletteEdit, palette_edit};

/// A pose composed with both sides of the render-time head pose pair: `previous` with the
/// previous-tick body frame and anchor, `current` with the current tick's. The engine interpolates
/// the camera between the two by `dtf`, and so does [`at`](Self::at).
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PosePair {
    pub previous: Pose,
    pub current: Pose,
    /// The head pair that transports the fixed latest tracking pose into the world.
    pub transport: Option<[Mat4; 2]>,
}

impl PosePair {
    /// The pose at the interpolation fraction `dtf`.
    pub fn at(&self, dtf: f32) -> Pose {
        let Some(parent) = self.transport else {
            return hand_pose::interp(self.previous, self.current, dtf);
        };
        let matrix = interpolate_attached(
            parent,
            [pose_matrix(self.previous), pose_matrix(self.current)],
            dtf,
        );
        let (_, orientation, position) = matrix.to_scale_rotation_translation();
        Pose {
            position,
            orientation,
        }
    }
}

/// One hand's render-time world poses from the latest controller frame, which the late update
/// corrects the hand toward.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct RenderHand {
    /// The character's wrist frame.
    pub wrist: PosePair,
    /// The controller's grip pose (moved with the wrist by the remap).
    pub grip: PosePair,
    /// The controller's aim pose (moved with the wrist by the remap).
    pub aim: PosePair,
}

/// One hand's world poses as the hand is drawn at a render interpolation fraction.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct DrawnHand {
    pub wrist: Pose,
    pub grip: Pose,
    pub aim: Pose,
}

/// The hands as they are drawn at the interpolation fraction `dtf`, indexed by [`Hand::index`]:
/// the solved wrist moved by the hand's correction, which is what the palette edit draws, with the
/// grip and the aim carried on it as the controller holds them. Anything placed in a hand or
/// anchored to it at render time takes these rather than the controller's own render-time poses,
/// so it stays on the hand where the hand falls short of the controller: an arm that cannot reach,
/// a hand blending to or from the animation. A hand the correction does not apply to is drawn where
/// the tick solved it; one the IK did not drive this tick takes the controller's render-time pose.
/// `None` for an inert or untracked hand.
pub fn drawn_hands(dtf: f32) -> [Option<DrawnHand>; 2] {
    let frame = FRAME.get().flatten();
    frame.map_or([None; 2], |frame| {
        Hand::BOTH.map(|hand| frame.drawn(hand, dtf))
    })
}

/// The world-space edit that carries a thing riding `hand`'s forearm, as the tick posed it, onto the
/// forearm as the presentation layer draws it at `dtf`, or `None` while the layer re-poses nothing.
pub fn drawn_forearm_delta(hand: Hand, dtf: f32) -> Option<Mat4> {
    let frame = FRAME.get().flatten()?;
    frame.forearm_delta(hand, dtf)
}

/// The world-space edit that carries a thing riding the chest, as the tick posed it, onto the chest
/// as the presentation layer draws it at `dtf`, or `None` while the layer re-poses nothing.
pub fn drawn_sternum_delta(dtf: f32) -> Option<Mat4> {
    let frame = FRAME.get().flatten()?;
    frame.sternum_delta(dtf)
}

/// Count a palette upload edited by a draw outside this module (the presentation layer's), for the
/// readout's tally.
pub fn count_palette_edit() {
    PALETTES_EDITED.bump();
}

/// Count a gun model matrix re-pushed by the weapon render detour, for the readout's tally.
pub(super) fn count_weapon_update() {
    WEAPONS_UPDATED.bump();
}

/// Why a hand was or was not corrected at the sampled render interpolation fraction.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub enum LateReason {
    /// No late frame is published: the hands are inert.
    #[default]
    Disabled,
    NoTrackedRenderHand,
    NoSimTarget,
    InvalidPoseOrWeight,
    ExcessTranslation,
    /// Applied, with the wrist's turn from the ticks' target held to the late update's bound.
    CappedRotation,
    Applied,
}

impl LateReason {
    /// The stable label written by controller diagnostics.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::NoTrackedRenderHand => "no_tracked_render_hand",
            Self::NoSimTarget => "no_sim_target",
            Self::InvalidPoseOrWeight => "invalid_pose_or_weight",
            Self::ExcessTranslation => "excess_translation",
            Self::CappedRotation => "capped_rotation",
            Self::Applied => "applied",
        }
    }

    /// Whether the hand was corrected.
    pub const fn applies(self) -> bool {
        matches!(self, Self::Applied | Self::CappedRotation)
    }
}

/// One hand's late-correction status at the camera's last render interpolation fraction.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct HandLateStatus {
    pub reason: LateReason,
    /// The physical distance between the latest and reference wrist positions, in metres.
    pub physical_displacement_m: Option<f32>,
    /// The relative wrist rotation between the latest and reference poses, in degrees.
    pub relative_rotation_deg: Option<f32>,
    /// The current simulation tick's requested wrist position, in world metres.
    pub requested_wrist_position: Option<Vec3>,
    /// The interpolated simulation reference wrist position, in world metres.
    pub reference_wrist_position: Option<Vec3>,
    /// The latest render wrist position, in world metres.
    pub latest_wrist_position: Option<Vec3>,
    /// The interpolated solved wrist position, in character model metres.
    ///
    /// The late render seam has no model instance matrix, so this is deliberately not presented as a
    /// world-space position.
    pub achieved_wrist_position_model: Option<Vec3>,
    /// The interpolated shortfall of the solved wrist from its target, metres.
    pub solve_miss_m: Option<f32>,
    /// How far the rendered hand is detached from the solved wrist toward the target, metres.
    pub detach_m: Option<f32>,
}

impl HandLateStatus {
    /// The applied physical displacement in metres and relative rotation in degrees, or `None`
    /// when the hand was not corrected.
    pub fn applied_delta(&self) -> Option<(f32, f32)> {
        match (
            self.reason,
            self.physical_displacement_m,
            self.relative_rotation_deg,
        ) {
            (reason, Some(displacement), Some(rotation)) if reason.applies() => {
                Some((displacement, rotation))
            }
            _ => None,
        }
    }
}

/// The late update's per-hand readout and cumulative counters.
#[derive(Debug, Copy, Clone, PartialEq, Default)]
pub struct LateStatus {
    /// Structured status for each hand, indexed by [`Hand::index`].
    pub hands: [HandLateStatus; 2],
    /// Gun model matrices re-pushed since the payload loaded.
    pub weapons_updated: u64,
    /// Palette uploads edited since the payload loaded.
    pub palettes_edited: u64,
}

/// The late update's readout.
pub fn status() -> LateStatus {
    let frame = FRAME.get().flatten();
    let dtf = jc3vr_view::hooks::camera::last_dtf();
    let hands = frame.map_or([HandLateStatus::default(); 2], |frame| {
        Hand::BOTH.map(|hand| frame.hand_status(hand, dtf))
    });
    LateStatus {
        hands,
        weapons_updated: WEAPONS_UPDATED.get(),
        palettes_edited: PALETTES_EDITED.get(),
    }
}

/// Snapshot the frame's late-update inputs. Called once per rendered frame from `Game::UpdateRender`
/// after the VR head pose pair is published and before the engine's render update.
pub fn begin_frame() {
    crate::controllers::hands::late::weapon::begin_frame();
    // All model and palette consumers share this post-step measurement for the rendered frame.
    if let Some(sample) =
        contributions::get().and_then(|contributions| contributions.post_step_sample)
    {
        sample();
    }
    let Some(source) = frame::latest() else {
        FRAME.set(None);
        return;
    };
    let Some(active) = hands::active_hands_from_frame(&source, DrawTime::Render) else {
        FRAME.set(None);
        return;
    };
    let hands = compose_render_hands(&active);
    let solved = bones::solved();
    FRAME.set(Some(LateFrame {
        hands,
        shoulders: compose_render_shoulders(&active),
        ticks: ik::tick_records(),
        transport: character_transport(),
        solved,
        reach: HANDS.get().reach,
    }));
}

pub fn shoulder_target(hand: Hand, dtf: f32) -> Option<Vec3> {
    let frame = FRAME.get().flatten()?;
    let target = frame.ticks.current[hand.index()]?;
    (target.owner == ik::TargetOwner::Controller)
        .then(|| frame.shoulders[hand.index()].map(|pair| pair.at(dtf).position))
        .flatten()
}

pub fn arm_target(hand: Hand, dtf: f32) -> Option<(Pose, f32)> {
    let frame = FRAME.get().flatten()?;
    frame.arm_target(hand, dtf)
}

/// The world-space correction of `hand` at the interpolation fraction `dtf`, as a matrix, for a
/// render seam that re-pushes a model riding that hand; `None` when the hand is not corrected.
pub fn hand_correction(hand: Hand, dtf: f32) -> Option<Mat4> {
    let frame = FRAME.get().flatten()?;
    frame.hand_delta(hand, dtf).map(pose_matrix)
}

/// Interpolate a model attachment in the same parent frame as this frame's hand references.
pub fn interpolate_in_character(matrices: [Mat4; 2], dtf: f32) -> Mat4 {
    let transport = FRAME.get().flatten().and_then(|frame| frame.transport);
    transport.map_or_else(
        || lerp_transform(matrices[0], matrices[1], dtf),
        |parent| interpolate_attached(parent, matrices, dtf),
    )
}

/// The current frame's snapshot, for the weapon render seam's own guard and per-gun lookups.
pub(super) fn current() -> Option<LateFrame> {
    FRAME.get().flatten()
}

/// The frame's snapshot of the late update's inputs.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct LateFrame {
    hands: [Option<RenderHand>; 2],
    shoulders: [Option<PosePair>; 2],
    ticks: ik::TickRecords,
    transport: Option<[Mat4; 2]>,
    solved: Solved,
    /// The detach's tuning.
    reach: ReachTuning,
}

impl LateFrame {
    fn arm_target(&self, hand: Hand, dtf: f32) -> Option<(Pose, f32)> {
        let current = self.ticks.current[hand.index()]?;
        if !current.weight.is_finite() || current.weight <= 0.0 || !dtf.is_finite() {
            return None;
        }
        let reference = self.reference(hand, dtf)?;
        let target = match current.owner {
            ik::TargetOwner::Wingsuit => reference,
            ik::TargetOwner::Controller => self.hands[hand.index()]
                .map(|render| render.wrist.at(dtf))
                .and_then(|now| bounded(now, reference))
                .unwrap_or(reference),
        };
        Some((target, current.weight.clamp(0.0, 1.0)))
    }

    /// The world-space correction of `hand` at `dtf` (see the module docs), scaled by the weight
    /// the tick's IK was asked at.
    pub(super) fn hand_delta(&self, hand: Hand, dtf: f32) -> Option<Pose> {
        if let Some((delta, _)) = self.presentation_hand(hand, dtf) {
            let (_, orientation, position) = delta.to_scale_rotation_translation();
            return Some(Pose {
                position,
                orientation,
            });
        }
        let status = self.hand_status(hand, dtf);
        status.reason.applies().then(|| {
            let now = self.hands[hand.index()].unwrap().wrist.at(dtf);
            let current = self.ticks.current[hand.index()].unwrap();
            let reference = self.reference(hand, dtf).unwrap();
            let detached = Pose {
                position: reference.position - self.detach(hand, dtf),
                ..reference
            };
            // The detached reference can fail the plausibility bound the status passed only by the
            // cap's margin; the hand then stays on the arm rather than going uncorrected.
            let d = correction(now, detached, current.weight)
                .or_else(|| correction(now, reference, current.weight))
                .unwrap();
            self.keep_on_forearm(hand, dtf, d)
        })
    }

    /// `d` held to what the forearm's stretch reaches from the solved elbow, so every seam that
    /// draws from the correction (the palette, the gun, what rides the drawn hand) keeps the hand
    /// on the end of the arm when the controller has gone further than the arm can follow.
    fn keep_on_forearm(&self, hand: Hand, dtf: f32, d: Pose) -> Pose {
        let (Some(transport), Some(joints)) = (self.transport, self.solved.current[hand.index()])
        else {
            return d;
        };
        let previous = self.solved.previous[hand.index()].unwrap_or(joints);
        let to_world = lerp_transform(transport[0], transport[1], dtf);
        let elbow = to_world.transform_point3(previous.elbow.lerp(joints.elbow, dtf));
        let wrist = to_world.transform_point3(previous.wrist.lerp(joints.wrist, dtf));
        keep_on_forearm(d, elbow, wrist, self.reach.max_forearm_stretch)
    }

    /// `hand`'s forearm's world-space edit as the presentation layer draws it at `dtf`, through the
    /// body's interpolated instance matrix as the hand's is.
    fn forearm_delta(&self, hand: Hand, dtf: f32) -> Option<Mat4> {
        if !dtf.is_finite() {
            return None;
        }
        let transport = self.transport?;
        let instance = lerp_transform(transport[0], transport[1], dtf.clamp(0.0, 1.0));
        presentation::drawn_forearm(instance, dtf, hand)
    }

    /// The chest's world-space edit as the presentation layer draws it at `dtf`, through the
    /// body's interpolated instance matrix as the forearm's is.
    fn sternum_delta(&self, dtf: f32) -> Option<Mat4> {
        if !dtf.is_finite() {
            return None;
        }
        let transport = self.transport?;
        let instance = lerp_transform(transport[0], transport[1], dtf.clamp(0.0, 1.0));
        presentation::drawn_sternum(instance, dtf)
    }

    fn presentation_hand(&self, hand: Hand, dtf: f32) -> Option<(Mat4, Pose)> {
        if !dtf.is_finite() {
            return None;
        }
        let transport = self.transport?;
        let instance = lerp_transform(transport[0], transport[1], dtf.clamp(0.0, 1.0));
        presentation::drawn_hand(instance, dtf, hand)
    }

    /// `hand`'s poses as drawn at `dtf` (see [`drawn_hands`]).
    fn drawn(&self, hand: Hand, dtf: f32) -> Option<DrawnHand> {
        let render = self.hands[hand.index()]?;
        let (wrist, grip, aim) = (
            render.wrist.at(dtf),
            render.grip.at(dtf),
            render.aim.at(dtf),
        );
        let drawn = self
            .presentation_hand(hand, dtf)
            .map(|(_, wrist)| wrist)
            .unwrap_or_else(|| {
                self.reference(hand, dtf).map_or(wrist, |reference| {
                    let solved = Pose {
                        position: reference.position - self.miss(hand, dtf).unwrap_or(Vec3::ZERO),
                        ..reference
                    };
                    self.hand_delta(hand, dtf)
                        .map_or(solved, |d| d.compose(solved))
                })
            });
        let to_drawn = drawn.compose(wrist.inverse());
        Some(DrawnHand {
            wrist: drawn,
            grip: to_drawn.compose(grip),
            aim: to_drawn.compose(aim),
        })
    }

    /// The tick targets in the same interpolated parent frame as the rendered skeleton.
    fn reference(&self, hand: Hand, dtf: f32) -> Option<Pose> {
        let current = self.ticks.current[hand.index()]?;
        let previous = self.ticks.previous[hand.index()]
            .filter(|previous| previous.owner == current.owner)
            .unwrap_or(current);
        let Some(transport) = self.transport else {
            return Some(hand_pose::interp(previous.wrist, current.wrist, dtf));
        };
        let matrix = interpolate_attached(
            transport,
            [pose_matrix(previous.wrist), pose_matrix(current.wrist)],
            dtf,
        );
        let (_, orientation, position) = matrix.to_scale_rotation_translation();
        Some(Pose {
            position,
            orientation,
        })
    }

    /// The solved wrist's shortfall from its target, interpolated at `dtf`.
    fn miss(&self, hand: Hand, dtf: f32) -> Option<Vec3> {
        let current = self.solved.current[hand.index()]?.miss?;
        let previous = self.solved.previous[hand.index()]
            .and_then(|j| j.miss)
            .unwrap_or(current);
        Some(self.transport.map_or_else(
            || previous.lerp(current, dtf),
            |parent| {
                let local_previous = parent[0].inverse().transform_vector3(previous);
                let local_current = parent[1].inverse().transform_vector3(current);
                lerp_transform(parent[0], parent[1], dtf)
                    .transform_vector3(local_previous.lerp(local_current, dtf))
            },
        ))
    }

    /// How far the rendered hand leaves the solved wrist toward the target at `dtf`, in the world.
    fn detach(&self, hand: Hand, dtf: f32) -> Vec3 {
        self.miss(hand, dtf).map_or(Vec3::ZERO, |miss| {
            reach::detach_offset(miss, self.reach.detach_threshold_m, self.reach.detach_cap_m)
        })
    }

    pub(super) fn hand_status(&self, hand: Hand, dtf: f32) -> HandLateStatus {
        let Some(render_hand) = self.hands[hand.index()] else {
            return HandLateStatus {
                reason: LateReason::NoTrackedRenderHand,
                ..HandLateStatus::default()
            };
        };
        let Some(current) = self.ticks.current[hand.index()]
            .filter(|target| target.owner == ik::TargetOwner::Controller)
        else {
            return HandLateStatus {
                reason: LateReason::NoSimTarget,
                ..HandLateStatus::default()
            };
        };
        let reference = self.reference(hand, dtf).unwrap();
        let now = render_hand.wrist.at(dtf);
        let metrics = relative_metrics(now, reference);
        let (physical_displacement_m, relative_rotation_deg) = metrics
            .map(|(displacement, rotation)| (Some(displacement), Some(rotation)))
            .unwrap_or((None, None));
        let reason = match metrics {
            _ if !current.weight.is_finite() => LateReason::InvalidPoseOrWeight,
            None => LateReason::InvalidPoseOrWeight,
            Some((displacement, _)) if displacement >= MAX_SHIFT_M => LateReason::ExcessTranslation,
            Some((_, rotation)) if rotation >= MAX_TURN_RAD.to_degrees() => {
                LateReason::CappedRotation
            }
            Some(_) => LateReason::Applied,
        };
        let solved = (self.solved.previous[hand.index()].or(self.solved.current[hand.index()]))
            .zip(self.solved.current[hand.index()])
            .map(|(previous, current)| previous.wrist.lerp(current.wrist, dtf));
        HandLateStatus {
            reason,
            physical_displacement_m,
            relative_rotation_deg,
            requested_wrist_position: Some(current.wrist.position),
            reference_wrist_position: Some(reference.position),
            latest_wrist_position: Some(now.position),
            achieved_wrist_position_model: solved,
            solve_miss_m: self.miss(hand, dtf).map(Vec3::length),
            detach_m: reason.applies().then(|| self.detach(hand, dtf).length()),
        }
    }
}

fn character_transport() -> Option<[Mat4; 2]> {
    let current = unsafe { Character::GetLocalPlayerCharacter() };
    if !matches_local_character(GamePtr::new(current), ik::local_character()) {
        return None;
    }
    // The game-thread lookup owns the lifetime check; the IK's pointer is only an identity.
    let character = unsafe { current.as_ref() }?;
    let pair = [
        Mat4::from(character.m_WorldMatrixT0),
        Mat4::from(character.m_WorldMatrixT1),
    ];
    pair.iter()
        .all(|m| m.is_finite() && m.determinant().abs() > f32::EPSILON)
        .then_some(pair)
}

fn matches_local_character(
    current: Option<GamePtr<Character>>,
    recorded: Option<GamePtr<Character>>,
) -> bool {
    current.is_some() && current == recorded
}

fn compose_render_shoulders(active: &ActiveHands) -> [Option<PosePair>; 2] {
    let heads = [headpose::query_prev(), headpose::query()];
    let views = render_views(heads, eye_points(heads), active.head, active.world_scale);
    hands::arm_remaps(
        &active.config,
        active.head,
        active.torso,
        active.world_scale,
    )
    .map(|remap| {
        let shoulder = remap?.character_shoulder;
        let pose = Pose {
            position: shoulder,
            orientation: glam::Quat::IDENTITY,
        };
        Some(PosePair {
            previous: views[0].cockpit.pose_to_world(pose),
            current: views[1].cockpit.pose_to_world(pose),
            transport: Some([views[0].transport, views[1].transport]),
        })
    })
}

/// Each hand's render-time poses, composed on both sides of the head pose pair from the eye
/// midpoint the camera renders from on that side, so that the hand rides the camera across its
/// interpolation and lands where the player sees it.
fn compose_render_hands(active: &ActiveHands) -> [Option<RenderHand>; 2] {
    let heads = [headpose::query_prev(), headpose::query()];
    let views = render_views(heads, eye_points(heads), active.head, active.world_scale);
    let pair = |pose: Pose| PosePair {
        previous: views[0].cockpit.pose_to_world(pose),
        current: views[1].cockpit.pose_to_world(pose),
        transport: Some([views[0].transport, views[1].transport]),
    };
    active.hands.map(|hand| {
        hand.map(|h| RenderHand {
            wrist: pair(h.wrist),
            grip: pair(h.grip),
            aim: pair(h.aim),
        })
    })
}

/// One side of the head pose pair as the hands are composed on it.
#[derive(Debug, Copy, Clone, PartialEq)]
struct RenderView {
    /// The cockpit frame's map into the world on this side.
    cockpit: CockpitTransform,
    /// The camera's pose on this side, which the hands interpolate attached to.
    transport: Mat4,
}

/// Both sides of the head pose pair `heads` as the hands are composed on them: the cockpit head
/// `cockpit_head` at the eye midpoint `eyes` the camera renders from on that side, with the body
/// frame recovered from the head's orientation.
fn render_views(
    heads: [headpose::HeadPose; 2],
    eyes: [Vec3; 2],
    cockpit_head: Pose,
    world_scale: f32,
) -> [RenderView; 2] {
    [0, 1].map(|i| RenderView {
        cockpit: CockpitTransform {
            head_world: eyes[i],
            head_cockpit: cockpit_head.position,
            body: body_of_head(heads[i].orientation, cockpit_head.orientation),
            world_scale,
        },
        transport: Mat4::from_rotation_translation(heads[i].orientation, eyes[i]),
    })
}

static FRAME: RenderFrameSlot<Option<LateFrame>> = RenderFrameSlot::new();
static WEAPONS_UPDATED: Counter = Counter::new();
static PALETTES_EDITED: Counter = Counter::new();
