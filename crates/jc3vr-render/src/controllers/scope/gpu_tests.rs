//! The lens drawn on a device by its own renderer and the committed shaders: the light each eye sees in
//! its half of a shared target, against the exit pupil's arithmetic, and what the scene covers of it.

use glam::{Mat4, Vec2, Vec3, Vec4};
use jc3vr_view::controllers::lens_frame::{ExitPupil, EyeCamera, LensConstants, LensDraw};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
                D3D_FEATURE_LEVEL_11_0,
            },
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ,
                D3D11_CREATE_DEVICE_FLAG, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
                D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11_VIEWPORT, D3D11CreateDevice,
                ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11ShaderResourceView,
                ID3D11Texture2D,
            },
            Dxgi::Common::{
                DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32_FLOAT, DXGI_SAMPLE_DESC,
            },
        },
    },
    core::Interface as _,
};

use crate::controllers::scope::{
    mask::{MaskConstants, region},
    renderer::{LensPass, MaskPass, Renderer},
};

/// Held at arm's length between the eyes, the lens shows each eye a spot of light where its lines to
/// the lens pass through the exit pupil, black around it, and nothing outside its glass. The spot is on
/// the side of the lens away from the eye.
#[test]
fn each_eye_sees_its_own_spot_of_light() {
    for (eye, middle) in EYES.into_iter().zip(spots(EYES)) {
        assert!(middle * eye.x < 0.0, "{eye:?}: {middle}");
    }
}

/// An eye nearer the lens than the exit pupil sees the light that would reach the pupil past it: the
/// spot is on the eye's own side of the lens, and the rest is black.
#[test]
fn an_eye_nearer_than_the_pupil_sees_the_light_on_its_own_side() {
    let eyes = [(0, -0.004), (1, 0.004)].map(|(index, x)| Eye {
        index,
        x,
        behind_m: 0.06,
    });
    for (eye, middle) in eyes.into_iter().zip(spots(eyes)) {
        assert!(middle * eye.x > 0.0, "{eye:?}: {middle}");
    }
}

/// Draws the lens for `eyes`, checks every pixel against the exit pupil's arithmetic, and returns how far
/// right of the lens's middle each eye's spot of light is, in radii.
fn spots(eyes: [Eye; 2]) -> [f32; 2] {
    let gpu = Gpu::new();
    let mut renderer = Renderer::new(&gpu.device).expect("the pipeline builds");
    let depth = gpu.depth([2 * SIDE, SIDE], |_, _| f32::INFINITY);
    let target = gpu.target();
    for eye in eyes {
        gpu.mask(&mut renderer, eye, &depth, [2 * SIDE, SIDE]);
        gpu.draw(&mut renderer, &target, eye);
    }
    let image = gpu.read(&target);
    eyes.map(|eye| {
        let mut lit = Vec::new();
        for (x, y) in pixels() {
            let (q, crossing) = eye.through(x, y);
            let seen = image[(y * 2 * SIDE + eye.left() + x) as usize];
            // A pixel's own width aside from each edge, which the shader softens.
            if q.length() > 1.03 {
                assert_eq!(seen, Seen::Uncovered, "{eye:?} {x} {y}");
            } else if q.length() < 0.97 && crossing > PUPIL.radius_m * 1.03 {
                assert_eq!(seen, Seen::Black, "{eye:?} {x} {y}");
            } else if q.length() < 0.8 && crossing < PUPIL.radius_m * 0.7 {
                assert_eq!(seen, Seen::Lit, "{eye:?} {x} {y}");
                lit.push(q.x);
            }
        }
        assert!(!lit.is_empty(), "{eye:?}");
        lit.iter().sum::<f32>() / lit.len() as f32
    })
}

