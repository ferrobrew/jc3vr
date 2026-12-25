//! An extra view's own exposure.
//!
//! The engine sets its exposure by the eyes' picture, which suits a view that looks where they do. A view
//! of somewhere brighter or darker than where the eyes are, such as the road outside a dark cabin, asks for
//! its own ([`ViewExposure::Own`](jc3vr_view::views::ViewExposure::Own)), and is exposed here as
//! [`ToneMappingEffect::Update`](jc3gi::graphics_engine::tone_mapping::ToneMappingEffect::Update) exposes
//! the eyes. What is metered is the finished picture, whose brightness the exposure itself sets: the target
//! is the key over the brightness that nearly all of the picture is below, and each drawn frame takes a
//! share of the way to it.
//!
//! The brightness is read back from a small image ([`Meter`]), a few frames late. A view starts at the
//! eyes' exposure, which can be far off, so its first readings each take it half the way instead.

use anyhow::Context as _;
use jc3gi::graphics_engine::{post_effects::PostEffectContext, texture::Texture};
use jc3vr_view::views::ViewId;
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_CPU_ACCESS_READ, D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ,
        D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, ID3D11Device,
        ID3D11DeviceContext, ID3D11PixelShader, ID3D11ShaderResourceView, ID3D11Texture2D,
    },
    Dxgi::Common::{DXGI_FORMAT_R32G32_FLOAT, DXGI_SAMPLE_DESC},
};

use crate::{
    tuning::RENDER,
    views::gpu::{Constants, Image, ImageDesc, Kit, Quad, Sampling, Scope},
};

/// What the engine sets an exposure by, and the one it gave the eyes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rule {
    key: f32,
    limits: [f32; 2],
    /// The share of the last exposure kept each frame when it falls and when it rises.
    kept: [f32; 2],
    /// The scene's brightness that the bloom's threshold counts as one.
    range: f32,
    eyes: Exposed,
}

impl Rule {
    pub(super) fn new(effects: &PostEffectContext) -> Self {
        Self {
            key: effects.m_AutoExposureKey,
            limits: [effects.m_MinExposure, effects.m_MaxExposure],
            kept: [effects.m_ExposureSpeedDown, effects.m_ExposureSpeedUp],
            range: effects.m_MaxRawHdrRange,
            eyes: Exposed {
                exposure: effects.m_Exposure,
                bright: effects.m_HistogramBrightPointAfterExposure,
            },
        }
    }

    /// The exposure of the eyes' image.
    pub(super) fn of_eyes(&self) -> f32 {
        self.eyes.exposure
    }

    /// The exposure the engine heads for from a picture whose brightest part is as bright as `picture`.
    fn target(&self, picture: f32) -> f32 {
        self.limited(self.key / picture.max(DARKEST))
    }

    /// The exposure a frame after `now`, on the way to `target`.
    fn step(&self, now: f32, target: f32) -> f32 {
        let [falling, rising] = self.kept;
        let kept = if target > now { rising } else { falling };
        now * kept + target * (1.0 - kept)
    }

    /// The exposure to go on with from a reading taken at the exposure `at`, on the way to the one that
    /// gives itself as the target. The picture brightens with the exposure, but less than in proportion,
    /// so the middle of the two is always nearer to it.
    fn settle(&self, at: f32, target: f32) -> f32 {
        self.limited((at * target).sqrt())
    }

    fn limited(&self, exposure: f32) -> f32 {
        let [low, high] = self.limits;
        exposure.max(low).min(high)
    }
}

/// How a view's picture is exposed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Exposed {
    pub(super) exposure: f32,
    /// How bright the brightest part of the scene is once exposed, as a share of the engine's range.
    pub(super) bright: f32,
}

