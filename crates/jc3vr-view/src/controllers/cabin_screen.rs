//! The camera screen in an enclosed vehicle's cabin, as the vehicles place it and its pass draws it, with
//! the room around it where the vehicle's model has none.
//!
//! The vehicles, in a layer above, say on the game thread which screen a frame has ([`set_screen`]), and
//! the vehicle's own render update says where the frame draws the vehicle ([`set_vehicle`]). The two meet
//! in the frame's draw ([`placed`]), so the screen sits on the dashboard the eyes see, however fast the
//! vehicle moves.

use glam::{Mat4, Vec3};
use jc3vr_core::render_frame::RenderFrameSlot;

use crate::views::ViewId;

/// The [extra view](crate::views) that is the screen's picture: the vehicles ask for it, and the screen's
/// pass shows it.
pub const VIEW: ViewId = ViewId::new("cabin screen");

/// A flat screen.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct CabinScreen {
    pub centre: Vec3,
    /// From the centre to the middle of the right edge, as the driver sees it, and of the top edge.
    pub right: Vec3,
    pub up: Vec3,
    /// How far a frame reaches beyond the picture on every side, metres.
    pub frame_m: f32,
    /// What the picture is multiplied by.
    pub brightness: f32,
    /// The space it is in, which its glass mirrors.
    pub room: CabinRoom,
    /// Whether to draw that space as a plain room, for a vehicle whose model has no inside.
    pub draw_room: bool,
}

/// The space in a cabin, as a box seen from inside.
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct CabinRoom {
    pub centre: Vec3,
    /// From the centre to the middle of the right wall, the ceiling, and the wall behind the driver.
    pub right: Vec3,
    pub up: Vec3,
    pub back: Vec3,
}

impl CabinRoom {
    /// Whether `point`, in the space the room is placed in, is inside it.
    pub fn holds(&self, point: Vec3) -> bool {
        let to = point - self.centre;
        [self.right, self.up, self.back]
            .iter()
            .all(|half| to.dot(*half).abs() <= half.length_squared())
    }

    fn placed(&self, vehicle: Mat4) -> Self {
        Self {
            centre: vehicle.transform_point3(self.centre),
            right: vehicle.transform_vector3(self.right),
            up: vehicle.transform_vector3(self.up),
            back: vehicle.transform_vector3(self.back),
        }
    }
}

impl CabinScreen {
    /// The screen of a vehicle's own space where `vehicle` places it in the world.
    fn placed(&self, vehicle: Mat4) -> Self {
        Self {
            centre: vehicle.transform_point3(self.centre),
            right: vehicle.transform_vector3(self.right),
            up: vehicle.transform_vector3(self.up),
            frame_m: self.frame_m,
            brightness: self.brightness,
            room: self.room.placed(vehicle),
            draw_room: self.draw_room,
        }
    }
}

/// Give the frame being prepared the screen of the vehicle at `vehicle`, in that vehicle's own space, or
/// none. Game thread, once a frame.
pub fn set_screen(screen: Option<(usize, CabinScreen)>) {
    SCREEN.set(screen);
}

/// Record where the frame being prepared draws the vehicle at `vehicle`. Any thread, in the vehicle's
/// render update.
pub fn set_vehicle(vehicle: usize, world: Mat4) {
    VEHICLE.set((vehicle, world));
}

/// Where the frame this thread prepares or draws has the vehicle at `vehicle`, as far as it is known.
pub fn vehicle(vehicle: usize) -> Option<Mat4> {
    VEHICLE
        .get()
        .filter(|(at, world)| *at == vehicle && world.is_finite())
        .map(|(_, world)| world)
}

/// The screen of the frame this thread draws, placed in the world.
pub fn placed() -> Option<CabinScreen> {
    let (at, screen) = SCREEN.get().flatten()?;
    Some(screen.placed(vehicle(at)?))
}

static SCREEN: RenderFrameSlot<Option<(usize, CabinScreen)>> = RenderFrameSlot::new();
static VEHICLE: RenderFrameSlot<(usize, Mat4)> = RenderFrameSlot::new();

#[cfg(test)]
mod tests {
    use glam::Quat;

    use super::*;

    /// The one test of the statics: a screen is placed by its own vehicle alone.
    #[test]
    fn a_screen_rides_its_own_vehicle() {
        let screen = CabinScreen {
            centre: Vec3::new(0.0, 1.0, -1.0),
            right: Vec3::X * 0.2,
            up: Vec3::Y * 0.1,
            frame_m: 0.0,
            brightness: 1.0,
            room: CabinRoom {
                centre: Vec3::Y,
                right: Vec3::X,
                up: Vec3::Y,
                back: Vec3::Z,
            },
            draw_room: false,
        };
        let world = Mat4::from_rotation_translation(
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(10.0, 0.0, 0.0),
        );
        set_screen(Some((1, screen)));
        assert!(placed().is_none());
        set_vehicle(2, world);
        assert!(placed().is_none(), "another vehicle does not place it");
        set_vehicle(1, world);
        let at = placed().unwrap();
        assert!(at.centre.distance(Vec3::new(9.0, 1.0, 0.0)) < 1e-5);
        assert!(at.right.distance(Vec3::NEG_Z * 0.2) < 1e-6);
        set_screen(None);
        assert!(placed().is_none());
    }
}