/// A hand before the lens covers it, and the gun's own glass, a little before the lens, does not. The
/// depth is half the size of the image, and only the right eye has a hand before it.
#[test]
fn what_is_before_the_lens_covers_it() {
    let gpu = Gpu::new();
    let mut renderer = Renderer::new(&gpu.device).expect("the pipeline builds");
    let hand = SIDE + SIDE / 2;
    let depth = gpu.depth([SIDE, SIDE / 2], |x, _| match 2 * x {
        x if x >= hand => 0.3,
        x if x >= SIDE => BEHIND_M - TOLERANCE_M * 0.5,
        _ => BEHIND_M + 1.0,
    });
    let target = gpu.target();
    for eye in EYES {
        gpu.mask(&mut renderer, eye, &depth, [SIDE, SIDE / 2]);
        gpu.draw(&mut renderer, &target, eye);
    }
    let image = gpu.read(&target);
    for eye in EYES {
        for (x, y) in pixels() {
            let (q, _) = eye.through(x, y);
            let covered = q.length() > 1.03 || eye.left() + x >= hand;
            let seen = image[(y * 2 * SIDE + eye.left() + x) as usize];
            if covered {
                assert_eq!(seen, Seen::Uncovered, "{eye:?} {x} {y}");
            } else if q.length() < 0.97 {
                assert_ne!(seen, Seen::Uncovered, "{eye:?} {x} {y}");
            }
        }
    }

    // The mask was of that dispatch alone: the next draw without one covers everything.
    let target = gpu.target();
    gpu.draw(&mut renderer, &target, EYES[1]);
    let image = gpu.read(&target);
    let lens = |x: u32, y: u32| EYES[1].through(x, y).0.length() < 0.97;
    assert!(
        pixels()
            .filter(|&(x, y)| lens(x, y))
            .all(|(x, y)| { image[(y * 2 * SIDE + SIDE + x) as usize] != Seen::Uncovered })
    );
}

/// The side of an eye's half of the target, pixels.
const SIDE: u32 = 128;
/// How far behind the lens the eyes at arm's length are, metres.
const BEHIND_M: f32 = 0.6;
const RADIUS_M: f32 = 0.0138;
const PUPIL: ExitPupil = ExitPupil {
    back_m: 0.12,
    radius_m: 0.007,
    near_radius_m: 0.007,
    near_m: 0.25,
    far_m: 0.45,
};
const TOLERANCE_M: f32 = 0.015;
/// How far to a side of the lens's middle an eye's image reaches, metres: a little past its edge, so that
/// the lens is large on the image.
const FIELD_M: f32 = 0.018;
/// The near and far planes, metres.
const PLANES: [f32; 2] = [0.1, 10_000.0];
/// The eyes at arm's length, with the scope between them.
const EYES: [Eye; 2] = [
    Eye {
        index: 0,
        x: -0.032,
        behind_m: BEHIND_M,
    },
    Eye {
        index: 1,
        x: 0.032,
        behind_m: BEHIND_M,
    },
];

/// An eye `behind_m` behind the lens and `x` to the right of the scope's axis, metres, with the lens in
/// the middle of its image.
#[derive(Debug, Copy, Clone)]
struct Eye {
    index: usize,
    x: f32,
    behind_m: f32,
}

impl Eye {
    fn left(self) -> u32 {
        self.index as u32 * SIDE
    }

    fn position(self) -> Vec3 {
        Vec3::new(self.x, 0.0, self.behind_m)
    }

    /// The half-width of the eye's field, as a tangent.
    fn field(self) -> f32 {
        FIELD_M / self.behind_m
    }

    /// The projection, off its axis so that the lens is in the middle while the eye looks straight
    /// ahead: a point's view distance is its distance along the scope's axis.
    fn projection(self) -> Mat4 {
        let [near, far] = PLANES;
        let (a, b) = (near / (far - near), near * far / (far - near));
        Mat4::from_cols(
            Vec4::new(1.0 / self.field(), 0.0, 0.0, 0.0),
            Vec4::new(0.0, 1.0 / self.field(), 0.0, 0.0),
            Vec4::new(-self.x / FIELD_M, 0.0, a, -1.0),
            Vec4::new(0.0, 0.0, b, 0.0),
        )
    }

