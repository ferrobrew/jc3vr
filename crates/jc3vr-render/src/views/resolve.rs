//! An extra view's finish: the corner of the lit scene copied to a texture of the view's own, exposed
//! and tone mapped as the eyes were (`shaders/view_resolve_ps.hlsl`).
//!
//! The view runs none of the engine's post chain. Instead, [`capture_composite`] keeps what the
//! engine's composite drew the eyes with on the same dispatch (its constants, the operator, the
//! grading table, and the dirt on the lens), and the resolve adds the view's bloom ([`bloom`]) and applies
//! the same curve with them.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context as _;
use jc3gi::graphics_engine::{
    graphics_engine::{GraphicsEngine, HContext_t},
    post_effects::PostEffectContext,
    texture::Texture,
};
use jc3vr_view::{
    stereo::{
        engine_context::EngineContext,
        extra_view::{self, ExtraView},
    },
    views::{
        ViewCamera, ViewExposure, ViewId, ViewImage, ViewQuality, ViewRequest, publish_image,
        requests,
    },
};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{
        D3D11_BIND_CONSTANT_BUFFER, D3D11_BUFFER_DESC, D3D11_USAGE_DEFAULT, ID3D11Buffer,
        ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11ShaderResourceView,
    },
    Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT},
};

use crate::{
    controllers::cabin_screen,
    views::{
        bloom,
        exposure::{self, Exposed, Rule},
        gpu::{Constants, Image, ImageDesc, Kit, Quad, Sampling, Scope},
        history::{self, Shown},
        steady::{self, Blend},
    },
};

/// Keep what the engine's composite just drew with, for a view drawn later in the dispatch. Called
/// after the composite's draw, while its bindings are still in place; costs one load when no view
/// is wanted.
///
/// # Safety
///
/// `context` and `effects` are the live arguments of the engine's composite, on the draw thread.
pub(crate) unsafe fn capture_composite(
    context: *const HContext_t,
    effects: *const PostEffectContext,
) {
    // While the mod shuts down, frames still run after the views' resources are released.
    if requests().is_none() || context.is_null() || jc3vr_core::is_shutting_down() {
        return;
    }
    // SAFETY: per this function's contract.
    let Some(effects) = (unsafe { effects.as_ref() }) else {
        return;
    };
    let Some(d3d) = EngineContext::get() else {
        return;
    };
    let mut state = STATE.lock();
    // SAFETY: the immediate context under the engine's mutex.
    let kept = d3d.with_lock(|ctx| unsafe {
        Composite::keep(
            ctx,
            effects.m_ToneMappingTechnique as u32,
            Rule::new(effects),
            state.composite.take(),
        )
    });
    match kept {
        Ok(composite) => state.composite = Some(composite),
        // This frame gets no view, and a later one's composite may be kept.
        Err(error) if !std::mem::replace(&mut state.composite_warned, true) => {
            tracing::warn!("views: no view on a frame whose composite is not kept: {error:#}");
        }
        Err(_) => {}
    }
}

/// Whether a view drawn now can be finished: the composite has run with a view wanted.
pub(super) fn ready() -> bool {
    let state = STATE.lock();
    state.composite.is_some() && !broken()
}

/// Whether no more views are drawn this session, because the resolve failed.
pub(super) fn broken() -> bool {
    BROKEN.load(Ordering::Relaxed)
}

