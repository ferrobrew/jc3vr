//! The lens's mask: which of the lens's pixels the scene leaves clear for an eye, so that a hand, a
//! wall, or another gun before the scope covers its lens.
//!
//! The lens is drawn after the scope's own view, which the engine draws into the eyes' targets, their
//! depth included. So the depth is read before that, on every dispatch, into a small target that
//! covers the lens's place on the eye's image alone, and the lens's draw reads that.

use anyhow::Context as _;
use glam::{Mat4, Vec2, Vec3};
use jc3vr_view::controllers::lens_frame::LensConstants;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC,
        D3D11_USAGE_DEFAULT, D3D11_VIEWPORT, ID3D11Device, ID3D11RenderTargetView,
        ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Dxgi::Common::{DXGI_FORMAT_R8_UNORM, DXGI_SAMPLE_DESC},
};

/// The constants of the lens shaders' `cbuffer Mask`.
#[repr(C)]
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) struct MaskConstants {
    /// The mask's top-left corner, pixels of the eye's target.
    pub origin: [f32; 2],
    /// Depth texels per target pixel.
    pub depth_scale: [f32; 2],
    /// The eye's projection's z row, from which the depth's view distance follows.
    pub depth_z_row: [f32; 2],
    /// The last depth texel.
    pub depth_max: [f32; 2],
    /// How much nearer than the lens the scene must be to cover it, metres.
    pub depth_tolerance: f32,
    /// 1 when the lens has a mask, 0 when nothing covers it.
    pub masked: f32,
    pub padding: [f32; 2],
}

impl MaskConstants {
    /// The constants of a lens without a mask.
    pub(super) const UNMASKED: Self = Self {
        origin: [0.0; 2],
        depth_scale: [0.0; 2],
        depth_z_row: [0.0; 2],
        depth_max: [0.0; 2],
        depth_tolerance: 0.0,
        masked: 0.0,
        padding: [0.0; 2],
    };
}

/// A rectangle of an eye's target, in whole pixels.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Region {
    pub left: u32,
    pub top: u32,
    pub size: [u32; 2],
}

impl Region {
    /// `viewport` moved so that the region's corner lands on a target's own. The move is by whole
    /// pixels, so the same draw covers the same pixels of the region through both.
    pub(super) fn viewport(&self, viewport: &D3D11_VIEWPORT) -> D3D11_VIEWPORT {
        D3D11_VIEWPORT {
            TopLeftX: viewport.TopLeftX - self.left as f32,
            TopLeftY: viewport.TopLeftY - self.top as f32,
            ..*viewport
        }
    }
}

/// The pixels the lens's square covers of an eye's `viewport`, or `None` when it is outside it.
pub(super) fn region(lens: &LensConstants, viewport: &D3D11_VIEWPORT) -> Option<Region> {
    let view_projection = Mat4::from_cols_array(&lens.view_projection);
    let [centre, right, up] = [lens.eyepiece_from_eye, lens.right, lens.up].map(Vec3::from_array);
    let first = Vec2::new(viewport.TopLeftX, viewport.TopLeftY);
    let size = Vec2::new(viewport.Width, viewport.Height);
    let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].map(|(x, y)| {
        let clip = view_projection * (centre + (right * x + up * y) * lens.radius).extend(1.0);
        // A corner beside the eye or behind it is nowhere on the image.
        (clip.w > MIN_CLIP_W).then(|| {
            let ndc = clip.truncate().truncate() / clip.w;
            first + Vec2::new(0.5 + 0.5 * ndc.x, 0.5 - 0.5 * ndc.y) * size
        })
    });
    let last = first + size;
    let (low, high) = if corners.iter().any(Option::is_none) {
        (first, last)
    } else {
        let corners = corners.iter().flatten().copied();
        (
            corners.clone().reduce(Vec2::min)?.clamp(first, last),
            corners.reduce(Vec2::max)?.clamp(first, last),
        )
    };
    let (low, high) = (low.floor().as_uvec2(), high.ceil().as_uvec2());
    (low.cmplt(high).all()).then(|| Region {
        left: low.x,
        top: low.y,
        size: (high - low).to_array(),
    })
}

/// One eye's mask.
pub(super) struct EyeMask {
    pub target: ID3D11RenderTargetView,
    pub view: ID3D11ShaderResourceView,
    size: [u32; 2],
    /// The constants the mask was drawn with, until the lens is drawn with it: a mask is of the
    /// dispatch it was drawn in alone.
    pub drawn: Option<MaskConstants>,
}

