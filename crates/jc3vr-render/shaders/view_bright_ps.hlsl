// Extra view bright pass: the part of a view's lit scene that blooms, at half the view's size. The
// arithmetic is the engine's own bright pass.

cbuffer Bright : register(b0)
{
    // The part of the scene's target the view was drawn into, and the furthest a lookup may reach
    // without blending in what lies outside it, as shares of the target.
    float2 Corner;
    float2 Limit;
    float Exposure;
    float Threshold;
    float Contrast;
    float Padding;
};

Texture2D<float4> Scene : register(t0);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target
{
    float3 scene = Scene.SampleLevel(Linear, min(i.uv * Corner, Limit), 0.0).rgb;
    // A pixel that is not a number compares false, and would spread over the whole picture.
    scene = scene > 0.0 ? min(scene, 65504.0) : 0.0;
    float3 exposed = scene * Exposure;
    float above = dot(exposed, 1.0 / 3.0) - Threshold;
    float3 bright = pow(max(exposed * above, 0.0), Contrast);
    return float4(min(bright, 4094.0), 1.0);
}
