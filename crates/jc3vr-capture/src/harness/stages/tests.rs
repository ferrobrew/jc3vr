use windows::Win32::Graphics::{
    Direct3D11::D3D11_TEXTURE2D_DESC,
    Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_UNORM,
        DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_D32_FLOAT,
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT, DXGI_FORMAT_R8G8B8A8_TYPELESS,
        DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R11G11B10_FLOAT,
        DXGI_FORMAT_R16_TYPELESS, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_R24G8_TYPELESS,
        DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_R32G8X24_TYPELESS,
    },
};

use super::*;
use crate::harness::stages::readback::{decode_r11g11b10, split_mean, stage_means};

#[test]
fn split_means_exclude_padding_and_alpha_and_handle_odd_widths() {
    let bytes = [
        0, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 255, 255, 255, 255,
    ];
    assert_eq!(
        split_mean(&bytes, 16, 3, 1, DXGI_FORMAT_B8G8R8A8_UNORM).unwrap(),
        SplitMean {
            left: [1.0, 0.0, 0.0],
            right: [0.0, 0.0, 1.0],
        }
    );
    assert!(split_mean(&bytes[..8], 16, 3, 1, DXGI_FORMAT_B8G8R8A8_UNORM).is_err());
}

#[test]
fn typeless_stage_means_preserve_byte_channel_order() {
    for (format, expected) in [
        (DXGI_FORMAT_R8G8B8A8_TYPELESS, [1.0, 0.0, 0.0]),
        (DXGI_FORMAT_B8G8R8A8_TYPELESS, [0.0, 0.0, 1.0]),
    ] {
        assert_eq!(
            split_mean(&[255, 0, 0, 255, 0, 0, 0, 255], 8, 2, 1, format).unwrap(),
            SplitMean {
                left: expected,
                right: [0.0; 3],
            }
        );
    }
}

#[test]
fn raw_hdr_artifact_preserves_every_bit_without_row_padding() {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 2,
        Height: 2,
        Format: DXGI_FORMAT_R11G11B10_FLOAT,
        ..Default::default()
    };
    let bytes: Vec<u8> = (0..24).collect();
    let wrong_format = D3D11_TEXTURE2D_DESC {
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        ..desc
    };
    for stage in [
        Stage::MainColor,
        Stage::AfterApplyClouds,
        Stage::BeforeFogVolumeApply,
        Stage::AfterFogVolumeApply,
        Stage::PreAtmosphere,
        Stage::PostAtmosphere,
        Stage::PostResolve,
        Stage::PostSun,
        Stage::WaterBefore,
        Stage::WaterAfterLeft,
        Stage::WaterAfterRight,
    ] {
        let StageArtifact::Raw(packed) = stage_image(stage, &bytes, 12, &desc).unwrap() else {
            panic!("expected raw HDR");
        };
        assert_eq!(packed, [&bytes[..8], &bytes[12..20]].concat());
        assert!(stage_image(stage, &bytes[..19], 12, &desc).is_err());
        assert!(stage_image(stage, &bytes, 4, &desc).is_err());
        assert!(stage_image(stage, &bytes, 12, &wrong_format).is_err());
    }
    assert!(stage_image(Stage::PreAa, &bytes, 12, &desc).is_err());
}

#[test]
fn hdr_stages_serialize_as_snake_case_and_are_hdr() {
    for (stage, name) in [
        (Stage::MainColor, "main_color"),
        (Stage::PreAtmosphere, "pre_atmosphere"),
        (Stage::PostAtmosphere, "post_atmosphere"),
        (Stage::PostResolve, "post_resolve"),
        (Stage::PostSun, "post_sun"),
        (Stage::WaterBefore, "water_before"),
        (Stage::WaterAfterLeft, "water_after_left"),
        (Stage::WaterAfterRight, "water_after_right"),
    ] {
        assert_eq!(serde_json::to_value(stage).unwrap(), name);
        assert!(stage.is_hdr());
    }
    for stage in [Stage::GeometryDepth, Stage::PreAa, Stage::PostAa] {
        assert!(!stage.is_hdr());
    }
}

#[test]
fn water_depth_stages_are_named_raw_and_map_to_their_water_brackets() {
    for (stage, name) in [
        (Stage::WaterDepthBefore, "water_depth_before"),
        (Stage::WaterDepthAfterLeft, "water_depth_after_left"),
        (Stage::WaterDepthAfterRight, "water_depth_after_right"),
    ] {
        assert_eq!(serde_json::to_value(stage).unwrap(), name);
        assert!(!stage.is_hdr());
    }
    assert_eq!(
        water_before_stages(),
        (HdrStage::WaterBefore, Stage::WaterDepthBefore)
    );
    assert_eq!(
        water_after_stages(0),
        Some((HdrStage::WaterAfterLeft, Stage::WaterDepthAfterLeft))
    );
    assert_eq!(
        water_after_stages(1),
        Some((HdrStage::WaterAfterRight, Stage::WaterDepthAfterRight))
    );
    assert_eq!(water_after_stages(2), None);
}

