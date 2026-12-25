//! `RenderBlockParticle::Draw`: the lens flares, such as the headlights' at night, for each eye and for an
//! extra view.
//!
//! The engine makes the sprites of a flare with the eyes' centre camera while it prepares the frame, as
//! slopes from that camera's axis: one at the source, and more along the line from there to the centre of
//! the screen. The draw scales them by the projection, and uploads the place its source has on the
//! viewport, where the pixel shader looks in the depth buffer whether anything stands before it.
//!
//! That is right for one camera that looks straight through the middle of its screen and covers the whole
//! targets. An eye looks from beside the centre camera through a lens that is off its middle, and an extra
//! view from anywhere. Under the collapse an eye covers half the targets, and a view covers a corner. So
//! the draw runs once for each of them ([`Screen`]), with three things changed:
//!
//! - the render context holds the screen's own camera, which tells where the source is on it;
//! - that place is moved to the screen's part of the targets on its way to the shader
//!   ([`source_on_targets`]);
//! - the viewport is moved aside by as much as the source lies from where the engine put it, and widened
//!   to take in all that then shows ([`placement`]), with a scissor rectangle to keep the sprites to the
//!   screen's part. Only the sprites towards the centre, which nothing in the scene tells the place of,
//!   are a little off.
//!
//! Left alone under the collapse, an eye looks for the source at a pixel of the wrong place, mostly of the
//! other eye's half, and what stands there hides the flare or lets it through a wall.

use std::cell::Cell;

use detours_macro::detour;
use glam::{Mat4, Vec2, Vec3};
use jc3gi::{
    graphics_engine::{
        graphics_engine::RenderContext,
        render_block::{ParticleBlockFlags, RBIInfo, RenderBlockParticle},
    },
    types::math::Matrix4,
};
use jc3vr_view::stereo::{
    active, center_transform, collapse_eye,
    config::SinglePassSwitch,
    current_eye_view,
    engine_context::EngineContext,
    extra_view::{self, ExtraView},
    layout::collapse_active,
};
use re_utilities::hook_library::HookLibrary;
use windows::Win32::{
    Foundation::RECT,
    Graphics::Direct3D11::{D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION, D3D11_VIEWPORT},
};

use crate::{
    hooks::graphics_engine::reconstruction::{
        corner::{Corner, CornerMask},
        current_viewport,
    },
    stereo::single_pass::{config_flags, draw_per_eye_half_ignoring_bound_vs},
};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&RENDER_BLOCK_PARTICLE_DRAW_BINDER)
}

#[detour(address = jc3gi::graphics_engine::render_block::RenderBlockParticle::Draw_ADDRESS)]
fn render_block_particle_draw(
    this: *const RenderBlockParticle,
    rc: *mut RenderContext,
    info: *const RBIInfo,
) {
    let draw = || {
        RENDER_BLOCK_PARTICLE_DRAW
            .get()
            .unwrap()
            .call(this, rc, info)
    };
    let view = extra_view::current();
    // SAFETY: the engine draws a live block.
    let flags = unsafe { (*this).m_Flags };
    // A flare is marked as on the screen too, so it is told first.
    if !flags.contains(ParticleBlockFlags::FLARE) {
        // What hangs on the eyes' camera, as drops on its lens do, is no part of what a view sees.
        if view.is_none() || !flags.contains(ParticleBlockFlags::ON_SCREEN) {
            draw();
        }
        return;
    }
    let Some(center) = center_transform().map(Mat4::from) else {
        return draw();
    };
    // SAFETY: the engine draws with a live context and info.
    let source = unsafe {
        let mut transform = Matrix4::default();
        (*info).GetMatrix(&raw mut transform, (*rc).m_RenderFrameIndex as i32);
        Mat4::from(transform).w_axis.truncate()
    };
    let draw_on = |screen: Screen| {
        // SAFETY: `rc` is the live context the block draws with, on this thread.
        unsafe { screen.draw(rc, center, source, draw) };
    };
    if let Some(view) = view {
        return draw_on(Screen::of_view(&view));
    }
    if !active() || !config_flags().has(SinglePassSwitch::FlaresPerEye) {
        return draw();
    }
    if !collapse_active() {
        return Screen::of_dispatch().map_or_else(draw, draw_on);
    }
    let split = draw_per_eye_half_ignoring_bound_vs(|eye| {
        if let Some(screen) = Screen::of_half(eye) {
            draw_on(screen);
        }
    });
    if !split {
        draw();
    }
}

