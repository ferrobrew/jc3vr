// Cabin screen pixel shader: the outside camera's picture, wherever nothing in the cabin is before the
// screen.
//
// The scene depth is reverse-Z with a finite far plane, so a device depth `z` is at view distance
// `B / (z + A)` for the projection's z row `(A, B)`. The dashboard the screen is set in is where the screen
// is, so the scene counts as before the screen only when it is nearer by more than a tolerance.

cbuffer Screen : register(b0)
{
    row_major float4x4 ViewProjection;
    float3 CentreFromEye;
    float Brightness;
    float3 Right;          // from the centre to the middle of the right edge
    float DepthTolerance;  // metres
    float3 Up;             // from the centre to the middle of the top edge
    float Padding;
    float2 DepthScale;     // depth texels per target pixel
    float2 DepthZRow;      // the projection's z row (A, B)
    float2 DepthMax;       // the last depth texel
    float2 Padding2;
};

Texture2D Picture : register(t0);
Texture2D<float> SceneDepth : register(t1);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 q : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target
{
    // Every derivative is taken before the discard, where all pixels of a quad are still running.
    float2 uv = float2(i.q.x * 0.5 + 0.5, 0.5 - i.q.y * 0.5);
    float2 across = ddx(uv);
    float2 down = ddy(uv);
    float2 edge = saturate((1.0 - abs(i.q)) / max(fwidth(i.q), 1e-5));
    float coverage = min(edge.x, edge.y);

    float3 fromEye = CentreFromEye + Right * i.q.x + Up * i.q.y;
    float screenDistance = mul(float4(fromEye, 1.0), ViewProjection).w;
    uint2 texel = (uint2)clamp(i.position.xy * DepthScale, 0.0, DepthMax);
    float sceneDistance = DepthZRow.y / (SceneDepth.Load(int3(texel, 0)) + DepthZRow.x);
    if (coverage <= 0.0 || screenDistance > sceneDistance + DepthTolerance)
    {
        discard;
    }

    // Four samples of the pixel's share of the picture, which can hold more than the eye's pixels do.
    float3 colour = Picture.SampleLevel(Linear, uv + 0.125 * across + 0.375 * down, 0.0).rgb
                  + Picture.SampleLevel(Linear, uv - 0.125 * across - 0.375 * down, 0.0).rgb
                  + Picture.SampleLevel(Linear, uv + 0.375 * across - 0.125 * down, 0.0).rgb
                  + Picture.SampleLevel(Linear, uv - 0.375 * across + 0.125 * down, 0.0).rgb;
    return float4(colour * 0.25 * Brightness, coverage);
}
