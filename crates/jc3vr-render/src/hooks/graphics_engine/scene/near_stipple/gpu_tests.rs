//! The stippled shaders run on a device: the pixels the depth-only stipple keeps against the band's
//! arithmetic, for an eye alone and for both halves of a shared target, and a variant's lifetime over
//! a bind. The shaders are the committed ones, so the tests need no shader compiler.

use std::mem::size_of_val;

use dxbc_stereo::{
    EyeRays, EyeWindow, STIPPLE_CB_REGISTER, SolidBall, SolidReach, StippleBand, StippleConstants,
    stipple_threshold,
};
use windows::Win32::{
    Foundation::HMODULE,
    Graphics::{
        Direct3D::{
            D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
            D3D_FEATURE_LEVEL_11_0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        },
        Direct3D11::{
            D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_DEPTH_STENCIL, D3D11_BUFFER_DESC,
            D3D11_CLEAR_DEPTH, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_FLAG, D3D11_CULL_NONE,
            D3D11_FILL_SOLID, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_RASTERIZER_DESC,
            D3D11_SDK_VERSION, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
            D3D11_USAGE_IMMUTABLE, D3D11_USAGE_STAGING, D3D11_VIEWPORT, D3D11CreateDevice,
            ID3D11Buffer, ID3D11DeviceContext, ID3D11RasterizerState, ID3D11Texture2D,
        },
        Dxgi::Common::{DXGI_FORMAT_D32_FLOAT, DXGI_SAMPLE_DESC},
    },
};

use super::*;

const BAND: StippleBand = StippleBand {
    opaque_from_m: 0.25,
    stippled_within_m: 0.1,
    min_coverage: 0.25,
};
const REACH: SolidReach = SolidReach {
    whole_m: 0.03,
    none_m: 0.08,
};
const WIDTH: u32 = 96;
const HEIGHT: u32 = 80;

/// The pixels a surface at one view depth keeps are the ones the pattern admits at each pixel's
/// distance along its own view ray, in an eye's own target and in each half of a shared one, whose
/// eyes look through different projections.
#[test]
fn the_shader_keeps_the_pixels_the_band_admits() {
    let gpu = Gpu::new();
    let window = |left: u32| EyeWindow {
        left: left as f32,
        top: 0.0,
        width: WIDTH as f32,
        height: HEIGHT as f32,
    };
    // Tangents of about 1.3 on the outer side and 0.9 on the inner, mirrored between the eyes.
    let (scale, shear) = ([2.0 / 2.2, 2.0 / 2.3], [-0.4 / 2.2, 0.1 / 2.3]);
    let mirrored = [-shear[0], shear[1]];
    let left = EyeRays::new(scale, shear, window(0));
    let right = EyeRays::new(scale, mirrored, window(WIDTH));
    for band in [BAND, BAND.eased_solid(0.5), BAND.eased_solid(1.0)] {
        for depth in [0.05, 0.12, 0.16, 0.2, 0.3] {
            let alone = StippleConstants {
                eyes: [left; 2],
                boundary: None,
                band,
                balls: [[SolidBall::NONE; 2]; 2],
                reach: REACH,
            };
            let kept = gpu.draw(WIDTH, &alone, depth);
            let expected = expected(WIDTH, depth, band, |_| left);
            assert_eq!(first_difference(WIDTH, &kept, &expected), None, "{depth}");

            let pair = StippleConstants {
                eyes: [left, right],
                boundary: Some(WIDTH as f32),
                band,
                balls: [[SolidBall::NONE; 2]; 2],
                reach: REACH,
            };
            let kept = gpu.draw(2 * WIDTH, &pair, depth);
            let expected =
                self::expected(
                    2 * WIDTH,
                    depth,
                    band,
                    |x| {
                        if x < WIDTH { left } else { right }
                    },
                );
            assert_eq!(
                first_difference(2 * WIDTH, &kept, &expected),
                None,
                "{depth}"
            );
        }
    }
    // The band is crossed within the view, or the test says nothing about the ray.
    let kept = expected(WIDTH, 0.16, BAND, |_| left);
    let axis = expected(WIDTH, 0.16, BAND, |_| EyeRays::AXIAL);
    assert_ne!(kept, axis);
}