/// The fragment constants a flare's draw is uploading, with the place of its source moved to the part of
/// the targets the flare is drawn on; `None` for any other upload. The fragment constants detour's half of
/// the flares.
///
/// # Safety
///
/// `data` must point to `rows` float4 rows when it is not null.
pub(crate) unsafe fn source_on_targets(
    buffer: i32,
    first_row: u32,
    data: *const f32,
    rows: u32,
) -> Option<[f32; 4]> {
    let sought = SOUGHT.get()?;
    if (buffer, first_row, rows) != SOURCE_UPLOAD || data.is_null() {
        return None;
    }
    // SAFETY: per this function's contract, one row of four floats, which are aligned as such at least.
    let [u, v, depth, rest] = unsafe { data.cast::<[f32; 4]>().read_unaligned() };
    let [u, v] = sought.on_targets([u, v]);
    Some([u, v, depth, rest])
}

/// The buffer, the first row, and the rows of the upload that holds the place of a flare's source.
const SOURCE_UPLOAD: (i32, u32, u32) = (1, 0, 1);

/// A part of the targets, in texture coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    origin: [f32; 2],
    size: [f32; 2],
}

/// Where a flare's source is looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sought {
    part: Part,
    /// How far from a source the shader looks, as a share of the part.
    reach: [f32; 2],
}

impl Sought {
    /// Where a place on the part's own screen lies on the targets. A place at the edge or past it is moved
    /// in by as much as the shader looks about it, or it would look in what is drawn beside the part.
    fn on_targets(&self, place: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|axis| {
            let reach = self.reach[axis].min(0.5);
            let place = place[axis].clamp(reach, 1.0 - reach);
            self.part.origin[axis] + place * self.part.size[axis]
        })
    }
}

/// How far from a flare's source its pixel shader looks in the depth buffer, in pixels, rounded up.
const SHADER_REACH_PX: f32 = 7.0;

/// What a flare is drawn on: an eye, or an extra view.
struct Screen {
    /// The camera's world transform.
    world: Mat4,
    projection: Mat4,
    part: Part,
}

impl Screen {
    fn of_view(view: &ExtraView) -> Self {
        Self {
            world: view.world,
            projection: view.projection,
            part: Part {
                origin: [0.0; 2],
                size: std::array::from_fn(|axis| view.size[axis] as f32 / view.target[axis] as f32),
            },
        }
    }

    /// The whole of the targets, for the eye a dispatch without the collapse draws.
    fn of_dispatch() -> Option<Self> {
        let (view, projection) = current_eye_view()?;
        Some(Self {
            world: view.inverse(),
            projection,
            part: Part {
                origin: [0.0; 2],
                size: [1.0; 2],
            },
        })
    }

    /// The half of the double-wide targets `eye` is drawn into under the collapse.
    fn of_half(eye: usize) -> Option<Self> {
        let camera = collapse_eye(eye)?;
        Some(Self {
            world: camera.world(),
            projection: Mat4::from(camera.params.projection_reverse_z),
            part: Part {
                origin: [eye as f32 * 0.5, 0.0],
                size: [0.5, 1.0],
            },
        })
    }

    /// Run `draw`, the draw of a flare whose source is at `source` and whose sprites the camera at `center`
    /// placed, for this screen, whose viewport is bound.
    ///
    /// # Safety
    ///
    /// `rc` is the live render context `draw` draws with, on this thread.
    unsafe fn draw(&self, rc: *mut RenderContext, center: Mat4, source: Vec3, draw: impl FnOnce()) {
        let (Some(viewport), Some(d3d)) = (current_viewport(), EngineContext::get()) else {
            return;
        };
        let Some(placed) = placement(center, self.world, self.projection, &viewport, source) else {
            return;
        };
        let Some(_mask) = CornerMask::raise(Corner::Pixels(pixels(&viewport))) else {
            return;
        };
        let bind = |viewport| {
            // SAFETY: the immediate context under the engine's mutex. The viewport detour leaves a bind
            // alone both inside a view's walk and while a block is drawn for one eye.
            d3d.with_lock(|ctx| unsafe { ctx.RSSetViewports(Some(&[viewport, viewport])) });
        };
        let view_projection = self.projection * self.world.inverse();
        let mut projection = self.projection;
        projection.x_axis.x /= placed.widened;
        projection.y_axis.y /= placed.widened;
        // SAFETY: per this function's contract; nothing else touches the context during the draw.
        let camera = unsafe {
            [
                (&raw mut (*rc).m_ProjectionF).replace(projection.into()),
                (&raw mut (*rc).m_ViewProjectionF).replace(view_projection.into()),
            ]
        };
        SOUGHT.set(Some(Sought {
            part: self.part,
            reach: [viewport.Width, viewport.Height].map(|side| SHADER_REACH_PX / side),
        }));
        bind(placed.viewport);
        draw();
        bind(viewport);
        SOUGHT.set(None);
        let [projection, view_projection] = camera;
        // SAFETY: as above.
        unsafe {
            (*rc).m_ProjectionF = projection;
            (*rc).m_ViewProjectionF = view_projection;
        }
    }
}

