//! Detours on the post-effects chain.
//!
//! Two concerns share this file. First, the motion blur and the depth of field smear the view with
//! the camera's motion and focus, which in the headset are the player's own head and eyes, so
//! neither runs while a VR session runs ([`vr_forces_blurs_off`]): the motion blur's `Apply` is
//! skipped (it returns its source slot index, so returning `input` is a clean pass-through), and the
//! depth of field's own passes are dropped by answering `IsBokehActive` with false, which leaves the
//! chain on the plain blur and the composite without depth of field -- except while a world-locked
//! menu is up, where the engine's own answer is let through so the game's menu blur runs (see
//! `is_bokeh_active`). The composite itself is the HDR-to-LDR tonemap, so
//! `DepthOfFieldEffect::Apply` always runs in VR. Outside VR the `post_fx.skip_*` switches skip the
//! passes as bisection aids. Second, the manager-level filter enqueues (`ApplyWorldFilters` /
//! `ApplyGlobalFilters`) step dt-driven accumulators that must only advance once per real frame, so
//! their `dt` is zeroed on later scene dispatches.

use std::{
    cell::Cell,
    ffi::c_void,
    sync::atomic::{AtomicBool, AtomicU8, Ordering},
};

use detours_macro::detour;
use jc3gi::{
    graphics_engine::{
        graphics_engine::{HContext_t, HTexture_t, RenderContextFlags},
        post_effects::{
            AAMode, AntiAliasingEffect, GlareEffect, PlayerDamageEffect, PostEffectContext,
            PostEffectsManager, SunHaloEffect,
        },
        texture::Texture,
    },
    types::math::Vector4,
    ui::ui_manager::GetIUIManager,
};
use jc3vr_view::{
    fsr::{AntiAliasing, FSR_CONFIG},
    hooks::{
        camera::world_ticks,
        graphics_engine::capture::{
            POST_STAGE_DOF, POST_STAGE_MB, capture_post_stage, previews_visible,
        },
    },
    stereo,
    stereo::{config::SinglePassSwitch, draw_index, later_scene},
};
use parking_lot::Mutex;
use re_utilities::hook_library::HookLibrary;
use windows::{
    Win32::Graphics::{
        Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Texture2D},
        Dxgi::Common::{
            DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_FORMAT_B8G8R8A8_UNORM_SRGB, DXGI_FORMAT_R8G8B8A8_TYPELESS,
            DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R8G8B8A8_UNORM_SRGB,
        },
    },
    core::Interface,
};

use crate::{
    debug::trace::{TraceEvent, TraceState},
    hooks::graphics_engine::config::POST_FX_CONFIG,
    probes,
    probes::{BlockScope, PipelinePoint, PostEffect, scoped},
    tuning::RENDER,
    views,
};

/// Whether the motion blur and the depth of field are forced off: while a VR session runs, whatever
/// the `post_fx` switches say. The eye images then go to the headset, where both effects would blur
/// the view with the player's own head motion and gaze. The depth of field is let through behind a
/// world-locked menu by `is_bokeh_active`.
pub fn vr_forces_blurs_off() -> bool {
    jc3vr_view::vr::is_running_published()
}

pub(super) fn hook_library() -> HookLibrary {
    HookLibrary::new()
        .with_static_binder(&RENDER_BLOCK_POST_EFFECTS_DRAW_BINDER)
        .with_static_binder(&APPLY_WORLD_FILTERS_BINDER)
        .with_static_binder(&APPLY_GLOBAL_FILTERS_BINDER)
        .with_static_binder(&MOTION_BLUR_APPLY_BINDER)
        .with_static_binder(&DOF_APPLY_BINDER)
        .with_static_binder(&IS_BOKEH_ACTIVE_BINDER)
        .with_static_binder(&GET_FOCAL_PARAMS_BINDER)
        .with_static_binder(&FADE_APPLY_BINDER)
        .with_static_binder(&GLARE_APPLY_BINDER)
        .with_static_binder(&PLAYER_DAMAGE_APPLY_BINDER)
        .with_static_binder(&SUN_HALO_PRE_APPLY_BINDER)
        .with_static_binder(&SUN_HALO_APPLY_BINDER)
        .with_static_binder(&ANTI_ALIASING_APPLY_BINDER)
}

/// The mod's temporal resolve chosen for this frame, with its settings.
#[derive(Clone, Copy)]
enum TemporalResolve {
    /// FSR, with its optional RCAS strength.
    Fsr(Option<f32>),
    /// The mod's own resolve.
    Taa,
}

impl TemporalResolve {
    const fn code(self) -> u8 {
        match self {
            Self::Fsr(_) => 1,
            Self::Taa => 2,
        }
    }
}

/// The code of the resolve chosen in the last AA stage, or [`NO_RESOLVE`] when the engine's own AA
/// was.
static LAST_RESOLVE: AtomicU8 = AtomicU8::new(NO_RESOLVE);
const NO_RESOLVE: u8 = 0;

/// Restart a temporal resolve's history when it is chosen after a frame that chose another AA: its
/// history then predates the frames in between, and reprojecting it would smear the old view over
/// the new one.
fn note_resolve_choice(resolve: Option<TemporalResolve>) {
    let code = resolve.map_or(NO_RESOLVE, TemporalResolve::code);
    let previous = LAST_RESOLVE.swap(code, Ordering::Relaxed);
    if code != NO_RESOLVE && previous != code {
        crate::fsr::request_history_reset();
    }
}

