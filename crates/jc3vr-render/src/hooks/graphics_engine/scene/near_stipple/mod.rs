//! The near-eye stipple: the player's own geometry fades to a screen door where it comes too close
//! to an eye, the usual signal that an object is too close, instead of filling the view.
//!
//! The engine has no fade it applies to a character by its distance from the camera (its
//! per-instance fade, [`ModelInstance::m_FadeAlpha`], moves the whole model to a forward-lit alpha
//! blend), so the stipple is a pixel-shader prologue ([`dxbc_stereo::stipple_near_eye`]) that drops
//! an ordered share of a draw's pixels by their distance from the eye along the view ray.
//!
//! The stippled shaders are variants of the engine's own, bound only for the player's draws, so the
//! rest of the world keeps the engine's shaders and their early depth test:
//!
//! - Every fragment program the engine creates keeps the bytecode it was created from, as private
//!   data on its shader ([`remember`]). The variant is built from that bytecode the first time the
//!   player's geometry draws with the program, and hangs off the same shader.
//! - The render blocks that draw the player's geometry (the character, skin, and general blocks)
//!   open a [`Scope`] around each of the player's draws ([`begin`]): its ownership test is the draw's
//!   render info against the player's model slots and the models the player carries
//!   ([`player_draw::player_draw`]). Shadow, reflection, and mirror passes are left alone, so the
//!   player keeps a whole shadow. [`coverage`] logs, once per carried model, whether one ever stippled it.
//! - A block binds its pixel shader through [`SetFragmentProgram`], in its setup, usually before
//!   the draw. The scope rebinds the program the context has bound with its variant when it opens,
//!   swaps the variant in for every bind inside it, and binds the engine's program again when it
//!   closes, so the next block, which may skip its own setup, draws with the engine's shader. The
//!   thread owns a reference to each variant for as long as the engine may read it.
//! - A depth-only draw binds no pixel shader. The scope binds a stipple of its own there
//!   (`shaders/near_stipple_depth_ps.hlsl`), so the depth a prepass leaves matches the pixels the
//!   colour pass keeps, and the world behind the dropped pixels is drawn.
//!
//! What the variants read per draw is a constant buffer of their own ([`constants`]): each eye's view
//! rays, so the distance is right in a two-pass render and in either half of the single-pass
//! collapse's target, and the band from [`RENDER`]'s `near_stipple`, taken back by as much as the
//! draw's model is held solid ([`PlayerDraw::solid`], for a gun being aimed). A model held wholly solid
//! opens no scope.
//!
//! The pattern is fixed to the pixels, so it holds still in the image. FSR would still blur the
//! player's geometry under it along the camera's motion, which is not the geometry's own, so it is
//! given a reactive mask over what is near enough to be stippled ([`reactive_mask`]).
//!
//! [`ModelInstance::m_FadeAlpha`]: jc3gi::graphics_engine::model_instance::ModelInstance::m_FadeAlpha
//! [`PlayerDraw::solid`]: jc3vr_view::hooks::graphics_engine::player_draw::PlayerDraw::solid
//! [`SetFragmentProgram`]: jc3gi::graphics_engine::draw::SetFragmentProgram

mod constants;
mod coverage;
#[cfg(test)]
mod gpu_tests;

use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    mem::size_of,
    sync::atomic::{AtomicBool, Ordering},
};

use detours_macro::detour;
use dxbc_stereo::{Applicable, stipple_near_eye};
use jc3gi::graphics_engine::{
    draw::HFragmentProgram_t,
    graphics_engine::{HContext_t, RenderContext},
    render_block::RBIInfo,
    render_pass::RenderStatus,
};
use jc3vr_view::{
    hooks::graphics_engine::player_draw::{self, PlayerDraw},
    stereo::{engine_context::EngineContext, extra_view, later_scene},
};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;
use windows::{
    Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11PixelShader},
    core::{GUID, IUnknown, Interface},
};

use crate::{fsr::ReactiveMask, stereo::single_pass::config_flags, tuning::RENDER};

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new().with_static_binder(&SET_FRAGMENT_PROGRAM_BINDER)
}