impl EyeMask {
    /// A mask that holds `size` pixels, and as many more as the next ones may need.
    pub(super) fn new(d3d: &ID3D11Device, size: [u32; 2]) -> anyhow::Result<Self> {
        let size = size.map(|side| side.next_multiple_of(SIZE_STEP));
        let [width, height] = size;
        // SAFETY: `d3d` is the live engine device; the descriptor is valid for a target that is read.
        unsafe {
            let mut texture = None;
            d3d.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: 0,
                },
                None,
                Some(&mut texture),
            )
            .with_context(|| format!("scope lens: creating a {width}x{height} mask"))?;
            let texture: ID3D11Texture2D = texture.context("scope lens: no mask was created")?;
            let mut target = None;
            d3d.CreateRenderTargetView(&texture, None, Some(&mut target))
                .context("scope lens: creating the mask's render-target view")?;
            let mut view = None;
            d3d.CreateShaderResourceView(&texture, None, Some(&mut view))
                .context("scope lens: creating the mask's view")?;
            Ok(Self {
                target: target.context("scope lens: no mask render-target view was created")?,
                view: view.context("scope lens: no mask view was created")?,
                size,
                drawn: None,
            })
        }
    }

    /// Whether `size` pixels fit in it.
    pub(super) fn holds(&self, size: [u32; 2]) -> bool {
        size[0] <= self.size[0] && size[1] <= self.size[1]
    }
}

/// The mask's sides are a multiple of this, so that a lens that grows on the image as it comes nearer
/// does not need a new mask every frame.
const SIZE_STEP: u32 = 128;
/// The least view distance at which a corner of the lens still projects onto the image, metres.
const MIN_CLIP_W: f32 = 1e-3;

#[cfg(test)]
mod tests {
    use glam::Vec4;

    use super::*;

    #[test]
    fn the_constants_fill_whole_registers() {
        assert_eq!(size_of::<MaskConstants>() % 16, 0);
        assert_eq!(size_of::<MaskConstants>(), 48);
    }

    /// The constants of a lens of `radius` at `from_eye`, facing the eye, through a projection a right
    /// angle wide.
    fn lens(from_eye: Vec3, radius: f32) -> LensConstants {
        LensConstants {
            view_projection: Mat4::from_cols(
                Vec4::X,
                Vec4::Y,
                Vec4::new(0.0, 0.0, 0.0, -1.0),
                Vec4::new(0.0, 0.0, 0.1, 0.0),
            )
            .to_cols_array(),
            eyepiece_from_eye: from_eye.to_array(),
            radius,
            right: [1.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            ..LensConstants::default()
        }
    }

    /// The right eye's half of a double-wide target.
    const HALF: D3D11_VIEWPORT = D3D11_VIEWPORT {
        TopLeftX: 1000.0,
        TopLeftY: 0.0,
        Width: 1000.0,
        Height: 800.0,
        MinDepth: 0.0,
        MaxDepth: 1.0,
    };

    #[test]
    fn the_region_is_where_the_lens_is_on_the_image() {
        let region = region(&lens(Vec3::new(0.1, 0.1, -0.5), 0.01), &HALF).unwrap();
        // The centre is a fifth of the way from the middle of the image to its right and top edges,
        // and the lens is a fiftieth of the way to each side.
        assert_eq!((region.left, region.top), (1590, 312));
        assert_eq!(region.size, [20, 16]);
        let moved = region.viewport(&HALF);
        assert_eq!((moved.TopLeftX, moved.TopLeftY), (-590.0, -312.0));
        assert_eq!((moved.Width, moved.Height), (1000.0, 800.0));
    }

    #[test]
    fn the_region_stays_inside_the_eyes_half() {
        let across = region(&lens(Vec3::new(-0.5, 0.0, -0.5), 0.05), &HALF).unwrap();
        assert_eq!((across.left, across.size[0]), (1000, 50));
        assert_eq!(region(&lens(Vec3::new(-0.8, 0.0, -0.5), 0.05), &HALF), None);
        // A lens that reaches past the eye can be anywhere on the image.
        let mut beside = lens(Vec3::new(0.0, 0.0, -0.01), 0.05);
        beside.right = [0.0, 0.0, 1.0];
        let whole = region(&beside, &HALF).unwrap();
        assert_eq!((whole.left, whole.top, whole.size), (1000, 0, [1000, 800]));
    }
}