/// What a temporal resolve left behind.
#[derive(Clone, Copy)]
struct Resolved {
    /// The texture that holds the resolved image.
    result: *mut Texture,
    /// Whether that texture is the chain's target, which leaves the engine's anti-aliasing nothing
    /// to draw.
    in_target: bool,
}

/// The texture the chain's final copy draws into, when a resolve's result can be copied straight
/// into it: the target has one colour texture, of the slot's size and of a format a copy from the
/// slot's may land in, and is not multisampled. The engine's passthrough reads the slot and writes
/// the target through views of one encoding, so the copy lands the same bytes.
///
/// # Safety
/// `mgr` must be the live post-effects manager and `slot_color` one of its slot textures.
unsafe fn copyable_chain_target(mgr: *mut c_void, slot_color: &Texture) -> Option<*mut Texture> {
    // SAFETY: the caller's contract; the setup and its textures are live while the chain runs.
    unsafe {
        let setup = mgr
            .cast::<PostEffectsManager>()
            .as_ref()?
            .m_TargetRenderSetup
            .as_ref()?;
        if setup.m_ColorTextureCount != 1 {
            return None;
        }
        let target = setup.m_ColorTextures[0];
        let slot_desc = texture_desc(slot_color)?;
        let target_desc = texture_desc(target.as_ref()?)?;
        (target_desc.Width == slot_desc.Width
            && target_desc.Height == slot_desc.Height
            && copy_family(target_desc.Format) == copy_family(slot_desc.Format)
            && target_desc.SampleDesc.Count == 1
            && slot_desc.SampleDesc.Count == 1)
            .then_some(target)
    }
}

/// The typeless format whose members Direct3D copies between, for the two four-channel byte
/// layouts the post chain's textures use; any other format stands for itself.
fn copy_family(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_R8G8B8A8_TYPELESS
        | DXGI_FORMAT_R8G8B8A8_UNORM
        | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => DXGI_FORMAT_R8G8B8A8_TYPELESS,
        DXGI_FORMAT_B8G8R8A8_TYPELESS
        | DXGI_FORMAT_B8G8R8A8_UNORM
        | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => DXGI_FORMAT_B8G8R8A8_TYPELESS,
        other => other,
    }
}

/// The description of the Direct3D texture behind an engine texture, or `None` when the resource
/// is not a two-dimensional texture.
fn texture_desc(texture: &Texture) -> Option<D3D11_TEXTURE2D_DESC> {
    let texture: ID3D11Texture2D = texture.m_Texture.cast().ok()?;
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: `texture` is a live texture and `desc` receives its description.
    unsafe { texture.GetDesc(&mut desc) };
    Some(desc)
}

/// Dispatch the chosen temporal resolve for the current eye, reading the chain's current slot color
/// (`mgr[slot + PostEffectsManager::RESULT_TEXTURE_SLOT_BASE]`) as
/// input and writing the anti-aliased result into the chain's target, or back into the slot when
/// the target cannot take a copy. Returns where the result is when the resolve ran (in which case
/// the engine AA should be neutralized to a passthrough). Mirrors `capture_post_result`'s slot
/// access.
fn temporal_dispatch(mgr: *mut c_void, slot: u32, resolve: TemporalResolve) -> Option<Resolved> {
    if mgr.is_null() {
        return None;
    }
    // SAFETY: at the AA stage
    // `mgr[slot + PostEffectsManager::RESULT_TEXTURE_SLOT_BASE]` is the chain's current result
    // texture (the LDR, post-tonemap color), and the engine buffers are live on the render thread.
    let resolved = unsafe {
        let slot_color = (mgr as *const *mut Texture)
            .add(slot as usize + PostEffectsManager::RESULT_TEXTURE_SLOT_BASE as usize)
            .read();
        let ge = jc3gi::graphics_engine::graphics_engine::GraphicsEngine::get()?;
        let (Some(device), Some(color), Some(depth), Some(velocity)) = (
            ge.m_Device.as_ref(),
            slot_color.as_ref(),
            ge.m_MainDepthTexture.as_ref(),
            ge.m_VelocityBufferTexture.as_ref(),
        ) else {
            return None;
        };
        let layout = if jc3vr_view::stereo::layout::double_wide_active()
            && crate::stereo::single_pass::config_flags().has(SinglePassSwitch::FsrPerEye)
        {
            crate::fsr::EyeLayout::SideBySide
        } else {
            crate::fsr::EyeLayout::Single(draw_index())
        };
        let target = copyable_chain_target(mgr, color);
        let result = target.unwrap_or(slot_color);
        let textures = crate::fsr::ChainTextures {
            slot_color: color,
            result: &*result,
            depth,
            velocity,
        };
        #[cfg(feature = "profiler")]
        let _gpu = crate::profiler::gpu::nested_seam(crate::profiler::gpu::GpuSeam::Fsr);
        let ran = match resolve {
            TemporalResolve::Fsr(sharpness) => crate::fsr::dispatch(
                &mut crate::fsr::FSR_STATE.lock(),
                device,
                &textures,
                layout,
                sharpness,
            ),
            TemporalResolve::Taa => crate::fsr::taa::dispatch(
                &mut crate::fsr::taa::TAA_STATE.lock(),
                device,
                &textures,
                layout,
            ),
        };
        ran.then_some(Resolved {
            result,
            in_target: target.is_some(),
        })
    };
    TraceState::record_eye(TraceEvent::FsrDispatch {
        input: slot,
        ran: resolved.is_some(),
    });
    resolved
}

