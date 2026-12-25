// Cabin screen pixel shader: the outside camera's picture as a monitor shows it, behind glass that faintly mirrors
// the cabin, and the frame around it, wherever nothing in the cabin is before the screen.
//
// The dashboard the screen is set in is where the screen is, so the scene counts as before the screen only when it is
// nearer by more than a tolerance.

#include "cabin.hlsli"

Texture2D Picture : register(t0);
Texture2D<float> SceneDepth : register(t1);
SamplerState Bilinear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 p : TEXCOORD0;
    nointerpolation float3 lamps[LAMPS] : LAMP;
};

// The frame's own light, dark metal, and the share of the picture's light it gives back at the picture's edge.
static const float3 FRAME_BASE = float3(0.00035, 0.00040, 0.00045);
static const float FRAME_GLOW = 0.05;

// The share of a screen pixel's side that is the gap to the next.
static const float GAP = 0.2;
// The eye's pixels across one of the screen's at which the gaps begin to show, and at which they show in full.
static const float2 GAP_SHOWS = float2(2.5, 6.0);

// How soft the edges of what the glass mirrors are, metres.
static const float MIRROR_SOFT = 0.03;

// How much of a line from zero to `x` is gaps, for gaps at the start of every unit.
float2 Gaps(float2 x) { return floor(x) * GAP + min(frac(x), GAP); }

uint Hash(uint x)
{
    x = x * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    return (x >> 22u) ^ x;
}

// Noise of a screen pixel, from -1 to 1, mostly near zero.
float3 Grain(int2 cell)
{
    uint hash = Hash(uint(cell.x) + Hash(uint(cell.y) + Hash(Seed)));
    float3 first = float3(hash & 1023u, (hash >> 10u) & 1023u, (hash >> 20u) & 1023u) / 1023.0;
    hash = Hash(hash);
    float3 second = float3(hash & 1023u, (hash >> 10u) & 1023u, (hash >> 20u) & 1023u) / 1023.0;
    float3 grain = first - second;
    // Mostly in brightness, and a little in colour.
    return lerp(grain.xxx, grain, 0.3);
}

// The light that comes from the cabin along `dir`, which leaves the glass at `at`.
float3 Mirrored(float3 at, float3 dir, float3 lamps[LAMPS])
{
    float3 way = abs(dir) < 1e-4 ? 1e-4 : dir;
    float3 to = (sign(way) * RoomHalf - at) / way;
    float nearest = min(to.x, min(to.y, to.z));
    float3 normal = to.x <= nearest ? float3(-sign(way.x), 0.0, 0.0)
                  : to.y <= nearest ? float3(0.0, -sign(way.y), 0.0)
                  : float3(0.0, 0.0, -sign(way.z));
    return Wall(at + way * max(nearest, 0.0), normal, MIRROR_SOFT, lamps);
}

