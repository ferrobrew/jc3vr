use std::sync::atomic::Ordering;

use jc3vr_view::stereo::{dispatch, dispatch::RenderMode};

use crate::harness::{
    ANY_PHASE, CascadeScale, NO_PENDING, PENDING_STATE, Phase, STATE, SunDepthClip,
    WaterReflection, frame_identity, snapshot,
};

/// Whether a screenshot or a snapshot waits for this frame's eyes.
pub(crate) fn wants_eyes() -> bool {
    screenshot_wants_eyes() || snapshot::wants_eyes()
}

/// Whether a screenshot (not a snapshot) waits for this frame's eyes and stages.
pub(crate) fn screenshot_wants_eyes() -> bool {
    match PENDING_STATE.load(Ordering::Acquire) {
        NO_PENDING => false,
        ANY_PHASE => true,
        phase => crate::testing::visual::capture_phase_due(phase),
    }
}

pub(crate) fn diagnostic_capture_id() -> Option<String> {
    if !screenshot_wants_eyes()
        || !crate::testing::visual::ready()
        || !jc3vr_core::hooks::in_gameplay()
        || !jc3vr_view::vr::is_running_published()
        || !jc3vr_view::stereo::active()
    {
        return None;
    }
    let mut state = STATE.lock();
    let active = state.active.as_mut()?;
    let frame = frame_identity()?;
    if !matches!(active.phase, Phase::Pending) || active.after.is_some_and(|after| frame <= after) {
        return None;
    }
    let chosen = active.diagnostic_frame.get_or_insert(frame);
    (*chosen == frame).then(|| active.id.0.clone())
}

pub(crate) fn water_reflection_requested() -> Option<WaterReflection> {
    requested_water_diagnostic().map(|t| match t {
        WaterReflection::LakeNearPatch
        | WaterReflection::LakeTessPatch
        | WaterReflection::LakePatchDraw
        | WaterReflection::LakeCameraControl
        | WaterReflection::LakePatchOwners
        | WaterReflection::LakeDomainCamera
        | WaterReflection::LakeHullCamera => WaterReflection::LakeResponse,
        other => other,
    })
}

pub(crate) fn requested_water_diagnostic() -> Option<WaterReflection> {
    diagnostic_capture_id()?;
    let state = STATE.lock();
    let active = state.active.as_ref()?;
    active.options.water_reflection.filter(|t| {
        t.supported(dispatch::mode(), active.options.water_tess_draw)
            && matches!(active.phase, Phase::Pending)
    })
}

/// The frame a requested draw census records, while that frame is drawing.
pub(crate) fn draw_census_frame() -> Option<i64> {
    if !screenshot_wants_eyes()
        || !STATE
            .lock()
            .active
            .as_ref()
            .is_some_and(|a| a.options.draw_census)
    {
        return None;
    }
    diagnostic_capture_id()?;
    frame_identity()
}

pub(crate) fn late_sky_stages_requested() -> bool {
    if !screenshot_wants_eyes()
        || !STATE
            .lock()
            .active
            .as_ref()
            .is_some_and(|a| a.options.late_sky_stages)
    {
        return false;
    }
    diagnostic_capture_id().is_some()
}

pub(crate) fn water_surface_inputs_requested() -> bool {
    STATE
        .lock()
        .active
        .as_ref()
        .is_some_and(|a| a.options.water_surface_inputs && matches!(a.phase, Phase::Pending))
}

pub(crate) fn second_patch_ordinal() -> Option<u8> {
    STATE.lock().active.as_ref()?.options.second_patch_ordinal
}

pub(crate) fn patch_draw_ordinal() -> Option<u8> {
    STATE.lock().active.as_ref()?.options.patch_draw_ordinal
}

pub(crate) fn water_tess_draw() -> Option<u8> {
    STATE.lock().active.as_ref()?.options.water_tess_draw
}

pub(crate) fn water_inputs_requested() -> bool {
    STATE
        .lock()
        .active
        .as_ref()
        .is_some_and(|active| active.options.water_inputs && matches!(active.phase, Phase::Pending))
}

pub(crate) fn sun_inputs_requested() -> bool {
    STATE
        .lock()
        .active
        .as_ref()
        .is_some_and(|active| active.options.sun_inputs && matches!(active.phase, Phase::Pending))
}

pub(crate) fn sun_depth_clip_disabled_right() -> bool {
    if diagnostic_capture_id().is_none() {
        return false;
    }
    STATE.lock().active.as_ref().is_some_and(|active| {
        active.options.sun_depth_clip == Some(SunDepthClip::DisabledRight)
            && matches!(active.phase, Phase::Pending)
    })
}

pub(crate) fn cascade_scale(frame: i64) -> Option<CascadeScale> {
    if dispatch::mode() != RenderMode::Multipass {
        return None;
    }
    let state = STATE.lock();
    let active = state.active.as_ref()?;
    active.options.cascade_scale.filter(|_| {
        active.diagnostic_frame == Some(frame) && matches!(active.phase, Phase::Pending)
    })
}

