//! The sight-line settings: the in-headset tuning tool's switch, in the aim's group, and the
//! correction a sight table entry gives a weapon's sight line.

use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// The in-headset sight tuning tool (see [`crate::controllers::aim::sights::tuning`]): a marker
/// placed ahead of the head, and a capture that stores the held weapon's sight offset that makes
/// its sight line pass through the marker.
#[derive(Copy, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SightTuningConfig {
    /// Offer the tuning tool: the line-up marker, the capture, and the capture chord (both grips
    /// held and the dominant A pressed, on foot, while the marker is placed).
    pub enabled: bool,
}

impl SightTuningConfig {
    pub const fn new() -> Self {
        Self { enabled: false }
    }
}

impl Default for SightTuningConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// A correction to one weapon type's sight line, keyed by the weapon's name hash. The derived
/// sight line runs from the gun's current fire point along the fire point's barrel axis; the
/// correction moves its origin and turns its direction, both in the fire point's frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SightOverride {
    /// The weapon type's name hash
    /// ([`WeaponBase::m_WeaponNameHash`](jc3gi::equipment::weapon::WeaponBase::m_WeaponNameHash)).
    pub weapon_hash: u32,
    /// The sight's origin relative to the fire point, in the fire point's frame (+Y up, -Z along
    /// the barrel), metres.
    pub offset_m: Vec3,
    /// The sight line's pitch (positive up) and yaw (positive left) relative to the barrel axis,
    /// degrees.
    pub angles_deg: Vec2,
}

impl SightOverride {
    /// No correction for `weapon_hash`: the derived sight line as it is.
    pub const fn identity(weapon_hash: u32) -> Self {
        Self {
            weapon_hash,
            offset_m: Vec3::ZERO,
            angles_deg: Vec2::ZERO,
        }
    }
}
