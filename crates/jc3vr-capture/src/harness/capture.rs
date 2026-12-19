use std::sync::atomic::Ordering;

use jc3gi::graphics_engine::{
    graphics_engine::{GraphicsEngine, get_render_frame_counters},
    light_manager::LightManager,
};
use jc3vr_core::config::Snapshot;
use jc3vr_render::{
    image_writer,
    image_writer::ImageTarget,
    screenshot::{CaptureSource, read_back},
};
use jc3vr_view::{
    stereo::{dispatch, dispatch::RenderMode},
    vr::VR_CONFIG,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

use crate::{
    harness::{
        ANY_PHASE, NO_PENDING, PENDING_STATE, Phase, STATE, constants, draw_census,
        fail_unwritten_stages, frame_identity, publish_logged, readiness, resolve_probe,
        screenshot_wants_eyes,
        sidecar::CaptureSidecar,
        stages, sync_pending,
        types::{
            CameraInput, CaptureKind, CaptureState, CapturedFrame, ComparisonInputs, EyeInput,
            SunInput,
        },
        wants_eyes,
    },
    testing::visual::{HISTORY_FRAMES, VisualMetadata},
};

pub(crate) fn note_eye(eye: usize, copied: bool) {
    if !wants_eyes() {
        return;
    }
    let frame = copied.then(frame_identity).flatten();
    let mut state = STATE.lock();
    if let Some(slot) = state.eyes.get_mut(eye) {
        *slot = frame;
    }
}

/// Whether the eyes `selected` names (both when `None`) were copied fresh for `frame`.
pub(crate) fn eyes_fresh(frame: i64, selected: Option<usize>) -> bool {
    let fresh = STATE.lock().eyes.map(|eye| eye == Some(frame));
    required_eyes_fresh(selected, fresh)
}

pub(crate) fn capture(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    source: CaptureSource<'_>,
) {
    if !screenshot_wants_eyes() {
        return;
    }
    let frame = frame_identity();
    let running = jc3vr_view::vr::is_running_published();
    let gameplay = jc3vr_core::hooks::in_gameplay();
    let effective_config = Snapshot::take();
    let mode = dispatch::mode();
    let selected_eye = mode.selected_eye();
    let target_phase = match PENDING_STATE.load(Ordering::Acquire) {
        NO_PENDING | ANY_PHASE => None,
        phase => Some(phase),
    };
    let visual = match target_phase {
        Some(_) => {
            let Some(frame) = frame else {
                return;
            };
            crate::testing::visual::capture_metadata(frame)
        }
        None => {
            let visual = crate::testing::visual::metadata();
            if mode != RenderMode::Native && !visual.ready {
                return;
            }
            visual
        }
    };
    let mut state = STATE.lock();
    let fresh = state.eyes.map(|eye| frame.is_some() && eye == frame);
    let Some(active) = state.active.as_mut() else {
        return;
    };
    if !matches!(active.phase, Phase::Pending) || active.target_phase != target_phase {
        return;
    }
    if let Some(target) = active.target_phase {
        let Some(frame) = frame else {
            return;
        };
        if let Err(error) = motion_capture_gate(&visual, target, frame) {
            active.result.state = CaptureState::Failed;
            active.result.error = Some(error);
            publish_logged(&active.result_path(), &active.result);
            state.active = None;
            sync_pending(&state);
            return;
        }
    }
    if !eligible(
        running,
        gameplay,
        jc3vr_view::stereo::active(),
        frame,
        active.after,
        fresh,
        selected_eye,
    ) {
        return;
    }
    PENDING_STATE.store(NO_PENDING, Ordering::Release);
    let source_name = match &source {
        CaptureSource::Full(_) if selected_eye.is_some() => CaptureKind::IsolatedEye,
        CaptureSource::Full(_) => CaptureKind::CollapsedBackBuffer,
        CaptureSource::Eyes(_) => CaptureKind::EyeTextures,
    };
    let capture = match read_back(device, context, source) {
        Ok(capture) => capture,
        Err(error) => {
            active.result.error = Some(format!("screenshot harness: readback: {error:#}"));
            publish_logged(&active.result_path(), &active.result);
            state.active = None;
            return;
        }
    };
    state.ordinal += 1;
    let ordinal = state.ordinal;
    let active = state.active.as_mut().unwrap();
    let png = active.folder.join(format!("{}.capture.png", active.id.0));
    let metadata = png.with_extension("json");
    let eye_width = capture.image.width() / if selected_eye.is_some() { 1 } else { 2 };
    let comparison_inputs = comparison_inputs(
        eye_width,
        capture.image.height(),
        &visual,
        active.target_phase.is_some(),
    );
    active.result.state = CaptureState::Captured;
    active.result.readiness = readiness();
    let (mut stage_records, stage_images) = stages::take(frame.unwrap());
    if active.options.late_sky_stages {
        let eyes = if mode == RenderMode::SinglePass {
            [true, false]
        } else {
            required_eyes(selected_eye)
        };
        stages::complete_late_sky(&mut stage_records, frame.unwrap(), eyes);
    }
    if active.options.water_inputs {
        stages::complete_water_inputs(
            active.options.water_surface_inputs,
            &mut stage_records,
            frame.unwrap(),
            &active.id.0,
            required_eyes(selected_eye),
        );
    }
    if active.options.water_reflection.is_some() {
        stages::complete_water_treatment(
            &mut stage_records,
            frame.unwrap(),
            &active.id.0,
            required_eyes(selected_eye),
        );
    }
    if active.options.sun_inputs {
        stages::complete_sun_inputs(
            &mut stage_records,
            frame.unwrap(),
            &active.id.0,
            required_eyes(selected_eye),
        );
    }
    if active.options.sun_depth_clip.is_some() && mode == RenderMode::SinglePass {
        stages::complete_sun_treatment(&mut stage_records, frame.unwrap(), &active.id.0);
    }
    let resolve_inputs = active.options.resolve_inputs.then(|| {
        resolve_probe::take(
            frame.unwrap(),
            visual.generation,
            required_eyes(selected_eye),
        )
    });
    active.result.capture = Some(CapturedFrame {
        png: png.clone(),
        metadata,
        frame_ordinal: ordinal,
        predicted_display_time_ns: frame.unwrap(),
        source: source_name,
        width: capture.image.width(),
        height: capture.image.height(),
        eye_width,
        eye_height: capture.image.height(),
        format: capture.format,
        fresh_eyes: fresh,
        rendered_eyes: required_eyes(selected_eye),
        selected_eye,
        mode,
        visual,
        comparison_inputs,
        stages: stage_records,
        constants: constants::take(frame.unwrap()),
        draw_census: active
            .options
            .draw_census
            .then(|| draw_census::take(frame.unwrap())),
        resolve_inputs,
        water_reflection: active.options.water_reflection,
        aa_weights: active.options.aa_weights.then_some(true),
        aa_draws: active.options.aa_draws.then_some(true),
        lake_owner_four: active.options.lake_owner_four.then_some(true),
        lake_producer: active.options.lake_producer.then_some(true),
        lake_gradients: active.options.lake_gradients.then_some(true),
        lake_waves: active.options.lake_waves.then_some(true),
        lake_normals: active.options.lake_normals.then_some(true),
        lake_displacement: active.options.lake_displacement.then_some(true),
        aa_color_edge: active.options.aa_color_edge,
        patch63_hull: active.options.patch63_hull,
        owner_four_domain: active.options.owner_four_domain,
        lake_color_mirror: active.options.lake_color_mirror,
        lake_depth_edge: active.options.lake_depth_edge,
        lake_ds_mvp: active.options.lake_ds_mvp,
        lake_inner_edge: active.options.lake_inner_edge,
        patch_draw_ordinal: active.options.patch_draw_ordinal,
        second_patch_ordinal: active.options.second_patch_ordinal,
        cascade_scale: active.options.cascade_scale,
        sun_depth_clip: active.options.sun_depth_clip,
        effective_config,
        single_pass: if mode == RenderMode::SinglePass {
            capture.diagnostics
        } else {
            None
        },
    });
    let sidecar = active.result.clone();
    active.result.state = CaptureState::Failed;
    match image_writer::try_submit(
        ImageTarget::Attached {
            path: png,
            sidecar: Box::new(CaptureSidecar::new(Box::new(sidecar), stage_images)),
        },
        capture.image,
    ) {
        Ok(receiver) => active.phase = Phase::Writing(receiver),
        Err(error) => {
            fail_unwritten_stages(&mut active.result, "image writer: admission failed");
            active.result.error = Some(format!("screenshot harness: writer admission: {error:#}"));
            publish_logged(&active.result_path(), &active.result);
            state.active = None;
        }
    }
}

pub(crate) fn motion_capture_gate(
    visual: &VisualMetadata,
    target: u32,
    frame: i64,
) -> Result<(), String> {
    if let Some(error) = &visual.error {
        return Err(error.clone());
    }
    if !visual.ready {
        return Err("screenshot harness: visual control is not ready".to_owned());
    }
    let Some(motion) = &visual.motion else {
        return Err(
            "screenshot harness: motion capture requires an active visual motion".to_owned(),
        );
    };
    if motion.phase != target {
        return Err(format!(
            "screenshot harness: motion capture requested phase {target}, but the frame rendered \
             phase {}",
            motion.phase
        ));
    }
    if motion.rendered_frame != frame {
        return Err(format!(
            "screenshot harness: motion capture frame {frame} does not match the scheduler's \
             rendered frame {}",
            motion.rendered_frame
        ));
    }
    if motion.cycle < 1 || motion.history.len() < HISTORY_FRAMES {
        return Err(format!(
            "screenshot harness: motion capture phase {target} lacks a completed cycle and \
             {HISTORY_FRAMES} prior motion frames"
        ));
    }
    Ok(())
}

pub(super) fn eligible(
    running: bool,
    gameplay: bool,
    stereo: bool,
    frame: Option<i64>,
    after: Option<i64>,
    fresh: [bool; 2],
    selected_eye: Option<usize>,
) -> bool {
    running
        && gameplay
        && stereo
        && frame.is_some()
        && frame != after
        && required_eyes_fresh(selected_eye, fresh)
}

pub(super) fn required_eyes(selected: Option<usize>) -> [bool; 2] {
    match selected {
        Some(0) => [true, false],
        Some(1) => [false, true],
        _ => [true, true],
    }
}

fn required_eyes_fresh(selected: Option<usize>, fresh: [bool; 2]) -> bool {
    required_eyes(selected)
        .into_iter()
        .zip(fresh)
        .all(|(required, fresh)| !required || fresh)
}

fn comparison_inputs(
    eye_width: u32,
    eye_height: u32,
    visual: &VisualMetadata,
    motion: bool,
) -> ComparisonInputs {
    let camera = if motion {
        visual.pose.as_ref().map(|pose| CameraInput {
            position: pose.applied.position,
            orientation: pose.applied.orientation,
        })
    } else {
        jc3vr_view::vr::pose_control::current().map(|pose| CameraInput {
            position: pose.position.to_array(),
            orientation: pose.orientation().to_array(),
        })
    };
    let eyes = [0, 1].map(|eye| {
        jc3vr_view::vr::render_params(eye).map(|params| EyeInput {
            offset: params.local_offset.to_array(),
            orientation_delta: params.orientation_delta.to_array(),
            projection_standard: glam::Mat4::from(params.projection_standard).to_cols_array(),
            projection_reverse_z: glam::Mat4::from(params.projection_reverse_z).to_cols_array(),
        })
    });
    ComparisonInputs {
        build_stamp: jc3vr_core::lifecycle::build_stamp(),
        profile: visual.profile,
        camera,
        eyes,
        eye_width,
        eye_height,
        world_scale: VR_CONFIG.query(|config| config.world_scale),
        sun: sun_input(),
    }
}

/// The sun's direction and the sun shadow's transform for the captured frame. A capture holds the
/// game paused, so neither moves while it is read.
fn sun_input() -> Option<SunInput> {
    // SAFETY: the light manager is the live singleton or absent; the read is of three floats the
    // paused game does not write.
    let light = unsafe { LightManager::get() }?;
    let direction = light.m_GlobalLightDirection.data;
    // SAFETY: the render-frame counters live for the process, and the graphics engine and its
    // shadow manager are live or absent; the paused game does not refit the cascades.
    let shadow_transform = unsafe {
        let parity = (get_render_frame_counters().m_FrameIndex & 1) as usize;
        GraphicsEngine::get()
            .and_then(|engine| engine.m_ShadowManager.as_ref())
            .map(|manager| manager.m_ShadowCascades[parity].m_Transform.data)
    };
    let anchor = jc3vr_view::stereo::shadow_anchor();
    Some(SunInput {
        light_direction: direction,
        shadow_transform,
        anchor_eye_delta: anchor.eye_delta.to_array(),
        anchor_center: anchor.center.map(|center| center.to_array()),
        anchor_fit: anchor.fit.map(|fit| fit.to_array()),
    })
}
