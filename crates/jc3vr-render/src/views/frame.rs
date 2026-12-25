//! An extra view's frame: the size of the corner it is drawn into, the scale that makes the engine's
//! own viewports cover that corner, its projection, and the engine camera built from them.

use glam::{Mat4, Vec2, Vec3};
use jc3gi::{
    camera::camera::{Camera, CameraState},
    types::math::Matrix4,
};
use jc3vr_view::{
    fsr::jitter::translation,
    views::{Pose, ViewCamera, ViewRequest},
    vr::projection::{Fov, OffAxisProjection},
    world_view::WorldView,
};

/// The pixels a view covers of targets of size `target`: what it asks for, kept inside them.
pub(super) fn corner(requested: [u32; 2], target: [u32; 2]) -> [u32; 2] {
    [
        requested[0].min(target[0]).max(1),
        requested[1].min(target[1]).max(1),
    ]
}

/// The scale the engine turns a `target`-wide viewport into a `size`-wide one with. The engine rounds
/// the scaled side up, so the scale is the largest that does not reach past `size`: the quotient's own
/// rounding would add a pixel for some sizes.
pub(super) fn corner_scale(target: u32, size: u32) -> f32 {
    let (target, size) = (target as f32, size as f32);
    let mut scale = size / target;
    while target * scale > size {
        scale = scale.next_down();
    }
    scale
}

/// A view's field, planes, and pose.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lens {
    pub(super) pose: Pose,
    /// The half-widths at unit distance, the margin included.
    pub(super) tan: [f32; 2],
    pub(super) near: f32,
    pub(super) far: f32,
}

impl Lens {
    /// `request` drawn into `size` pixels, in a scene with the planes `scene`.
    pub(super) fn new(request: &ViewRequest, size: [u32; 2], scene: [f32; 2]) -> Self {
        let up = (request.fov_y * 0.5).tan() * (1.0 + request.margin);
        Self {
            pose: request.pose,
            tan: [up * size[0] as f32 / size[1] as f32, up],
            near: request.near.unwrap_or(scene[0]),
            far: scene[1],
        }
    }

    /// The lens with its field wider by `angle` radians on every side, short of a half-sphere.
    pub(super) fn widened(self, angle: f32) -> Self {
        const WIDEST: f32 = 1.5;
        Self {
            tan: self
                .tan
                .map(|tan| (tan.atan() + angle).clamp(0.0, WIDEST).tan().max(tan)),
            ..self
        }
    }

    /// The lens `distance` metres further back, which sees all it saw and what stood just behind it.
    pub(super) fn moved_back(mut self, distance: f32) -> Self {
        self.pose.position += self.pose.orientation * Vec3::Z * distance;
        self
    }

    /// The corners of the field `distance` metres out.
    pub(super) fn corners(&self, distance: f32) -> [Vec3; 4] {
        let [right, up] = self.tan;
        [[-right, -up], [right, -up], [-right, up], [right, up]].map(|[x, y]| {
            self.pose.position + self.pose.orientation * (Vec3::new(x, y, -1.0) * distance)
        })
    }

    fn projection(&self) -> OffAxisProjection {
        let [right, up] = self.tan.map(f32::atan);
        OffAxisProjection::new(
            Fov {
                left: -right,
                right,
                up,
                down: -up,
            },
            self.near,
            self.far,
        )
    }

    /// The camera a consumer of the image maps through.
    pub(super) fn view_camera(&self) -> ViewCamera {
        ViewCamera {
            pose: self.pose,
            projection: Mat4::from(self.projection().reverse_z),
        }
    }

    /// The camera the engine picks the world for, while a view with this lens has it.
    pub(super) fn world_view(&self) -> WorldView {
        WorldView::new(
            Mat4::from_rotation_translation(self.pose.orientation, self.pose.position),
            Mat4::from(self.projection().standard_depth),
        )
    }

    /// The engine camera the passes draw with: `eyes`, the frame's render camera, with everything the
    /// view decides replaced. Its previous matrices are its current ones, so nothing it draws moves on
    /// the screen: no pass of the walk keeps a history.
    ///
    /// # Safety
    ///
    /// The engine is up, and nothing writes `eyes` meanwhile.
    pub(super) unsafe fn engine_camera(&self, eyes: &Camera, size: [u32; 2]) -> Camera {
        // SAFETY: a camera is plain data the engine itself copies by assignment.
        let mut camera = unsafe { std::ptr::read(eyes) };
        let world = Mat4::from_rotation_translation(self.pose.orientation, self.pose.position);
        let projection = self.projection();
        let view = Matrix4::from(world.inverse());

        camera.m_TransformF = Matrix4::from(world);
        camera.m_PreviousTransformF = camera.m_TransformF;
        camera.m_View = view;
        camera.m_Projection = projection.standard_depth;
        camera.m_ProjectionF = projection.reverse_z;
        camera.m_ViewProjection = view * projection.standard_depth;
        camera.m_ViewProjectionF = view * projection.reverse_z;
        camera.m_PreviousView = view;
        camera.m_PreviousViewF = view;
        camera.m_PreviousProj = camera.m_Projection;
        camera.m_PreviousProjF = camera.m_ProjectionF;
        camera.m_PreviousViewProjection = camera.m_ViewProjection;
        camera.m_PreviousViewProjectionF = camera.m_ViewProjectionF;

        let fov = 2.0 * self.tan[1].atan();
        camera.m_FOV = fov;
        camera.m_FOVT0 = fov;
        camera.m_FOVT1 = fov;
        camera.m_FOVProjFactor = self.tan[1].recip();
        camera.m_Near = self.near;
        camera.m_Far = self.far;
        camera.m_AspectRatio = size[0] as f32 / size[1] as f32;
        camera.m_Width = size[0] as i32;
        camera.m_Height = size[1] as i32;

        // The engine builds the planes of a camera that is not yet a render camera, from the
        // standard-depth matrices.
        let state = camera.m_StateBitfield;
        camera.m_StateBitfield.remove(CameraState::m_IsRenderCamera);
        let transform = camera.m_TransformF;
        // SAFETY: `camera` is a whole engine camera, and both calls only read and write it.
        unsafe {
            camera.m_FOVFactor = camera.CalculateFovFactor();
            camera.UpdateFrustum(&transform);
        }
        camera.m_StateBitfield = state;
        camera
    }
}

