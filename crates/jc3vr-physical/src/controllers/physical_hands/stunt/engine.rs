//! The stunt positions' engine side: which stunt position the game has the player in, the
//! vehicle a hand grips, its stunt areas, and the entry into a stunt position
//! (`docs/engine/gameplay/stunt-positions.md`).
//!
//! The game holds a character in a stunt position through the vehicle's interaction graph: a
//! standing character occupies a stunt-area node ([`Character::IsInStuntArea`]), and a character
//! on a helicopter hangs from it ([`Character::IsStuntHanging`]). The entry is the game's own
//! ([`Character::AutoAttachToClosestStuntAreaOnVehicle`], and for a character standing on a
//! vehicle [`Character::AutoAttachToStuntAreaOnVehicleBelow`]), which the game's graph scripts and
//! on-foot movement tasks call from the game update.
//!
//! Every function here runs on the game thread before the world update (the game stage): the
//! predicates walk the character's rule system and interaction graph, and the entry changes them.

use std::{fmt, num::NonZeroUsize, ptr};

use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::Character,
    types::math::Vector3,
    vehicle::{
        stunt_areas::GetNearestStuntArea_World,
        vehicle::{Helicopter, Vehicle},
    },
};
use jc3vr_body::controllers::physics::{bodies::is_type, local_player::LocalPlayer};
use jc3vr_core::game_tick::GameTick;

use crate::controllers::physical_hands::{physics, stunt::solve::StuntKind};

/// Why the game did not take the player into a stunt position.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum StuntError {
    /// There is no local player character.
    NoPlayer,
    /// The game refused: a helicopter without a hang, or a vehicle without a stunt area or the
    /// interaction that enters one.
    Refused,
}

impl fmt::Display for StuntError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            StuntError::NoPlayer => "there is no local player character",
            StuntError::Refused => "the game refused the stunt position",
        };
        write!(f, "stunt positions: {what}")
    }
}

impl std::error::Error for StuntError {}

/// The stunt position the game has the local player in, and the speed of the vehicle it is on.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PositionRead {
    pub kind: Option<StuntKind>,
    /// Whether native vehicle attachment or stunt traversal owns the character's movement.
    pub(crate) owns_movement: bool,
    /// The vehicle's speed over the last simulation step, metres per second; zero off a vehicle.
    pub(crate) vehicle_speed_mps: f32,
}

/// Read the local player's stunt position, or `None` without a player.
pub(super) fn position(game: &GameTick<'_>) -> Option<PositionRead> {
    let local_player = LocalPlayer::get(game)?;
    let character = local_player.character();
    unsafe {
        crate::controllers::physical_hands::stunt::observation::read_ready(character, |character| {
            position_ready(character)
        })
    }
}

unsafe fn position_ready(character: &Character) -> PositionRead {
    let in_position = unsafe { character.IsInStuntPosition() };
    let in_area = unsafe { character.IsInStuntArea() };
    let traversing = unsafe { character.IsStuntTraversing() };
    let owns_movement =
        unsafe { character.IsInVehicleAttachState() } || in_position || in_area || traversing;
    let kind = unsafe {
        if !in_position {
            None
        } else if character.IsStuntHanging() {
            Some(StuntKind::Hanging)
        } else if in_area && !traversing {
            Some(StuntKind::Standing)
        } else {
            None
        }
    };
    let vehicle_speed_mps = kind
        .and_then(|_| unsafe { character.GetVehiclePtr().as_ref() })
        .map_or(0.0, |vehicle| {
            let from = Mat4::from(vehicle.m_WorldMatrixT0).w_axis.truncate();
            let to = Mat4::from(vehicle.m_WorldMatrixT1).w_axis.truncate();
            // The two transforms are a tick apart, over which the world takes one step.
            let speed = from.distance(to) / physics::step_seconds();
            if speed.is_finite() { speed } else { 0.0 }
        });
    PositionRead {
        kind,
        owns_movement,
        vehicle_speed_mps,
    }
}

/// Whether the live vehicle `vehicle` is a helicopter.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
pub(super) unsafe fn is_helicopter(vehicle: NonZeroUsize) -> bool {
    unsafe { is_type(vehicle, Helicopter::TYPE_ID()) }
}

/// The point on `vehicle`'s nearest stunt area and its distance from the point searched, metres.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct AreaPoint {
    /// The point on the area: the search point's projection onto it, or the nearest edge point.
    pub point: Vec3,
    /// How far `point` is from the search point, metres.
    pub distance: f32,
}