#[test]
fn raw_rows_preserve_depth_material_and_water_depth_bits() {
    for (stage, format, pixel_bytes) in [
        (Stage::GeometryDepth, DXGI_FORMAT_R32G8X24_TYPELESS, 8),
        (Stage::GeometryDepth, DXGI_FORMAT_D32_FLOAT_S8X24_UINT, 8),
        (Stage::WaterDepthBefore, DXGI_FORMAT_R32G8X24_TYPELESS, 8),
        (
            Stage::WaterDepthAfterLeft,
            DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
            8,
        ),
        (
            Stage::WaterDepthAfterRight,
            DXGI_FORMAT_R32G8X24_TYPELESS,
            8,
        ),
        (Stage::GBuffer0, DXGI_FORMAT_R8G8B8A8_TYPELESS, 4),
        (Stage::GBuffer1, DXGI_FORMAT_R10G10B10A2_UNORM, 4),
        (Stage::GBuffer2, DXGI_FORMAT_R16G16B16A16_FLOAT, 8),
        (Stage::GBuffer3, DXGI_FORMAT_B8G8R8A8_UNORM, 4),
        (Stage::Velocity, DXGI_FORMAT_R8G8B8A8_UNORM, 4),
    ] {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 2,
            Height: 2,
            Format: format,
            ..Default::default()
        };
        let row_bytes = 2 * pixel_bytes;
        let pitch = row_bytes + 4;
        let bytes: Vec<u8> = (0..2 * pitch as u8).collect();
        let end = pitch + row_bytes;
        let StageArtifact::Raw(packed) = stage_image(stage, &bytes[..end], pitch, &desc).unwrap()
        else {
            panic!("expected raw geometry");
        };
        assert_eq!(packed, [&bytes[..row_bytes], &bytes[pitch..end]].concat());
        assert_eq!(packed[3], 3);
        assert_eq!(packed[row_bytes + 3], (pitch + 3) as u8);
        assert!(stage_image(stage, &bytes[..end - 1], pitch, &desc).is_err());
        assert!(stage_image(stage, &bytes, row_bytes - 1, &desc).is_err());
    }
}

#[test]
fn descriptors_reject_unknown_multisampled_and_array_textures() {
    let mut desc = D3D11_TEXTURE2D_DESC {
        Width: 2,
        Height: 2,
        ArraySize: 1,
        Format: DXGI_FORMAT_R32G8X24_TYPELESS,
        ..Default::default()
    };
    desc.SampleDesc.Count = 1;
    assert!(validate_desc(&desc).is_ok());
    assert_eq!(format_byte_width(desc.Format), Some(8));
    for count in [0, 2, 4] {
        desc.SampleDesc.Count = count;
        assert!(validate_desc(&desc).is_err());
    }
    desc.SampleDesc.Count = 1;
    for size in [0, 2] {
        desc.ArraySize = size;
        assert!(validate_desc(&desc).is_err());
    }
    desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT(0);
    assert!(validate_desc(&desc).is_err());
    assert!(stage_image(Stage::GBuffer0, &[0; 16], 8, &desc).is_err());
}

#[test]
fn depth_staging_uses_only_copy_compatible_typeless_families() {
    for (source, staging, size) in [
        (
            DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
            DXGI_FORMAT_R32G8X24_TYPELESS,
            8,
        ),
        (DXGI_FORMAT_D24_UNORM_S8_UINT, DXGI_FORMAT_R24G8_TYPELESS, 4),
        (DXGI_FORMAT_D32_FLOAT, DXGI_FORMAT_R32_TYPELESS, 4),
        (DXGI_FORMAT_D16_UNORM, DXGI_FORMAT_R16_TYPELESS, 2),
    ] {
        assert_eq!(staging_format(source), staging);
        assert_eq!(staging_format(staging), staging);
        assert_eq!(format_byte_width(source), Some(size));
        assert_eq!(format_byte_width(staging), Some(size));
    }
}

#[test]
fn raw_formats_without_rgb_means_are_not_errors() {
    for format in [
        DXGI_FORMAT_R32G8X24_TYPELESS,
        DXGI_FORMAT_D32_FLOAT_S8X24_UINT,
        DXGI_FORMAT_R10G10B10A2_UNORM,
        DXGI_FORMAT_R16G16B16A16_FLOAT,
    ] {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 2,
            Height: 1,
            Format: format,
            ..Default::default()
        };
        assert_eq!(stage_means(&[0; 16], 16, &desc).unwrap(), None);
    }
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 1,
        Height: 1,
        Format: DXGI_FORMAT_R8G8B8A8_TYPELESS,
        ..Default::default()
    };
    assert_eq!(stage_means(&[0; 4], 4, &desc).unwrap(), None);
}

#[test]
fn aa_artifacts_accept_rgba_and_bgra_typeless_rows() {
    for format in [DXGI_FORMAT_R8G8B8A8_TYPELESS, DXGI_FORMAT_B8G8R8A8_TYPELESS] {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: 2,
            Height: 2,
            Format: format,
            ..Default::default()
        };
        for stage in [Stage::PreAa, Stage::PostAa] {
            let StageArtifact::Png(image) = stage_image(stage, &[0; 24], 12, &desc).unwrap() else {
                panic!("expected PNG");
            };
            assert_eq!((image.width(), image.height()), (2, 2));
            assert!(stage_image(stage, &[0; 19], 12, &desc).is_err());
        }
    }
}

#[test]
fn hdr_mean_retains_linear_values_and_black_half() {
    let one = (15u32 << 6) | ((15u32 << 6) << 11) | ((15u32 << 5) << 22);
    let mut bytes = one.to_le_bytes().to_vec();
    bytes.extend_from_slice(&[0; 4]);
    assert_eq!(
        split_mean(&bytes, 8, 2, 1, DXGI_FORMAT_R11G11B10_FLOAT).unwrap(),
        SplitMean {
            left: [1.0; 3],
            right: [0.0; 3],
        }
    );
    assert_eq!(decode_r11g11b10(1)[0], 2f64.powi(-20));
    assert!(decode_r11g11b10(31 << 6)[0].is_nan());
}