/// The exposure to draw `id`'s picture with on `frame`, from what has arrived of the readings of its last.
///
/// # Safety
///
/// `ctx` is the caller-locked immediate context.
pub(super) unsafe fn next(
    ctx: &ID3D11DeviceContext,
    id: ViewId,
    rule: &Rule,
    frame: u32,
) -> Exposed {
    let mut state = STATE.lock();
    let meters = &mut state.meters;
    let recent =
        |meter: &Meter| frame.wrapping_sub(meter.frame) <= RENDER.get().views.history_frames;
    let index = match meters.iter().position(|meter| meter.id == id) {
        Some(index) if recent(&meters[index]) => index,
        held => {
            // One that starts over leaves its readings of whatever it showed last.
            if let Some(index) = held {
                meters.swap_remove(index);
            }
            let settling = RENDER.get().views.settling_readings;
            meters.push(Meter::new(id, rule.eyes.exposure, settling));
            meters.len() - 1
        }
    };
    let meter = &mut meters[index];
    meter.frame = frame;
    // SAFETY: per this function's contract.
    unsafe { meter.read(ctx, rule) };
    if meter.settling == 0 {
        meter.now = rule.step(meter.now, meter.target);
    }
    Exposed {
        exposure: meter.now,
        // Until something is read, a picture blooms where the eyes' does.
        bright: meter.scene.map_or(rule.eyes.bright, |scene| {
            (meter.now * scene / rule.range).clamp(0.0, 1.0)
        }),
    }
}

/// Meter `picture`, which `id` was just drawn with at its own exposure from the `size` corner of `scene`. If
/// that fails, every view goes on with the exposure it has.
///
/// # Safety
///
/// `ctx` is the caller-locked immediate context, inside the view's walk, with nothing drawing to either.
pub(super) unsafe fn meter(
    ctx: &ID3D11DeviceContext,
    scene: &Texture,
    picture: &ID3D11ShaderResourceView,
    id: ViewId,
    size: [u32; 2],
) {
    let mut state = STATE.lock();
    if state.failed {
        return;
    }
    // SAFETY: per this function's contract.
    if let Err(error) = unsafe { state.meter(ctx, scene, picture, id, size) } {
        state.failed = true;
        tracing::error!("views: a view's exposure stays as it is this session: {error:#}");
    }
}

/// Release every meter and the pipeline, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

struct State {
    pipeline: Option<Pipeline>,
    meters: Vec<Meter>,
    /// Set by the first failure, so that a broken meter is neither retried nor logged every frame.
    failed: bool,
}

impl State {
    const NEW: Self = Self {
        pipeline: None,
        meters: Vec::new(),
        failed: false,
    };

    /// # Safety
    ///
    /// As for [`meter`].
    unsafe fn meter(
        &mut self,
        ctx: &ID3D11DeviceContext,
        scene: &Texture,
        picture: &ID3D11ShaderResourceView,
        id: ViewId,
        size: [u32; 2],
    ) -> anyhow::Result<()> {
        let Some(meter) = self.meters.iter_mut().find(|meter| meter.id == id) else {
            return Ok(());
        };
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let device = unsafe { ctx.GetDevice() }.context("views: no device")?;
            self.pipeline = Some(Pipeline::new(&device)?);
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        // SAFETY: per this function's contract.
        unsafe { meter.take(ctx, pipeline, scene, picture, size) }
    }
}

static STATE: Mutex<State> = Mutex::new(State::NEW);

struct Pipeline {
    kit: Kit,
    pixel_shader: ID3D11PixelShader,
    constants: Constants<[f32; 4]>,
}

impl Pipeline {
    fn new(device: &ID3D11Device) -> anyhow::Result<Self> {
        let kit = Kit::new(device)?;
        Ok(Self {
            pixel_shader: kit.pixel_shader(PIXEL_DXBC)?,
            constants: Constants::new(device)?,
            kit,
        })
    }
}

/// One view's meter.
struct Meter {
    id: ViewId,
    /// The frame it was last used on.
    frame: u32,
    image: Option<Image>,
    readings: [Option<Reading>; READINGS],
    next: usize,
    now: f32,
    target: f32,
    /// The scene's brightness as last read.
    scene: Option<f32>,
    /// How many more readings settle the exposure rather than ease it.
    settling: u32,
}

