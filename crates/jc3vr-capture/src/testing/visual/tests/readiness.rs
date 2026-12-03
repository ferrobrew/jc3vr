use pretty_assertions::assert_eq;

use super::*;

#[test]
fn warmup_counts_only_distinct_completed_frames() {
    let mut state = warming(Mode::Multipass, 3);
    state.complete(observation(&state, 1), true);
    state.complete(observation(&state, 1), true);
    assert_eq!(state.completed_frames, 1);
    assert!(!state.ready);
    state.complete(observation(&state, 2), true);
    assert!(!state.ready);
    state.complete(observation(&state, 3), true);
    assert!(state.ready);
}

#[test]
fn stale_shaders_hold_off_readiness_until_the_rebuild_lands() {
    let mut state = warming(Mode::SinglePass, 2);
    let mut stale = observation(&state, 1);
    stale.shaders_current = false;
    state.complete(stale, true);
    assert_eq!(state.completed_frames, 0);
    state.complete(observation(&state, 2), true);
    let mut stale = observation(&state, 3);
    stale.shaders_current = false;
    state.complete(stale, true);
    assert_eq!(state.completed_frames, 0);
    state.complete(observation(&state, 4), true);
    state.complete(observation(&state, 5), true);
    assert!(state.ready);
}

#[test]
fn single_pass_switch_overrides_survive_the_profile_and_reset_with_it() {
    crate::test_config::register();
    let overrides = VisualOverrides::try_from(
        toml::from_str::<VisualOverridesTable>(
            "[single_pass]\nssr_per_eye = false\nclouds_per_eye = false\n",
        )
        .unwrap(),
    )
    .unwrap();
    let mut config = Snapshot::defaults();
    apply_profile_with_overrides(&mut config, Mode::SinglePass, Some(overrides));
    let sps = config.part(&STEREO_CONFIG).single_pass;
    assert!(sps.enabled && sps.reproject);
    assert!(!sps.ssr_per_eye && !sps.clouds_per_eye);
    apply_profile_with_overrides(&mut config, Mode::SinglePass, None);
    assert!(
        config.part(&STEREO_CONFIG).single_pass.ssr_per_eye
            && config.part(&STEREO_CONFIG).single_pass.clouds_per_eye
    );
}

#[test]
fn horizon_map_readiness_gates_completed_frames() {
    let mut state = warming(Mode::Multipass, 1);
    let mut observed = observation(&state, 1);
    observed.horizon_map_ready = false;
    state.complete(observed, true);
    assert_eq!(state.completed_frames, 0);
    assert!(!state.ready);
    state.complete(observation(&state, 2), true);
    assert_eq!(state.completed_frames, 1);
    assert!(state.ready);
}

#[test]
fn horizon_maps_ready_requires_two_distinct_non_fallback_slices() {
    let loaded = [[Some(1), Some(3)], [Some(2), Some(4)]];
    assert!(horizon_maps_ready(true, Some(0), loaded));
    assert!(horizon_maps_ready(
        false,
        None,
        [[None::<u32>, None], [None, None]]
    ));
    assert!(!horizon_maps_ready(
        true,
        Some(0),
        [[None, Some(3)], [Some(2), Some(4)]]
    ));
    assert!(!horizon_maps_ready(
        true,
        Some(0),
        [[Some(0), Some(3)], [Some(2), Some(4)]]
    ));
    assert!(!horizon_maps_ready(true, None, loaded));
    assert!(!horizon_maps_ready(
        true,
        Some(0),
        [[Some(1), Some(3)], [Some(1), Some(4)]]
    ));
    assert!(!horizon_maps_ready(
        true,
        Some(0),
        [[Some(1), None], [Some(2), Some(4)]]
    ));
}

#[test]
fn horizon_map_loss_invalidates_completed_frames() {
    let mut state = warming(Mode::Multipass, 1);
    state.complete(observation(&state, 1), true);
    assert!(state.ready);
    let mut observed = observation(&state, 2);
    observed.horizon_map_ready = false;
    state.complete(observed, true);
    assert_eq!(state.completed_frames, 0);
    assert!(!state.ready);
}

#[test]
fn horizon_map_loss_fails_running_motion_closed() {
    let base = base_pose();
    let mut state = motion_state(Mode::Multipass, 1, 32);
    complete_motion_frame(&mut state, 1, base, base);
    assert!(state.motion.as_ref().is_some_and(MotionState::running));
    let request = state.requested_motion.clone().unwrap();
    let mut observed = observation(&state, 2);
    observed.horizon_map_ready = false;
    state.complete_motion(&request, observed, Some((base, base)), true);
    assert!(!state.ready);
    assert!(state.error.is_some());
    assert!(state.motion.is_none());
    assert!(state.requested_motion.is_none());
}

#[test]
fn stale_generations_cannot_warm_a_new_mode() {
    let mut state = warming(Mode::RightOnly, 1);
    let mut old = observation(&state, 1);
    old.generation -= 1;
    state.complete(old, true);
    assert_eq!(state.completed_frames, 0);
    assert!(!state.ready);
}