/// Move what `camera` draws by `offset` in its clip space.
pub(super) fn shift(camera: &mut Camera, offset: Vec2) {
    let shift = translation(offset);
    for matrix in [
        &mut camera.m_Projection,
        &mut camera.m_ProjectionF,
        &mut camera.m_ViewProjection,
        &mut camera.m_ViewProjectionF,
        &mut camera.m_PreviousProj,
        &mut camera.m_PreviousProjF,
        &mut camera.m_PreviousViewProjection,
        &mut camera.m_PreviousViewProjectionF,
    ] {
        *matrix = Matrix4::from(shift * Mat4::from(*matrix));
    }
}

#[cfg(test)]
mod tests {
    use glam::{Quat, Vec4};
    use jc3vr_view::views::{Exclude, ViewExposure, ViewQuality};
    use test_case::test_case;

    use super::*;

    /// The engine's own rounding of a scaled viewport side.
    fn engine_side(side: u32, scale: f32) -> i32 {
        let scaled = side as f32 * scale;
        let whole = scaled as i32 as f32;
        if whole - scaled < 0.0 {
            whole as i32 + 1
        } else {
            whole as i32
        }
    }

    #[test]
    fn the_engines_viewport_covers_exactly_the_corner() {
        for target in [7168, 3584, 3561, 2160, 1920, 1080, 5374, 4999] {
            for size in [1, 63, 512, 768, 1000, 1024, 1079] {
                let scale = corner_scale(target, size);
                assert_eq!(
                    engine_side(target, scale),
                    size as i32,
                    "{size} of {target}"
                );
                assert!(scale <= 1.0);
            }
        }
        assert_eq!(corner_scale(3561, 3561), 1.0);
    }

    #[test_case([1024, 1024], [7168, 3561], [1024, 1024]; "fits")]
    #[test_case([1280, 720], [1024, 1024], [1024, 720]; "wider than the targets")]
    fn a_view_stays_inside_the_targets(requested: [u32; 2], target: [u32; 2], expected: [u32; 2]) {
        assert_eq!(corner(requested, target), expected);
    }

    fn lens(margin: f32) -> Lens {
        let request = ViewRequest {
            pose: Pose {
                position: Vec3::new(10.0, 20.0, 30.0),
                orientation: Quat::from_rotation_y(0.7),
            },
            fov_y: 5.0_f32.to_radians(),
            size: [1024, 512],
            near: None,
            exclude: Exclude::default(),
            zoom: 1.0,
            margin,
            rate: 1,
            priority: 0,
            quality: ViewQuality::FULL,
            exposure: ViewExposure::Eyes,
            world: None,
        };
        Lens::new(&request, request.size, [0.1, 10_000.0])
    }

    #[test]
    fn a_widened_field_reaches_further_by_the_angle() {
        let narrow = lens(0.0);
        let wide = narrow.widened(5.0_f32.to_radians());
        for (narrow, wide) in narrow.tan.into_iter().zip(wide.tan) {
            assert!((wide.atan() - narrow.atan() - 5.0_f32.to_radians()).abs() < 1e-5);
        }
        assert!(
            narrow
                .widened(3.0)
                .tan
                .iter()
                .all(|tan| *tan > 0.0 && tan.is_finite())
        );
    }

    /// The edge of the requested field lands at the edge of the image, or inside it by the margin.
    #[test_case(0.0)]
    #[test_case(0.2)]
    fn the_field_fills_the_image_up_to_its_margin(margin: f32) {
        let camera = lens(margin).view_camera();
        let up = 2.5_f32.to_radians().tan();
        let edge = camera.pose.orientation * Vec3::new(2.0 * up, up, -1.0) * 50.0;
        let clip = camera.offset_view_projection() * Vec4::from((edge, 1.0));
        let expected = 1.0 / (1.0 + margin);
        assert!((clip.x / clip.w - expected).abs() < 1e-4);
        assert!((clip.y / clip.w - expected).abs() < 1e-4);
    }
}