/// Keep the bytecode `shader` was created from, for the stippled variant [`begin`] builds the first
/// time the player's geometry draws with it. `code` is what the engine created the shader from,
/// the payload's other rewrites included.
pub(crate) fn remember(shader: &ID3D11PixelShader, code: &[u8]) {
    let Ok(len) = u32::try_from(code.len()) else {
        return;
    };
    // SAFETY: `code` is `len` readable bytes, which the runtime copies.
    if let Err(error) = unsafe { shader.SetPrivateData(&CODE, len, Some(code.as_ptr().cast())) } {
        warn_once(
            &REMEMBER_WARNED,
            &format!("near stipple: keeping a shader's bytecode: {error}"),
        );
    }
}

/// Release the depth-only stipple and the constant buffers, so they do not outlive an eject. The
/// variants go with the engine's shaders they hang off.
pub(crate) fn release() {
    DEPTH.lock().take();
    constants::release();
}

/// The reactive mask FSR takes while the stipple is on, for a scene drawn with the near plane at
/// `near_m`: over whatever the depth puts within the band. The mask tests the view depth, which is
/// never longer than the distance, so it covers all the stipple can reach, and whatever else is that
/// near.
pub(crate) fn reactive_mask(near_m: f32) -> Option<ReactiveMask> {
    let tuning = &RENDER.get().near_stipple;
    (config_flags().near_stipple() && tuning.fsr_reactive > 0.0).then(|| ReactiveMask {
        nearer: near_m / tuning.opaque_from_m,
        value: tuning.fsr_reactive,
    })
}

/// The start of a dispatch, on the draw thread: the frame's first reads the coverage marks.
pub(crate) fn begin_dispatch() {
    if config_flags().near_stipple() && !later_scene() {
        coverage::step();
    }
}

/// The scope [`begin`] opens; binds the engine's program again when it closes.
pub(crate) struct Scope(());

impl Drop for Scope {
    fn drop(&mut self) {
        if let Some(active) = ACTIVE.take()
            && let Some(original) = SET_FRAGMENT_PROGRAM.get()
        {
            // The context and program are the live ones the scope saw bound; the call is the
            // engine's own bind.
            original.call(active.ctx, active.program);
        }
        // The context compares programs by address and holds the engine's again, so the slots may let
        // their variants go.
        SLOTS.with(|slots| {
            for slot in slots {
                slot.borrow_mut().m_Program = None;
            }
        });
    }
}

/// Open the stipple's scope around a render block's draw when it draws the player's geometry
/// (`info` is the player's or a model the player carries, and is not held wholly solid) in a colour or
/// depth pass of the eyes' view, with the switch on and a VR session running. `None`, changing
/// nothing, otherwise. An extra view is not the eyes': the stipple's rays and distances are laid out
/// for them.
///
/// # Safety
///
/// `rc` and `info` must be the live render context and render info the detoured draw received.
pub(crate) unsafe fn begin(rc: *mut RenderContext, info: *const RBIInfo) -> Option<Scope> {
    if jc3vr_core::is_shutting_down()
        || !config_flags().near_stipple()
        || ACTIVE.get().is_some()
        || extra_view::drawing()
    {
        return None;
    }
    let draw = player_draw::player_draw(info as usize)?;
    let original = SET_FRAGMENT_PROGRAM.get()?;
    // SAFETY: per the contract.
    let rc = unsafe { rc.as_ref() }?;
    if rc.m_RenderStatus.intersects(
        RenderStatus::RENDERSTATUS_SHADOWMAP
            | RenderStatus::RENDERSTATUS_REFLECTIONS
            | RenderStatus::RENDERSTATUS_MIRROR
            | RenderStatus::RENDERSTATUS_RSM,
    ) {
        return None;
    }
    let ctx = rc.m_Context;
    if !constants::bind(ctx, draw) {
        return None;
    }
    // SAFETY: the render context's graphics context is live for its dispatch.
    let program = unsafe { ctx.as_ref() }?.m_FragmentProgram;
    let active = Active {
        ctx,
        program,
        draw,
        info: info as usize,
    };
    ACTIVE.set(Some(active));
    if let Some(substitute) = active.substitute() {
        // The substitute is a stable slot owning a live shader; the call is the engine's own bind.
        original.call(ctx, substitute);
    }
    Some(Scope(()))
}

