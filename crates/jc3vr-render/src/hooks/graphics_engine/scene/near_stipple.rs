//! The near-eye stipple: the player's own geometry fades to a screen door where it comes too close
//! to an eye, the usual signal that an object is too close, instead of filling the view.
//!
//! The engine has no fade it applies to a character by its distance from the camera (its
//! per-instance fade, [`ModelInstance::m_FadeAlpha`], moves the whole model to a forward-lit alpha
//! blend), so the stipple is a pixel-shader prologue ([`dxbc_stereo::stipple_near_eye`]) that drops
//! an ordered share of a draw's pixels by their depth from the eye, baked with the band from
//! [`RENDER`]'s `near_stipple`. It reads only the pixel position, so it is per eye in a two-pass
//! render and under the single-pass collapse alike.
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
//!   ([`player_draw::is_player_draw`]). Shadow, reflection, and mirror passes are left alone, so the
//!   player keeps a whole shadow.
//! - A block binds its pixel shader through [`SetFragmentProgram`], in its setup, usually before
//!   the draw. The scope rebinds the program the context has bound with its variant when it opens,
//!   swaps the variant in for every bind inside it, and binds the engine's program again when it
//!   closes, so the next block, which may skip its own setup, draws with the engine's shader.
//! - A depth-only draw binds no pixel shader. The scope binds a stipple of its own there
//!   (`shaders/near_stipple_depth_ps.hlsl`), so the depth a prepass leaves matches the pixels the
//!   colour pass keeps, and the world behind the dropped pixels is drawn.
//!
//! [`ModelInstance::m_FadeAlpha`]: jc3gi::graphics_engine::model_instance::ModelInstance::m_FadeAlpha
//! [`SetFragmentProgram`]: jc3gi::graphics_engine::draw::SetFragmentProgram

use std::{
    cell::Cell,
    ffi::c_void,
    mem::size_of,
    sync::atomic::{AtomicBool, Ordering},
};

use detours_macro::detour;
use dxbc_stereo::{Applicable, StippleBand, stipple_near_eye};
use jc3gi::graphics_engine::{
    draw::HFragmentProgram_t,
    graphics_engine::{HContext_t, RenderContext},
    render_block::RBIInfo,
    render_pass::RenderStatus,
};
use jc3vr_view::{hooks::graphics_engine::player_draw, stereo::engine_context::EngineContext};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;
use windows::{
    Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11PixelShader},
    core::{GUID, IUnknown, Interface},
};

use crate::{stereo::single_pass::config_flags, tuning::RENDER};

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

/// Release the depth-only stipple, so it does not outlive an eject. The variants go with the
/// engine's shaders they hang off.
pub(crate) fn release() {
    DEPTH.lock().take();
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
    }
}

/// Open the stipple's scope around a render block's draw when it draws the player's geometry
/// (`info` is the player's or a model the player carries) in a colour or depth pass of the eyes'
/// view, with the switch on and a VR session running. `None`, changing nothing, otherwise.
///
/// # Safety
///
/// `rc` and `info` must be the live render context and render info the detoured draw received.
pub(crate) unsafe fn begin(rc: *mut RenderContext, info: *const RBIInfo) -> Option<Scope> {
    if jc3vr_core::is_shutting_down()
        || !config_flags().near_stipple()
        || ACTIVE.get().is_some()
        || !player_draw::is_player_draw(info as usize)
    {
        return None;
    }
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
    // SAFETY: the render context's graphics context is live for its dispatch.
    let program = unsafe { ctx.as_ref() }?.m_FragmentProgram;
    ACTIVE.set(Some(Active { ctx, program }));
    if let Some(substitute) = substitute(program) {
        // The substitute is a stable slot holding a live shader; the call is the engine's own bind.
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
        ACTIVE.set(Some(Active { ctx, program }));
        if let Some(substitute) = substitute(program) {
            return original.call(ctx, substitute);
        }
    }
    original.call(ctx, program)
}

/// The band [`RENDER`] sets.
fn band() -> StippleBand {
    let tuning = &RENDER.get().near_stipple;
    StippleBand {
        opaque_from_m: tuning.opaque_from_m,
        stippled_within_m: tuning.stippled_within_m,
        min_coverage: tuning.min_coverage,
    }
}

/// The scope open on this thread: the context it binds on, and the engine's program it binds again
/// when it closes.
#[derive(Clone, Copy)]
struct Active {
    ctx: *mut HContext_t,
    program: *mut HFragmentProgram_t,
}

