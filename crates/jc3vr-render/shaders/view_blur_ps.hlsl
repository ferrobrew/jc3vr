// Extra view blur: one direction of a blur over seventeen texels in nine lookups, whose weights are the
// caller's. With no reach it copies, and halves a picture into a target half its size.

cbuffer Blur : register(b0)
{
    // One texel along the blur, as a share of the source.
    float2 Step;
    // The weight of the texel itself.
    float Centre;
    float Padding;
    // The distance in texels and the weight of the lookups to either side, in xy.
    float4 Taps[4];
};

Texture2D<float4> Source : register(t0);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target
{
    float3 sum = Source.SampleLevel(Linear, i.uv, 0.0).rgb * Centre;
    [unroll]
    for (uint tap = 0; tap < 4; ++tap)
    {
        float2 reach = Step * Taps[tap].x;
        sum += Taps[tap].y
            * (Source.SampleLevel(Linear, i.uv - reach, 0.0).rgb
                + Source.SampleLevel(Linear, i.uv + reach, 0.0).rgb);
    }
    return float4(sum, 1.0);
}
