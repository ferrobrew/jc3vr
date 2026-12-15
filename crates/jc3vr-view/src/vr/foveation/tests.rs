use pretty_assertions::assert_eq;

use super::*;

fn params(layout: EyeLayout) -> FoveationParams {
    FoveationParams {
        layout,
        inner_fraction: 0.5,
        outer_fraction: 1.0,
        max_drop: 0.8,
        mask_bit: MASK_BIT,
        debug_show_mask: false,
        cell_px: 2,
        occlusion_size: None,
    }
}

#[test]
fn the_gbuffer_switch_extends_the_foveated_passes() {
    let base = FoveatedPasses {
        terrain_detail: false,
        gbuffer: false,
        lighting: false,
    };
    let gbuffer = FoveatedPasses {
        terrain_detail: false,
        gbuffer: true,
        lighting: false,
    };
    for pass in [
        RenderPassId::RP_TERRAIN_APPLY_NEAR,
        RenderPassId::RP_ROAD_JUNCTION_OPAQUE,
        RenderPassId::RP_DECALS,
    ] {
        assert!(!base.contains(pass as i32));
        assert!(gbuffer.contains(pass as i32));
    }
    for pass in [
        RenderPassId::RP_Z_AND_VELOCITY_PASS,
        RenderPassId::RP_ROAD_STENCIL,
        RenderPassId::RP_TERRAINPATCH_DETAIL_MID,
        RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR,
        RenderPassId::RP_DOWNSAMPLE_DEPTH,
        RenderPassId::RP_SSAO,
        RenderPassId::RP_DEFERRED_LIGHTS,
    ] {
        assert!(!gbuffer.contains(pass as i32));
    }
    assert!(base.contains(RenderPassId::RP_VEGETATION_OPAQUE as i32));
    assert!(gbuffer.first() < base.first());
    assert!(gbuffer.contains(gbuffer.first()));
    assert_eq!(gbuffer.fill_before(), None);
}

#[test]
fn the_terrain_detail_switch_foveates_the_detail_passes_and_fills_their_depth() {
    let base = FoveatedPasses {
        terrain_detail: false,
        gbuffer: false,
        lighting: false,
    };
    let detail = FoveatedPasses {
        terrain_detail: true,
        ..base
    };
    for pass in [
        RenderPassId::RP_TERRAINPATCH_DETAIL_MID,
        RenderPassId::RP_TERRAINPATCH_DETAIL_LOW,
    ] {
        assert!(!base.contains(pass as i32));
        assert!(!base.fills_depth(pass as i32));
        assert!(detail.contains(pass as i32));
        assert!(detail.fills_depth(pass as i32));
    }
    for pass in [
        RenderPassId::RP_Z_AND_VELOCITY_PASS,
        RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR,
        RenderPassId::RP_MODELS_DYNAMIC,
    ] {
        assert!(!detail.fills_depth(pass as i32));
    }
    assert!(!detail.contains(RenderPassId::RP_TERRAINPATCH_BASEMESH_NEAR as i32));
    assert_eq!(
        detail.first(),
        RenderPassId::RP_TERRAINPATCH_DETAIL_MID as i32
    );
}

#[test]
fn the_occlusion_size_becomes_a_texel_side_in_eye_pixels() {
    let mut side_by_side = params(EyeLayout::SideBySide {
        center_uv: [glam::Vec2::splat(0.5); 2],
    });
    side_by_side.occlusion_size = Some([896, 890]);
    let constants = pass_constants(&side_by_side, 7168, 3561);
    let texel = [4.0, 3561.0 / 890.0];
    assert_eq!(
        constants[12..],
        [texel[0], texel[1], 1.0 / texel[0], 1.0 / texel[1]]
    );
    // One 2 by 2 cell of each texel is kept, so the rest drop more often.
    let kept = 4.0 / (texel[0] * texel[1]);
    assert_eq!(constants[6], 0.8 / (1.0 - kept));

    let mut unsized_target = side_by_side;
    unsized_target.occlusion_size = Some([0, 890]);
    let constants = pass_constants(&unsized_target, 7168, 3561);
    assert_eq!(constants[12..], [-1.0, -1.0, 0.0, 0.0]);
    assert_eq!(constants[6], 0.8);
}

#[test]
fn the_lighting_switch_foveates_the_lighting_and_fills_after_it() {
    let lighting = FoveatedPasses {
        terrain_detail: false,
        gbuffer: false,
        lighting: true,
    };
    for pass in [
        RenderPassId::RP_DEFERRED_LIGHTS,
        RenderPassId::RP_SKYBOX,
        RenderPassId::RP_FOG_GRADIENT,
    ] {
        assert!(lighting.contains(pass as i32));
    }
    for pass in [
        RenderPassId::RP_SSAO,
        RenderPassId::RP_SCREEN_SPACE_REFLECTIONS,
        RenderPassId::RP_OCCLUSION_QUERY,
        RenderPassId::RP_COPY_FRAMEBUFFER,
        RenderPassId::RP_WATER,
    ] {
        assert!(!lighting.contains(pass as i32));
    }
    let fill = lighting.fill_before().expect("the fill-in moves");
    assert!(lighting.contains(fill - 1));
    assert!(fill <= RenderPassId::RP_COPY_FRAMEBUFFER as i32);
    assert!((fill..RenderPassId::RP_RENDERPASS_COUNT as i32).all(|p| !lighting.contains(p)));
}

#[test]
fn one_eye_uses_the_whole_target_and_never_splits() {
    let constants = pass_constants(
        &params(EyeLayout::Single {
            center_uv: glam::Vec2::new(0.25, 0.5),
        }),
        300,
        400,
    );
    // Half-diagonal of 300 x 400 is 250.
    assert_eq!(
        constants,
        [
            75.0, 200.0, 75.0, 200.0, 125.0, 250.0, 0.8, 0.0, 301.0, 2.0, 0.0, 0.0, -1.0, -1.0,
            0.0, 0.0
        ]
    );
}

#[test]
fn side_by_side_eyes_get_eye_sized_radii_and_eye_local_centres() {
    let constants = pass_constants(
        &params(EyeLayout::SideBySide {
            center_uv: [glam::Vec2::new(0.6, 0.5), glam::Vec2::new(0.4, 0.25)],
        }),
        600,
        400,
    );
    // Each eye is 300 x 400, whose half-diagonal is 250, and eye 1 starts at column 300.
    assert_eq!(
        constants,
        [
            180.0, 200.0, 120.0, 100.0, 125.0, 250.0, 0.8, 0.0, 300.0, 2.0, 0.0, 0.0, -1.0, -1.0,
            0.0, 0.0
        ]
    );
}

#[test]
fn the_forced_tests_compare_only_the_mask_bit_against_zero() {
    for (bits, comparison) in [
        (packed_stencil_test(MASK_BIT), 3u64),
        (packed_stencil_complement(MASK_BIT), 6u64),
    ] {
        assert_eq!(bits & (1 << 6), 1 << 6, "stencil enable");
        assert_eq!((bits >> 7) & 0xF, comparison, "stencil func");
        assert_eq!((bits >> 11) & 0xFF, u64::from(MASK_BIT), "read mask");
        assert_eq!((bits >> 19) & 0xFF, 0, "write mask");
        assert_eq!((bits >> 27) & 0xF, 1, "fail op");
        assert_eq!(bits & 0xF, 0, "depth bits untouched");
        assert_eq!((bits >> 32) & 0xF, 1, "depth-fail op");
        assert_eq!((bits >> 36) & 0xF, 1, "pass op");
    }
}
