// Cabin screen pixel shader: the outside camera's picture and the frame around it, wherever nothing in the
// cabin is before the screen.
//
// The scene depth is reverse-Z with a finite far plane, so a device depth `z` is at view distance
// `B / (z + A)` for the projection's z row `(A, B)`. The dashboard the screen is set in is where the screen
// is, so the scene counts as before the screen only when it is nearer by more than a tolerance.

cbuffer Screen : register(b0)
{
    row_major float4x4 ViewProjection;
    row_major float4x4 PictureViewProjection;  // the picture's camera's, of a position relative to it
    float3 CentreFromEye;
    float Brightness;
    float3 Right;          // from the centre to the middle of the frame's right edge
    float DepthTolerance;  // metres
    float3 Up;             // from the centre to the middle of the frame's top edge
    float Window;          // 1 for a window, 0 for a flat picture
    float2 DepthScale;     // depth texels per target pixel
    float2 DepthZRow;      // the projection's z row (A, B)
    float2 DepthMax;       // the last depth texel
    float2 PictureShare;   // the share of the framed screen that is the picture
};

Texture2D Picture : register(t0);
Texture2D<float> SceneDepth : register(t1);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 q : TEXCOORD0;
};

// The frame, unlit as the picture is: dark metal, a little lighter towards the picture that lights it.
static const float3 FRAME_OUTER = float3(0.010, 0.011, 0.012);
static const float3 FRAME_INNER = float3(0.035, 0.037, 0.040);

float4 main(VSOut i) : SV_Target
{
    // Where the pixel is on the picture, which the frame lies beyond.
    float2 p = i.q / PictureShare;
    float3 fromEye = CentreFromEye + Right * i.q.x + Up * i.q.y;
    float inPicture = 1.0;
    float2 at = p;
    if (Window > 0.5)
    {
        // What the camera sees in the direction the eye looks through this point, however far away.
        float4 clip = mul(float4(fromEye, 0.0), PictureViewProjection);
        at = clip.xy / max(clip.w, 1e-4);
        inPicture = clip.w > 1e-4 && all(abs(at) <= 1.0) ? 1.0 : 0.0;
    }
    // Every derivative is taken before the discard, where all pixels of a quad are still running.
    float2 uv = float2(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5);
    float2 rim = max(fwidth(p), 1e-5);
    float2 across = ddx(uv);
    float2 down = ddy(uv);
    float2 edge = saturate((1.0 - abs(i.q)) / max(fwidth(i.q), 1e-5));
    float coverage = min(edge.x, edge.y);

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
    colour *= 0.25 * Brightness * inPicture;

    float2 beyond = saturate((abs(p) - 1.0) / rim);
    float framed = max(beyond.x, beyond.y);
    // How far out across the frame the pixel is, on the side it is on.
    float2 out2 = saturate((abs(i.q) - PictureShare) / max(1.0 - PictureShare, 1e-5));
    float3 metal = lerp(FRAME_INNER, FRAME_OUTER, max(out2.x, out2.y));
    return float4(lerp(colour, metal, framed), coverage);
}
