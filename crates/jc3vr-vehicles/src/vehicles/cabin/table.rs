//! The cabin table: `data/vehicles/cabins.toml`, the vehicles a driver cannot see out of and the camera
//! screen each one has instead ([`CABINS`]). A cabin is keyed by the name of the part its measures are
//! taken in.

use std::collections::HashSet;

use glam::{Quat, Vec2, Vec3};
use jc3vr_core::{
    config::{Invalid, nonnegative, positive, range},
    data::Data,
};
use jc3vr_view::{
    controllers::cabin_screen::{CabinRoom, CabinScreen},
    views::Pose,
};
use serde::Deserialize;

jc3vr_core::data_file! {
    /// The cabin table.
    pub static CABINS: CabinFile = "vehicles/cabins.toml";
}

/// The vehicles without windows, the screen in each one's cabin, and the camera outside that the screen
/// shows. Places are metres in the vehicle's own space: +X right, +Y up, and -Z ahead.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CabinFile {
    /// What every screen shares.
    pub picture: PictureTuning,
    /// One vehicle's cabin.
    pub cabin: Vec<CabinEntry>,
}

/// What every screen shares.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureTuning {
    /// What the picture's brightness is multiplied by on the screen.
    pub brightness: f32,
    /// How far behind the camera the game still keeps the world, in metres. It must reach past the
    /// vehicle's tail, or parts of the vehicle vanish around the driver.
    pub world_behind_m: f32,
    /// How far outside the cabin's walls the driver's eyes may lean before they see the world again, in
    /// metres.
    pub lean_out_m: f32,
}

/// One vehicle's cabin.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CabinEntry {
    /// The name of the vehicle's part that is its cabin.
    pub part: String,
    /// The lowest corner of the space inside the cabin's walls.
    pub inside_min: Vec3,
    /// The highest corner of the space inside the cabin's walls.
    pub inside_max: Vec3,
    /// Whether the vehicle's model has no cabin: the space inside is then drawn as a plain dark room, in
    /// place of the hull around it.
    pub room: bool,
    /// Where the axis is that the cabin turns about with the vehicle's turret, across and along the
    /// vehicle, for a driver who sits in the turret. The cabin's other places are for a turret that points
    /// dead ahead. A cabin in the hull has no such axis.
    pub turret_axis: Option<Vec2>,
    /// The screen the driver looks at.
    pub screen: ScreenEntry,
    /// The camera outside whose picture the screen shows.
    pub camera: CameraEntry,
}

/// The screen the driver looks at.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenEntry {
    /// The screen's centre.
    pub centre: Vec3,
    /// The screen's width and height, in metres.
    pub size_m: Vec2,
    /// How far the screen leans back, in degrees: zero is upright, facing the driver.
    pub lean_deg: f32,
    /// How wide a frame to draw around the screen, in metres: zero where the vehicle's own model has one.
    pub frame_m: f32,
}

/// The camera outside whose picture the screen shows.
#[derive(Copy, Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraEntry {
    /// Where the camera sits on the vehicle.
    pub position: Vec3,
    /// How far up the camera looks, in degrees; a negative angle looks down.
    pub pitch_deg: f32,
    /// How wide a field the camera sees, in degrees across.
    pub fov_deg: f32,
    /// The picture's width in pixels; its height follows from the screen's shape.
    pub width_px: u32,
}

impl CabinEntry {
    /// The plain room the space inside is drawn as, for a vehicle whose model has no cabin.
    pub(super) fn room(&self) -> Option<CabinRoom> {
        let half = (self.inside_max - self.inside_min) * 0.5;
        self.room.then(|| CabinRoom {
            centre: self.inside_min + half,
            right: Vec3::X * half.x,
            up: Vec3::Y * half.y,
            back: Vec3::Z * half.z,
        })
    }

    /// Whether `point`, in the vehicle's own space, is inside the walls or within `margin` of them.
    pub(super) fn holds(&self, point: Vec3, margin: f32) -> bool {
        point.cmpge(self.inside_min - margin).all() && point.cmple(self.inside_max + margin).all()
    }

