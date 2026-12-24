//! An extra view's bloom.
//!
//! The engine makes the eyes' bloom in its post chain, which a view does not run. This makes the view's
//! from the view's own scene, as [`GlareEffect::Apply`] does with its settings from construction: what is
//! brighter than the threshold, at half the view's size, is halved three times, and each level is blurred
//! and added into the next larger one. A blur of the eighth level is the secondary bloom. The resolve adds
//! both before the tone curve, with the weights of the engine's composite.
//!
//! The threshold follows the brightness of the eyes' picture, so [`capture_glare`] keeps it when the
//! engine makes theirs, or of the view's when that has an exposure of its own.

use anyhow::Context as _;
use jc3gi::graphics_engine::post_effects::{GlareEffect, PostEffectContext, PostEffectsManager};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BLEND_ONE, D3D11_COLOR_WRITE_ENABLE_ALL, ID3D11BlendState, ID3D11Device,
        ID3D11DeviceContext, ID3D11PixelShader, ID3D11ShaderResourceView,
    },
    Dxgi::Common::DXGI_FORMAT_R11G11B10_FLOAT,
};

use crate::views::{
    exposure::Exposed,
    gpu::{Constants, Image, ImageDesc, Kit, Quad, Sampling},
};

/// Keep what the engine is about to make the eyes' bloom with.
///
/// # Safety
///
/// The live arguments of [`GlareEffect::Apply`], on the draw thread.
pub(crate) unsafe fn capture_glare(
    glare: *const GlareEffect,
    effects: *const PostEffectContext,
    manager: *const PostEffectsManager,
) {
    // SAFETY: per this function's contract; the manager's context lives as long as it does.
    let settings = unsafe {
        glare
            .as_ref()
            .zip(effects.as_ref())
            .zip(
                manager
                    .as_ref()
                    .and_then(|manager| manager.m_WorldContext.as_ref()),
            )
            .and_then(|((glare, effects), world)| Settings::new(glare, effects, world))
    };
    STATE.lock().settings = settings;
}

/// Forget the bloom's settings: the frame's eyes are drawn without one.
pub(crate) fn skip_glare() {
    STATE.lock().settings = None;
}

/// The two pictures the resolve adds to a view, or `None` when the eyes have no bloom. A view exposed on its
/// `own` blooms by that.
///
/// # Safety
///
/// As for [`Kit::draw`]. `scene` is the engine's lit scene, whose `size` corner of `target` holds the view.
pub(super) unsafe fn draw(
    ctx: &ID3D11DeviceContext,
    scene: &ID3D11ShaderResourceView,
    size: [u32; 2],
    target: [u32; 2],
    own: Option<Exposed>,
) -> anyhow::Result<Option<[ID3D11ShaderResourceView; 2]>> {
    let mut state = STATE.lock();
    let Some(settings) = state.settings.map(|settings| settings.exposed(own)) else {
        return Ok(None);
    };
    // SAFETY: per this function's contract.
    unsafe { state.draw(ctx, scene, size, target, &settings) }.map(Some)
}

/// Release the targets and the shaders, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

/// What the bright pass and the blur go by.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    exposed: Exposed,
    /// The share of the brightest exposed part of the picture that does not bloom, times the range.
    threshold_scale: f32,
    contrast: f32,
    /// How many of the levels are blurred into the bloom.
    blurred: usize,
}

impl Settings {
    fn new(
        glare: &GlareEffect,
        effects: &PostEffectContext,
        world: &PostEffectContext,
    ) -> Option<Self> {
        glare.m_Enabled.then(|| Self {
            exposed: Exposed {
                exposure: effects.m_Exposure,
                bright: effects.m_HistogramBrightPointAfterExposure,
            },
            threshold_scale: effects.m_MaxRawHdrRange * world.m_BloomThreshold,
            contrast: world.m_BloomContrast,
            blurred: glare.m_MaxDownSamplePower.clamp(1, LEVELS as i32) as usize,
        })
    }

    /// The settings for a picture exposed on its `own`.
    fn exposed(self, own: Option<Exposed>) -> Self {
        Self {
            exposed: own.unwrap_or(self.exposed),
            ..self
        }
    }