thread_local! {
    /// Whether the engine's next non-indexed draw on this thread is the anti-aliasing passthrough
    /// of a resolve that already wrote the chain's target.
    static PASSTHROUGH_DRAW_IS_REDUNDANT: Cell<bool> = const { Cell::new(false) };
}

/// Whether the engine draw being issued on this thread is the anti-aliasing passthrough of a resolve
/// whose result is already in the chain's target, so the draw would copy the stale slot over it.
/// Consumes the mark: the passthrough is one draw.
pub(crate) fn take_redundant_passthrough_draw() -> bool {
    PASSTHROUGH_DRAW_IS_REDUNDANT.replace(false)
}

/// Whether the world post-effects block has already drawn during the current dispatch. Reset by the
/// Draw driver at each dispatch begin ([`reset_post_block_gate`]).
static WORLD_POST_BLOCK_RAN: AtomicBool = AtomicBool::new(false);

/// Re-arm the once-per-dispatch world post-effects block gate. Called by the Draw driver (the
/// payload's `hooks::game`) at the start of every dispatch.
pub fn reset_post_block_gate() {
    WORLD_POST_BLOCK_RAN.store(false, Ordering::Relaxed);
}

// RenderBlockPostEffects::Draw -- the world post-effect chain (histogram, blur, glare, DoF, motion
// blur, tonemap, AA/FSR, sun halo, fade). `ApplyWorldFilters` enqueues the block into pass
// RP_POSTEFFECTS's *draw* list at draw time, and the between-eye list-parity restore only zeroes the
// *add* lists -- so eye 0's entry survives into eye 1's list and eye 1 draws the block twice
// (confirmed by the render trace: three chains per real frame). The second run double-steps every
// temporal consumer in the chain -- most visibly FSR, whose eye-1 history then oscillates (the
// residual per-eye flicker of issue #10) -- and advances the post slot ring an extra step. Gate the
// block to once per dispatch: the duplicate entries reference the same stateless block object, and
// the chain's per-eye behaviour (histogram gates, FSR eye index) is decided live at run time, so
// running the first entry and skipping the repeat is exact.
#[detour(
    address = jc3gi::graphics_engine::post_effects::RenderBlockPostEffects::Draw_ADDRESS
)]
fn render_block_post_effects_draw(this: *mut c_void, ctx: *mut c_void, info: *mut c_void) -> u64 {
    let repeat = WORLD_POST_BLOCK_RAN.swap(true, Ordering::Relaxed);
    TraceState::record_eye(TraceEvent::PostEffectsBlockDraw {
        repeat,
        skip: repeat,
    });
    if repeat {
        return 0;
    }
    probes::point(PipelinePoint::MainColor);
    #[cfg(feature = "profiler")]
    let _gpu = crate::profiler::gpu::detail_interval("post: world block");
    RENDER_BLOCK_POST_EFFECTS_DRAW
        .get()
        .unwrap()
        .call(this, ctx, info)
}

// PostEffectsManager::ApplyWorldFilters -- enqueues the world post block and steps the world-fade
// accumulator (ApplyWorldFadeFilter) by `dt`. Zero `dt` on later scene dispatches so
// the fade advances once per real frame.
#[detour(address = jc3gi::graphics_engine::post_effects::PostEffectsManager::ApplyWorldFilters_ADDRESS)]
#[allow(clippy::too_many_arguments)]
fn apply_world_filters(
    this: *mut c_void,
    dt: f32,
    setup: *mut c_void,
    a4: *mut c_void,
    a5: *mut c_void,
    a6: *mut c_void,
    a7: *mut c_void,
    a8: *mut c_void,
) {
    let gated = later_scene();
    TraceState::record_eye(TraceEvent::ApplyWorldFilters { gated });
    let dt = if gated { 0.0 } else { dt };
    APPLY_WORLD_FILTERS
        .get()
        .unwrap()
        .call(this, dt, setup, a4, a5, a6, a7, a8);
}

// PostEffectsManager::ApplyGlobalFilters -- enqueues the global post block and steps its dt-driven
// accumulators (screen-fade alpha, sun-direction / heat-haze). Zero `dt` on later scene
// dispatches for the same once-per-real-frame reason.
#[detour(address = jc3gi::graphics_engine::post_effects::PostEffectsManager::ApplyGlobalFilters_ADDRESS)]
fn apply_global_filters(this: *mut c_void, dt: f32, ctx: *mut c_void) {
    let gated = later_scene();
    TraceState::record_eye(TraceEvent::ApplyGlobalFilters { gated });
    let dt = if gated { 0.0 } else { dt };
    APPLY_GLOBAL_FILTERS.get().unwrap().call(this, dt, ctx);
}

