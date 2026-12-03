use std::path::PathBuf;

use jc3vr_render::image_writer::Image;
use serde::Serialize;

use crate::harness::stages::{WaterInputSlot, aa, lake_projection, velocity, water_inputs};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Stage {
    GeometryDepth,
    PatchDepthOwners,
    DomainCameraSubmission,
    SecondCameraSubmission,
    BeforePatchDrawDepth,
    BeforePatchDrawAlbedo,
    AfterPatchDrawDepth,
    AfterPatchDrawAlbedo,
    BeforeTessPatchDepth,
    BeforeTessPatchAlbedo,
    AfterTessPatchDepth,
    AfterTessPatchAlbedo,
    BeforeZPassDepth,
    AfterZPassDepth,
    AfterZVelocityDepth,
    VelocityTrace,
    BarkColorTrace,
    AfterBaseNearDepth,
    AfterTessFarDepth,
    AfterBaseFarDepth,
    AfterTessColorDepth,
    AfterBaseColorDepth,
    AfterApplyNearDetailedDepth,
    AfterApplyNearDepth,
    BeforeDynamicModelsDepth,
    AfterDynamicModelsDepth,
    AfterStaticModelsDepth,
    AfterOpaqueVegetationDepth,
    AfterForestDepth,
    AfterFinsDepth,
    AfterGroupDepth,
    AfterGroup2Depth,
    IntervalTrace,
    TerrainSources,
    BaseSources,

    BeforeNearPatchDepth,
    AfterNearPatchDepth,
    BeforeNearPatchAlbedo,
    AfterNearPatchAlbedo,
    #[serde(rename = "gbuffer0")]
    GBuffer0,
    #[serde(rename = "gbuffer1")]
    GBuffer1,
    #[serde(rename = "gbuffer2")]
    GBuffer2,
    #[serde(rename = "gbuffer3")]
    GBuffer3,
    /// The velocity buffer the depth-and-velocity pass writes, as the G-buffer fill leaves it.
    Velocity,
    MainColor,
    AfterApplyClouds,
    BeforeFogVolumeApply,
    AfterFogVolumeApply,
    FogInput,
    FogGenDepth,
    FogGenerated,
    FogLocalUv,
    PreAtmosphere,
    PostAtmosphere,
    PostResolve,
    PreSunColor,
    PreSunDepth,
    SunDepthClipTreatment,
    PostSun,
    WaterBefore,
    WaterAfterLeft,
    WaterAfterRight,
    WaterDepthBefore,
    WaterDepthAfterLeft,
    WaterDepthAfterRight,
    WaterReflectionTreatment,
    WaterInputReflection,
    WaterInputReflectionAlpha,
    WaterInputStaticReflection,
    WaterInputRefraction,
    WaterInputRefractionDepth,
    LakeSampleUv,
    LakeSampleDepth,
    LakeSampleColor,
    LakeSamplePlanar,
    LakeResponseColor,
    LakeResponseUv,
    LakeResponseTint,
    LakeResponseOutput,
    ResolveHalfSamples,
    ResolveShadowTerms,
    ResolveShadowTap,
    ResolveFullSamples,
    ProxyNativeObserved,
    ProxyEyeApplied,
    SsrGridNative,
    SsrGridPhysical,
    SsrVetoPacked,
    SsrVetoNative,
    SsrMarchNative,
    SsrMarchPacked,
    SsrPrepDepth,
    SsrPrepNormal,
    SsrPrepPlane,
    SsrPrepScene,
    SsrHistoryUv,
    SsrHistorySample,
    SsrHistorySource,
    SsrHistoryNative,
    SsrHistoryPhysical,
    SsrRayInput,
    SsrRayNormal,
    SsrRaySegment,
    SsrRayWorld,
    SsrRayMarch,
    SsrRayMask,
    SsrRayColor,
    SsrRayAlpha,
    SsrBlurColor,
    SsrBlurAlpha,
    ResolveWorld,
    ResolveView,
    LakeResponseAir,
    LakeGradientSample,
    LakeGradientUv,
    LakeGradientCoarseX,
    LakeGradientCoarseY,
    LakeGradientFineX,
    LakeGradientFineY,
    #[serde(rename = "lake_wave_samples_7_8")]
    LakeWaveSamples78,
    #[serde(rename = "lake_wave_samples_9_10")]
    LakeWaveSamples910,
    #[serde(rename = "lake_wave_uv_7_8")]
    LakeWaveUv78,
    #[serde(rename = "lake_wave_uv_9_10")]
    LakeWaveUv910,
    LakeWaveWeights,
    LakeWaveCombined,
    LakeNormalMesh,
    LakeNormalMixed,
    LakeDisplacementDepth,
    LakeDisplacementSurface,
    LakeLightingBase,
    LakeLightingMixed,
    LakeLightingLit,
    LakeLightingOutput,
    WaterInputWave0,
    WaterInputWave1,
    WaterInputWave2,
    WaterInputWave3,
    WaterInputAmbientOcclusion,

    DofEdgeLocal,
    AaWeights,
    DofScene,
    DofComposite,
    DofReturned,
    PreAa,
    PostAa,
}

