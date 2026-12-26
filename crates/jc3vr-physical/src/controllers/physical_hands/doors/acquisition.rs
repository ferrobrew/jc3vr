//! Pure acquisition of a door panel reported by a ray on the vehicle's body.

use glam::Vec3;
use jc3gi::physics::PhysicsGameObject;
use jc3vr_core::game_ptr::GamePtr;

use crate::controllers::physical_hands::{
    doors::{
        engine::DoorRead,
        geometry::{DoorKind, DoorReach, door_handle},
        scan::kind_of,
        table,
    },
    pickup::diagnostics::scan::{Scan, ScanEntry, ScanResult},
};

/// The body offered by a reached panel.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(crate) enum PanelBody {
    LatchedHandle,
    OpenPanel {
        object: GamePtr<PhysicsGameObject>,
        body: u32,
    },
}

/// A panel's geometry, outward direction, and body a hand can take there.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PanelAcquisition {
    pub reach: DoorReach,
    pub outward: Vec3,
    pub body: PanelBody,
}

/// How near a palm must be to a door to reach it.
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) struct PanelReach {
    /// How far outside the door's box the palm still reaches the door, metres.
    pub(crate) box_m: f32,
    /// How far from a closed door's handle the palm takes the door, metres. The door scan offers a
    /// handle at the same distance, so a closed door is taken alike whichever finds it.
    pub handle_m: f32,
    /// How far above a shut side door's handle the palm climbs the vehicle rather than takes the
    /// door, metres; `None` takes the door anywhere.
    pub(crate) climb_above_handle_m: Option<f32>,
}

impl PanelReach {
    /// One reach for both the box and the handle, taking a door anywhere.
    pub(crate) const fn uniform(reach_m: f32) -> Self {
        Self {
            box_m: reach_m,
            handle_m: reach_m,
            climb_above_handle_m: None,
        }
    }
}

/// Why a vehicle-reported panel offers no door grip.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PanelRefusal {
    NoBox,
    OutOfReach,
    NoOpenBody,
    LatchedWithOwnBody,
    /// The hit is on a vehicle part's own object, but no door of the vehicle's controller owns it.
    NoDoorOwns,
    /// The hit is on a door's glass, which is not taken.
    Glass,
    /// The palm reaches a shut side door's window frame or top edge, well above its handle, where
    /// a hand holds on to climb the vehicle.
    ClimbingHold,
}

/// What a palm at `palm` takes of `door`: a latched door anywhere within the box reach, closing on
/// its handle from the outer side within the handle reach, and an open door's own body within the
/// box reach. A shut side door's window frame and top edge, more than
/// [`PanelReach::climb_above_handle_m`] above its handle, are left to the climb: a hand there
/// holds on to the vehicle rather than opening the door under it.
pub(crate) fn panel(
    door: &DoorRead,
    palm: Vec3,
    radii: PanelReach,
    handle_share: f32,
    vehicle_origin: Vec3,
) -> Result<PanelAcquisition, PanelRefusal> {
    let door_box = door.door_box.ok_or(PanelRefusal::NoBox)?;
    let in_box = |m: f32| door_box.reach(palm, m).is_some();
    let mut reach = door_box
        .reach(palm, radii.box_m.max(radii.handle_m))
        .ok_or(PanelRefusal::OutOfReach)?;
    let kind = kind_of(door.slot);
    let handle = door_handle(&door_box, kind, door.part_hash.and_then(table::lookup));
    if door.latched
        && kind == DoorKind::Side
        && !table::is_canopy(door.part_hash)
        && let (Some(above), Some(handle)) = (radii.climb_above_handle_m, handle)
        && door_box.height_above(reach.point, handle.point) > above.max(0.0)
    {
        return Err(PanelRefusal::ClimbingHold);
    }
    // A closed door is taken wherever the palm reaches it, as an open one is: the force the hand
    // puts on it acts at that point, so a pull near the hinge barely swings it. Within the handle's
    // reach the hand closes on the handle itself.
    let at_handle = handle.map_or_else(
        || in_box(radii.box_m) && reach.handle >= handle_share.clamp(0.0, 1.0),
        |handle| palm.distance(handle.point) <= radii.handle_m.max(0.0),
    );
    let body = match door.body {
        None if door.latched => {
            if !at_handle && !in_box(radii.box_m) {
                return Err(PanelRefusal::OutOfReach);
            }
            PanelBody::LatchedHandle
        }
        Some((object, body)) if !door.latched => {
            if !in_box(radii.box_m) {
                return Err(PanelRefusal::OutOfReach);
            }
            PanelBody::OpenPanel { object, body }
        }
        None => return Err(PanelRefusal::NoOpenBody),
        Some(_) => return Err(PanelRefusal::LatchedWithOwnBody),
    };
    if door.latched
        && at_handle
        && let Some(handle) = handle
        && (palm - handle.point).dot(handle.normal) >= 0.0
    {
        reach.point = handle.point;
        reach.distance = palm.distance(handle.point);
        reach.handle = 1.0;
    }
    Ok(PanelAcquisition {
        reach,
        outward: handle.map_or_else(|| door_box.outward(vehicle_origin), |h| h.normal),
        body,
    })
}

