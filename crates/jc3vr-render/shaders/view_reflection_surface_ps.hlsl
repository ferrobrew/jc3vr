// Extra view reflecting surfaces: what a view's reflections start from, at half its size. The planes the
// game lays over water stand in for the ground below them, as in the engine's own pass.

cbuffer Surface : register(b0)
{
    // The part of the engine's targets the view was drawn into.
    float2 Corner;
    // The distance is one over the reverse-Z depth times `Scale`, plus `Bias`.
    float Scale;
    float Bias;
    // Which way the surface of water faces: up, or down when the camera is below it.
    float WaterUp;
    float3 Padding;
};

Texture2D<float> Distance : register(t0);
// World space normals, packed into zero to one.
Texture2D<float4> Normals : register(t1);
Texture2D<float4> Gloss : register(t2);
Texture2D<float> WaterDepth : register(t3);
SamplerState Point : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

struct Reflecting
{
    // The world space normal, and how glossy the surface is.
    float4 normal : SV_Target0;
    float distance : SV_Target1;
};

Reflecting main(VSOut i)
{
    Reflecting surface;
    surface.distance = Distance.SampleLevel(Point, i.uv, 0.0);
    float2 place = i.uv * Corner;
    float water = WaterDepth.SampleLevel(Point, place, 0.0);
    float to_water = 1.0 / (water * Scale + Bias);
    if (water > 0.0 && to_water < surface.distance)
    {
        surface.normal = float4(0.0, WaterUp, 0.0, 1.0);
        surface.distance = to_water;
        return surface;
    }
    float3 normal = Normals.SampleLevel(Point, place, 0.0).xyz * 2.0 - 1.0;
    surface.normal = float4(normalize(normal), Gloss.SampleLevel(Point, place, 0.0).x);
    return surface;
}