    fn threshold(&self) -> f32 {
        self.threshold_scale * self.exposed.bright
    }
}

/// The levels of the bloom, each half the one before, from half the view's size down.
const LEVELS: usize = 4;
/// The level the secondary bloom is blurred from.
const SECONDARY_LEVEL: usize = 2;

struct State {
    settings: Option<Settings>,
    pipeline: Option<Pipeline>,
    levels: [[Option<Image>; 2]; LEVELS],
}

impl State {
    const NEW: Self = Self {
        settings: None,
        pipeline: None,
        levels: [const { [None, None] }; LEVELS],
    };

    /// # Safety
    ///
    /// As for [`draw`].
    unsafe fn draw(
        &mut self,
        ctx: &ID3D11DeviceContext,
        scene: &ID3D11ShaderResourceView,
        size: [u32; 2],
        target: [u32; 2],
        settings: &Settings,
    ) -> anyhow::Result<[ID3D11ShaderResourceView; 2]> {
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let device = unsafe { ctx.GetDevice() }.context("views: no device")?;
            self.pipeline = Some(Pipeline::new(&device)?);
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        let mut held = Vec::with_capacity(LEVELS);
        for (index, images) in self.levels.iter_mut().enumerate() {
            let desc = ImageDesc {
                size: size.map(|side| (side >> (index + 1)).max(1)),
                format: DXGI_FORMAT_R11G11B10_FLOAT,
                levels: false,
            };
            let [first, second] = images;
            let device = pipeline.kit.device();
            held.push([
                Image::fitted(first, device, desc)?,
                Image::fitted(second, device, desc)?,
            ]);
        }

        // Of each level's two images, the second holds the picture and the first a blur halfway done.
        // SAFETY: per this function's contract; every bound object is live.
        unsafe {
            pipeline.kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.bright_shader,
                    target: &held[0][1].target,
                    also: None,
                    size: held[0][1].desc.size,
                    constants: &[pipeline
                        .bright_constants
                        .upload(ctx, &BrightConstants::new(size, target, settings))],
                    textures: &[Some(scene.clone())],
                    sampling: Sampling::Linear,
                    blend: None,
                },
            );
            for pair in held.windows(2) {
                pipeline.blur(ctx, pair[0][1], pair[1][1], &BlurConstants::COPY, false);
            }
            for level in (0..settings.blurred).rev() {
                let [first, second] = held[level];
                pipeline.blur(
                    ctx,
                    second,
                    first,
                    &GAUSSIAN.along(first, [1.0, 0.0]),
                    false,
                );
                pipeline.blur(
                    ctx,
                    first,
                    second,
                    &GAUSSIAN.along(first, [0.0, 1.0]),
                    false,
                );
                if let Some(larger) = level.checked_sub(1) {
                    pipeline.blur(ctx, second, held[larger][1], &BlurConstants::COPY, true);
                }
            }
            let [first, second] = held[SECONDARY_LEVEL];
            let across = SAW.along(first, [3.0, 0.0]);
            let down = SAW.along(first, [0.0, 2.0]);
            pipeline.blur(ctx, second, first, &across, false);
            pipeline.blur(ctx, first, second, &across, false);
            pipeline.blur(ctx, second, first, &across, false);
            pipeline.blur(ctx, first, second, &down, false);
            pipeline.blur(ctx, second, first, &down, false);
            Ok([held[0][1].shader_view.clone(), first.shader_view.clone()])
        }
    }
}

/// The constants of `view_bright_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct BrightConstants {
    corner: [f32; 2],
    limit: [f32; 2],
    exposure: f32,
    threshold: f32,
    contrast: f32,
    padding: f32,
}

impl BrightConstants {
    fn new(size: [u32; 2], target: [u32; 2], settings: &Settings) -> Self {
        let share = |axis: usize, inset: f32| (size[axis] as f32 - inset) / target[axis] as f32;
        Self {
            corner: std::array::from_fn(|axis| share(axis, 0.0)),
            limit: std::array::from_fn(|axis| share(axis, 0.5)),
            exposure: settings.exposed.exposure,
            threshold: settings.threshold(),
            contrast: settings.contrast,
            padding: 0.0,
        }
    }
}

