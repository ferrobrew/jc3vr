// Extra view ambient occlusion: the result, with that of the volumes the game places under and around
// models, for the lighting. Only the alpha is written, multiplied onto what the surfaces wrote there.

cbuffer Apply : register(b0)
{
    // The part of the volumes' texture the view was drawn into.
    float2 VolumeScale;
    float2 Padding;
};

Texture2D<float2> Occlusion : register(t0);
Texture2D<float4> Volumes : register(t1);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target
{
    float open = Occlusion.SampleLevel(Linear, i.uv, 0.0).x;
    return open * Volumes.SampleLevel(Linear, i.uv * VolumeScale, 0.0).x;
}
