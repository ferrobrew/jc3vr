//! Detour on the SSAO pass.
//!
//! The SSAO history index advances once per `CRenderBlockSSAO::Draw` (an inlined
//! `SetNextHistoryBuffer` at the end of the apply), not in the per-frame list rotation. A stereo render
//! dispatches that draw twice per frame, so the two-slot AO history double-steps and each eye's
//! temporal filter blends against the other eye's AO.
//!
//! The engine's own "no valid history" lever is `m_FirstPass`: on, it skips the history resolve and
//! weights the temporal shader fully toward the current AO. The render block clears it after the first
//! apply; [`ssao_draw`] forces it back on before each stereo eye so every dispatch computes AO fresh
//! from its own depth, with the apply still running. Each eye packs and reads its own current
//! depth-buffer slot, so the still-advancing index causes no cross-eye depth contamination.
//!
//! With `m_FirstPass` forced, the temporal resolve only copies the blurred occlusion into the history
//! slot the composite then reads, so in stereo the hook also clears `m_EnableTemporalFilter`, which
//! skips that resolve: the composite sits outside the flag's branch and reads the blurred occlusion
//! directly instead. The game's own value of the flag is kept and put back once stereo is off.
//!
//! In stereo the hook also sets the pass's working scale (`SSAOPass::m_Resolution`) from the tuning's
//! `ssao.resolution`: the pass sizes its targets against the display size, which at a headset's eye
//! size is several times the pixels the game ships for. The engine reads the scale only when it
//! resizes the pass's targets, so the hook calls that resize itself when the scale in force is not
//! the one the targets were last sized for. The game's value is put back with the flag's.

use std::{
    ptr,
    sync::atomic::{AtomicPtr, AtomicU8, AtomicU32, Ordering},
};

use detours_macro::detour;
use jc3gi::graphics_engine::{graphics_engine::GraphicsEngine, ssao::SSAOPass};
use jc3vr_view::stereo;
use re_utilities::hook_library::HookLibrary;

use crate::{
    debug::trace::{TraceEvent, TraceState},
    tuning::RENDER,
};

/// The live `CSSAOPass` instance, captured from [`ssao_draw`]. The between-eye SSAO history-index
/// restore in the payload's `hooks::game` needs this pointer but has no singleton path to it, so the pass records itself
/// here each time it draws. Null until the first SSAO draw (so the first frame's restore is a no-op).
static SSAO_PASS: AtomicPtr<SSAOPass> = AtomicPtr::new(ptr::null_mut());

/// The last-seen `CSSAOPass` instance, or null before the pass has drawn once.
pub fn ssao_pass() -> *mut SSAOPass {
    SSAO_PASS.load(Ordering::Relaxed)
}

/// The size of the occlusion target for a display of `width` by `height`, at the scale the pass's
/// targets were last sized for: the display size times the scale, truncated, and halved on each
/// axis. `None` before the pass has drawn.
pub(crate) fn occlusion_size(width: u32, height: u32) -> Option<[u32; 2]> {
    let sized_for = SIZED_FOR.load(Ordering::Relaxed);
    if sized_for == NO_RESOLUTION {
        return None;
    }
    let scale = f32::from_bits(sized_for);
    let side = |full: u32| ((full as f32 * scale) as u32) / 2;
    Some([side(width), side(height)])
}