/// How the sprites of a flare are put on a screen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    viewport: D3D11_VIEWPORT,
    /// How many times larger the viewport is than the screen, which the sprites are scaled down by.
    widened: f32,
}

/// The viewport that puts the sprites of a flare, whose source is at `source`, where the camera at `world`
/// sees it on the screen `viewport` covers, or `None` when the source is behind either camera. The engine
/// placed them for the camera at `center`, and scales them as `projection` does without the rest of it.
///
/// What a viewport does not cover is not drawn, so one that was only moved would lose the sprites the
/// engine put beyond the edge of its own screen, however well this one sees them. It is therefore widened
/// about its middle until it covers the screen again.
fn placement(
    center: Mat4,
    world: Mat4,
    projection: Mat4,
    viewport: &D3D11_VIEWPORT,
    source: Vec3,
) -> Option<Placement> {
    let ahead = |seen: Vec3| (seen.z < 0.0).then_some(seen);
    let from = ahead(center.inverse().transform_point3(source))?;
    let from = Vec2::new(
        projection.x_axis.x * from.x / -from.z,
        projection.y_axis.y * from.y / -from.z,
    );
    let to = projection.project_point3(ahead(world.inverse().transform_point3(source))?);
    let aside = to.truncate() - from;
    let widened = 1.0 + aside.abs().max_element();
    let half = Vec2::new(viewport.Width, viewport.Height) * 0.5;
    let middle = Vec2::new(viewport.TopLeftX, viewport.TopLeftY)
        + half
        + aside * half * Vec2::new(1.0, -1.0);
    let size = half * 2.0 * widened;
    let origin = middle - size * 0.5;
    (size.max_element() <= LARGEST_PX).then_some(Placement {
        viewport: D3D11_VIEWPORT {
            TopLeftX: origin.x,
            TopLeftY: origin.y,
            Width: size.x,
            Height: size.y,
            ..*viewport
        },
        widened,
    })
}

/// The largest side of a viewport every device takes. Only a narrow screen that looks far from where the
/// eyes do needs a larger one, and goes without the flare.
const LARGEST_PX: f32 = D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION as f32;

/// The pixels `viewport` covers.
fn pixels(viewport: &D3D11_VIEWPORT) -> RECT {
    RECT {
        left: viewport.TopLeftX as i32,
        top: viewport.TopLeftY as i32,
        right: (viewport.TopLeftX + viewport.Width) as i32,
        bottom: (viewport.TopLeftY + viewport.Height) as i32,
    }
}

