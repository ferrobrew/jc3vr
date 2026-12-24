// Scope lens mask pixel shader: 1 where an eye's view of the lens is clear and 0 where something in the
// scene is before it, drawn over the lens's square (scope_lens_vs) into a target of the square's own.
//
// The scene depth is reverse-Z with a finite far plane, so a device depth `z` is at view distance
// `B / (z + A)` for the projection's z row `(A, B)`. The gun's own glass is where the lens is, so the
// scene counts as before the lens only when it is nearer by more than a tolerance.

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
    float2 DepthScale;     // depth texels per target pixel
    float2 DepthZRow;      // the projection's z row (A, B)
    float2 DepthMax;       // the last depth texel
    float DepthTolerance;  // metres
    float Masked;
    float2 MaskPadding;
};

Texture2D<float> SceneDepth : register(t1);

struct VSOut
{
    float4 position : SV_Position;
    float2 q : TEXCOORD0;
};

float main(VSOut i) : SV_Target
{
    float3 fromEye = EyepieceFromEye + (Right * i.q.x + Up * i.q.y) * Radius;
    float lensDistance = mul(float4(fromEye, 1.0), ViewProjection).w;
    uint2 texel = (uint2)clamp((i.position.xy + MaskOrigin) * DepthScale, 0.0, DepthMax);
    float sceneDistance = DepthZRow.y / (SceneDepth.Load(int3(texel, 0)) + DepthZRow.x);
    return lensDistance <= sceneDistance + DepthTolerance ? 1.0 : 0.0;
}
