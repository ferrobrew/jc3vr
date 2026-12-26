//! Copied weapon-socket observations shared by docking and the body mirror.
//!
//! Engine objects are observed only by the input-thread caller. These values neither keep an
//! object alive nor authorize a grab; the loadout and the grab rules keep that role.

use std::time::{Duration, Instant};

use glam::{Mat4, Quat, Vec3};
use jc3gi::equipment::weapon::WeaponBase;
use jc3vr_core::game_ptr::GamePtr;
use jc3vr_input::frame::{Hand, Pose};

use crate::controllers::{
    loadout::{ItemId, ObjectAddress, Socket},
    weapons::{
        docks::{SocketPoint, SocketUse},
        hold::tuning::HOLSTERS,
    },
};

/// Whether the loadout has an item on the socket, independently of whether its grip was observed.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Occupancy {
    Empty,
    Occupied { object: Option<ObjectAddress> },
}

/// The observation that places a socket's marker. Object addresses are diagnostic identity only.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum PoseSource {
    VisibleGrip { object: GamePtr<WeaponBase> },
    RememberedGrip { object: GamePtr<WeaponBase> },
    NativeBone { object: GamePtr<WeaponBase> },
    OffsetBone { object: Option<GamePtr<WeaponBase>> },
    UnavailableWeapon { object: Option<ObjectAddress> },
}

/// Why an existing socket has no pose in this observation.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum Missing {
    Weapon,
    Grip,
    Bone,
    Transform,
}

/// A socket's pose in the world, optionally specialized for a hand's existing docking offer.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct Attachment {
    pub socket: Socket,
    pub hand: Option<Hand>,
    pub usage: Option<SocketUse>,
    pub(crate) occupancy: Occupancy,
    /// The loadout's session identity of the socket occupant, when occupied.
    pub item: Option<ItemId>,
    pub source: PoseSource,
    pub pose: Result<Pose, Missing>,
}

/// One input-thread observation, with its owner, age, and source character transform.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Sample {
    /// The address of the character the sample is of, an identity only.
    pub owner: usize,
    pub at: Instant,
    pub character: Mat4,
    pub(crate) attachments: Vec<Attachment>,
}

impl Sample {
    /// The hand-specific docking points, without changing the resolver's hand or socket decisions.
    pub(crate) fn points(&self) -> Vec<SocketPoint> {
        self.attachments
            .iter()
            .filter_map(|attachment| {
                Some(SocketPoint {
                    socket: attachment.socket,
                    hand: attachment.hand?,
                    point: attachment.pose.ok()?.position,
                    usage: attachment.usage?,
                })
            })
            .collect()
    }

    /// Copy this observation onto the owner's current world transform, or reject an old or foreign
    /// observation. Bone-relative poses remain the input tick's observations, not fresh joint reads.
    pub(crate) fn in_world(&self, owner: usize, character: Mat4, now: Instant) -> Option<Self> {
        if self.owner != owner || now.checked_duration_since(self.at)? > max_age() {
            return None;
        }
        if !usable_transform(self.character) || !usable_transform(character) {
            return None;
        }
        let change = character * self.character.inverse();
        let (_, rotation, _) = change.to_scale_rotation_translation();
        if !rotation.is_finite() {
            return None;
        }
        let mut sample = self.clone();
        sample.character = character;
        let rebase = |pose: Pose| {
            finite_pose(Pose {
                position: change.transform_point3(pose.position),
                orientation: (rotation * pose.orientation).normalize(),
            })
        };
        for attachment in &mut sample.attachments {
            attachment.pose = attachment.pose.and_then(rebase);
        }
        Some(sample)
    }

    /// Show the actual hand-specific offers when present, otherwise the socket's observation.
    pub(crate) fn markers(&self) -> impl Iterator<Item = &Attachment> {
        self.attachments.iter().filter(|attachment| {
            attachment.hand.is_some()
                || !self
                    .attachments
                    .iter()
                    .any(|other| other.socket == attachment.socket && other.hand.is_some())
        })
    }
}

/// Inputs copied from the already-validated engine reads on the input thread.
#[derive(Debug, Copy, Clone)]
pub(crate) enum Placement {
    Visible {
        object: GamePtr<WeaponBase>,
        grip: Option<Vec3>,
    },
    Free {
        object: Option<GamePtr<WeaponBase>>,
        remembered: Option<Vec3>,
        native: bool,
        offset: Vec3,
    },
}

pub(crate) fn waist_relocation(native: Mat4, target: Mat4, grip: Vec3) -> Mat4 {
    let rotation = rotation_of(target) * rotation_of(native).inverse();
    Mat4::from_rotation_translation(rotation, target.w_axis.truncate() - rotation * grip)
}

/// The placement rule shared by the docking points and the body mirror's copied values.
pub(crate) fn socket_pose(
    character: Mat4,
    bone: Option<Mat4>,
    placement: Placement,
) -> (PoseSource, Result<Pose, Missing>) {
    match placement {
        Placement::Visible { object, grip } => {
            let source = PoseSource::VisibleGrip { object };
            let pose = grip.ok_or(Missing::Grip).and_then(|position| {
                let orientation = bone.map_or(Quat::IDENTITY, rotation_of);
                finite_pose(Pose {
                    position,
                    orientation,
                })
            });
            (source, pose)
        }
        Placement::Free {
            object,
            remembered,
            native,
            offset,
        } => {
            let source = match (object, remembered, native) {
                (Some(object), Some(_), _) => PoseSource::RememberedGrip { object },
                (Some(object), None, true) => PoseSource::NativeBone { object },
                _ => PoseSource::OffsetBone { object },
            };
            let pose = bone.ok_or(Missing::Bone).and_then(|bone| {
                let position = if let Some(local) = remembered {
                    bone.transform_point3(local)
                } else {
                    bone.w_axis.truncate()
                        + if native {
                            Vec3::ZERO
                        } else {
                            character.transform_vector3(offset)
                        }
                };
                finite_pose(Pose {
                    position,
                    orientation: rotation_of(bone),
                })
            });
            (source, pose)
        }
    }
}

/// How long the attachment offers stay current: the mirror must not keep showing them after the
/// input observations stop ([`DocksTuning::attachments_max_age_ms`]).
///
/// [`DocksTuning::attachments_max_age_ms`]: crate::controllers::weapons::hold::tuning::DocksTuning::attachments_max_age_ms
pub(crate) fn max_age() -> Duration {
    HOLSTERS.get().docks.attachments_max_age_ms.duration()
}

fn usable_transform(matrix: Mat4) -> bool {
    matrix.is_finite() && matrix.determinant().abs() > 1.0e-6
}

fn rotation_of(matrix: Mat4) -> Quat {
    let (_, rotation, _) = matrix.to_scale_rotation_translation();
    if rotation.is_finite() && rotation.length_squared() > f32::EPSILON {
        rotation
    } else {
        Quat::IDENTITY
    }
}

fn finite_pose(pose: Pose) -> Result<Pose, Missing> {
    if pose.position.is_finite()
        && pose.orientation.is_finite()
        && pose.orientation.length_squared() > f32::EPSILON
    {
        Ok(pose)
    } else {
        Err(Missing::Transform)
    }
}

#[cfg(test)]
mod tests;