/// A surface keeps its pixels around each ball in the eye's own view, by the ball's hold-back, and is
/// stippled as ever past them, in both halves of a shared target.
#[test]
fn a_ball_keeps_the_pixels_around_it() {
    let gpu = Gpu::new();
    let depth = 0.12;
    let ball = |x: f32, y: f32, solid| SolidBall {
        centre: [x, y, depth + 0.01],
        solid,
    };
    let window = |left: u32| EyeWindow {
        left: left as f32,
        top: 0.0,
        width: WIDTH as f32,
        height: HEIGHT as f32,
    };
    let rays = [0, WIDTH].map(|left| EyeRays::new([0.9, 0.9], [0.0; 2], window(left)));
    let balls = [
        [ball(-0.04, 0.02, 1.0), ball(0.06, -0.03, 0.5)],
        [ball(-0.07, 0.02, 1.0), ball(0.03, -0.03, 0.5)],
    ];
    let constants = StippleConstants {
        eyes: rays,
        boundary: Some(WIDTH as f32),
        band: BAND,
        balls,
        reach: REACH,
    };
    let kept = gpu.draw(2 * WIDTH, &constants, depth);
    let share = |x: u32, y: u32| {
        let eye = usize::from(x >= WIDTH);
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        let (scale, bias) = (rays[eye].scale, rays[eye].bias);
        let at = [
            (px * scale[0] + bias[0]) * depth,
            (py * scale[1] + bias[1]) * depth,
            depth,
        ];
        balls[eye]
            .iter()
            .map(|ball| {
                let from = (0..3)
                    .map(|i| (at[i] - ball.centre[i]).powi(2))
                    .sum::<f32>();
                REACH.share(from.sqrt()) * ball.solid
            })
            .fold(BAND.coverage(rays[eye].distance(px, py, depth)), f32::max)
    };
    // A pixel on a threshold may round either way on the device.
    let (mut held, mut wrong) = (0, 0);
    for y in 0..HEIGHT {
        for x in 0..2 * WIDTH {
            let (share, threshold) = (share(x, y), stipple_threshold(x, y));
            held += u32::from(share >= 1.0);
            if (share - threshold).abs() > 1e-4 {
                wrong += u32::from(kept[(y * 2 * WIDTH + x) as usize] != (threshold < share));
            }
        }
    }
    assert_eq!(wrong, 0);
    assert!(held > 100, "a ball covers some of the view: {held}");
}

/// A slot's program outlives the engine's shader letting go of the variant, as it does when another
/// thread's build replaces it between the lookup and the bind.
#[test]
fn a_held_variant_outlives_its_replacement() {
    let gpu = Gpu::new();
    let original = create_on(&gpu.device, DEPTH_PS).expect("a shader");
    remember(&original, DEPTH_PS);
    let built = variant(&original).expect("the stipple applies");
    let raw = built.as_raw();
    let program = hold(built);
    let other = create(&original, DEPTH_PS).expect("a shader");
    // SAFETY: the interface is stored with its own reference, releasing the variant's.
    unsafe { original.SetPrivateDataInterface(&VARIANT, &other) }.expect("the runtime keeps it");
    // SAFETY: the slot is this thread's and is not borrowed.
    let held = unsafe { program.as_ref() }.and_then(|program| program.m_Program.as_ref());
    assert_eq!(held.map(Interface::as_raw), Some(raw));
    // One reference is left, and it is the slot's.
    assert_eq!(references(held.expect("the slot holds it")), 1);
    assert!(
        variant(&original).is_some_and(|found| found.as_raw() == other.as_raw()),
        "the next lookup finds the replacement"
    );
}

/// The references held to `shader`.
fn references(shader: &ID3D11PixelShader) -> u32 {
    let raw = shader.clone().into_raw();
    // SAFETY: `raw` carries the clone's reference, which this releases; the count returned is what is
    // left to the others.
    unsafe { (Interface::vtable(shader).base__.base__.Release)(raw) }
}

/// The scope lens's vertex shader, which draws a quad its constants place: here one that fills the
/// target at one view depth.
const QUAD_VS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/scope_lens_vs.dxbc"
));