// Graphics::SetFragmentProgram -- binds a fragment program on a graphics context unless the context
// has it bound already. Inside a stipple scope on this thread, it binds the program's stippled
// variant in its place, and remembers the program for the scope to bind again when it closes.
#[detour(address = jc3gi::graphics_engine::draw::SetFragmentProgram_ADDRESS)]
fn set_fragment_program(ctx: *mut HContext_t, program: *mut HFragmentProgram_t) {
    let original = SET_FRAGMENT_PROGRAM.get().unwrap();
    if let Some(active) = ACTIVE.get()
        && active.ctx == ctx
    {
        let active = Active { program, ..active };
        ACTIVE.set(Some(active));
        if let Some(substitute) = active.substitute() {
            return original.call(ctx, substitute);
        }
    }
    original.call(ctx, program)
}

/// The scope open on this thread: the context it binds on, the engine's program it binds again when it
/// closes, and the draw it is open for.
#[derive(Clone, Copy)]
struct Active {
    ctx: *mut HContext_t,
    program: *mut HFragmentProgram_t,
    draw: PlayerDraw,
    /// The draw's render info.
    info: usize,
}

impl Active {
    /// The program to bind in place of the engine's, noting for the coverage log that the draw's model
    /// stipples when that is a pixel shader's variant: a depth-only draw says nothing of the colour
    /// ones.
    fn substitute(&self) -> Option<*mut HFragmentProgram_t> {
        let substitute = substitute(self.program)?;
        if !self.program.is_null() {
            coverage::mark(self.draw, self.info);
        }
        Some(substitute)
    }
}

thread_local! {
    /// The scope open on this thread, if any. Thread-local because render blocks draw on several
    /// threads at once, each on its own graphics context.
    static ACTIVE: Cell<Option<Active>> = const { Cell::new(None) };

    /// The fragment programs the substitutes are bound through, each owning a reference to the one
    /// shader it holds. Two, used in turn, because the engine skips a bind of the program it last
    /// bound, and a substitute's address is the program it compares.
    static SLOTS: [RefCell<HFragmentProgram_t>; 2] =
        const { [const { RefCell::new(HFragmentProgram_t { m_Program: None }) }; 2] };
    static NEXT_SLOT: Cell<usize> = const { Cell::new(0) };
}

/// The program to bind in place of `program`: its stippled variant, or the depth-only stipple for
/// no program. `None` when there is none to bind, and the engine's program is bound.
fn substitute(program: *mut HFragmentProgram_t) -> Option<*mut HFragmentProgram_t> {
    let shader = if program.is_null() {
        depth_shader()?
    } else {
        // SAFETY: a non-null program is a live engine program.
        let original = unsafe { program.as_ref() }?.m_Program.as_ref()?;
        variant(original)?
    };
    Some(hold(shader))
}

/// Put `shader` in this thread's next slot, which owns it until the slot is used again or the scope
/// closes, and return the slot as the program the engine reads it through. The slot's own reference
/// is what keeps the shader alive over the bind: another thread may replace the variant the engine's
/// shader keeps at any moment.
fn hold(shader: ID3D11PixelShader) -> *mut HFragmentProgram_t {
    let index = NEXT_SLOT.replace(NEXT_SLOT.get() ^ 1);
    SLOTS.with(|slots| {
        slots[index].borrow_mut().m_Program = Some(shader);
        slots[index].as_ptr()
    })
}

/// `original`'s stippled variant, built from its kept bytecode on first use. `None` when the shader
/// kept none or the stipple does not apply to it.
fn variant(original: &ID3D11PixelShader) -> Option<ID3D11PixelShader> {
    if read_value::<u32>(original, &BUILT).is_some() {
        return read_interface(original, &VARIANT);
    }
    let code = read_bytes(original, &CODE)?;
    let built = match stipple_near_eye(&code).applicable() {
        Ok(Some(bytes)) => create(original, &bytes),
        Ok(None) => None,
        Err(error) => {
            warn_once(&BUILD_WARNED, &format!("near stipple: {error}"));
            None
        }
    };
    // SAFETY: an interface is stored with its own reference, and the mark is one word, which the
    // runtime copies. The mark goes last, so a reader that finds it finds the variant.
    let stored = unsafe {
        built
            .as_ref()
            .map_or(Ok(()), |variant| {
                original.SetPrivateDataInterface(&VARIANT, variant)
            })
            .and_then(|()| {
                let mark = 1_u32;
                original.SetPrivateData(
                    &BUILT,
                    size_of::<u32>() as u32,
                    Some((&raw const mark).cast()),
                )
            })
    };
    if let Err(error) = stored {
        warn_once(
            &BUILD_WARNED,
            &format!("near stipple: keeping a variant: {error}"),
        );
    }
    built
}

