//! A reel onto a moving vehicle lands ahead along its approach.
//!
//! A reel onto a vehicle steers to the start of the landing entry the game chooses on the
//! vehicle's stunt area, not to the hook ([`VehicleGrapplePointProxy`]). A stunt area carries no
//! authored facing, so the reel's update
//! ([`VehicleGrapplePointProxy::UpdateVehicleReelInEntrySelection`]) faces the entry along the
//! reel's direction on the previous tick, which is the direction toward that same entry. Once
//! Rico passes the entry on a vehicle moving under him, that direction points back the way he
//! came, the entry is placed or chosen again behind him, and the reel drags him back along the
//! roof: 12.6 m on the 18 December take's train.
//!
//! For the local player's reel onto a vehicle other than a helicopter, the detour hands the
//! update the reel's original direction instead
//! ([`ReelActionParams::m_OriginalDir`]), so the entry keeps facing the approach. The game commits
//! a recalculated start only when it lies ahead of the character, so after an overshoot the pinned
//! direction can leave the last start where it was, behind Rico, and the reel would chase it. Each
//! tick the detour therefore checks what the pinned update left:
//!
//! - an entry whose start the update placed, or one still ahead of Rico: it stands;
//! - a start left where it was behind Rico: the entry is chosen afresh along the approach, from
//!   where Rico is now, and that entry stands if the game finds one;
//! - otherwise, or with no entry at all: the proxy's selection is put back as it was, and the
//!   update runs with the game's own direction, exactly as the game would have.
//!
//! The reel's turn is the head pose's concern ([`crate::grapple::held_heading`], applied by the
//! lock's motion detour); this module changes only where the reel goes. A helicopter keeps the
//! game's selection, whose door-side and hang entries do not face along the reel. The switch is the
//! grapple comfort settings' `vehicle_entry_ahead`, on by default.
//!
//! [`ReelActionParams::m_OriginalDir`]: jc3gi::character::reel_action_params::ReelActionParams::m_OriginalDir

use detours_macro::detour;
use glam::{Mat4, Vec3};
use jc3gi::{
    character::character::Character,
    equipment::grapple_point_proxy::{VehicleGrapplePointProxy, VehicleGrappleType},
    types::math::Vector3,
};
use jc3vr_view::headpose::config::HEADPOSE_CONFIG;
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&UPDATE_ENTRY_SELECTION_BINDER)
}

#[detour(
    address = jc3gi::equipment::grapple_point_proxy::VehicleGrapplePointProxy::UpdateVehicleReelInEntrySelection_ADDRESS
)]
fn update_entry_selection(
    proxy: *mut VehicleGrapplePointProxy,
    character: *mut Character,
    extension: *const Vector3,
    direction: *const Vector3,
) -> bool {
    let update = move |direction: *const Vector3| {
        UPDATE_ENTRY_SELECTION
            .get()
            .unwrap()
            .call(proxy, character, extension, direction)
    };
    // SAFETY: the reel task's own arguments, on the character update that owns the reel.
    let Some(pin) = (unsafe { pin(proxy, character) }) else {
        return update(direction);
    };
    let pinned = Vector3 {
        data: pin.direction.to_array(),
    };
    // SAFETY: as above; the proxy is live for the whole update.
    let before = unsafe { Selection::read(proxy) };
    if update(&pinned) {
        let after = unsafe { Selection::read(proxy) };
        let behind = unsafe { start_behind(proxy, pin) };
        match verdict(before, after, behind) {
            Verdict::Stands => {
                note(proxy, Outcome::Pinned, &pin, direction);
                return true;
            }
            Verdict::Stale => {
                // SAFETY: as above. A cleared index makes the update choose afresh.
                unsafe { (*proxy).m_ReelInEntryIndex = NO_ENTRY };
                if update(&pinned) {
                    note(proxy, Outcome::ChosenAgain, &pin, direction);
                    return true;
                }
            }
        }
    }
    // SAFETY: as above.
    unsafe { before.write(proxy) };
    note(proxy, Outcome::GameDirection, &pin, direction);
    update(direction)
}

/// The reel's original direction and its level part, and the character's root, for a reel the
/// detour pins.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Pin {
    direction: Vec3,
    level: Vec3,
    root: Vec3,
}

