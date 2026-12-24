// Extra view reflection blur: one direction of the engine's blur, which is as wide as the surface is rough.

cbuffer Blur : register(b0)
{
    // One texel along the blur, as a share of the source.
    float2 Step;
    // The gloss a wet surface has at least.
    float Wet;
    float LeastGloss;
    float Far;
    float3 Padding;
};

Texture2D<float4> Reflection : register(t0);
Texture2D<float4> Surfaces : register(t1);
Texture2D<float> Distance : register(t2);
SamplerState Point : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

struct Reflected
{
    // The reflected light, already weighted, and the weight, which the engine keeps in a target apart.
    float4 light : SV_Target0;
    float weight : SV_Target1;
};

Reflected main(VSOut i)
{
    float gloss = Surfaces.SampleLevel(Point, i.uv, 0.0).w;
    float distance = Distance.SampleLevel(Point, i.uv, 0.0);
    int reach = gloss < LeastGloss ? 0 : 6 - min(int(saturate(max(gloss, Wet)) * 6.0), 5);
    float4 sum = 0.0;
    float weights = 0.0;
    [loop]
    for (int tap = -reach; tap <= reach; ++tap)
    {
        float2 uv = i.uv + Step * tap;
        float apart = abs(Distance.SampleLevel(Point, uv, 0.0) - distance) / max(Far, 1.0);
        float weight = max(1.0 - 0.9 * apart, 0.0);
        sum += Reflection.SampleLevel(Point, uv, 0.0) * weight;
        weights += weight;
    }
    Reflected reflected;
    reflected.light = sum / max(weights, 1e-5);
    reflected.weight = reflected.light.a;
    return reflected;
}