// The light of the picture at `p`: its pixels, the grid between them, and what the glass adds.
float3 Shown(float2 p, float2 across, float2 down, float3 at, float3 lamps[LAMPS])
{
    float2 uv = float2(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    float2 pixels = 2.0 * float2(length(ScreenRight), length(ScreenUp)) / PixelSize;
    float2 cell = uv * pixels;
    float2 wide = max((abs(across) + abs(down)) * pixels, 1e-4);
    float close = smoothstep(GAP_SHOWS.x, GAP_SHOWS.y, 1.0 / max(wide.x, wide.y));

    // Four samples of the eye's pixel's share of the picture, which can hold more than the eye's pixels do. Close to,
    // of the screen's own pixel, which is one colour all over.
    float2 middle = lerp(uv, (floor(cell) + 0.5) / pixels, close);
    across = lerp(across, float2(1.0 / pixels.x, 0.0), close);
    down = lerp(down, float2(0.0, 1.0 / pixels.y), close);
    float3 colour = Picture.SampleLevel(Bilinear, middle + 0.125 * across + 0.375 * down, 0.0).rgb
                  + Picture.SampleLevel(Bilinear, middle - 0.125 * across - 0.375 * down, 0.0).rgb
                  + Picture.SampleLevel(Bilinear, middle + 0.375 * across - 0.125 * down, 0.0).rgb
                  + Picture.SampleLevel(Bilinear, middle - 0.375 * across + 0.125 * down, 0.0).rgb;
    colour *= 0.25;
    // The noise fades where the eye's pixels are too coarse for it.
    colour += Grain(int2(floor(cell))) * (Noise * saturate(1.0 / max(wide.x, wide.y)));

    float3 light = Linear(colour) * Brightness * (1.0 - EdgeDarkening * 0.5 * dot(p, p));
    light = lerp(BlackLevel, 1.0, light);

    // The rest of each pixel makes up for its gaps, so the picture is as bright from everywhere.
    float2 gap = (Gaps(cell + 0.5 * wide) - Gaps(cell - 0.5 * wide)) / wide;
    float open = (1.0 - gap.x) * (1.0 - gap.y);
    float mean = (1.0 - GAP) * (1.0 - GAP);
    float dark = PixelGrid * close;
    light *= lerp(1.0, open, dark) / lerp(1.0, mean, dark);

    if (Reflectance > 0.0)
    {
        float3 facing = normalize(cross(ScreenRight, ScreenUp));
        float3 fromEye = FromEye(at);
        float3 look = normalize(float3(dot(fromEye, Right), dot(fromEye, Up), dot(fromEye, Back)));
        float3 dir = reflect(look, facing);
        float slant = 1.0 - saturate(dot(dir, facing));
        light += (Reflectance + (1.0 - Reflectance) * pow(slant, 5.0)) * Mirrored(at, dir, lamps);
    }
    return light;
}

// The light of the frame at `p`: lit by the part of the picture nearest to it, less so further out.
float3 FrameAt(float2 p, float3 lamps[LAMPS])
{
    float2 q = saturate(float2(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5)) * float2(LAMPS_ACROSS, LAMPS_DOWN) - 0.5;
    float3 near = 0.0;
    [unroll]
    for (uint lamp = 0; lamp < LAMPS; ++lamp)
    {
        float2 off = abs(clamp(q, 0.0, float2(LAMPS_ACROSS, LAMPS_DOWN) - 1.0)
                         - float2(lamp % LAMPS_ACROSS, lamp / LAMPS_ACROSS));
        near += lamps[lamp] * saturate(1.0 - off.x) * saturate(1.0 - off.y);
    }
    float2 out2 = saturate((abs(p) - 1.0) / max(Framed - 1.0, 1e-5));
    float inner = 1.0 - max(out2.x, out2.y);
    return FRAME_BASE + near * (FRAME_GLOW * inner * inner);
}

float4 main(VSOut i) : SV_Target
{
    // Every derivative is taken before the discard, where all pixels of a quad are still running.
    float2 rim = max(fwidth(i.p), 1e-5);
    float2 across = ddx(i.p) * float2(0.5, -0.5);
    float2 down = ddy(i.p) * float2(0.5, -0.5);
    float2 edge = saturate((Framed - abs(i.p)) / rim);
    float coverage = min(edge.x, edge.y);

    float3 at = ScreenAt + ScreenRight * i.p.x + ScreenUp * i.p.y;
    float screenDistance = mul(float4(FromEye(at), 1.0), ViewProjection).w;
    if (coverage <= 0.0 || screenDistance > SceneDistance(SceneDepth, i.position.xy) + DepthTolerance)
    {
        discard;
    }

    float2 beyond = saturate((abs(i.p) - 1.0) / rim);
    float framed = max(beyond.x, beyond.y);
    float3 light = lerp(Shown(i.p, across, down, at, i.lamps), FrameAt(i.p, i.lamps), framed);
    return float4(Encoded(light), coverage);
}