thread_local! {
    /// The scope open on this thread, if any. Thread-local because render blocks draw on several
    /// threads at once, each on its own graphics context.
    static ACTIVE: Cell<Option<Active>> = const { Cell::new(None) };

    /// The fragment programs the substitutes are bound through: each holds one shader, laid out as
    /// the engine's program is. Two, used in turn, because the engine skips a bind of the program it
    /// last bound, and a substitute's address is the program it compares.
    static SLOTS: [Cell<usize>; 2] = const { [Cell::new(0), Cell::new(0)] };
    static NEXT_SLOT: Cell<usize> = const { Cell::new(0) };
}

/// The program to bind in place of `program`: its stippled variant, or the depth-only stipple for
/// no program. `None` when there is none to bind, and the engine's program is bound.
fn substitute(program: *mut HFragmentProgram_t) -> Option<*mut HFragmentProgram_t> {
    let band = band();
    let shader = if program.is_null() {
        depth_shader(band)?
    } else {
        // SAFETY: a non-null program is a live engine program.
        let original = unsafe { program.as_ref() }?.m_Program.as_ref()?;
        variant(original, band)?
    };
    // The variant stays alive through the private data or the depth shader's cell, which hold
    // their own references, so the slot holds the bare pointer the engine reads.
    let raw = shader.as_raw() as usize;
    let index = NEXT_SLOT.replace(NEXT_SLOT.get() ^ 1);
    Some(SLOTS.with(|slots| {
        slots[index].set(raw);
        slots[index].as_ptr().cast::<HFragmentProgram_t>()
    }))
}

/// `original`'s stippled variant for `band`, built from its kept bytecode on first use. `None` when
/// the shader kept none or the stipple does not apply to it.
fn variant(original: &ID3D11PixelShader, band: StippleBand) -> Option<ID3D11PixelShader> {
    let key = band_key(band);
    if read_value::<[u32; 3]>(original, &BAND) == Some(key) {
        return read_interface(original, &VARIANT);
    }
    let code = read_bytes(original, &CODE)?;
    let built = match stipple_near_eye(&code, band).applicable() {
        Ok(Some(bytes)) => create(original, &bytes),
        Ok(None) => None,
        Err(error) => {
            warn_once(&BUILD_WARNED, &format!("near stipple: {error}"));
            None
        }
    };
    // SAFETY: an interface is stored with its own reference, and a declined shader's earlier
    // variant is cleared, so the next lookup stops at the band; the key is three words, which the
    // runtime copies.
    let stored = unsafe {
        match built.as_ref() {
            Some(variant) => original.SetPrivateDataInterface(&VARIANT, variant),
            None => original.SetPrivateData(&VARIANT, 0, None),
        }
        .and_then(|()| {
            original.SetPrivateData(
                &BAND,
                size_of::<[u32; 3]>() as u32,
                Some(key.as_ptr().cast()),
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

/// The depth-only stipple for `band`, built on first use and rebuilt when the band changes.
fn depth_shader(band: StippleBand) -> Option<ID3D11PixelShader> {
    let key = band_key(band);
    let mut depth = DEPTH.lock();
    if let Some((built_for, shader)) = depth.as_ref()
        && *built_for == key
    {
        return Some(shader.clone());
    }
    let bytes = stipple_near_eye(DEPTH_PS, band)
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
    *depth = Some((key, shader.clone()));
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

/// The band as the bits it is stored under.
fn band_key(band: StippleBand) -> [u32; 3] {
    [
        band.opaque_from_m.to_bits(),
        band.stippled_within_m.to_bits(),
        band.min_coverage.to_bits(),
    ]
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
/// band the variant was built for.
const CODE: GUID = GUID::from_u128(0x5b1e_6c2a_93d4_4f0e_8a71_2c9e_04d5_b301);
const VARIANT: GUID = GUID::from_u128(0x5b1e_6c2a_93d4_4f0e_8a71_2c9e_04d5_b302);
const BAND: GUID = GUID::from_u128(0x5b1e_6c2a_93d4_4f0e_8a71_2c9e_04d5_b303);

/// The depth-only stipple and the band it was built for.
static DEPTH: Mutex<Option<([u32; 3], ID3D11PixelShader)>> = Mutex::new(None);

/// Whether keeping a shader's bytecode, and building or keeping a variant, have failed and been
/// reported.
static REMEMBER_WARNED: AtomicBool = AtomicBool::new(false);
static BUILD_WARNED: AtomicBool = AtomicBool::new(false);