    fn viewport(self) -> D3D11_VIEWPORT {
        D3D11_VIEWPORT {
            TopLeftX: self.left() as f32,
            TopLeftY: 0.0,
            Width: SIDE as f32,
            Height: SIDE as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        }
    }

    fn lens(self) -> LensConstants {
        let lens = LensDraw {
            eyepiece: Vec3::ZERO,
            direction: Vec3::NEG_Z,
            focus_m: 100.0,
            radius_m: RADIUS_M,
            zoom: 4.0,
            vignette_start: 0.98,
            pupil: PUPIL,
        };
        let eye = EyeCamera {
            position: self.position(),
            offset_view_projection: self.projection(),
        };
        // A picture wider than anything the lens shows.
        let source = EyeCamera {
            position: Vec3::ZERO,
            offset_view_projection: Mat4::perspective_infinite_reverse_rh(1.0, 1.0, 0.1),
        };
        LensConstants {
            reticle: 0.0,
            ..lens.constants(&eye, &source)
        }
    }

    /// Where the eye's line through the middle of its pixel `x`, `y` meets the lens, in radii off its
    /// centre, and how far off the exit pupil's centre it passes, metres.
    fn through(self, x: u32, y: u32) -> (Vec2, f32) {
        let ndc = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
        let eye = Vec2::new(self.x, 0.0);
        let slope = Vec2::new(ndc.x, -ndc.y) * self.field() - eye / self.behind_m;
        let at = |behind_m: f32| eye + slope * (self.behind_m - behind_m);
        (at(0.0) / RADIUS_M, at(PUPIL.back_m).length())
    }
}

/// What a pixel of the target shows.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Seen {
    /// What was there before the lens, which the lens left.
    Uncovered,
    Black,
    Lit,
    /// The edge between two of the others.
    Between,
}

fn pixels() -> impl Iterator<Item = (u32, u32)> {
    (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y)))
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
}