/// Copy the `size` corner of the engine's lit scene to `id`'s image, finished as `request` asks, and
/// publish it as drawn with `camera` on frame `frame`.
pub(super) fn resolve(
    engine: &GraphicsEngine,
    id: ViewId,
    size: [u32; 2],
    request: &ViewRequest,
    camera: ViewCamera,
    frame: u32,
) {
    let ViewRequest {
        quality: ViewQuality { effects, .. },
        exposure,
        ..
    } = *request;
    // SAFETY: the scene's colour target is live while its dispatch draws.
    let Some(scene) = (unsafe { engine.m_MainColorBuffer.as_ref() }) else {
        return;
    };
    let Some(d3d) = EngineContext::get() else {
        return;
    };
    let mut state = STATE.lock();
    // SAFETY: the immediate context under the engine's mutex, on the draw thread.
    let drawn: anyhow::Result<(Image, f32)> = d3d.with_lock(|ctx| unsafe {
        let own = match (exposure, &state.composite) {
            (ViewExposure::Own, Some(composite)) => {
                let rule = composite.rule;
                Some(exposure::next(ctx, id, &rule, frame))
            }
            _ => None,
        };
        let view = extra_view::current().filter(|_| effects);
        let last = view.as_ref().and_then(|_| history::last(id, frame));
        let effects = view.as_ref().map(|view| (engine, view, last.as_ref()));
        let image = state.draw(ctx, scene, id, size, own, effects)?;
        if effects.is_some() {
            history::keep(ctx, scene, id, size, camera, frame)?;
        }
        if own.is_some() {
            exposure::meter(ctx, scene, &image.shader_view, id, size);
        }
        cabin_screen::draw_in_view(ctx, &image.target, id, &camera, size, frame);
        let eyes = state.composite.as_ref().map(|kept| kept.rule.of_eyes());
        let exposure = own.map(|own| own.exposure).or(eyes).unwrap_or(0.0);
        Ok((image, exposure))
    });
    match drawn {
        Ok((target, exposure)) => publish_image(
            id,
            ViewImage {
                texture: target.texture,
                shader_view: target.shader_view,
                camera,
                size,
                exposure,
                frame,
            },
        ),
        Err(error) if !BROKEN.swap(true, Ordering::Relaxed) => {
            tracing::error!("views: no more views are drawn this session: {error:#}");
        }
        Err(_) => {}
    }
}

/// Release every resource of the resolve, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
    BROKEN.store(false, Ordering::Relaxed);
}

/// The operator, the constants, and the grading table of the engine's last composite.
struct Composite {
    operator: u32,
    /// What the engine sets the exposure in the constants by.
    rule: Rule,
    constants: ID3D11Buffer,
    /// The bytes of `constants`.
    width: u32,
    grading: Option<ID3D11ShaderResourceView>,
    /// Where the lens is dirty, over the whole picture.
    dirt: Option<ID3D11ShaderResourceView>,
}

impl Composite {
    /// Copy the bindings of the draw that has just run, into `last`'s buffer when it fits.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context.
    unsafe fn keep(
        ctx: &ID3D11DeviceContext,
        operator: u32,
        rule: Rule,
        last: Option<Self>,
    ) -> anyhow::Result<Self> {
        let mut bound = [None];
        let mut dirt_and_grading = [const { None }; 2];
        // SAFETY: per this function's contract; the out-pointers are live locals.
        unsafe {
            ctx.PSGetConstantBuffers(COMPOSITE_CONSTANTS_SLOT, Some(&mut bound));
            ctx.PSGetShaderResources(COMPOSITE_DIRT_SLOT, Some(&mut dirt_and_grading));
        }
        let [bound] = bound;
        let [dirt, grading] = dirt_and_grading;
        let bound: ID3D11Buffer = bound.context("views: the composite has no constants bound")?;
        let mut desc = D3D11_BUFFER_DESC::default();
        // SAFETY: `bound` is a live buffer.
        unsafe { bound.GetDesc(&mut desc) };
        anyhow::ensure!(
            desc.ByteWidth >= COMPOSITE_ROWS * 16,
            "views: the composite's constants are {} bytes, short of its {COMPOSITE_ROWS} rows",
            desc.ByteWidth
        );
        let constants = match last {
            Some(last) if last.width == desc.ByteWidth => last.constants,
            _ => {
                let mut created = None;
                // SAFETY: a valid description of a buffer the copy below fills.
                unsafe {
                    ctx.GetDevice()?.CreateBuffer(
                        &D3D11_BUFFER_DESC {
                            ByteWidth: desc.ByteWidth,
                            Usage: D3D11_USAGE_DEFAULT,
                            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                            ..Default::default()
                        },
                        None,
                        Some(&mut created),
                    )
                }
                .context("views: creating the copy of the composite's constants")?;
                created.context("views: no constant buffer was created")?
            }
        };
        // SAFETY: both buffers are live and of one size.
        unsafe { ctx.CopyResource(&constants, &bound) };
        Ok(Self {
            operator,
            rule,
            constants,
            width: desc.ByteWidth,
            grading,
            dirt,
        })
    }
}