/// The point on `vehicle`'s nearest stunt area to `at` and its distance, or `None` for a vehicle
/// without one ([`GetNearestStuntArea_World`]).
///
/// # Safety
///
/// `vehicle` must be a live vehicle, on the game thread before the world update.
pub(super) unsafe fn nearest_stunt_area(vehicle: NonZeroUsize, at: Vec3) -> Option<AreaPoint> {
    let vehicle = vehicle.get() as *const Vehicle;
    let position = Vector3::from(at);
    let mut closest = Vector3::from(Vec3::ZERO);
    let mut distance_squared = f32::MAX;
    let mut found = false;
    let area = unsafe {
        GetNearestStuntArea_World(
            vehicle,
            ptr::addr_of!((*vehicle).m_StuntAreas),
            &position,
            &mut closest,
            &mut distance_squared,
            &mut found,
            false,
        )
    };
    if area.is_null() || !found {
        return None;
    }
    let point = Vec3::from(closest);
    let distance = point.distance(at);
    (point.is_finite() && distance.is_finite()).then_some(AreaPoint { point, distance })
}

/// How far `at` is from the nearest point of `vehicle`'s stunt areas, metres, or `None` for a
/// vehicle without one ([`GetNearestStuntArea_World`]).
///
/// # Safety
///
/// `vehicle` must be a live vehicle, on the game thread before the world update.
pub(super) unsafe fn stunt_area_distance(vehicle: NonZeroUsize, at: Vec3) -> Option<f32> {
    unsafe { nearest_stunt_area(vehicle, at) }.map(|area| area.distance)
}

/// The local player's world position and heading, for the entry's log.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct LocalPose {
    /// The root's world position, metres.
    pub position: Vec3,
    /// The heading of the character's world rotation about +Y, radians.
    pub heading: f32,
}

/// The local player's world position and heading, or `None` without a player.
pub(super) fn local_pose(game: &GameTick<'_>) -> Option<LocalPose> {
    let local_player = LocalPlayer::get(game)?;
    let character = local_player.character();
    let (_, rotation, position) =
        Mat4::from(character.m_WorldMatrixT1).to_scale_rotation_translation();
    Some(LocalPose {
        position,
        heading: body_rig::math::angle::heading(rotation),
    })
}

/// How the game took the player into a stunt position.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Entry {
    /// Onto the stunt area under the player, where the player stands.
    Below,
    /// Onto the stunt position nearest the point given, turned to the vehicle's heading.
    Nearest,
}

impl Entry {
    pub const fn label(self) -> &'static str {
        match self {
            Entry::Below => "the stunt area below",
            Entry::Nearest => "the nearest stunt position",
        }
    }
}

/// Take the local player into a roof stunt position on `vehicle` near `from`. The entry first
/// asks for the stunt area under the player, which keeps the player's heading, then tries the
/// nearest stunt position, which turns the player to the vehicle's heading and places it at the
/// nearest point of the nearest area, so the player is set down at the point climbed to rather
/// than the area's centre.
///
/// # Safety
///
/// `vehicle` must be a live vehicle.
pub(super) unsafe fn enter(
    game: &GameTick<'_>,
    vehicle: NonZeroUsize,
    from: Vec3,
) -> Result<Entry, StuntError> {
    let mut local_player = LocalPlayer::get(game).ok_or(StuntError::NoPlayer)?;
    let character = local_player.character_mut();
    if !unsafe { character.IsThisVehicleBelow(vehicle.get() as *const Vehicle) } {
        return Err(StuntError::Refused);
    }
    // The automatic entry below passes through the climb's attachment gate, which `deliberate`
    // opens for this one call.
    if crate::controllers::physical_hands::climb::native::deliberate(character, || unsafe {
        character.AutoAttachToStuntAreaOnVehicleBelow()
    }) {
        return Ok(Entry::Below);
    }
    let position =
        Vector3::from(unsafe { nearest_stunt_area(vehicle, from) }.map_or(from, |area| area.point));
    if unsafe {
        character.AutoAttachToClosestStuntAreaOnVehicle(vehicle.get() as *mut Vehicle, &position)
    } {
        Ok(Entry::Nearest)
    } else {
        Err(StuntError::Refused)
    }
}