/// The pin for the local player's reel onto a vehicle other than a helicopter while the switch is
/// on: the reel's original direction, when it has a level part to face along. `None` leaves the
/// update to the game.
///
/// # Safety
///
/// The game thread, on the reel task's update of `character`'s reel onto `proxy`.
unsafe fn pin(proxy: *mut VehicleGrapplePointProxy, character: *mut Character) -> Option<Pin> {
    let character = unsafe { character.as_ref() }.filter(|c| c.m_IsLocalCharacter)?;
    let proxy = unsafe { proxy.as_ref() }?;
    if !HEADPOSE_CONFIG.query(|c| c.grapple.vehicle_entry_ahead) {
        return None;
    }
    if !matches!(
        unsafe { proxy.GetVehicleType() },
        VehicleGrappleType::Car
            | VehicleGrappleType::Boat
            | VehicleGrappleType::MotorBike
            | VehicleGrappleType::AirPlane
    ) {
        return None;
    }
    let direction = Vec3::from_array(character.m_ReelActionParams.m_OriginalDir.data);
    let level = level(direction)?;
    let root = Mat4::from(character.m_WorldMatrixT1).w_axis.truncate();
    Some(Pin {
        direction,
        level,
        root,
    })
}

/// The level unit part of `direction`, or `None` for one with none (straight up or down, or not
/// finite).
fn level(direction: Vec3) -> Option<Vec3> {
    Vec3::new(direction.x, 0.0, direction.z).try_normalize()
}

/// What the proxy holds of the reel's chosen entry. The placement policy
/// ([`VehicleGrapplePointProxy::m_StuntplaneTargetPolicy`]) is kept as its raw value, so that a
/// value the game never wrote is carried back unread.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Selection {
    index: i32,
    start: [f32; 3],
    goal: [f32; 3],
    policy: i32,
}

impl Selection {
    /// # Safety
    ///
    /// `proxy` must be live.
    unsafe fn read(proxy: *const VehicleGrapplePointProxy) -> Self {
        let proxy = unsafe { &*proxy };
        let policy = std::ptr::addr_of!(proxy.m_StuntplaneTargetPolicy).cast::<i32>();
        Self {
            index: proxy.m_ReelInEntryIndex,
            start: proxy.m_ReelInEntryPositionGS.data,
            goal: proxy.m_ReelInGoalPositionGS.data,
            policy: unsafe { policy.read() },
        }
    }

    /// Put the selection back on `proxy`, as the game's update left it on the last tick.
    ///
    /// # Safety
    ///
    /// `proxy` must be live, on the game thread.
    unsafe fn write(self, proxy: *mut VehicleGrapplePointProxy) {
        let proxy = unsafe { &mut *proxy };
        proxy.m_ReelInEntryIndex = self.index;
        proxy.m_ReelInEntryPositionGS.data = self.start;
        proxy.m_ReelInGoalPositionGS.data = self.goal;
        let policy = std::ptr::addr_of_mut!(proxy.m_StuntplaneTargetPolicy).cast::<i32>();
        unsafe { policy.write(self.policy) };
    }

    fn chosen(&self) -> bool {
        self.index != NO_ENTRY
    }
}

/// The index of no entry ([`VehicleGrapplePointProxy::m_ReelInEntryIndex`]).
const NO_ENTRY: i32 = -1;

/// Whether the chosen entry's start lies behind the character's root along the pin's level
/// direction, by the sign test the game uses for a start ahead of the character. `false` when the
/// start cannot be read.
///
/// # Safety
///
/// The game thread, on the reel task's update; `proxy` must be live.
unsafe fn start_behind(proxy: *const VehicleGrapplePointProxy, pin: Pin) -> bool {
    let proxy = unsafe { &*proxy };
    let mut start = Vector3 { data: [0.0; 3] };
    if !unsafe { proxy.GetReelInStuntPosition(&mut start) } {
        return false;
    }
    behind(Vec3::from_array(start.data), pin.root, pin.level)
}

/// Whether `start` lies behind `root` along the level direction `level`.
fn behind(start: Vec3, root: Vec3, level: Vec3) -> bool {
    let offset = start - root;
    let along = offset.x * level.x + offset.z * level.z;
    along < 0.0
}

/// What a pinned update that chose an entry left.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Verdict {
    /// The entry stands.
    Stands,
    /// The update left the last start where it was, behind the character: the reel would chase it
    /// back along the vehicle.
    Stale,
}

/// The verdict on a pinned update that chose an entry, from the proxy's selection `before` and
/// `after` it and whether the start lies `behind` the character along the pin. A start the update
/// placed passed the game's own tests and stands wherever it is; one left where it was stands
/// while it is still ahead.
fn verdict(before: Selection, after: Selection, behind: bool) -> Verdict {
    let left_in_place =
        after.chosen() && after.index == before.index && after.start == before.start;
    if left_in_place && behind {
        Verdict::Stale
    } else {
        Verdict::Stands
    }
}