/// The lens's constants for a quad that fills the target at view depth `depth`: the row-major
/// view-projection leaves the quad's corners alone and gives them that depth as their `w`, and its
/// radius undoes the divide.
fn quad_constants(depth: f32) -> [f32; 56] {
    let mut rows = [0.0; 56];
    rows[0] = 1.0;
    rows[5] = 1.0;
    rows[14] = 0.5 * depth;
    rows[15] = depth;
    // The radius, and the quad's right and up axes.
    rows[35] = depth;
    rows[36] = 1.0;
    rows[41] = 1.0;
    rows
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

    fn constants(&self, bytes: &[f32]) -> ID3D11Buffer {
        let mut buffer = None;
        // SAFETY: a valid immutable buffer description with its whole contents.
        unsafe {
            self.device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: size_of_val(bytes) as u32,
                    Usage: D3D11_USAGE_IMMUTABLE,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                Some(&D3D11_SUBRESOURCE_DATA {
                    pSysMem: bytes.as_ptr().cast(),
                    ..Default::default()
                }),
                Some(&mut buffer),
            )
        }
        .expect("a constant buffer");
        buffer.expect("a constant buffer")
    }

    /// Whether each pixel of a `width`-wide depth target is written by the depth-only stipple over a
    /// surface that fills it at view depth `depth`.
    fn draw(&self, width: u32, constants: &StippleConstants, depth: f32) -> Vec<bool> {
        let stippled = stipple_near_eye(DEPTH_PS).expect("it stipples");
        let pixel = create_on(&self.device, &stippled).expect("a stippled pixel shader");
        let quad = self.constants(&quad_constants(depth));
        let stipple = self.constants(constants.rows().as_flattened());
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: HEIGHT,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_D32_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_DEPTH_STENCIL.0 as u32,
            ..Default::default()
        };
        let texture = |desc: &D3D11_TEXTURE2D_DESC| -> ID3D11Texture2D {
            let mut texture = None;
            // SAFETY: a valid description without initial data.
            unsafe { self.device.CreateTexture2D(desc, None, Some(&mut texture)) }
                .expect("a texture");
            texture.expect("a texture")
        };
        let target = texture(&desc);
        let staging = texture(&D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        });
        let (mut view, mut vertex) = (None, None);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: every object is live and belongs to this device; the mapped rows are read within
        // their pitch before the unmap.
        unsafe {
            self.device
                .CreateDepthStencilView(&target, None, Some(&mut view))
                .expect("a view");
            self.device
                .CreateVertexShader(QUAD_VS, None, Some(&mut vertex))
                .expect("a vertex shader");
            let context = &self.context;
            // The default depth state writes what is nearer than the far clear.
            context.ClearDepthStencilView(
                view.as_ref().expect("a view"),
                D3D11_CLEAR_DEPTH.0,
                1.0,
                0,
            );
            context.OMSetRenderTargets(None, view.as_ref());
            context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width as f32,
                Height: HEIGHT as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
            context.RSSetState(&self.no_cull());
            context.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(vertex.as_ref(), None);
            context.VSSetConstantBuffers(0, Some(&[Some(quad)]));
            context.PSSetShader(&pixel, None);
            context.PSSetConstantBuffers(STIPPLE_CB_REGISTER, Some(&[Some(stipple)]));
            context.Draw(4, 0);
            context.CopyResource(&staging, &target);
            context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .expect("the target maps");
            let kept = (0..HEIGHT)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .map(|(x, y)| {
                    let at = y as usize * mapped.RowPitch as usize + x as usize * 4;
                    mapped.pData.byte_add(at).cast::<f32>().read() < 1.0
                })
                .collect();
            context.Unmap(&staging, 0);
            kept
        }
    }

    fn no_cull(&self) -> ID3D11RasterizerState {
        let mut state = None;
        // SAFETY: a valid rasterizer description.
        unsafe {
            self.device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut state),
            )
        }
        .expect("a rasterizer state");
        state.expect("a rasterizer state")
    }
}

/// The pixels the band admits, each seen through the rays `rays` gives its column.
fn expected(width: u32, depth: f32, band: StippleBand, rays: impl Fn(u32) -> EyeRays) -> Vec<bool> {
    (0..HEIGHT)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| {
            let distance = rays(x).distance(x as f32 + 0.5, y as f32 + 0.5, depth);
            stipple_threshold(x, y) < band.coverage(distance)
        })
        .collect()
}

/// The first pixel two images of `width` differ at.
fn first_difference(width: u32, kept: &[bool], expected: &[bool]) -> Option<(u32, u32)> {
    let at = kept.iter().zip(expected).position(|(a, b)| a != b)? as u32;
    Some((at % width, at / width))
}