impl Stage {
    pub(crate) fn is_hdr(self) -> bool {
        matches!(
            self,
            Self::MainColor
                | Self::DofScene
                | Self::AfterApplyClouds
                | Self::BeforeFogVolumeApply
                | Self::AfterFogVolumeApply
                | Self::PreAtmosphere
                | Self::PostAtmosphere
                | Self::PostResolve
                | Self::PreSunColor
                | Self::PostSun
                | Self::WaterBefore
                | Self::WaterAfterLeft
                | Self::WaterAfterRight
        )
    }
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct StageRecord {
    pub frame: i64,
    pub stage: Stage,
    pub eye: usize,
    pub source: Option<Source>,
    pub viewports: Vec<Viewport>,
    pub scissors: Vec<Scissor>,
    pub(crate) scissor_enabled: Option<bool>,
    pub means: Option<SplitMean>,
    pub png: Option<PathBuf>,
    pub raw: Option<PathBuf>,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) water_input: Option<WaterInputMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) aa: Option<aa::Observation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sun_input: Option<SunInputMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub velocity: Option<velocity::Evidence>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SunInputMetadata {
    pub(crate) capture_id: String,
    pub view: usize,
    pub resource: usize,
    pub(crate) view_format: Option<i32>,
    pub(crate) view_dimension: Option<i32>,
    pub mip: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct WaterInputMetadata {
    pub(crate) capture_id: String,
    pub slot: WaterInputSlot,
    pub(crate) shader_slot: u32,
    pub(crate) treatment_draws: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projection: Option<lake_projection::LakeProjection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sampler: Option<[i32; 5]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) wave_footprint: Option<water_inputs::WaveFootprint>,
    pub pixel_shader: usize,
    pub shader_identity: jc3vr_render::stereo::single_pass::shader_identity::IdentityResult,
    pub draw_index: usize,
    pub tessellated: bool,
    pub(crate) tess_index: Option<usize>,
    pub(crate) view_format: Option<i32>,
    pub(crate) view_dimension: Option<i32>,
    pub(crate) most_detailed_mip: Option<u32>,
    pub(crate) mip_levels: Option<u32>,
    pub resource: Option<usize>,
    pub(crate) resource_format: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Source {
    pub width: u32,
    pub height: u32,
    pub format: String,
    pub(crate) format_id: i32,
    pub(crate) bytes_per_pixel: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub(crate) min_depth: f32,
    pub(crate) max_depth: f32,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct Scissor {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// RGB means over every pixel in each horizontal half, excluding row padding and alpha.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct SplitMean {
    pub left: [f64; 3],
    pub right: [f64; 3],
}

pub(crate) struct StageImage {
    pub record: usize,
    pub artifact: StageArtifact,
}

pub(crate) enum StageArtifact {
    Png(Image),
    Raw(Vec<u8>),
}