    fn validate(&self) -> Result<(), Invalid> {
        let at = |key: &str| format!("cabin {}: {key}", self.part);
        if !self.inside_min.cmplt(self.inside_max).all() {
            return Err(Invalid(format!(
                "{} must be below inside_max on every axis",
                at("inside_min")
            )));
        }
        for (key, place) in self
            .turret_axis
            .iter()
            .flat_map(|axis| [("across", axis.x), ("along", axis.y)])
        {
            range(&at(&format!("turret_axis {key}")), place, -20.0, 20.0)?;
        }
        for (key, side) in [
            ("width", self.screen.size_m.x),
            ("height", self.screen.size_m.y),
        ] {
            positive(&at(&format!("screen.size_m {key}")), side, 10.0)?;
        }
        range(&at("screen.lean_deg"), self.screen.lean_deg, -90.0, 90.0)?;
        nonnegative(&at("screen.frame_m"), self.screen.frame_m, 1.0)?;
        if !(16..=4096).contains(&self.camera.width_px) {
            return Err(Invalid(format!(
                "{} must be in [16, 4096], got {}",
                at("camera.width_px"),
                self.camera.width_px
            )));
        }
        range(&at("camera.pitch_deg"), self.camera.pitch_deg, -90.0, 90.0)?;
        range(&at("camera.fov_deg"), self.camera.fov_deg, 1.0, 150.0)
    }
}

impl ScreenEntry {
    /// The screen in the vehicle's own space, in `room` when the cabin has none of its own.
    pub(super) fn placed(&self, brightness: f32, room: Option<CabinRoom>) -> CabinScreen {
        let lean = Quat::from_rotation_x(-self.lean_deg.to_radians());
        CabinScreen {
            centre: self.centre,
            right: Vec3::X * (self.size_m.x * 0.5),
            up: lean * Vec3::Y * (self.size_m.y * 0.5),
            frame_m: self.frame_m,
            brightness,
            room,
        }
    }
}

impl CameraEntry {
    /// The camera in the vehicle's own space.
    pub(super) fn pose(&self) -> Pose {
        Pose {
            position: self.position,
            orientation: Quat::from_rotation_x(self.pitch_deg.to_radians()),
        }
    }

    /// The size of the picture of `screen`, pixels.
    pub(super) fn size(&self, screen: &ScreenEntry) -> [u32; 2] {
        let height = self.width_px as f32 * screen.size_m.y / screen.size_m.x;
        [self.width_px, (height.round() as u32).max(1)]
    }

    /// The vertical field, radians, of a picture `width` by `height`.
    pub(super) fn fov_y(&self, [width, height]: [u32; 2]) -> f32 {
        let across = (self.fov_deg.to_radians() * 0.5).tan();
        2.0 * (across * height as f32 / width as f32).atan()
    }
}

impl Data for CabinFile {
    fn validate(&self) -> Result<(), Invalid> {
        let picture = &self.picture;
        nonnegative("picture.brightness", picture.brightness, 10.0)?;
        nonnegative("picture.world_behind_m", picture.world_behind_m, 200.0)?;
        nonnegative("picture.lean_out_m", picture.lean_out_m, 2.0)?;
        let mut seen = HashSet::new();
        for cabin in &self.cabin {
            cabin.validate()?;
            if !seen.insert(cabin.part.as_str()) {
                return Err(Invalid(format!("cabin {} repeats", cabin.part)));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_screen_is_before_its_cabins_walls_and_its_camera_outside() {
        let table = CABINS.get();
        for cabin in &table.cabin {
            let screen = cabin.screen.placed(1.0, cabin.room());
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = screen.centre + screen.right * x + screen.up * y;
                assert!(cabin.holds(corner, 0.0), "{}: {corner}", cabin.part);
            }
            assert!(
                !cabin.holds(cabin.camera.position, 0.0),
                "{}: the camera is inside",
                cabin.part
            );
        }
    }

    #[test]
    fn the_picture_has_the_screens_shape_and_the_cameras_field() {
        let screen = ScreenEntry {
            centre: Vec3::ZERO,
            size_m: Vec2::new(0.4, 0.2),
            lean_deg: 0.0,
            frame_m: 0.0,
        };
        let camera = CameraEntry {
            position: Vec3::ZERO,
            pitch_deg: 0.0,
            fov_deg: 90.0,
            width_px: 1000,
        };
        let size = camera.size(&screen);
        assert_eq!(size, [1000, 500]);
        assert!(((camera.fov_y(size) * 0.5).tan() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn a_screen_leans_its_top_away_from_the_driver() {
        let entry = ScreenEntry {
            centre: Vec3::ZERO,
            size_m: Vec2::ONE,
            lean_deg: 30.0,
            frame_m: 0.0,
        };
        let up = entry.placed(1.0, None).up;
        assert!(up.y > 0.0 && up.z < 0.0, "ahead is -Z: {up}");
    }
}