/// Where the engine's composite reads its constants, how many rows of them it reads, and where it reads
/// the dirt on the lens, with the grading table right after it.
const COMPOSITE_CONSTANTS_SLOT: u32 = 1;
const COMPOSITE_DIRT_SLOT: u32 = 10;
const COMPOSITE_ROWS: u32 = 17;

/// The resolve's one draw.
struct Pipeline {
    kit: Kit,
    pixel_shader: ID3D11PixelShader,
    constants: Constants<[u32; 4]>,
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

struct State {
    composite: Option<Composite>,
    /// Set once a composite that could not be kept has been logged.
    composite_warned: bool,
    pipeline: Option<Pipeline>,
    images: Vec<(ViewId, Image)>,
    /// The picture of the view being drawn before it is blended with its last.
    toned: Option<Image>,
}

impl State {
    const NEW: Self = Self {
        composite: None,
        composite_warned: false,
        pipeline: None,
        images: Vec::new(),
        toned: None,
    };

    /// Draw the resolve into `id`'s image, at its `own` exposure or the eyes', with the effects of the view
    /// when it has them: the engine, the view, and what it last showed.
    ///
    /// # Safety
    ///
    /// `ctx` is the caller-locked immediate context, inside the view's walk, where a plain viewport
    /// bind is not split between the eyes.
    unsafe fn draw(
        &mut self,
        ctx: &ID3D11DeviceContext,
        scene: &Texture,
        id: ViewId,
        size: [u32; 2],
        own: Option<Exposed>,
        effects: Option<(&GraphicsEngine, &ExtraView, Option<&Shown>)>,
    ) -> anyhow::Result<Image> {
        let composite = self
            .composite
            .as_ref()
            .context("views: the composite has not run")?;
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let device = unsafe { ctx.GetDevice() }.context("views: no device")?;
            self.pipeline = Some(Pipeline::new(&device)?);
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        let desc = ImageDesc {
            size,
            format: DXGI_FORMAT_R8G8B8A8_UNORM,
            levels: false,
        };
        let held = self
            .images
            .iter()
            .position(|(held, image)| *held == id && image.desc == desc);
        let image = match held {
            Some(index) => self.images[index].1.clone(),
            None => {
                let image = Image::new(pipeline.kit.device(), desc)?;
                self.images.retain(|(held, _)| *held != id);
                self.images.push((id, image.clone()));
                image
            }
        };
        let target = [u32::from(scene.m_Width), u32::from(scene.m_Height)];
        let scene = &scene.m_SRV;
        // SAFETY: per this function's contract; every bound object is live.
        unsafe {
            let _scope = Scope::enter(ctx);
            let bloom = effects
                .is_some()
                .then(|| bloom::draw(ctx, scene, size, target, own))
                .transpose()?
                .flatten();
            let words = [
                composite.operator,
                u32::from(composite.grading.is_some()),
                u32::from(bloom.is_some()),
                own.map_or(0.0, |own| own.exposure).to_bits(),
            ];
            let [bloom, secondary] = bloom.map_or([None, None], |bloom| bloom.map(Some));
            let toned = match effects {
                Some(_) => Image::fitted(
                    &mut self.toned,
                    pipeline.kit.device(),
                    ImageDesc {
                        format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                        ..desc
                    },
                )?,
                None => &image,
            };
            pipeline.kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.pixel_shader,
                    target: &toned.target,
                    also: None,
                    size,
                    constants: &[
                        Some(composite.constants.clone()),
                        pipeline.constants.upload(ctx, &words),
                    ],
                    textures: &[
                        Some(scene.clone()),
                        composite.grading.clone(),
                        bloom,
                        secondary,
                        composite.dirt.clone(),
                    ],
                    sampling: Sampling::Linear,
                    blend: None,
                },
            );
            if let Some((engine, view, last)) = effects {
                steady::draw(
                    ctx,
                    &Blend {
                        engine,
                        view,
                        id,
                        drawn: toned,
                        last,
                        shown: &image,
                    },
                )?;
            }
        }
        Ok(image)
    }
}

static STATE: Mutex<State> = Mutex::new(State::NEW);
/// Set by the first failure, so that a broken resolve is neither retried nor logged every frame. Apart from
/// the state, which the draw thread holds while it draws, for the game thread to read.
static BROKEN: AtomicBool = AtomicBool::new(false);

/// The committed, precompiled resolve shader (entry point `main`).
const PIXEL_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_resolve_ps.dxbc"
));