/// The depth-only stipple, built on first use.
fn depth_shader() -> Option<ID3D11PixelShader> {
    let mut depth = DEPTH.lock();
    if let Some(shader) = depth.as_ref() {
        return Some(shader.clone());
    }
    let bytes = stipple_near_eye(DEPTH_PS)
        .inspect_err(|error| {
            warn_once(
                &BUILD_WARNED,
                &format!("near stipple: depth shader: {error}"),
            )
        })
        .ok()?;
    let device = EngineContext::get()?.with_lock(|ctx| {
        // SAFETY: the engine's live immediate context, under its own lock.
        unsafe { ctx.GetDevice() }.ok()
    })?;
    let shader = create_on(&device, &bytes)?;
    *depth = Some(shader.clone());
    Some(shader)
}

/// Create a variant on `original`'s device.
fn create(original: &ID3D11PixelShader, bytes: &[u8]) -> Option<ID3D11PixelShader> {
    // SAFETY: `original` is a live shader; its device outlives it.
    let device = unsafe { original.GetDevice() }.ok()?;
    create_on(&device, bytes)
}

fn create_on(device: &ID3D11Device, bytes: &[u8]) -> Option<ID3D11PixelShader> {
    let mut shader = None;
    // SAFETY: resource creation on the device is free-threaded, and `bytes` is a whole container.
    match unsafe { device.CreatePixelShader(bytes, None, Some(&mut shader)) } {
        Ok(()) => shader,
        Err(error) => {
            warn_once(
                &BUILD_WARNED,
                &format!("near stipple: creating a variant: {error}"),
            );
            None
        }
    }
}

fn read_value<T: Copy + Default>(shader: &ID3D11PixelShader, key: &GUID) -> Option<T> {
    let mut value = T::default();
    let mut size = size_of::<T>() as u32;
    // SAFETY: `value` is `size` writable bytes.
    unsafe { shader.GetPrivateData(key, &mut size, Some((&raw mut value).cast())) }.ok()?;
    (size as usize == size_of::<T>()).then_some(value)
}

fn read_bytes(shader: &ID3D11PixelShader, key: &GUID) -> Option<Vec<u8>> {
    let mut size = 0;
    // SAFETY: a size query writes only `size`.
    unsafe { shader.GetPrivateData(key, &mut size, None) }.ok()?;
    let mut bytes = vec![0u8; size as usize];
    // SAFETY: `bytes` is `size` writable bytes.
    unsafe { shader.GetPrivateData(key, &mut size, Some(bytes.as_mut_ptr().cast())) }.ok()?;
    bytes.truncate(size as usize);
    Some(bytes)
}

fn read_interface(shader: &ID3D11PixelShader, key: &GUID) -> Option<ID3D11PixelShader> {
    let mut value: Option<IUnknown> = None;
    let mut size = size_of::<Option<IUnknown>>() as u32;
    // SAFETY: an interface's private data is read back as one interface pointer with its own
    // reference, which `value` takes.
    unsafe { shader.GetPrivateData(key, &mut size, Some((&raw mut value).cast::<c_void>())) }
        .ok()?;
    value?.cast().ok()
}

fn warn_once(flag: &AtomicBool, message: &str) {
    if !flag.swap(true, Ordering::Relaxed) {
        tracing::warn!(target: "render", "{message}");
    }
}

/// The depth-only stipple's source shader, which writes nothing.
const DEPTH_PS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/shaders/near_stipple_depth_ps.dxbc"
));

/// The private-data keys the stipple keeps on an engine shader: its bytecode, its variant, and the
/// mark that the build has run, which stands alone for a shader the stipple does not apply to.
const CODE: GUID = GUID::from_u128(0x5b1e_6c2a_93d4_4f0e_8a71_2c9e_04d5_b301);
const VARIANT: GUID = GUID::from_u128(0x5b1e_6c2a_93d4_4f0e_8a71_2c9e_04d5_b302);
const BUILT: GUID = GUID::from_u128(0x5b1e_6c2a_93d4_4f0e_8a71_2c9e_04d5_b303);

/// The depth-only stipple.
static DEPTH: Mutex<Option<ID3D11PixelShader>> = Mutex::new(None);

/// Whether keeping a shader's bytecode, and building or keeping a variant, have failed and been
/// reported.
static REMEMBER_WARNED: AtomicBool = AtomicBool::new(false);
static BUILD_WARNED: AtomicBool = AtomicBool::new(false);