/// The constants of `view_blur_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct BlurConstants {
    step: [f32; 2],
    centre: f32,
    padding: f32,
    /// The distance in texels and the weight of each pair of lookups.
    taps: [[f32; 4]; 4],
}

impl BlurConstants {
    /// The source as it is, which the lookup's own filter halves into a target half its size.
    const COPY: Self = Self {
        step: [0.0; 2],
        centre: 1.0,
        padding: 0.0,
        taps: [[0.0; 4]; 4],
    };

    /// The blur over `image`, with its lookups `texels` as far apart along each axis.
    fn along(self, image: &Image, texels: [f32; 2]) -> Self {
        Self {
            step: std::array::from_fn(|axis| texels[axis] / image.desc.size[axis] as f32),
            ..self
        }
    }
}

/// The engine's two blurs over seventeen texels (`blur_1dgaussian_17sample` and `blur_1dsaw_17sample`).
/// Each pair of texels is one lookup between them.
const GAUSSIAN: BlurConstants = BlurConstants {
    centre: 0.196381,
    taps: [
        [1.411765, 0.296753, 0.0, 0.0],
        [3.294118, 0.094421, 0.0, 0.0],
        [5.176471, 0.010376, 0.0, 0.0],
        [7.058824, 0.000259, 0.0, 0.0],
    ],
    ..BlurConstants::COPY
};
const SAW: BlurConstants = BlurConstants {
    centre: 0.111111,
    taps: [
        [1.466667, 0.185185, 0.0, 0.0],
        [3.454545, 0.135802, 0.0, 0.0],
        [5.428571, 0.08642, 0.0, 0.0],
        [7.333333, 0.037037, 0.0, 0.0],
    ],
    ..BlurConstants::COPY
};

struct Pipeline {
    kit: Kit,
    bright_shader: ID3D11PixelShader,
    blur_shader: ID3D11PixelShader,
    bright_constants: Constants<BrightConstants>,
    blur_constants: Constants<BlurConstants>,
    /// Adds what the shader returns to the target.
    onto: ID3D11BlendState,
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> anyhow::Result<Self> {
        let kit = Kit::new(device)?;
        Ok(Self {
            bright_shader: kit.pixel_shader(BRIGHT_DXBC)?,
            blur_shader: kit.pixel_shader(BLUR_DXBC)?,
            bright_constants: Constants::new(device)?,
            blur_constants: Constants::new(device)?,
            onto: kit.blend(
                D3D11_BLEND_ONE,
                D3D11_BLEND_ONE,
                D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            )?,
            kit,
        })
    }

    /// Draw `from` through a blur into `to`, or onto what `to` holds.
    ///
    /// # Safety
    ///
    /// As for [`Kit::draw`].
    unsafe fn blur(
        &self,
        ctx: &ID3D11DeviceContext,
        from: &Image,
        to: &Image,
        constants: &BlurConstants,
        onto: bool,
    ) {
        // SAFETY: per this function's contract.
        unsafe {
            self.kit.draw(
                ctx,
                &Quad {
                    shader: &self.blur_shader,
                    target: &to.target,
                    also: None,
                    size: to.desc.size,
                    constants: &[self.blur_constants.upload(ctx, constants)],
                    textures: &[Some(from.shader_view.clone())],
                    sampling: Sampling::Linear,
                    blend: onto.then_some(&self.onto),
                },
            );
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

const BRIGHT_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_bright_ps.dxbc"
));
const BLUR_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_blur_ps.dxbc"
));

#[cfg(test)]
mod tests {
    use test_case::test_case;

    use super::*;

    /// A blur neither brightens nor darkens an even picture.
    #[test_case(BlurConstants::COPY; "copy")]
    #[test_case(GAUSSIAN; "gaussian")]
    #[test_case(SAW; "saw")]
    fn a_blur_keeps_the_brightness(blur: BlurConstants) {
        let sum = blur.centre + 2.0 * blur.taps.iter().map(|tap| tap[1]).sum::<f32>();
        assert!((sum - 1.0).abs() < 1e-4, "{sum}");
    }
}
