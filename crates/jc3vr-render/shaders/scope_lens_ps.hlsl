// Scope lens pixel shader: what an eye sees in a telescope's eyepiece, resampled from the scope's own
// view of the world, or from the eye's image while there is none.
//
// A telescope turns each direction in front of it into a beam of parallel light, at that direction's
// angle off the axis times the zoom. So what the eye sees at a point of the lens depends on the
// direction it looks through the point in, not on the point: the scene point is found along that
// direction, at its tangents off the sight line over the zoom. As the eye moves aside, the picture
// slides behind the glass and the crosshair, at the sight line itself, stays on the target.
//
// The scene point is taken at the focus distance, relative to the source's camera, and projected into
// the source's image. Outside that image, or behind that camera, the lens is black. It is black too
// where the eye's line to the lens misses the exit pupil (`ExitPupil`), a disc fixed in the air behind
// the lens: that draws the crescent of an eye off the axis, and the spot of light an eye at arm's
// length sees. The rim darkens from `VignetteStart` of the radius.
//
// What the scene has before the lens covers it, as the mask says (scope_lens_mask_ps).

cbuffer Lens : register(b0)
{
    row_major float4x4 ViewProjection;
    row_major float4x4 SourceViewProjection;
    float3 EyepieceFromEye;
    float Radius;
    float3 Right;
    float Zoom;
    float3 Up;
    float Focus;
    float3 Direction;
    float VignetteStart;
    float3 EyepieceFromSource;
    float Reticle;
    float PupilRadius;
    float PupilShare;
    float2 Padding;
};

cbuffer Mask : register(b1)
{
    float2 MaskOrigin;     // the mask's top-left corner, pixels of the eye's target
    float2 DepthScale;
    float2 DepthZRow;
    float2 DepthMax;
    float DepthTolerance;
    float Masked;          // 1 when the lens has a mask
    float2 MaskPadding;
};

Texture2D<float4> Source : register(t0);
Texture2D<float> Clear : register(t1);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 q : TEXCOORD0;
};

// Half the crosshair's width, a tangent as the eye sees it.
static const float RETICLE_WIDTH = 0.0016;
// The share of the exit pupil's radius over which its edge darkens.
static const float PUPIL_EDGE = 0.25;

float4 main(VSOut i) : SV_Target
{
    float3 fromEye = EyepieceFromEye + (Right * i.q.x + Up * i.q.y) * Radius;
    // The direction the eye looks through this point in, as tangents off the sight line.
    float2 seen = float2(dot(fromEye, Right), dot(fromEye, Up)) / max(dot(fromEye, Direction), 1e-4);

    // Every derivative is taken before the discard, where all pixels of a quad are still running.
    float r = length(i.q);
    float edge = max(fwidth(r), 1e-4);
    float2 aa = max(fwidth(seen), 1e-6);
    float coverage = saturate((1.0 - r) / edge);
    if (Masked > 0.5)
    {
        coverage *= Clear.Load(int3(int2(i.position.xy - MaskOrigin), 0));
    }
    if (coverage <= 0.0)
    {
        discard;
    }

    float3 direction = normalize(Direction + (Right * seen.x + Up * seen.y) / Zoom);
    float3 p = EyepieceFromSource + direction * Focus;
    float4 clip = mul(float4(p, 1.0), SourceViewProjection);
    float3 color = float3(0.0, 0.0, 0.0);
    if (clip.w > 1e-4)
    {
        float2 ndc = clip.xy / clip.w;
        float2 uv = float2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        if (all(uv >= 0.0) && all(uv <= 1.0))
        {
            color = Source.SampleLevel(Linear, uv, 0.0).rgb;
        }
    }

    if (Reticle > 0.5)
    {
        float2 bars = 1.0 - saturate((abs(seen) - RETICLE_WIDTH) / aa);
        color *= 1.0 - max(bars.x, bars.y);
    }

    // Where the eye's line to this point crosses the exit pupil's plane, off its centre. The share is
    // past one for an eye nearer the lens than the pupil.
    float2 eye = -float2(dot(EyepieceFromEye, Right), dot(EyepieceFromEye, Up));
    float2 crossing = eye * PupilShare + i.q * Radius * (1.0 - PupilShare);
    color *= 1.0 - smoothstep(PupilRadius * (1.0 - PUPIL_EDGE), PupilRadius, length(crossing));
    color *= 1.0 - smoothstep(VignetteStart, 1.0, r);

    return float4(color, coverage);
}