// AntiAliasingEffect::Apply -- the AA stage of the post chain. Three roles:
//   * FSR or the mod's TAA chosen: resolve the slot color ourselves (post-tonemap) via
//     temporal_dispatch, then neutralize the engine AA to AA_NONE, whose passthrough binds the
//     chain's target for the effects after it; its blit is dropped when the resolve already wrote
//     the target (docs/mod/rendering/fsr.md, docs/mod/rendering/taa.md).
//   * else, in stereo, drop T2X to SMAA 1x -- T2X's temporal resolve blends a single history shared
//     across the two eye dispatches, so each eye ghosts the other.
//   * no anti-aliasing chosen: drop the engine AA to AA_NONE with nothing resolving in its place.
// Either way, restore the real mode afterwards so the engine's own state stays intact.
#[detour(address = jc3gi::graphics_engine::post_effects::AntiAliasingEffect::Apply_ADDRESS)]
fn anti_aliasing_apply(
    this: *mut AntiAliasingEffect,
    ctx: *mut c_void,
    pec: *mut c_void,
    mgr: *mut c_void,
    slot: *mut u32,
) -> u64 {
    if let Some(probes) = probes::armed() {
        // SAFETY: the AA hook receives the current chain slot as a live in/out parameter.
        let slot = unsafe { *slot };
        probes.point(PipelinePoint::BeforeAntiAliasing { mgr, slot });
    }
    let force_smaa_1x = stereo::active();
    let (fsr, skip_aa) = FSR_CONFIG.query(|fsr| match fsr.antialiasing {
        AntiAliasing::Fsr => (
            Some(TemporalResolve::Fsr(fsr.sharpen.then_some(fsr.sharpness))),
            false,
        ),
        AntiAliasing::Taa => (Some(TemporalResolve::Taa), false),
        AntiAliasing::Engine => (None, false),
        AntiAliasing::None => (None, true),
    });

    // When FSR or the mod's TAA is chosen, resolve the current slot ourselves, then let the engine
    // AA run as a passthrough (AA_NONE blits the slot onward without filtering). The mod's resolve
    // replaces SMAA, so its 1x-forcing is moot here.
    let saved_mode = unsafe { (*this).m_Mode };
    let mut restore = false;
    note_resolve_choice(fsr);
    let resolved = fsr.and_then(|resolve| {
        // SAFETY: `slot` is a valid out-param holding the current chain slot index.
        let slot_index = unsafe { *slot };
        temporal_dispatch(mgr, slot_index, resolve)
    });
    if resolved.is_some() || skip_aa {
        unsafe { (*this).m_Mode = AAMode::AA_NONE };
        restore = true;
    } else if fsr.is_none() && force_smaa_1x && saved_mode == AAMode::AA_SMAA_T2X {
        // T2X's temporal resolve blends a single shared history across the two eye dispatches, so each
        // eye ghosts the other; 1x carries no history.
        unsafe { (*this).m_Mode = AAMode::AA_SMAA };
        restore = true;
    }

    let r = scoped(
        probes::armed(),
        // SAFETY: `this` is the live effect, and the scope carries no pointer.
        |probes, body| unsafe {
            probes.block_scope(BlockScope::AntiAliasing((*this).m_Mode), body)
        },
        || {
            #[cfg(feature = "profiler")]
            let gpu = crate::profiler::gpu::detail_interval("post: engine anti-aliasing");
            // With the result already in the target, the passthrough still binds the target and
            // the state the sun halo and the fade draw with, but its one draw is dropped.
            let in_target = resolved.is_some_and(|resolved| resolved.in_target);
            PASSTHROUGH_DRAW_IS_REDUNDANT.set(in_target);
            let r = ANTI_ALIASING_APPLY
                .get()
                .unwrap()
                .call(this, ctx, pec, mgr, slot);
            PASSTHROUGH_DRAW_IS_REDUNDANT.set(false);
            #[cfg(feature = "profiler")]
            drop(gpu);
            if let Some(probes) = probes::armed() {
                let result = match resolved {
                    Some(resolved) => resolved.result,
                    // SAFETY: the engine's AA leaves its result in the slot it returns through the
                    // live slot parameter.
                    None => unsafe {
                        (mgr as *const *mut Texture)
                            .add(
                                *slot as usize
                                    + PostEffectsManager::RESULT_TEXTURE_SLOT_BASE as usize,
                            )
                            .read()
                    },
                };
                probes.point(PipelinePoint::AfterAntiAliasing { result });
            }
            r
        },
    );
    if restore {
        unsafe { (*this).m_Mode = saved_mode };
    }
    r
}

/// Read a stage's slot result texture
/// (`CTX[slot + PostEffectsManager::RESULT_TEXTURE_SLOT_BASE]`, where `CTX` is the manager arg) and capture
/// it for the current eye into the debug overlay's per-stage preview. Debug-only: gated on the
/// Previews tab actually being open, so the CopyResource isn't paid for every dispatch by everyone.
fn capture_post_result(stage: usize, mgr: *mut c_void, slot: u32) {
    if mgr.is_null() || !previews_visible() {
        return;
    }
    let eye = draw_index();
    unsafe {
        let result = (mgr as *const *mut Texture)
            .add(slot as usize + PostEffectsManager::RESULT_TEXTURE_SLOT_BASE as usize)
            .read();
        capture_post_stage(stage, eye, result);
    }
}