/// A copy of the meter's image on its way to the CPU.
struct Reading {
    texture: ID3D11Texture2D,
    /// The exposure of the picture it is of, until it is read.
    of: Option<f32>,
}

impl Meter {
    fn new(id: ViewId, exposure: f32, settling: u32) -> Self {
        Self {
            id,
            frame: 0,
            image: None,
            readings: [const { None }; READINGS],
            next: 0,
            now: exposure,
            target: exposure,
            scene: None,
            settling,
        }
    }

    /// Draw the image and send it on its way, unless every reading still is.
    ///
    /// # Safety
    ///
    /// As for [`meter`].
    unsafe fn take(
        &mut self,
        ctx: &ID3D11DeviceContext,
        pipeline: &Pipeline,
        scene: &Texture,
        picture: &ID3D11ShaderResourceView,
        size: [u32; 2],
    ) -> anyhow::Result<()> {
        let device = pipeline.kit.device();
        let reading = match &mut self.readings[self.next] {
            Some(reading) if reading.of.is_some() => return Ok(()),
            Some(reading) => reading,
            empty => empty.insert(Reading::new(device)?),
        };
        let desc = ImageDesc {
            size: SIZE,
            format: DXGI_FORMAT_R32G32_FLOAT,
            levels: false,
        };
        let image = Image::fitted(&mut self.image, device, desc)?;
        let target = [scene.m_Width, scene.m_Height].map(f32::from);
        let [x, y] = [0, 1].map(|axis| size[axis] as f32 / target[axis]);
        let [limit_x, limit_y] = [0, 1].map(|axis| (size[axis] as f32 - 0.5) / target[axis]);
        // SAFETY: per this function's contract; every bound object is live, and the two textures of the
        // copy are of one size and format.
        unsafe {
            let _scope = Scope::enter(ctx);
            pipeline.kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.pixel_shader,
                    target: &image.target,
                    also: None,
                    size: SIZE,
                    constants: &[pipeline.constants.upload(ctx, &[x, y, limit_x, limit_y])],
                    textures: &[Some(picture.clone()), Some(scene.m_SRV.clone())],
                    sampling: Sampling::Linear,
                    blend: None,
                },
            );
            ctx.CopyResource(&reading.texture, &image.texture);
        }
        reading.of = Some(self.now);
        self.next = (self.next + 1) % READINGS;
        Ok(())
    }

    /// Take in the readings that have arrived, the oldest first.
    ///
    /// # Safety
    ///
    /// As for [`next`].
    unsafe fn read(&mut self, ctx: &ID3D11DeviceContext, rule: &Rule) {
        for index in 0..READINGS {
            let Some(reading) = &mut self.readings[(self.next + index) % READINGS] else {
                continue;
            };
            let Some(at) = reading.of else {
                continue;
            };
            // SAFETY: per this function's contract.
            let Some([mut picture, mut scene]) = (unsafe { reading.samples(ctx) }) else {
                break;
            };
            reading.of = None;
            let (Some(picture), Some(scene)) = (brightest(&mut picture), brightest(&mut scene))
            else {
                continue;
            };
            self.scene = Some(scene);
            self.target = rule.target(picture);
            if self.settling > 0 {
                self.settling -= 1;
                self.now = rule.settle(at, self.target);
            }
        }
    }
}