impl Gpu {
    /// A hardware device where there is one, WARP otherwise.
    fn new() -> Self {
        let create = |driver: D3D_DRIVER_TYPE| {
            let (mut device, mut context) = (None, None);
            // SAFETY: plain device creation with valid out pointers.
            unsafe {
                D3D11CreateDevice(
                    None,
                    driver,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_FLAG(0),
                    Some(&[D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
            }
            .map(|()| Self {
                device: device.expect("a device"),
                context: context.expect("a context"),
            })
        };
        create(D3D_DRIVER_TYPE_HARDWARE)
            .or_else(|_| create(D3D_DRIVER_TYPE_WARP))
            .expect("a D3D11 device")
    }

    fn mask(
        &self,
        renderer: &mut Renderer,
        eye: Eye,
        depth: &ID3D11ShaderResourceView,
        depth_size: [u32; 2],
    ) {
        let (lens, viewport) = (eye.lens(), eye.viewport());
        let projection = eye.projection();
        let pass = MaskPass {
            eye: eye.index,
            scene_depth: depth,
            viewport,
            region: region(&lens, &viewport).expect("the lens is on the image"),
            lens,
            mask: MaskConstants {
                depth_scale: [
                    depth_size[0] as f32 / (2 * SIDE) as f32,
                    depth_size[1] as f32 / SIDE as f32,
                ],
                depth_z_row: [projection.z_axis.z, projection.w_axis.z],
                depth_max: depth_size.map(|side| side as f32 - 1.0),
                depth_tolerance: TOLERANCE_M,
                ..MaskConstants::UNMASKED
            },
        };
        renderer
            .mask(&self.device, &self.context, &pass)
            .expect("the mask draws");
    }

    fn draw(&self, renderer: &mut Renderer, target: &ID3D11Texture2D, eye: Eye) {
        let white = self.texture([1, 1], DXGI_FORMAT_R8G8B8A8_UNORM, &[u32::MAX]);
        let pass = LensPass {
            eye: eye.index,
            target: &target.cast::<ID3D11Resource>().expect("a resource"),
            viewport: eye.viewport(),
            lens: eye.lens(),
            picture: Some(self.view(&white)),
        };
        renderer
            .draw(&self.device, &self.context, &pass)
            .expect("the lens draws");
    }

    /// A target for both eyes, green all over.
    fn target(&self) -> ID3D11Texture2D {
        const GREEN: u32 = 0xff00_ff00;
        self.texture(
            [2 * SIDE, SIDE],
            DXGI_FORMAT_R8G8B8A8_UNORM,
            &vec![GREEN; (2 * SIDE * SIDE) as usize],
        )
    }

    /// The scene's depth, with a surface at the view distance `at` gives each texel.
    fn depth(&self, size: [u32; 2], at: impl Fn(u32, u32) -> f32) -> ID3D11ShaderResourceView {
        let [near, far] = PLANES;
        let (a, b) = (near / (far - near), near * far / (far - near));
        let texels: Vec<u32> = (0..size[1])
            .flat_map(|y| (0..size[0]).map(move |x| (x, y)))
            .map(|(x, y)| (b / at(x, y) - a).max(0.0).to_bits())
            .collect();
        self.view(&self.texture(size, DXGI_FORMAT_R32_FLOAT, &texels))
    }

    /// A texture of four-byte `texels`.
    fn texture(&self, size: [u32; 2], format: DXGI_FORMAT, texels: &[u32]) -> ID3D11Texture2D {
        assert_eq!(texels.len(), (size[0] * size[1]) as usize);
        let desc = D3D11_TEXTURE2D_DESC {
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..description(size, format)
        };
        let data = D3D11_SUBRESOURCE_DATA {
            pSysMem: texels.as_ptr().cast(),
            SysMemPitch: size[0] * 4,
            SysMemSlicePitch: 0,
        };
        let mut texture = None;
        // SAFETY: a valid description with its whole contents.
        unsafe {
            self.device
                .CreateTexture2D(&desc, Some(&data), Some(&mut texture))
        }
        .expect("a texture");
        texture.expect("a texture")
    }

    fn view(&self, texture: &ID3D11Texture2D) -> ID3D11ShaderResourceView {
        let mut view = None;
        // SAFETY: the texture is readable by shaders.
        unsafe {
            self.device
                .CreateShaderResourceView(texture, None, Some(&mut view))
        }
        .expect("a view");
        view.expect("a view")
    }

    fn read(&self, target: &ID3D11Texture2D) -> Vec<Seen> {
        let size = [2 * SIDE, SIDE];
        let desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..description(size, DXGI_FORMAT_R8G8B8A8_UNORM)
        };
        let mut staging = None;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: both textures are live and of one description but for their use, and the mapped rows
        // are read within their pitch before the unmap.
        unsafe {
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .expect("a texture");
            let staging: ID3D11Texture2D = staging.expect("a texture");
            self.context.CopyResource(&staging, target);
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .expect("the target maps");
            let seen = (0..size[1])
                .flat_map(|y| (0..size[0]).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let at = y as usize * mapped.RowPitch as usize + x as usize * 4;
                    match mapped.pData.byte_add(at).cast::<[u8; 4]>().read() {
                        [0, 255, 0, _] => Seen::Uncovered,
                        [0, 0, 0, _] => Seen::Black,
                        [red, green, blue, _] if red.min(green).min(blue) >= 250 => Seen::Lit,
                        _ => Seen::Between,
                    }
                })
                .collect();
            self.context.Unmap(&staging, 0);
            seen
        }
    }
}

fn description(size: [u32; 2], format: DXGI_FORMAT) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size[0],
        Height: size[1],
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        ..Default::default()
    }
}