#[detour(address = jc3gi::graphics_engine::post_effects::MotionBlurEffect::Apply_ADDRESS)]
#[allow(clippy::too_many_arguments)]
fn motion_blur_apply(
    this: *mut c_void,
    ctx: *mut c_void,
    pec: *mut c_void,
    mgr: *mut c_void,
    input: u32,
    blur: f32,
    flag0: bool,
    flag1: bool,
) -> u32 {
    let (skip_motion_blur, skip_recon) =
        POST_FX_CONFIG.query(|c| (c.skip_motion_blur, c.skip_motion_blur_recon));
    let skip_motion_blur = skip_motion_blur || vr_forces_blurs_off();
    TraceState::record_eye(TraceEvent::MotionBlurApply {
        input,
        skip: skip_motion_blur,
    });
    let slot = if skip_motion_blur {
        input
    } else {
        // `flag0` (a7) gates the reconstruction-filter motion blur (`if g_EnableMotionBlur && !a7`).
        // Forcing it true skips that reprojection blur -- the flicker -- but keeps the composite draw.
        let flag0 = flag0 || skip_recon;
        #[cfg(feature = "profiler")]
        let _gpu = crate::profiler::gpu::detail_interval("post: motion blur");
        MOTION_BLUR_APPLY
            .get()
            .unwrap()
            .call(this, ctx, pec, mgr, input, blur, flag0, flag1)
    };
    capture_post_result(POST_STAGE_MB, mgr, slot);
    slot
}

#[detour(address = jc3gi::graphics_engine::post_effects::DepthOfFieldEffect::Apply_ADDRESS)]
fn dof_apply(
    this: *mut c_void,
    ctx: *mut c_void,
    pec: *mut PostEffectContext,
    mgr: *mut c_void,
    input: u32,
) -> u32 {
    let (skip_dof, dof_no_reproject) = POST_FX_CONFIG.query(|c| (c.skip_dof, c.dof_no_reproject));
    // The composite is also the tonemap, so skipping it in VR would hand the headset the HDR scene
    // unmapped; the depth of field is dropped in VR by `is_bokeh_active` instead.
    let skip_dof = skip_dof && !vr_forces_blurs_off();
    TraceState::record_eye(TraceEvent::DofApply {
        input,
        skip: skip_dof,
    });
    if skip_dof {
        return input;
    }
    let mut apply = || {
        #[cfg(feature = "profiler")]
        let gpu = crate::profiler::gpu::detail_interval("post: blur and composite");
        let slot = if dof_no_reproject {
            // The render context's `m_CameraUnderwater` flag selects the DoF composite's underwater
            // shader family -- the variant that carries the reprojection-style distortion this toggle
            // suppresses. Clear just that flag for the call so DoF composites through the plain
            // family, then restore.
            let rc = unsafe { pec.as_mut().and_then(|p| p.m_RenderContext.as_mut()) };
            if let Some(rc) = rc {
                let saved = rc.m_Flags;
                rc.m_Flags.remove(RenderContextFlags::m_CameraUnderwater);
                let result = DOF_APPLY.get().unwrap().call(this, ctx, pec, mgr, input);
                rc.m_Flags = saved;
                result
            } else {
                DOF_APPLY.get().unwrap().call(this, ctx, pec, mgr, input)
            }
        } else {
            DOF_APPLY.get().unwrap().call(this, ctx, pec, mgr, input)
        };
        #[cfg(feature = "profiler")]
        drop(gpu);
        slot
    };
    let slot = match probes::armed() {
        Some(probes) => probes.post_effect_scope(
            PostEffect::DepthOfField {
                pec: pec.cast_const(),
                input,
                mgr,
            },
            &mut apply,
        ),
        None => apply(),
    };
    // SAFETY: the engine's live arguments, right after its composite drew.
    unsafe { views::capture_composite(ctx.cast(), pec) };
    capture_post_result(POST_STAGE_DOF, mgr, slot);
    slot
}

// PostEffectsManager::IsBokehActive -- the post block's choice between the depth of field's own
// passes (the downscale-and-focus prepass, the bokeh blur, and the depth-of-field composite) and the
// plain blur with the plain composite. Answering false in VR drops the depth of field and keeps the
// blur the glare reads and the tonemap, except while a world-locked menu is up: the engine's own
// menu blur drives this gate from `CUIManager::UpdatePostEffects`, and the frozen world behind the
// menu can take the blur without smearing the player's own head motion. Every change in the
// engine's answer or the override is logged so a take shows the game asking for a blur that VR
// refused.
#[detour(address = jc3gi::graphics_engine::post_effects::PostEffectsManager::IsBokehActive_ADDRESS)]
fn is_bokeh_active(this: *const PostEffectsManager) -> bool {
    let engine = IS_BOKEH_ACTIVE.get().unwrap().call(this);
    if !vr_forces_blurs_off() {
        LAST_BOKEH_DECISION.store(NO_BOKEH_DECISION, Ordering::Relaxed);
        return engine;
    }
    let menu_up = menu_world_lock();
    let answer = bokeh_answer(engine, true, menu_up);
    let state = ((menu_up as u8) << 2) | ((engine as u8) << 1) | answer as u8;
    if LAST_BOKEH_DECISION.swap(state, Ordering::Relaxed) != state {
        // SAFETY: `this` is the live manager the engine asked about.
        let (near_focus_m, far_focus_m) = unsafe { this.as_ref() }
            .map_or((f32::NAN, f32::NAN), |m| {
                (m.m_NearFocusDistance, m.m_FarFocusDistance)
            });
        tracing::info!(
            engine,
            menu = menu_up,
            answer,
            near_focus_m,
            far_focus_m,
            "post: IsBokehActive (VR override)"
        );
    }
    answer
}

