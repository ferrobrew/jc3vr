// Extra view ambient occlusion: how much of the sky each point of a view is hidden from by what stands
// near it, as the engine's own pass finds it for the eyes (scalable ambient obscurance).
//
// Twenty-five taps on a spiral about the pixel, out to a disc whose radius in metres grows with the
// distance, each weighted by how far it rises above the surface and how near it is. The wide taps read
// the smaller levels of the depth.

cbuffer Occlusion : register(b0)
{
    // The half-widths of the view at unit distance, half the inverse of its vertical field of view in
    // radians, and the distance at which the far settings are reached and the occlusion has faded out.
    float2 Tangent;
    float Spread;
    float Range;
    // The disc's radius, the strength, the bias, and, in the first, the exponent.
    float4 Near;
    float4 Far;
    // The camera's axes in the world.
    float4 Right;
    float4 Up;
    float4 Forward;
    // The view's size in pixels.
    float2 Size;
    float2 Padding;
};

Texture2D<float> Depth : register(t0);
// World space normals, packed into zero to one.
Texture2D<float4> Normals : register(t1);
SamplerState Point : register(s0);

static const int TAPS = 25;
static const float TURNS = 7.0;
static const float TAU = 6.28318530718;

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

// The point of the scene at `uv`, right, up, and forward of the camera.
float3 point_at(float2 uv, float depth)
{
    return float3((uv.x * 2.0 - 1.0) * Tangent.x, (1.0 - uv.y * 2.0) * Tangent.y, 1.0) * depth;
}

float2 main(VSOut i) : SV_Target
{
    float depth = Depth.SampleLevel(Point, i.uv, 0.0);
    if (depth >= Range)
    {
        return float2(1.0, depth);
    }
    float3 here = point_at(i.uv, depth);
    float3 world = normalize(Normals.Load(int3(i.uv * Size, 0)).xyz * 2.0 - 1.0);
    float3 normal = float3(dot(world, Right.xyz), dot(world, Up.xyz), dot(world, Forward.xyz));

    float far = saturate(depth / Range);
    float radius = lerp(Near.x, Far.x, far);
    float strength = lerp(Near.y, Far.y, far);
    float bias = lerp(Near.z, Far.z, far);
    float reach = radius * Spread / depth;
    float turn = frac(dot(i.position.xy, float2(0.467944, -0.703648))) * TAU;

    float gathered = 0.0;
    [unroll]
    for (int tap = 0; tap < TAPS; tap++)
    {
        float along = (tap + 0.5) / TAPS;
        float2 direction;
        sincos(turn + along * TURNS * TAU, direction.y, direction.x);
        float2 uv = i.uv + direction * along * reach;
        float level = clamp(floor(log2(along * reach * 1000.0)) - 3.0, 0.0, 5.0);
        float3 to = point_at(uv, Depth.SampleLevel(Point, uv, level)) - here;
        float square = dot(to, to);
        float fade = max(radius * radius - square, 0.0);
        gathered += fade * fade * fade * max((dot(to, normal) - bias) / (square + 0.01), 0.0);
    }
    float square = radius * radius;
    float hidden = gathered * strength / (square * square * square) * (5.0 / TAPS);
    hidden *= saturate((Range - depth) / Range * 6.0);
    float open = saturate(1.0 - pow(max(hidden, 0.0), Near.w));
    return float2(open, depth);
}