/// [`panel`], with its result recorded in `scan` under `entry`.
pub(crate) fn observed_panel(
    door: &DoorRead,
    palm: Vec3,
    reach: PanelReach,
    handle_share: f32,
    vehicle_origin: Vec3,
    mut entry: ScanEntry,
    scan: &mut Scan,
) -> Result<PanelAcquisition, PanelRefusal> {
    let result = panel(door, palm, reach, handle_share, vehicle_origin);
    match result {
        Ok(acquired) => {
            entry.point = Some(acquired.reach.point);
            entry.distance = Some(acquired.reach.distance);
            entry.result = ScanResult::Offered;
        }
        Err(refusal) => entry.result = ScanResult::PanelRefused(refusal),
    }
    scan.push(entry);
    result
}

#[cfg(test)]
mod tests {
    use glam::Mat4;
    use jc3gi::vehicle::vehicle::DoorSlot;

    use super::*;
    use crate::controllers::physical_hands::doors::geometry::DoorBox;

    fn door(latched: bool) -> DoorRead {
        DoorRead {
            slot: DoorSlot::FRONT_LEFT,
            part_index: 1,
            latched,
            door_box: DoorBox::new(
                Mat4::IDENTITY,
                Mat4::IDENTITY,
                Vec3::ZERO,
                Vec3::new(0.1, 1.0, 1.0),
            ),
            body: (!latched).then_some((GamePtr::new(0x80 as *const _).unwrap(), 3)),
            part_hash: None,
        }
    }

    fn handle_point(door: &DoorRead) -> Vec3 {
        door_handle(&door.door_box.unwrap(), kind_of(door.slot), None)
            .unwrap()
            .point
    }

    #[test]
    fn a_shut_side_doors_window_frame_is_left_to_the_climb() {
        let reach = PanelReach {
            climb_above_handle_m: Some(0.2),
            ..PanelReach::uniform(0.1)
        };
        let closed = door(true);
        let handle = handle_point(&closed);
        // On the top rail, well above the handle: a hand there holds on to climb.
        let rail = Vec3::new(0.1, 1.0, handle.z);
        assert_eq!(
            panel(&closed, rail, reach, 0.7, Vec3::ZERO),
            Err(PanelRefusal::ClimbingHold)
        );
        // Just above the handle, the door is still taken.
        let near = Vec3::new(0.1, handle.y + 0.1, handle.z);
        assert!(panel(&closed, near, reach, 0.7, Vec3::ZERO).is_ok());
        // An open door is taken anywhere, and so is a shut one where nothing asks for the climb.
        assert!(panel(&door(false), rail, reach, 0.7, Vec3::ZERO).is_ok());
        assert!(panel(&closed, rail, PanelReach::uniform(0.1), 0.7, Vec3::ZERO).is_ok());
        // A hood's top is no climbing hold.
        let hood = DoorRead {
            slot: DoorSlot::HOOD,
            ..door(true)
        };
        assert_ne!(
            panel(&hood, rail, reach, 0.7, Vec3::ZERO),
            Err(PanelRefusal::ClimbingHold)
        );
    }

    #[test]
    fn a_closed_door_is_taken_anywhere_on_its_panel() {
        let closed = door(true);
        let corner = panel(
            &closed,
            Vec3::new(0.1, 1.0, 1.0),
            PanelReach::uniform(0.1),
            0.7,
            Vec3::ZERO,
        )
        .unwrap();
        assert_eq!(corner.body, PanelBody::LatchedHandle);
        assert!(
            corner.reach.point.distance(Vec3::new(0.1, 1.0, 1.0)) < 1e-4,
            "the hand takes the door where it reached it: {}",
            corner.reach.point
        );
        assert_eq!(
            panel(
                &closed,
                Vec3::new(1.0, 3.0, 3.0),
                PanelReach::uniform(0.1),
                0.7,
                Vec3::ZERO
            ),
            Err(PanelRefusal::OutOfReach)
        );
    }

    #[test]
    fn an_inner_panel_grip_does_not_snap_to_the_exterior_handle() {
        let door = door(true);
        let handle = door_handle(&door.door_box.unwrap(), kind_of(door.slot), None).unwrap();
        let palm = handle.point - handle.normal * 0.08;
        let acquired = panel(&door, palm, PanelReach::uniform(0.15), 0.4, Vec3::ZERO).unwrap();
        assert_ne!(acquired.reach.point, handle.point);
        assert_eq!(acquired.outward, handle.normal);
    }