// DOFUtil::GetFocalParams -- the bokeh's four focal coefficients, built from the manager's smoothed
// focus distances for the downscale prepass. Behind a world-locked menu in VR the engine's own menu
// blur runs (`is_bokeh_active`), and the pause menu's far focus leaves the ground at the player's
// feet sharp: on a flat screen that is the ground around the third-person character the menu frames,
// but in the headset it is the near world, which reads as unblurred against the blurred distance. The
// far focus is held to at most the render tuning's `menu_blur.far_focus_m` by rescaling the far pair
// the engine built, so nothing is written to the manager.
#[detour(address = jc3gi::graphics_engine::post_effects::GetFocalParams_ADDRESS)]
fn get_focal_params(out: *mut Vector4, manager: *mut PostEffectsManager) -> *mut Vector4 {
    let result = GET_FOCAL_PARAMS.get().unwrap().call(out, manager);
    if !vr_forces_blurs_off() || !menu_world_lock() {
        MENU_FOCUS_HELD.store(false, Ordering::Relaxed);
        return result;
    }
    // SAFETY: the engine passes its own output vector and returns it, live for the caller's frame.
    let Some(coefficients) = (unsafe { result.as_mut() }) else {
        return result;
    };
    let cap = RENDER.get().menu_blur.far_focus_m;
    let engine = coefficients.data;
    if let Some(held) = hold_far_focus(engine, cap) {
        coefficients.data = held;
        if !MENU_FOCUS_HELD.swap(true, Ordering::Relaxed) {
            tracing::info!(
                engine_far_focus_m = far_focus_m(engine),
                held_far_focus_m = far_focus_m(held),
                "post: the menu blur's far focus is held nearer, so the near world blurs too"
            );
        }
    }
    result
}

/// Whether [`get_focal_params`] is holding the menu blur's far focus, so the hold logs once per menu.
static MENU_FOCUS_HELD: AtomicBool = AtomicBool::new(false);

/// The focal coefficients with the far focus held to at most `cap_m`, or `None` when the far range
/// is off or already no farther. The engine builds the far pair as `w = 1 / far_differential` and
/// `z = -w / far_focus` (both zero when the far range is off), so the far focus is `-w / z`, and
/// rewriting `z` alone moves it and keeps the differential.
fn hold_far_focus(coefficients: [f32; 4], cap_m: f32) -> Option<[f32; 4]> {
    let far_focus = far_focus_m(coefficients)?;
    if cap_m.is_nan() || cap_m <= 0.0 || far_focus <= cap_m {
        return None;
    }
    let [x, y, _, w] = coefficients;
    Some([x, y, -w / cap_m, w])
}

/// The far focus distance the far pair of `coefficients` encodes, or `None` when the far range is
/// off.
fn far_focus_m([_, _, z, w]: [f32; 4]) -> Option<f32> {
    (w > 0.0 && z < 0.0 && w.is_finite() && z.is_finite()).then(|| -w / z)
}

/// The last `(menu, engine, answer)` state [`is_bokeh_active`] logged, or [`NO_BOKEH_DECISION`]
/// before the first VR call.
static LAST_BOKEH_DECISION: AtomicU8 = AtomicU8::new(NO_BOKEH_DECISION);
const NO_BOKEH_DECISION: u8 = 0xFF;

/// Whether the engine's bokeh answer passes through: always outside VR, and in VR only behind a
/// world-locked menu.
fn bokeh_answer(engine: bool, vr: bool, menu_up: bool) -> bool {
    engine && (!vr || menu_up)
}

/// Whether a menu with a live world behind it is up: an in-game static-background menu (pause,
/// map, mission) while the game runs, or the frontend's main menu over the loaded world. Mirrors
/// the HUD's `menu_world_lock` condition; the world is frozen or held in place then.
fn menu_world_lock() -> bool {
    let gameplay = jc3vr_core::hooks::in_gameplay();
    // SAFETY: `GetIUIManager` returns the live UI singleton or null; `IsUsingStaticBackGround` is a
    // const getter.
    let static_background = gameplay
        && unsafe {
            GetIUIManager()
                .as_ref()
                .is_some_and(|ui| ui.IsUsingStaticBackGround())
        };
    menu_condition(gameplay, static_background, world_ticks())
}

/// [`menu_world_lock`]'s condition over its two queries, split out to test.
fn menu_condition(gameplay: bool, static_background: bool, world_ticks: bool) -> bool {
    (gameplay && static_background) || (!gameplay && world_ticks)
}

