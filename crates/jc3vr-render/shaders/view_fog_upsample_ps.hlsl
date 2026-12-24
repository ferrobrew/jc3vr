// Extra view fog upsample: the fog gathered at a low resolution, spread over the view's corner of the
// target the engine adds to the scene. As in the engine's pass, each pixel takes the fog of the nine texels
// about it that lie at its own distance. The engine's reads past the first row and column wrap around to
// the last, so these stop at the corner's edge.

cbuffer Upsample : register(b0)
{
    // The view's corner of the fog, in whole texels, and that corner's exact size.
    int2 Last;
    float2 Size;
    // How sharply the fog stops at a step in the depth.
    float Sharpness;
    float3 Padding;
};

Texture2D<float4> Fog : register(t0);
Texture2D<float> Distance : register(t1);
SamplerState Point : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target
{
    float distance = Distance.SampleLevel(Point, i.uv, 0.0);
    int2 middle = int2(i.uv * Size);
    float4 sum = 0.0;
    float weights = 0.0;
    float4 nearest = 0.0;
    float nearest_apart = 1e30;
    for (int y = -1; y <= 1; ++y)
    {
        for (int x = -1; x <= 1; ++x)
        {
            int2 texel = clamp(middle + int2(x, y), 0, Last);
            float there = Distance.SampleLevel(Point, (texel + 0.5) / Size, 0.0);
            float4 fog = Fog.Load(int3(texel, 0));
            float apart = abs(there / distance - 1.0);
            float weight = saturate(1.0 - Sharpness * apart);
            sum += fog * weight;
            weights += weight;
            // Where nothing about the pixel lies at its distance, the texel closest to it stands in.
            if (apart < nearest_apart)
            {
                nearest_apart = apart;
                nearest = fog;
            }
        }
    }
    return weights > 0.001 ? sum / weights : nearest;
}
