// Extra view reflections from the eyes: what the eyes' reflections, drawn earlier in the frame, hold for
// each surface of a view. A view with a narrow field misses most of what its surfaces mirror, and the eyes
// see much more of it.

struct Eye
{
    // The X, Y, and W rows that take a place in the world, from the view's camera, to clip space over the
    // eyes' whole target.
    float4 x;
    float4 y;
    float4 w;
    // The part of that clip space across which the eye's own picture lies.
    float2 across;
    float2 padding;
};

cbuffer Eyes : register(b0)
{
    // The half-widths of the view at unit distance.
    float2 Tangent;
    // The distance a depth of one stands for.
    float Far;
    // How much nearer or further than the surface what the eye sees at its place may be, as a share of the
    // distance.
    float Match;
    // The camera's axes in the world.
    float4 Right;
    float4 Up;
    float4 Forward;
    Eye Each[2];
};

Texture2D<float> Distance : register(t0);
Texture2D<float4> Light : register(t1);
Texture2D<float> Weight : register(t2);
Texture2D<float> EyeDepth : register(t3);
SamplerState Point : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

float4 main(VSOut i) : SV_Target
{
    float distance = Distance.Load(int3(i.position.xy, 0));
    if (distance >= Far)
    {
        return 0.0;
    }
    float2 across = float2(i.uv.x * 2.0 - 1.0, 1.0 - i.uv.y * 2.0) * Tangent * distance;
    float4 place = float4(Right.xyz * across.x + Up.xyz * across.y + Forward.xyz * distance, 1.0);
    for (int eye = 0; eye < 2; ++eye)
    {
        float w = dot(Each[eye].w, place);
        if (w <= 0.0)
        {
            continue;
        }
        float2 ndc = float2(dot(Each[eye].x, place), dot(Each[eye].y, place)) / w;
        if (ndc.x < Each[eye].across.x || ndc.x > Each[eye].across.y || abs(ndc.y) > 1.0)
        {
            continue;
        }
        float2 uv = float2(ndc.x, -ndc.y) * 0.5 + 0.5;
        float seen = EyeDepth.SampleLevel(Point, uv, 0.0) * Far;
        if (abs(seen - w) > w * Match)
        {
            continue;
        }
        float4 found = float4(
            Light.SampleLevel(Point, uv, 0.0).rgb, Weight.SampleLevel(Point, uv, 0.0));
        return all(found >= 0.0) ? min(found, 65504.0) : 0.0;
    }
    return 0.0;
}