// FadeEffect::Apply -- alpha-blended fade quad. Skip = no-op (the u64 return is discarded).
#[detour(address = jc3gi::graphics_engine::post_effects::FadeEffect::Apply_ADDRESS)]
fn fade_apply(this: *mut c_void, a2: *mut c_void, a3: *mut c_void) -> u64 {
    let skip = POST_FX_CONFIG.lock().skip_fade;
    TraceState::record_eye(TraceEvent::FadeApply { skip });
    if skip {
        return 0;
    }
    #[cfg(feature = "profiler")]
    let _gpu = crate::profiler::gpu::detail_interval("post: fade");
    FADE_APPLY.get().unwrap().call(this, a2, a3)
}

// GlareEffect::Apply -- bloom/glare generator. Skip = no bloom. Otherwise, under the collapse, its
// filters read only their own eye's half of each source for the length of the call
// (`stereo::single_pass::post_filters`).
#[detour(address = jc3gi::graphics_engine::post_effects::GlareEffect::Apply_ADDRESS)]
fn glare_apply(
    this: *mut GlareEffect,
    ctx: *mut HContext_t,
    pec: *mut PostEffectContext,
    mgr: *mut PostEffectsManager,
    source: *mut HTexture_t,
) -> u64 {
    let skip = POST_FX_CONFIG.lock().skip_glare;
    TraceState::record_eye(TraceEvent::GlareApply { skip });
    if skip {
        views::skip_glare();
        return 0;
    }
    // SAFETY: the engine's live arguments.
    unsafe { views::capture_glare(this, pec, mgr) };
    let _eye_half = crate::stereo::single_pass::post_filters::Scope::enter();
    #[cfg(feature = "profiler")]
    let _gpu = crate::profiler::gpu::detail_interval("post: glare");
    GLARE_APPLY.get().unwrap().call(this, ctx, pec, mgr, source)
}

// PlayerDamageEffect::Apply -- red damage vignette. Slot-passthrough; skip = return input slot.
// A change-only log records the running effect and its parameters (strength, contrast switch, and
// contrast scale) against the take timeline without writing a line per dispatch.

/// The engine's unit-range clamp of [`PostEffectContext::m_DamageAmount`], computed here so the
/// logged strength matches the constant `Apply` uploads.
fn clamped_damage_strength(amount: f32) -> f32 {
    if amount.is_nan() || amount < 0.0 {
        0.0
    } else if amount > 1.0 {
        1.0
    } else {
        amount
    }
}

type PlayerDamageLogKey = (i32, bool, i32, bool);

/// Quantize the damage effect's parameters so a change-only log fires on a real change, not on
/// sub-display noise in the strength or the contrast scale.
fn player_damage_log_key(
    strength: f32,
    contrast: bool,
    contrast_scale: f32,
    skip: bool,
) -> PlayerDamageLogKey {
    (
        (strength * 64.0).round() as i32,
        contrast,
        (contrast_scale * 1000.0).round() as i32,
        skip,
    )
}

#[detour(address = jc3gi::graphics_engine::post_effects::PlayerDamageEffect::Apply_ADDRESS)]
fn player_damage_apply(
    this: *mut c_void,
    a2: *mut c_void,
    a3: *mut c_void,
    a4: *mut c_void,
    input: u32,
) -> u32 {
    let skip = POST_FX_CONFIG.lock().skip_player_damage;
    let effect = this.cast::<PlayerDamageEffect>();
    let context = a3.cast::<PostEffectContext>();
    // SAFETY: `this` and `pecc` are the live effect and post-effect context the engine passed to
    // `Apply`, on this thread.
    let (strength, contrast, contrast_scale) = unsafe {
        let amount = context.as_ref().map_or(0.0, |p| p.m_DamageAmount);
        let strength = clamped_damage_strength(amount);
        let contrast = context.as_ref().is_some_and(|p| p.m_DamageContrast);
        let contrast_scale = effect.as_ref().map_or(0.0, |e| e.m_Contrast);
        (strength, contrast, contrast_scale)
    };
    let key = player_damage_log_key(strength, contrast, contrast_scale, skip);
    if LAST_PLAYER_DAMAGE
        .lock()
        .replace(key)
        .is_none_or(|last| last != key)
    {
        tracing::info!(
            strength,
            contrast,
            contrast_scale,
            skip,
            active = strength > 0.0 && !skip,
            "post: player damage effect"
        );
    }
    TraceState::record_eye(TraceEvent::PlayerDamageApply {
        input,
        skip,
        strength,
        contrast,
        contrast_scale,
    });
    if skip {
        return input;
    }
    #[cfg(feature = "profiler")]
    let _gpu = crate::profiler::gpu::detail_interval("post: player damage");
    PLAYER_DAMAGE_APPLY
        .get()
        .unwrap()
        .call(this, a2, a3, a4, input)
}

/// The last logged `(quantized strength, contrast switch, quantized contrast scale, skip)` of the
/// player damage effect, so the session log notes it only when it starts, stops, or changes.
static LAST_PLAYER_DAMAGE: Mutex<Option<(i32, bool, i32, bool)>> = Mutex::new(None);