impl Reading {
    fn new(device: &ID3D11Device) -> anyhow::Result<Self> {
        let mut texture = None;
        // SAFETY: the live engine device, and a description valid for a texture the CPU reads.
        unsafe {
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: SIZE[0],
                    Height: SIZE[1],
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_R32G32_FLOAT,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )
        }
        .context("views: creating a meter's reading")?;
        Ok(Self {
            texture: texture.context("views: no reading was created")?,
            of: None,
        })
    }

    /// The brightness of every sample of the picture and of the scene, or `None` when they have not
    /// arrived.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context.
    unsafe fn samples(&self, ctx: &ID3D11DeviceContext) -> Option<[Vec<f32>; 2]> {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let [width, height] = SIZE.map(|side| side as usize);
        let mut samples = [const { Vec::new() }; 2];
        // SAFETY: per this function's contract; a mapped row holds the image's width of pairs.
        unsafe {
            let flags = D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32;
            ctx.Map(&self.texture, 0, D3D11_MAP_READ, flags, Some(&mut mapped))
                .ok()?;
            for row in 0..height {
                let row = mapped
                    .pData
                    .cast::<u8>()
                    .add(row * mapped.RowPitch as usize);
                for pair in std::slice::from_raw_parts(row.cast::<[f32; 2]>(), width) {
                    samples[0].push(pair[0]);
                    samples[1].push(pair[1]);
                }
            }
            ctx.Unmap(&self.texture, 0);
        }
        Some(samples)
    }
}

/// The value the brightest twentieth of `samples` starts at, which is the share the engine's meter goes by, or `None` when there are none or it is not a
/// number.
fn brightest(samples: &mut [f32]) -> Option<f32> {
    let index = (samples.len() * 19) / 20;
    let (_, value, _) =
        (index < samples.len()).then(|| samples.select_nth_unstable_by(index, f32::total_cmp))?;
    // Tested before it is limited, which would turn what is not a number into black.
    value.is_finite().then(|| value.max(0.0))
}

/// The meter's image, pixels.
const SIZE: [u32; 2] = [160, 90];
/// How many readings are on their way at most, one more than the frames the GPU may be behind.
const READINGS: usize = 4;
/// What the darkest picture is taken to be, so that the key can be divided by it.
const DARKEST: f32 = 1e-6;

/// The committed, precompiled meter shader (entry point `main`).
const PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_meter_ps.dxbc"
));

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: Rule = Rule {
        key: 0.06,
        limits: [0.07, 0.25],
        kept: [0.9, 0.95],
        range: 8.0,
        eyes: Exposed {
            exposure: 0.25,
            bright: 0.5,
        },
    };

    #[test]
    fn a_brighter_picture_is_exposed_less_within_the_engines_limits() {
        assert!((RULE.target(0.5) - 0.12).abs() < 1e-6);
        assert_eq!(RULE.target(1.0), 0.07);
        assert_eq!(RULE.target(0.0), 0.25);
    }

    #[test]
    fn the_exposure_falls_faster_than_it_rises() {
        assert!((RULE.step(0.1, 0.0) - 0.09).abs() < 1e-6);
        assert!((RULE.step(0.1, 0.2) - 0.105).abs() < 1e-6);
    }

    /// From the eyes' exposure in the dark, a daylit scene settles where the engine's rule would hold it,
    /// although every reading is of a picture three frames old.
    #[test]
    fn a_view_settles_on_the_exposure_that_gives_itself() {
        let picture = |exposure: f32| 1.0 - (-exposure * 6.0).exp2();
        let mut past = [RULE.eyes.exposure; 4];
        for _ in 0..RENDER.get().views.settling_readings {
            let at = past[0];
            let now = RULE.settle(at, RULE.target(picture(at)));
            past.rotate_left(1);
            past[3] = now;
        }
        let settled = past[3];
        let held = RULE.target(picture(settled));
        assert!(
            (settled / held - 1.0).abs() < 0.1,
            "{settled} against {held}"
        );
    }

    /// The sun's own disc is a small part of a picture, and does not darken it.
    #[test]
    fn the_brightest_part_is_not_the_brightest_pixel() {
        let mut samples: Vec<f32> = (0..1000)
            .map(|index| if index % 100 == 0 { 500.0 } else { 0.5 })
            .collect();
        assert_eq!(brightest(&mut samples), Some(0.5));
        assert_eq!(brightest(&mut []), None);
        assert_eq!(brightest(&mut [f32::NAN; 40]), None);
    }
}