    #[test]
    fn observed_panel_retains_the_exact_production_acquisition_result() {
        let door = door(true);
        let mut scan = Scan::new();
        let entry = ScanEntry {
            branch:
                crate::controllers::physical_hands::pickup::diagnostics::scan::Branch::DoorPanel,
            object: GamePtr::new(0x80 as *const _),
            body: Some(3),
            door: Some((
                GamePtr::new(0x80 as *const _).unwrap(),
                door.slot,
                door.part_index,
            )),
            point: None,
            distance: None,
            mass_kg: None,
            result: ScanResult::Offered,
        };
        let refused = observed_panel(
            &door,
            Vec3::new(1.0, 3.0, 3.0),
            PanelReach::uniform(0.1),
            0.7,
            Vec3::ZERO,
            entry,
            &mut scan,
        );
        assert_eq!(refused, Err(PanelRefusal::OutOfReach));
        assert_eq!(
            scan.entries[0].unwrap().result,
            ScanResult::PanelRefused(PanelRefusal::OutOfReach)
        );
        let accepted = observed_panel(
            &door,
            handle_point(&door),
            PanelReach::uniform(0.1),
            0.7,
            Vec3::ZERO,
            entry,
            &mut scan,
        )
        .unwrap();
        assert_eq!(scan.entries[1].unwrap().result, ScanResult::Offered);
        assert_eq!(scan.entries[1].unwrap().point, Some(accepted.reach.point));
        assert_eq!(scan.entries[1].unwrap().door, entry.door);
    }

    #[test]
    fn a_closed_panel_at_its_handle_is_taken_by_the_handle() {
        let door = door(true);
        let acquisition = panel(
            &door,
            handle_point(&door),
            PanelReach::uniform(0.1),
            0.7,
            Vec3::ZERO,
        )
        .unwrap();
        assert_eq!(acquisition.reach.handle, 1.0);
        assert_eq!(acquisition.body, PanelBody::LatchedHandle);
    }

    #[test]
    fn a_closed_door_near_its_handle_closes_on_the_handle() {
        let closed = door(true);
        let near_handle = handle_point(&closed) + Vec3::Y * 0.1;
        let reach = PanelReach {
            box_m: 0.06,
            handle_m: 0.15,
            climb_above_handle_m: Some(0.2),
        };
        let acquisition = panel(&closed, near_handle, reach, 0.4, Vec3::ZERO).unwrap();
        assert_eq!(acquisition.body, PanelBody::LatchedHandle);
        assert_eq!(acquisition.reach.point, handle_point(&closed));
        // An open door is still reached only within the box reach.
        let open = door(false);
        let outside = Vec3::new(-0.1, 0.5, 0.5);
        assert_eq!(
            panel(&open, outside, reach, 0.4, Vec3::ZERO),
            Err(PanelRefusal::OutOfReach)
        );
    }

    #[test]
    fn an_open_panel_is_available_at_the_hinge_without_a_handle() {
        let acquisition = panel(
            &door(false),
            Vec3::ZERO,
            PanelReach::uniform(0.1),
            1.0,
            Vec3::ZERO,
        )
        .unwrap();
        assert_eq!(acquisition.reach.handle, 0.0);
        assert_eq!(
            acquisition.body,
            PanelBody::OpenPanel {
                object: GamePtr::new(0x80 as *const _).unwrap(),
                body: 3,
            }
        );
        assert!(acquisition.outward.is_finite());
        assert_ne!(acquisition.outward, Vec3::ZERO);
    }

    #[test]
    fn an_open_panel_still_requires_reach_and_its_own_body() {
        let mut door = door(false);
        assert!(
            panel(
                &door,
                Vec3::new(-0.125, 0.0, 0.0),
                PanelReach::uniform(0.125),
                1.0,
                Vec3::ZERO
            )
            .is_ok()
        );
        assert_eq!(
            panel(
                &door,
                Vec3::new(-0.25, 0.0, 0.0),
                PanelReach::uniform(0.125),
                1.0,
                Vec3::ZERO
            ),
            Err(PanelRefusal::OutOfReach)
        );
        door.body = None;
        assert_eq!(
            panel(&door, Vec3::ZERO, PanelReach::uniform(0.1), 1.0, Vec3::ZERO),
            Err(PanelRefusal::NoOpenBody)
        );
        door.door_box = None;
        assert_eq!(
            panel(&door, Vec3::ZERO, PanelReach::uniform(0.1), 1.0, Vec3::ZERO),
            Err(PanelRefusal::NoBox)
        );
    }

    #[test]
    fn a_latched_panel_with_a_separate_body_is_not_reclassified() {
        let mut door = door(true);
        door.body = Some((GamePtr::new(0x80 as *const _).unwrap(), 3));
        assert_eq!(
            panel(
                &door,
                Vec3::new(0.1, 1.0, 1.0),
                PanelReach::uniform(0.1),
                0.7,
                Vec3::ZERO,
            ),
            Err(PanelRefusal::LatchedWithOwnBody)
        );
    }
}