// SunHaloEffect::PreApply -- prepares the halo. Skip = clear the ready flag so the paired Apply
// early-outs, then no-op.
#[detour(address = jc3gi::graphics_engine::post_effects::SunHaloEffect::PreApply_ADDRESS)]
fn sun_halo_pre_apply(
    this: *mut SunHaloEffect,
    a2: *mut c_void,
    a3: *mut c_void,
    a4: *mut c_void,
) -> u64 {
    let skip = POST_FX_CONFIG.lock().skip_sun_halo;
    TraceState::record_eye(TraceEvent::SunHaloPreApply { skip });
    if skip {
        if let Some(halo) = unsafe { this.as_mut() } {
            halo.m_Ready = false;
        }
        return 0;
    }
    #[cfg(feature = "profiler")]
    let _gpu = crate::profiler::gpu::detail_interval("post: sun halo prepare");
    SUN_HALO_PRE_APPLY.get().unwrap().call(this, a2, a3, a4)
}

// SunHaloEffect::Apply -- composites the halo additively. Skip = no-op.
#[detour(address = jc3gi::graphics_engine::post_effects::SunHaloEffect::Apply_ADDRESS)]
fn sun_halo_apply(this: *mut c_void, a2: *mut c_void) -> u64 {
    let skip = POST_FX_CONFIG.lock().skip_sun_halo;
    TraceState::record_eye(TraceEvent::SunHaloApply { skip });
    if skip {
        return 0;
    }
    #[cfg(feature = "profiler")]
    let _gpu = crate::profiler::gpu::detail_interval("post: sun halo");
    SUN_HALO_APPLY.get().unwrap().call(this, a2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typeless_slot_and_its_typed_target_share_a_copy_family() {
        assert_eq!(
            copy_family(DXGI_FORMAT_R8G8B8A8_TYPELESS),
            copy_family(DXGI_FORMAT_R8G8B8A8_UNORM)
        );
        assert_eq!(
            copy_family(DXGI_FORMAT_B8G8R8A8_UNORM_SRGB),
            copy_family(DXGI_FORMAT_B8G8R8A8_UNORM)
        );
        assert_ne!(
            copy_family(DXGI_FORMAT_R8G8B8A8_UNORM),
            copy_family(DXGI_FORMAT_B8G8R8A8_UNORM)
        );
    }

    /// A far focus farther than the hold moves to it with its differential kept; a nearer one, an
    /// inactive far range, and the near pair are left alone.
    #[test]
    fn the_menu_blur_holds_only_a_farther_far_focus() {
        let (far, differential) = (3.0f32, 0.5f32);
        let engine = [0.4, 0.2, -1.0 / (far * differential), 1.0 / differential];
        assert!((far_focus_m(engine).unwrap() - far).abs() < 1e-5);
        let held = hold_far_focus(engine, 0.5).expect("a farther focus is held");
        assert_eq!([held[0], held[1], held[3]], [0.4, 0.2, engine[3]]);
        assert!((far_focus_m(held).unwrap() - 0.5).abs() < 1e-6);
        let near = [0.0, 0.0, -1.0 / (0.25 * differential), 1.0 / differential];
        assert_eq!(hold_far_focus(near, 0.5), None);
        assert_eq!(hold_far_focus([0.4, 0.2, 0.0, 0.0], 0.5), None);
        assert_eq!(hold_far_focus(engine, 0.0), None);
    }

    #[test]
    fn vr_lets_the_engine_bokeh_through_only_behind_a_menu() {
        for (engine, vr, menu, expected) in [
            (false, false, false, false),
            (false, false, true, false),
            (false, true, false, false),
            (false, true, true, false),
            (true, false, false, true),
            (true, false, true, true),
            (true, true, false, false),
            (true, true, true, true),
        ] {
            assert_eq!(
                bokeh_answer(engine, vr, menu),
                expected,
                "engine={engine} vr={vr} menu={menu}"
            );
        }
    }

    #[test]
    fn the_damage_strength_matches_the_engines_unit_range_clamp() {
        assert_eq!(clamped_damage_strength(-0.5), 0.0);
        assert_eq!(clamped_damage_strength(0.0), 0.0);
        assert_eq!(clamped_damage_strength(0.375), 0.375);
        assert_eq!(clamped_damage_strength(1.0), 1.0);
        assert_eq!(clamped_damage_strength(2.0), 1.0);
        assert_eq!(clamped_damage_strength(f32::INFINITY), 1.0);
        assert_eq!(clamped_damage_strength(f32::NAN), 0.0);
    }

    #[test]
    fn the_damage_log_key_changes_only_on_quantized_parameter_changes() {
        let base = player_damage_log_key(0.5, false, 2.0, false);
        assert_eq!(base, player_damage_log_key(0.5005, false, 2.0001, false));
        assert_ne!(base, player_damage_log_key(0.6, false, 2.0, false));
        assert_ne!(base, player_damage_log_key(0.5, true, 2.0, false));
        assert_ne!(base, player_damage_log_key(0.5, false, 2.5, false));
        assert_ne!(base, player_damage_log_key(0.5, false, 2.0, true));
    }

    #[test]
    fn a_live_world_is_held_only_by_an_in_game_static_background_menu_or_the_main_menu() {
        for (gameplay, static_background, world_ticks, expected) in [
            (false, false, false, false),
            (false, false, true, true),
            (false, true, false, false),
            (false, true, true, true),
            (true, false, false, false),
            (true, false, true, false),
            (true, true, false, true),
            (true, true, true, true),
        ] {
            assert_eq!(
                menu_condition(gameplay, static_background, world_ticks),
                expected,
                "gameplay={gameplay} static_background={static_background} world_ticks={world_ticks}"
            );
        }
    }
}