/// Clear the pass's temporal filter while `skip` holds, keeping the game's value to put back once it
/// no longer does. The flag is read by the render block when it runs later in the dispatch, so it
/// stays cleared between the calls rather than only around this one.
fn override_temporal_filter(pass: &mut SSAOPass, skip: bool) {
    if skip {
        let saved = if pass.m_EnableTemporalFilter {
            SAVED_TRUE
        } else {
            SAVED_FALSE
        };
        let _ = SAVED_TEMPORAL_FILTER.compare_exchange(
            NOT_OVERRIDDEN,
            saved,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        pass.m_EnableTemporalFilter = false;
    } else {
        match SAVED_TEMPORAL_FILTER.swap(NOT_OVERRIDDEN, Ordering::Relaxed) {
            SAVED_TRUE => pass.m_EnableTemporalFilter = true,
            SAVED_FALSE => pass.m_EnableTemporalFilter = false,
            _ => {}
        }
    }
}

/// Set the pass's working scale to `scale` while one is given, keeping the game's value to put back
/// once none is, and resize the pass's targets when the scale in force changes.
fn override_resolution(pass: &mut SSAOPass, scale: Option<f32>) {
    // The targets were sized for the scale the pass holds the first time it is seen.
    let _ = SIZED_FOR.compare_exchange(
        NO_RESOLUTION,
        pass.m_Resolution.to_bits(),
        Ordering::Relaxed,
        Ordering::Relaxed,
    );
    match scale {
        Some(scale) => {
            let _ = SAVED_RESOLUTION.compare_exchange(
                NO_RESOLUTION,
                pass.m_Resolution.to_bits(),
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
            pass.m_Resolution = scale;
        }
        None => {
            let saved = SAVED_RESOLUTION.swap(NO_RESOLUTION, Ordering::Relaxed);
            if saved != NO_RESOLUTION {
                pass.m_Resolution = f32::from_bits(saved);
            }
        }
    }
    let in_force = pass.m_Resolution.to_bits();
    if SIZED_FOR.swap(in_force, Ordering::Relaxed) != in_force {
        resize_targets(pass);
    }
}

/// Resize the pass's targets for the scale it now holds, as the engine's own resize does, and mark
/// the history as holding nothing.
fn resize_targets(pass: &mut SSAOPass) {
    // SAFETY: the graphics engine, its device, and its depth buffer are live on the game thread
    // while it dispatches a draw, and no draw task is recording then.
    unsafe {
        let Some(ge) = GraphicsEngine::get() else {
            return;
        };
        let Some(depth) = ge.m_MainDepthTexture.as_ref() else {
            return;
        };
        pass.m_FirstPass = true;
        if !pass.ResizeTextures(
            ge.m_Device,
            i32::from(depth.m_Width),
            i32::from(depth.m_Height),
        ) {
            tracing::error!(
                scale = pass.m_Resolution,
                "ssao: the engine could not resize the pass's targets"
            );
        }
    }
}

/// The bits of the game's value of `m_Resolution` while [`override_resolution`] holds it replaced.
static SAVED_RESOLUTION: AtomicU32 = AtomicU32::new(NO_RESOLUTION);
/// The bits of the scale the pass's targets were last sized for.
static SIZED_FOR: AtomicU32 = AtomicU32::new(NO_RESOLUTION);
/// No scale is recorded: the bits of a NaN no scale takes.
const NO_RESOLUTION: u32 = u32::MAX;

/// The game's value of `m_EnableTemporalFilter` while [`override_temporal_filter`] holds it cleared.
static SAVED_TEMPORAL_FILTER: AtomicU8 = AtomicU8::new(NOT_OVERRIDDEN);
const NOT_OVERRIDDEN: u8 = 0;
const SAVED_FALSE: u8 = 1;
const SAVED_TRUE: u8 = 2;

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&SSAO_DRAW_BINDER)
}

#[detour(address = jc3gi::graphics_engine::ssao::SSAOPass::Draw_ADDRESS)]
fn ssao_draw(this: *mut SSAOPass) {
    SSAO_PASS.store(this, Ordering::Relaxed);

    let stereo = stereo::active();

    if let Some(pass) = unsafe { this.as_mut() } {
        pass.m_FirstPass |= stereo;
        override_temporal_filter(pass, stereo);
        override_resolution(pass, stereo.then(|| RENDER.get().ssao.resolution));
    }
    TraceState::record_eye(TraceEvent::SsaoDraw {
        forced_first_pass: stereo,
    });
    SSAO_DRAW.get().unwrap().call(this);
}
