// Extra view ambient occlusion: one direction of the blur that takes out the taps' noise and stops at
// steps in the depth, as the engine's own does.

cbuffer Blur : register(b0)
{
    // One tap's step in the texture, and how sharply a step in the depth stops the blur.
    float2 Step;
    float Sharpness;
    float Padding;
};

// The occlusion, and the depth in metres.
Texture2D<float2> Occlusion : register(t0);
SamplerState Point : register(s0);

static const float WEIGHTS[5] = { 0.153170, 0.144893, 0.122649, 0.092902, 0.062970 };
// The depth the engine measures steps in, metres.
static const float DEPTH_RANGE = 2500.0;

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float2 main(VSOut i) : SV_Target
{
    float2 here = Occlusion.SampleLevel(Point, i.uv, 0.0);
    float key = saturate(here.y / DEPTH_RANGE);
    // Far away the taps close in and the steps matter less.
    float near = 1.0 - key * 0.666;
    near *= near;
    float2 step = Step * (near * 0.75 + 0.25);
    float sharpness = Sharpness * near;

    float sum = here.x * WEIGHTS[0];
    float total = WEIGHTS[0];
    [unroll]
    for (int tap = -4; tap <= 4; tap++)
    {
        if (tap != 0)
        {
            float2 there = Occlusion.SampleLevel(Point, i.uv + step * tap, 0.0);
            float apart = abs(saturate(there.y / DEPTH_RANGE) - key);
            float weight = max(1.0 - sharpness * apart, 0.0) * (0.3 + WEIGHTS[abs(tap)]);
            sum += there.x * weight;
            total += weight;
        }
    }
    return float2(sum / total, here.y);
}