pub(crate) fn proxy_eye(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.proxy_eye.filter(|_| {
        a.options.ssr_prepare
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn march_eye(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.march_eye.filter(|_| {
        a.options.ssr_prepare
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn veto_eye(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.veto_eye.filter(|_| {
        a.options.ssr_prepare
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn grid_eye(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.grid_eye.filter(|_| {
        a.options.ssr_prepare
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn history_center(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.history_center.filter(|_| {
        a.options.ssr_history
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn resolve_eye_camera(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.resolve_eye_camera.filter(|_| {
        a.options.resolve_inputs
            && a.options.resolve_samples
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn resolve_samples_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.resolve_samples
            && a.options.resolve_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn ssr_prepare_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.ssr_prepare
            && a.options.ssr_operands
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn ssr_history_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.ssr_history
            && a.options.ssr_operands
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn dof_edge_local(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.dof_edge_local.filter(|_| {
        a.options.dof_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn card_atlas(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.card_atlas.filter(|_| {
        a.options.group_cards
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn group_fade(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.group_fade.filter(|_| {
        a.options.group_cards
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn group_atlas_scale(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.group_atlas_scale.filter(|_| {
        a.options.group_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn aa_color_edge(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.aa_color_edge.filter(|_| {
        a.options.aa_weights
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn patch63_hull(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.patch63_hull.filter(|_| {
        a.options.lake_owner_four
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn owner_four_domain(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.owner_four_domain.filter(|_| {
        a.options.lake_owner_four
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_color_mirror(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.lake_color_mirror.filter(|_| {
        a.options.lake_producer
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_depth_edge(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.lake_depth_edge.filter(|_| {
        a.options.lake_producer
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_ds_mvp(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.lake_ds_mvp.filter(|_| {
        a.options.lake_producer
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_inner_edge(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.lake_inner_edge.filter(|_| {
        a.options.lake_samplers
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn writer_domain_camera(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.writer_domain_camera.filter(|_| {
        a.options.tess_writer
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn base_eye_vp(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.base_eye_vp.filter(|_| {
        a.options.base_projection
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn fog_local_uv(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.fog_local_uv.filter(|_| {
        a.options.fog_generation
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn terrain_camera(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.terrain_camera.filter(|_| {
        a.options.terrain_sources
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn extra_bark_dither(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.extra_bark_dither.filter(|_| {
        a.options.residual_bark
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn left_atlas_scale(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.left_atlas_scale.filter(|_| {
        a.options.left_interval
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn impostor_scale(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.impostor_scale.filter(|_| {
        a.options.impostor_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn color_dither(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.color_dither.filter(|_| {
        a.options.bark_color_trace
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn bark_dither(frame: i64) -> Option<bool> {
    let state = STATE.lock();
    let a = state.active.as_ref()?;
    a.options.bark_dither.filter(|_| {
        a.options.velocity_trace
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn group_sources_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.group_sources
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn group_inputs_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.group_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn terrain_interval_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.terrain_interval
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn base_sources_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.base_sources
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn base_projection_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.base_projection
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn group_cards_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.group_cards
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn group_residual_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.group_residual
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn aa_weights_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.aa_weights
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn aa_draws_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.aa_draws && a.diagnostic_frame == Some(frame) && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_owner_four_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.lake_owner_four
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_producer_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.lake_producer
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_gradients_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.lake_gradients
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_waves_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.lake_waves
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_normals_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.lake_normals
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_displacement_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.lake_displacement
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn lake_samplers_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.lake_samplers
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn tess_writer_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.tess_writer
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn tess_owners_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.tess_owners
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn resolve_shadow_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.resolve_shadow
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn dof_inputs_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.dof_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn fog_generation_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.fog_generation
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn fog_inputs_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.fog_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn terrain_sources_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.terrain_sources
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn residual_bark_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.residual_bark
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn left_interval_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.left_interval
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn impostor_inputs_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.impostor_inputs
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn interval_trace_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.interval_trace
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn post_geometry_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.post_geometry
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn bark_color_trace_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.bark_color_trace
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn velocity_trace_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.velocity_trace
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn early_depth_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.early_depth
            && a.options.ssr_operands
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn ssr_operands_requested(frame: i64) -> bool {
    STATE.lock().active.as_ref().is_some_and(|a| {
        a.options.ssr_operands
            && a.options.ssr_bracket
            && a.diagnostic_frame == Some(frame)
            && matches!(a.phase, Phase::Pending)
    })
}

pub(crate) fn ssr_bracket_requested() -> bool {
    screenshot_wants_eyes()
        && STATE.lock().active.as_ref().is_some_and(|a| {
            a.options.ssr_bracket && a.options.resolve_samples && matches!(a.phase, Phase::Pending)
        })
}

pub(crate) fn resolve_inputs_requested() -> bool {
    STATE.lock().active.as_ref().is_some_and(|active| {
        active.options.resolve_inputs && matches!(active.phase, Phase::Pending)
    })
}
