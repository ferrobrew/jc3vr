// Extra view resolve: the lit scene in the corner a view was drawn into, exposed, tone mapped, and
// graded as the engine's composite does the eyes', and encoded for display.
//
// The engine's final buffer holds display-encoded values in a format without the encoding, and
// whatever shows a view's image reads it as it reads the eyes', so the encoding is applied here.

// The constants the engine's composite drew the eyes with, copied whole. Its rows:
//   1: the white scale in xyz
//   2: the exposure in x
//   3: the weights of the bloom, of the secondary bloom, and of the latter where the lens is dirty in xyz
//   10, 11: the operator's parameters
//   12: the scale and offset of the graded colour in xy
cbuffer Composite : register(b0)
{
    float4 Engine[17];
};

cbuffer View : register(b1)
{
    // 0 is Reinhard over luminance, 1 the filmic curve, and 2 the photographic exponential, as the
    // engine numbers them.
    uint Operator;
    // Whether the engine's grading table is bound.
    uint Graded;
    // Whether the view's bloom is bound.
    uint Blooms;
    // The view's own exposure, or zero to take the eyes'.
    float OwnExposure;
};

Texture2D<float4> Scene : register(t0);
Texture3D<float4> Grading : register(t1);
Texture2D<float4> Bloom : register(t2);
Texture2D<float4> SecondaryBloom : register(t3);
// Black where the lens is clean, and all over when the engine has none.
Texture2D<float4> LensDirt : register(t4);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float3 tone_map(float3 color)
{
    float4 p = Engine[10];
    if (Operator == 1)
    {
        float2 q = Engine[11].xy;
        float3 numerator = color * (color * p.x + p.y * p.z) + p.w * q.x;
        float3 denominator = color * (color * p.x + p.y) + p.w * q.y;
        return numerator / denominator - q.x / q.y;
    }
    if (Operator == 2)
    {
        return 1.0 - exp2(-color * p.x);
    }
    float luminance = max(dot(color, float3(0.2125, 0.7154, 0.0721)), 1e-4);
    return color * (1.0 + luminance / (p.x * p.x)) / (1.0 + luminance);
}

float3 encode(float3 color)
{
    float3 low = color * 12.92;
    float3 high = 1.055 * pow(max(color, 0.0031308), 1.0 / 2.4) - 0.055;
    return color <= 0.0031308 ? low : high;
}

float4 main(VSOut i) : SV_Target
{
    // The corner starts at the target's origin, so the pixels line up one to one. A pixel that is not
    // a number compares false and turns black.
    float3 scene = Scene.Load(int3(i.position.xy, 0)).rgb;
    scene = scene > 0.0 ? min(scene, 65504.0) : 0.0;

    float3 light = scene * (OwnExposure > 0.0 ? OwnExposure : Engine[2].x);
    if (Blooms != 0)
    {
        light += Bloom.SampleLevel(Linear, i.uv, 0.0).rgb * Engine[3].x;
        float3 dirt = LensDirt.SampleLevel(Linear, i.uv, 0.0).rgb;
        light += SecondaryBloom.SampleLevel(Linear, i.uv, 0.0).rgb * (Engine[3].y + dirt * Engine[3].z);
    }
    float3 mapped = tone_map(light) * Engine[1].xyz;
    // The grading table is indexed by the square root of the mapped colour and holds the same.
    float3 root = min(sqrt(max(mapped, 0.0)), 1.0);
    if (Graded != 0)
    {
        root = Grading.SampleLevel(Linear, root * (31.0 / 32.0) + 0.5 / 32.0, 0.0).rgb;
    }
    float3 display = saturate(root * root * Engine[12].x + Engine[12].y);
    return float4(encode(display), 1.0);
}
