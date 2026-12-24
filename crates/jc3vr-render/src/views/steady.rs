//! An extra view's antialiasing.
//!
//! Each picture of a view is drawn a different part of a pixel off ([`offset`]). This blends it with the
//! last one, moved to where the scene lies now, so that edges and fine leaves settle on the average of what
//! each pixel covers. The old picture is held to the colours about each pixel in the new one, which keeps
//! what moves by itself from trailing.
//!
//! The pictures kept for it are finer than the ones shown: with eight bits, a small share of a small
//! difference rounds away, and the blend would stop short of the average.

use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::Context as _;
use glam::{Mat3, Vec2, Vec3};
use jc3gi::graphics_engine::graphics_engine::GraphicsEngine;
use jc3vr_view::{
    fsr::jitter,
    stereo::extra_view::ExtraView,
    views::{MAX_CLIENTS, ViewId},
};
use parking_lot::Mutex;
use windows::Win32::Graphics::{
    Direct3D11::{ID3D11DeviceContext, ID3D11PixelShader},
    Dxgi::Common::DXGI_FORMAT_R16G16B16A16_FLOAT,
};

use crate::{
    tuning::RENDER,
    views::{
        depth,
        gpu::{Constants, Image, ImageDesc, Kit, Quad, Sampling},
        history::Shown,
    },
};

/// How far off the next picture of the client in place `index` is drawn, in the clip space of its `size`.
pub(super) fn offset(index: usize, size: [u32; 2]) -> Vec2 {
    let phase = PHASES[index].fetch_add(1, Ordering::Relaxed);
    jitter::ndc_offset(phase, size[0], size[1])
}

/// One picture to blend with the last.
pub(super) struct Blend<'a> {
    pub(super) engine: &'a GraphicsEngine,
    pub(super) view: &'a ExtraView,
    pub(super) id: ViewId,
    /// The view's new picture, toned.
    pub(super) drawn: &'a Image,
    /// What the view last showed, or `None` to begin anew.
    pub(super) last: Option<&'a Shown>,
    /// Where the blend is shown from.
    pub(super) shown: &'a Image,
}

/// Blend a view's picture with its last.
///
/// # Safety
///
/// As for [`Kit::draw`], with the engine live.
pub(super) unsafe fn draw(ctx: &ID3D11DeviceContext, blend: &Blend) -> anyhow::Result<()> {
    // SAFETY: per this function's contract.
    unsafe { STATE.lock().draw(ctx, blend) }
}

/// Release the pictures and the shader, for eject.
pub(super) fn release() {
    *STATE.lock() = State::NEW;
}

struct State {
    pipeline: Option<Pipeline>,
    kept: Vec<Kept>,
}

/// The pictures of one view.
struct Kept {
    id: ViewId,
    images: [Image; 2],
    /// Which of the two is the last.
    last: usize,
}

impl State {
    const NEW: Self = Self {
        pipeline: None,
        kept: Vec::new(),
    };

    /// # Safety
    ///
    /// As for [`draw`].
    unsafe fn draw(&mut self, ctx: &ID3D11DeviceContext, blend: &Blend) -> anyhow::Result<()> {
        if self.pipeline.is_none() {
            // SAFETY: the context belongs to the live device.
            let kit = Kit::new(&unsafe { ctx.GetDevice() }.context("views: no device")?)?;
            self.pipeline = Some(Pipeline {
                shader: kit.pixel_shader(STEADY_DXBC)?,
                constants: Constants::new(kit.device())?,
                kit,
            });
        }
        let pipeline = self.pipeline.as_ref().context("views: no pipeline")?;
        let desc = ImageDesc {
            size: blend.view.size,
            format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            levels: false,
        };
        let held = self.kept.iter().position(|kept| kept.id == blend.id);
        let (index, last) = match held {
            Some(index) if self.kept[index].images[0].desc == desc => (index, blend.last),
            held => {
                if let Some(index) = held {
                    self.kept.swap_remove(index);
                }
                let device = pipeline.kit.device();
                self.kept.push(Kept {
                    id: blend.id,
                    images: [Image::new(device, desc)?, Image::new(device, desc)?],
                    last: 0,
                });
                (self.kept.len() - 1, None)
            }
        };
        let kept = &mut self.kept[index];
        let next = 1 - kept.last;
        // SAFETY: per this function's contract; every bound object is live.
        unsafe {
            let distance = depth::of(ctx, blend.engine, blend.view)?;
            pipeline.kit.draw(
                ctx,
                &Quad {
                    shader: &pipeline.shader,
                    target: &kept.images[next].target,
                    also: Some(&blend.shown.target),
                    size: blend.view.size,
                    constants: &[pipeline
                        .constants
                        .upload(ctx, &SteadyConstants::new(blend.view, last))],
                    textures: &[
                        Some(blend.drawn.shader_view.clone()),
                        Some(distance),
                        Some(kept.images[kept.last].shader_view.clone()),
                    ],
                    sampling: Sampling::Linear,
                    blend: None,
                },
            );
        }
        kept.last = next;
        Ok(())
    }
}

/// The constants of `view_steady_ps.hlsl`.
#[repr(C)]
#[derive(Clone, Copy)]
struct SteadyConstants {
    tangent: [f32; 2],
    size: [f32; 2],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    last: [[f32; 4]; 3],
    share: f32,
    width: f32,
    padding: [f32; 2],
}

impl SteadyConstants {
    fn new(view: &ExtraView, last: Option<&Shown>) -> Self {
        let axes = Mat3::from_mat4(view.world);
        let row = |axis: Vec3| axis.extend(0.0).to_array();
        let tuning = RENDER.get();
        Self {
            tangent: [
                view.projection.x_axis.x.recip(),
                view.projection.y_axis.y.recip(),
            ],
            size: view.size.map(|side| side as f32),
            right: row(axes.x_axis),
            up: row(axes.y_axis),
            forward: row(-axes.z_axis),
            // With no last picture every place is behind its camera.
            last: last.map_or([[0.0; 4]; 3], |last| last.rows(view.position())),
            share: tuning.views.steady_share,
            width: tuning.views.steady_width,
            padding: [0.0; 2],
        }
    }
}

struct Pipeline {
    kit: Kit,
    shader: ID3D11PixelShader,
    constants: Constants<SteadyConstants>,
}

static STATE: Mutex<State> = Mutex::new(State::NEW);
/// How many pictures of each client were drawn, by its place.
static PHASES: [AtomicU32; MAX_CLIENTS] = [const { AtomicU32::new(0) }; MAX_CLIENTS];

const STEADY_DXBC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/view_steady_ps.dxbc"
));
