// Cabin room pixel shader: dark metal panels lit by the screen, wherever nothing in the room is before them.
//
// The scene depth is reverse-Z with a finite far plane, so a device depth `z` is at view distance
// `B / (z + A)` for the projection's z row `(A, B)`.

cbuffer Room : register(b0)
{
    row_major float4x4 ViewProjection;
    float3 CentreFromEye;
    float Base;           // the metal's own brightness
    float3 Right;         // from the centre to the middle of the right wall
    float Glow;           // how brightly the screen lights the metal
    float3 Up;            // of the ceiling
    float Pad0;
    float3 Back;          // of the wall behind the driver
    float Pad1;
    float3 ScreenAt;      // the screen's centre from the room's, along the axes above, metres
    float ScreenArea;     // square metres
    float2 DepthScale;    // depth texels per target pixel
    float2 DepthZRow;     // the projection's z row (A, B)
    float2 DepthMax;      // the last depth texel
    float2 Pad2;
};

Texture2D<float> SceneDepth : register(t0);

struct VSOut
{
    float4 position : SV_Position;
    float3 p : TEXCOORD0;
};

static const float3 METAL = float3(0.86, 0.94, 1.00);
static const float3 LIGHT = float3(0.80, 0.92, 1.00);
// The panels' size, and half the width of the seams between them, metres.
static const float PANEL = 0.4;
static const float SEAM = 0.004;

float4 main(VSOut i) : SV_Target
{
    float3 fromEye = CentreFromEye + Right * i.p.x + Up * i.p.y + Back * i.p.z;
    float wallDistance = mul(float4(fromEye, 1.0), ViewProjection).w;
    uint2 texel = (uint2)clamp(i.position.xy * DepthScale, 0.0, DepthMax);
    float sceneDistance = DepthZRow.y / (SceneDepth.Load(int3(texel, 0)) + DepthZRow.x);

    // The face is the axis the point is at the end of.
    float3 size = float3(length(Right), length(Up), length(Back));
    float3 at = i.p * size;
    float3 end = abs(i.p);
    float3 normal;
    float2 across;
    if (end.x >= end.y && end.x >= end.z) { normal = float3(-sign(i.p.x), 0.0, 0.0); across = at.zy; }
    else if (end.y >= end.z) { normal = float3(0.0, -sign(i.p.y), 0.0); across = at.xz; }
    else { normal = float3(0.0, 0.0, -sign(i.p.z)); across = at.xy; }

    // Light from the screen, which shines toward the back.
    float3 to = ScreenAt - at;
    float far2 = dot(to, to);
    float3 dir = to / sqrt(max(far2, 1e-6));
    float lit = saturate(dot(normal, dir)) * saturate(-dir.z) * ScreenArea / (far2 + ScreenArea);

    float2 seam = abs(frac(across / PANEL + 0.5) - 0.5) * PANEL;
    float edge = max(length(fwidth(at)), 1e-5);
    float groove = saturate((SEAM - min(seam.x, seam.y)) / edge + 0.5);
    float3 colour = METAL * Base * (1.0 - 0.6 * groove) + LIGHT * Glow * lit * (1.0 - 0.8 * groove);

    if (wallDistance > sceneDistance)
    {
        discard;
    }
    return float4(colour, 1.0);
}
