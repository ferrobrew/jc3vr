//! The depth-fill draw of a foveated pass: the engine's own draws of the pass, issued again over
//! the pixels the foveation dropped, with no pixel shader bound.
//!
//! The foveation forces its peripheral stencil test through the terrain's detail passes, which write
//! depth the prepasses do not. The passes that read a pixel's neighbourhood (the SSAO, the depth
//! downsample, the fog, and FSR) need that depth at the dropped pixels too, so each of those passes
//! is drawn a second time under the opposite test (`render_pass::run_scene_range`). Every pixel is
//! then covered by exactly one of the two draws, and the depth test runs as the engine staged it.
//! Direct3D 11 writes no colour and runs no pixel work for a draw with no pixel shader bound, so
//! the second draw costs its vertex work and the rasteriser's.
//!
//! The engine binds a block's pixel shader before the state flush at the top of each draw wrapper
//! ([`SetupRenderStates`](jc3gi::graphics_engine::graphics_engine::SetupRenderStates)), and skips
//! the bind when its own record says the shader is already bound. So while a scope is open the flush
//! detour unbinds whatever shader it finds and keeps it, and the scope's end binds the kept shader
//! again if the engine has bound no other since, so the engine's record stays true.

use std::sync::atomic::{AtomicBool, Ordering};

use jc3vr_view::stereo::engine_context::EngineContext;
use parking_lot::Mutex;
use windows::Win32::Graphics::Direct3D11::ID3D11PixelShader;

/// Unbind the pixel shader from every draw until the returned scope is dropped.
pub(super) fn enter() -> DepthFillScope {
    ACTIVE.store(true, Ordering::Relaxed);
    DepthFillScope
}

/// The scope [`enter`] opens.
pub(super) struct DepthFillScope;

impl Drop for DepthFillScope {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Relaxed);
        let Some(kept) = KEPT.lock().take() else {
            return;
        };
        let Some(d3d) = EngineContext::get() else {
            return;
        };
        d3d.with_lock(|context| {
            let mut bound = None;
            // SAFETY: the engine's immediate context, under its own mutex.
            unsafe {
                context.PSGetShader(&mut bound, None, None);
                if bound.is_none() {
                    context.PSSetShader(&kept, None);
                }
            }
        });
    }
}

/// Called after the engine's state flush, just before its draw: inside a scope, unbind the pixel
/// shader the engine bound for the draw.
#[inline]
pub(super) fn before_draw() {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Some(d3d) = EngineContext::get() else {
        return;
    };
    d3d.with_lock(|context| {
        let mut bound = None;
        // SAFETY: the engine's immediate context, under its own mutex.
        unsafe {
            context.PSGetShader(&mut bound, None, None);
            if let Some(bound) = bound {
                context.PSSetShader(None::<&ID3D11PixelShader>, None);
                *KEPT.lock() = Some(bound);
            }
        }
    });
}

/// Whether a scope is open.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The shader the engine last bound inside the scope, which its record still names as bound.
static KEPT: Mutex<Option<ID3D11PixelShader>> = Mutex::new(None);
