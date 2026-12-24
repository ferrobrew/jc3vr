// Extra view meter: the brightness of a view's finished picture and of the lit scene it was made from, in a
// small image the exposure is taken from. Brightness is the mean of the channels, which is what the engine
// meters the eyes by.

cbuffer Meter : register(b0)
{
    // The share of the scene's target the view covers, and the farthest place in it a sample may take
    // without reaching what is beside it.
    float2 Corner;
    float2 Limit;
};

// The picture, encoded for display.
Texture2D<float4> Picture : register(t0);
Texture2D<float4> Scene : register(t1);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float3 decode(float3 encoded)
{
    return encoded <= 0.04045 ? encoded / 12.92 : pow((encoded + 0.055) / 1.055, 2.4);
}

float2 brightness(float2 uv)
{
    float3 picture = decode(Picture.SampleLevel(Linear, uv, 0.0).rgb);
    float3 scene = Scene.SampleLevel(Linear, min(uv * Corner, Limit), 0.0).rgb;
    // A pixel that is not a number compares false and counts as black.
    scene = scene > 0.0 ? min(scene, 65504.0) : 0.0;
    return float2(dot(picture, 1.0 / 3.0), dot(scene, 1.0 / 3.0));
}

float2 main(VSOut i) : SV_Target
{
    float2 reach = 0.25 * float2(ddx(i.uv.x), ddy(i.uv.y));
    float2 sum = brightness(i.uv + reach) + brightness(i.uv - reach);
    reach.y = -reach.y;
    sum += brightness(i.uv + reach) + brightness(i.uv - reach);
    return sum * 0.25;
}