thread_local! {
    /// Where the source of the flare this thread draws is looked for.
    static SOUGHT: Cell<Option<Sought>> = const { Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use glam::Vec4;
    use test_case::test_case;

    use super::*;

    /// The right half of a pair of screens, each of 512 pixels.
    const SCREEN: D3D11_VIEWPORT = D3D11_VIEWPORT {
        TopLeftX: 512.0,
        TopLeftY: 0.0,
        Width: 512.0,
        Height: 512.0,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    };

    /// The projection of a narrow field, `shear` off the middle of its screen.
    fn projection(shear: f32) -> Mat4 {
        Mat4::from_cols(
            Vec4::X * 4.0,
            Vec4::Y * 4.0,
            Vec4::new(shear, 0.0, 0.0, -1.0),
            Vec4::new(0.0, 0.0, 0.1, 0.0),
        )
    }

    /// Where the sprite the engine puts at the source ends up, in pixels, for a camera `yaw` radians to the
    /// left of the centre camera, and whether the viewport covers it and the whole screen.
    fn drawn(yaw: f32, shear: f32, source: Vec3) -> Option<([f32; 2], bool)> {
        let projection = projection(shear);
        let world = Mat4::from_rotation_y(yaw);
        let placed = placement(Mat4::IDENTITY, world, projection, &SCREEN, source)?;
        let sprite = Vec2::new(source.x, source.y) / -source.z * 4.0 / placed.widened;
        let port = placed.viewport;
        let at = [
            port.TopLeftX + (sprite.x + 1.0) * 0.5 * port.Width,
            port.TopLeftY + (1.0 - sprite.y) * 0.5 * port.Height,
        ];
        let covers = port.TopLeftX <= SCREEN.TopLeftX + 0.01
            && port.TopLeftX + port.Width >= SCREEN.TopLeftX + SCREEN.Width - 0.01
            && port.TopLeftY <= 0.01
            && port.TopLeftY + port.Height >= SCREEN.Height - 0.01;
        Some((at, covers && sprite.abs().max_element() <= 1.0))
    }

    /// Where the camera itself sees the source, in pixels.
    fn seen(yaw: f32, shear: f32, source: Vec3) -> [f32; 2] {
        let view = Mat4::from_rotation_y(yaw).inverse();
        let at = projection(shear).project_point3(view.transform_point3(source));
        [768.0 + at.x * 256.0, 256.0 - at.y * 256.0]
    }

    /// The last is far outside the engine's own screen, and in the middle of the camera's.
    #[test_case(0.0, 0.0, Vec3::new(3.0, 1.0, -20.0); "the same camera")]
    #[test_case(0.05, 0.0, Vec3::new(0.0, 1.0, -20.0); "a camera turned a little")]
    #[test_case(0.0, 0.2, Vec3::new(-2.0, 0.0, -20.0); "a lens off its middle")]
    #[test_case(-0.7, 0.0, Vec3::new(16.84, 0.0, -20.0); "a camera turned away")]
    fn a_flare_is_drawn_where_its_source_is_seen(yaw: f32, shear: f32, source: Vec3) {
        let (at, whole) = drawn(yaw, shear, source).expect("the source is before both cameras");
        let expected = seen(yaw, shear, source);
        assert!(whole, "{at:?} is cut off");
        assert!(
            (0..2).all(|axis| (at[axis] - expected[axis]).abs() < 0.1),
            "{at:?} {expected:?}"
        );
    }

    #[test]
    fn a_camera_that_looks_as_the_centre_one_does_keeps_its_viewport() {
        let source = Vec3::new(3.0, 1.0, -20.0);
        let world = Mat4::IDENTITY;
        let placed = placement(world, world, projection(0.0), &SCREEN, source).unwrap();
        assert!((placed.widened - 1.0).abs() < 1e-5, "{placed:?}");
        assert!((placed.viewport.TopLeftX - SCREEN.TopLeftX).abs() < 1e-2);
    }

    #[test]
    fn a_source_behind_either_camera_has_no_flare() {
        let behind = Vec3::new(0.0, 0.0, 20.0);
        let half_turn = std::f32::consts::PI;
        assert_eq!(drawn(0.0, 0.0, behind), None);
        assert_eq!(drawn(half_turn, 0.0, behind), None);
        assert_eq!(drawn(half_turn, 0.0, -behind), None);
    }

    #[test_case([0.5, 0.25] => [0.75, 0.25]; "on the screen")]
    #[test_case([-0.3, 1.2] => [0.505, 0.99]; "past its edges")]
    fn a_source_is_looked_for_in_the_screens_own_part(place: [f32; 2]) -> [f32; 2] {
        let sought = Sought {
            part: Part {
                origin: [0.5, 0.0],
                size: [0.5, 1.0],
            },
            reach: [0.01; 2],
        };
        sought.on_targets(place)
    }

    #[test]
    fn only_the_upload_of_a_source_is_changed() {
        let upload = [0.5f32, 0.25, 0.75, 1.0];
        let moved = |rows| {
            // SAFETY: `upload` holds one row, and no more are read.
            unsafe { source_on_targets(1, 0, upload.as_ptr(), rows) }
        };
        assert_eq!(moved(1), None);
        SOUGHT.set(Some(Sought {
            part: Part {
                origin: [0.0; 2],
                size: [0.5; 2],
            },
            reach: [0.0; 2],
        }));
        assert_eq!(moved(1), Some([0.25, 0.125, 0.75, 1.0]));
        assert_eq!(moved(3), None);
        SOUGHT.set(None);
    }
}