#[test]
fn resolution_pipeline_camera_and_clock_must_match() {
    for mismatch in 0..7 {
        let mut state = warming(Mode::SinglePass, 2);
        state.complete(observation(&state, 1), true);
        let mut observed = observation(&state, 2);
        let paused = mismatch != 4;
        match mismatch {
            0 => observed.engine_dimensions.0 /= 2,
            1 => observed.single_pass = false,
            2 => observed.mode = Mode::Multipass,
            3 => observed.camera_frozen = false,
            4 => {}
            5 => observed.frame_identity = None,
            6 => {
                observed.engine_dimensions = (0, 0);
                observed.target_dimensions = (0, 0);
            }
            _ => unreachable!(),
        }
        state.complete(observed, paused);
        assert!(!state.ready, "mismatch {mismatch}");
        assert_eq!(state.completed_frames, 0, "mismatch {mismatch}");
        state.complete(observation(&state, 3), true);
        assert!(!state.ready);
        state.complete(observation(&state, 4), true);
        assert!(state.ready);
    }
}

#[test]
fn zero_warmup_still_requires_a_completed_matching_frame() {
    let mut state = warming(Mode::LeftOnly, 0);
    assert!(!state.ready);
    state.complete(observation(&state, 1), true);
    assert!(state.ready);
}

#[test]
fn failed_reload_never_becomes_ready() {
    let mut state = warming(Mode::SinglePass, 1);
    state.error = Some("shader reload: no graphics engine".to_owned());
    for ordinal in 1..=3 {
        state.complete(observation(&state, ordinal), true);
    }
    assert!(!state.ready);
    assert_eq!(state.completed_frames, 0);
}

#[test]
fn profile_states_single_pass_for_every_mode() {
    crate::test_config::register();
    for mode in [
        Mode::LeftOnly,
        Mode::RightOnly,
        Mode::Multipass,
        Mode::ReverseMultipass,
        Mode::SinglePass,
    ] {
        let mut config = Snapshot::defaults();
        apply_profile(&mut config, mode);
        let on = mode == Mode::SinglePass;
        let sps = &config.part(&STEREO_CONFIG).single_pass;
        assert_eq!(sps.enabled, on, "{mode:?}");
    }
}

#[test]
fn profile_keeps_per_eye_native_resolution_across_modes() {
    crate::test_config::register();
    let mut config = Snapshot::defaults();
    config.part_mut(&VR_CONFIG).resolution_scale = 0.75;
    config.part_mut(&POST_FX_CONFIG).skip_dof = true;
    config.part_mut(&POST_FX_CONFIG).dof_no_reproject = false;
    for mode in [
        Mode::LeftOnly,
        Mode::RightOnly,
        Mode::Multipass,
        Mode::ReverseMultipass,
        Mode::SinglePass,
    ] {
        apply_profile(&mut config, mode);
        assert!(config.part(&VR_CONFIG).native_resolution);
        assert_eq!(config.part(&VR_CONFIG).resolution_scale, 0.75);
        assert_eq!(config.part(&VR_CONFIG).freeze_mode, FreezeMode::FullCamera);
        assert!(*config.part(&PAUSED));
        assert_eq!(
            config.part(&FSR_CONFIG).antialiasing,
            jc3vr_view::fsr::AntiAliasing::Engine
        );
        assert!(!config.part(&FOVEATION_CONFIG).enabled);
        assert!(config.part(&EXPOSURE_CONFIG).force);
        assert_eq!(config.part(&EXPOSURE_CONFIG).forced_value, 0.11);
        assert!(
            config.part(&POST_FX_CONFIG).skip_motion_blur
                && config.part(&POST_FX_CONFIG).skip_motion_blur_recon
        );
        assert!(
            !config.part(&POST_FX_CONFIG).skip_dof && config.part(&POST_FX_CONFIG).dof_no_reproject
        );
        assert!(!config.part(&POST_FX_CONFIG).skip_glare);
        assert!(
            config.part(&POST_FX_CONFIG).skip_fade
                && config.part(&POST_FX_CONFIG).skip_player_damage
        );
        assert!(!config.part(&POST_FX_CONFIG).skip_sun_halo);
        let on = mode == Mode::SinglePass;
        let sps = &config.part(&STEREO_CONFIG).single_pass;
        assert_eq!(sps.enabled, on);
        assert_eq!(sps.reproject, on);
        assert_eq!(sps.terrain, on);
    }
}

#[test]
fn a_request_is_active_during_warmup_before_it_is_ready() {
    let state = warming(Mode::Multipass, 3);
    assert!(state.is_active());
    assert!(!state.is_ready());
}

#[test]
fn an_ended_request_is_inactive_after_the_mode_is_cleared() {
    let mut state = warming(Mode::Multipass, 3);
    assert!(state.is_active());
    state.mode = None;
    assert!(!state.is_active());
}