/// How a tick's selection went, for the log.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Outcome {
    /// The update with the pinned direction stood.
    Pinned,
    /// The pinned update left a stale start behind Rico, and an entry chosen afresh along the
    /// approach stood.
    ChosenAgain,
    /// The pinned direction left no entry the reel could use, and the game's own direction ran.
    GameDirection,
}

impl Outcome {
    const fn label(self) -> &'static str {
        match self {
            Outcome::Pinned => "the landing entry follows the reel's approach",
            Outcome::ChosenAgain => {
                "Rico passed the landing entry: chose one afresh along the approach"
            }
            Outcome::GameDirection => {
                "the approach left no landing entry: the game's own direction chose it"
            }
        }
    }
}

/// Log `outcome` when it differs from the reel's last, up to [`LOG_LIMIT`] lines a reel, with the
/// turn from the game's direction `game` to the pin's.
fn note(proxy: *const VehicleGrapplePointProxy, outcome: Outcome, pin: &Pin, game: *const Vector3) {
    let mut log = LOG.lock();
    let reel = proxy as usize;
    if log.reel != reel {
        *log = ReelLog {
            reel,
            last: None,
            lines: 0,
        };
    }
    if log.last == Some(outcome) || log.lines >= LOG_LIMIT {
        log.last = Some(outcome);
        return;
    }
    log.last = Some(outcome);
    log.lines += 1;
    // SAFETY: the reel task's own direction, read on its update.
    let game = unsafe { game.as_ref() }.and_then(|d| level(Vec3::from_array(d.data)));
    tracing::info!(
        target: "grapple",
        turn_deg = game.map(|game| game.angle_between(pin.level).to_degrees()),
        "grapple: a reel onto a vehicle: {}",
        outcome.label()
    );
}

/// The reel the log last wrote for, by its proxy's address, and what it wrote.
struct ReelLog {
    reel: usize,
    last: Option<Outcome>,
    lines: u32,
}

static LOG: Mutex<ReelLog> = Mutex::new(ReelLog {
    reel: 0,
    last: None,
    lines: 0,
});

/// The most lines [`note`] writes for one reel.
const LOG_LIMIT: u32 = 8;

#[cfg(test)]
mod tests {
    use super::*;

    fn selection(index: i32, start: [f32; 3]) -> Selection {
        Selection {
            index,
            start,
            goal: [0.0; 3],
            policy: 1,
        }
    }

    #[test]
    fn a_start_left_behind_is_stale_and_a_placed_one_stands() {
        let last = selection(3, [1.0, 2.0, 3.0]);
        // The recalculation committed nothing, and the old start is behind Rico.
        assert_eq!(verdict(last, last, true), Verdict::Stale);
        // Still ahead, the old start stands.
        assert_eq!(verdict(last, last, false), Verdict::Stands);
        // A start the update placed passed the game's own tests.
        let moved = selection(3, [1.0, 2.0, 4.0]);
        assert_eq!(verdict(last, moved, true), Verdict::Stands);
        // A different entry was chosen.
        let other = selection(5, [1.0, 2.0, 3.0]);
        assert_eq!(verdict(last, other, true), Verdict::Stands);
        // A fresh selection over no entry placed its start.
        let none = selection(NO_ENTRY, [0.0; 3]);
        assert_eq!(verdict(none, last, true), Verdict::Stands);
    }

    #[test]
    fn behind_is_along_the_level_approach() {
        let forward = level(Vec3::new(0.0, 0.5, -1.0)).unwrap();
        let root = Vec3::new(10.0, 4.0, 0.0);
        // Passed by: the start is back along the approach, whatever its height.
        assert!(behind(Vec3::new(10.0, 2.0, 3.0), root, forward));
        assert!(!behind(Vec3::new(10.0, 9.0, -3.0), root, forward));
        // Beside Rico is not behind him.
        assert!(!behind(Vec3::new(12.0, 4.0, 0.0), root, forward));
    }

    #[test]
    fn a_vertical_reel_has_nothing_to_pin() {
        assert_eq!(level(Vec3::Y), None);
        assert_eq!(level(Vec3::new(0.0, -1.0, 0.0)), None);
        assert_eq!(level(Vec3::new(f32::NAN, 0.0, 1.0)), None);
        let pinned = level(Vec3::new(3.0, 4.0, 0.0)).unwrap();
        assert!((pinned - Vec3::X).length() < 1e-6);
    }
}
