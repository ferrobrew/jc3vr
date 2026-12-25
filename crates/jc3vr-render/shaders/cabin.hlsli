// What the cabin's shaders share: where the room and its screen are, and how the screen's picture and a small lamp
// light the room.
//
// Places are in the room's own space, metres from its centre: +X right, +Y up, and +Z toward the wall behind the
// driver. Light is linear, as a share of white, until `Encoded` makes a colour of it.

cbuffer Cabin : register(b0)
{
    row_major float4x4 ViewProjection;  // of a position relative to the eye
    float3 CentreFromEye;    // the room's centre
    float RoomBase;          // the walls' own brightness
    float3 Right;            // the room's axes, unit length
    float RoomGlow;          // the share of the screen's light the walls give back
    float3 Up;
    float RoomBounce;        // the share of the screen's light that the driver and the wall behind him throw back
    float3 Back;
    float BlackLevel;        // the light of a black pixel
    float3 RoomHalf;         // half the room's size
    float Reflectance;       // of the glass, seen straight on
    float3 ScreenAt;         // the picture's centre
    float EdgeDarkening;     // the share of light the picture's corners lack
    float3 ScreenRight;      // from it to the middle of the picture's right edge
    float PixelGrid;         // the share of light the gaps between the screen's pixels lack
    float3 ScreenUp;         // and of its top edge
    float PixelSize;         // the side of one of the screen's pixels
    float Noise;             // the camera's noise, as a share of the display's range
    float RoomLamp;          // the light of the lamp on the wall behind the driver
    float Brightness;        // what the picture is multiplied by
    float DepthTolerance;    // how much nearer than the screen the scene must be to cover it
    float2 DepthScale;       // depth texels per target pixel
    float2 DepthZRow;        // the projection's z row (A, B)
    float2 DepthMax;         // the last depth texel
    float2 Framed;           // how far the frame's outer edge is out, in halves of the picture
    uint Seed;               // of the frame's noise
    float3 Pad;
};

// The picture's colour is taken in this many parts, each of which lights the cabin as a lamp of its own.
#define LAMPS_ACROSS 3
#define LAMPS_DOWN 2
#define LAMPS (LAMPS_ACROSS * LAMPS_DOWN)

static const float PI = 3.14159265;

static const float3 METAL = float3(0.90, 0.96, 1.00);

// The panels' size, and half the width of the seams between them, metres.
static const float PANEL = 0.4;
static const float SEAM = 0.004;

// The lamp on the wall behind the driver: where it is, as a share of the way to the wall's edges, half its size,
// how far its housing reaches beyond it, and its colour.
static const float2 LAMP_AT = float2(0.45, 0.72);
static const float2 LAMP_HALF = float2(0.14, 0.02);
static const float LAMP_HOUSING = 0.012;
static const float3 LAMP_COLOUR = float3(1.00, 0.68, 0.38);

float3 Linear(float3 colour) { return pow(max(colour, 0.0), 2.2); }
float3 Encoded(float3 light) { return pow(max(light, 0.0), 1.0 / 2.2); }

float3 FromEye(float3 at)
{
    return CentreFromEye + Right * at.x + Up * at.y + Back * at.z;
}

// The view distance of what the scene has at a target pixel. The depth is reverse-Z with a finite far plane, so
// a device depth `z` is at `B / (z + A)`.
float SceneDistance(Texture2D<float> depth, float2 position)
{
    uint2 texel = (uint2)clamp(position * DepthScale, 0.0, DepthMax);
    return DepthZRow.y / (depth.Load(int3(texel, 0)) + DepthZRow.x);
}

// The mean light of each part of the picture, rows from the top. For a vertex shader: a grid of texels stands
// for each part.
void ReadLamps(Texture2D picture, out float3 lamps[LAMPS])
{
    const uint2 grid = uint2(16, 12);
    uint2 size;
    picture.GetDimensions(size.x, size.y);
    for (uint lamp = 0; lamp < LAMPS; ++lamp)
    {
        uint2 part = uint2(lamp % LAMPS_ACROSS, lamp / LAMPS_ACROSS);
        float3 sum = 0.0;
        for (uint y = 0; y < grid.y; ++y)
        {
            for (uint x = 0; x < grid.x; ++x)
            {
                float2 uv = (part + (uint2(x, y) + 0.5) / grid) / float2(LAMPS_ACROSS, LAMPS_DOWN);
                sum += Linear(picture.Load(int3(uv * size, 0)).rgb);
            }
        }
        lamps[lamp] = sum * Brightness / (grid.x * grid.y);
    }
}

// The light a face at `at` gets from the picture: each part of it shines toward the driver.
float3 Lit(float3 at, float3 normal, float3 lamps[LAMPS])
{
    float3 facing = normalize(cross(ScreenRight, ScreenUp));
    float area = 4.0 * length(ScreenRight) * length(ScreenUp) / LAMPS;
    float3 sum = 0.0;
    [unroll]
    for (uint lamp = 0; lamp < LAMPS; ++lamp)
    {
        float2 q = (float2(lamp % LAMPS_ACROSS, lamp / LAMPS_ACROSS) + 0.5) / float2(LAMPS_ACROSS, LAMPS_DOWN);
        float3 to = ScreenAt + ScreenRight * (q.x * 2.0 - 1.0) + ScreenUp * (1.0 - q.y * 2.0) - at;
        float far2 = max(dot(to, to), 1e-6);
        float3 dir = to / sqrt(far2);
        sum += lamps[lamp] * (saturate(dot(normal, dir)) * saturate(-dot(facing, dir)) * area / (PI * far2 + area));
    }
    return sum;
}

// The light a face at `at` gets from what the picture lights behind the driver. It is of the sky's colour above and
// of the ground's below, as the light it comes from is.
float3 Bounced(float3 at, float3 normal, float3 lamps[LAMPS])
{
    float3 above = 0.0;
    float3 below = 0.0;
    [unroll]
    for (uint column = 0; column < LAMPS_ACROSS; ++column)
    {
        above += lamps[column] / LAMPS_ACROSS;
        below += lamps[LAMPS - 1 - column] / LAMPS_ACROSS;
    }
    float3 to = float3(0.0, 0.0, 0.6 * RoomHalf.z) - at;
    float far2 = dot(to, to);
    float facing = 0.5 + 0.5 * dot(normal, to / sqrt(max(far2, 1e-6)));
    return lerp(below, above, smoothstep(-RoomHalf.y, RoomHalf.y, at.y)) * (facing / (1.0 + far2));
}

// The light a face at `at` gets from the lamp.
float3 LampLit(float3 at, float3 normal)
{
    float3 to = float3(LAMP_AT * RoomHalf.xy, RoomHalf.z) - at;
    float far2 = max(dot(to, to), 1e-6);
    float3 dir = to / sqrt(far2);
    float area = 4.0 * LAMP_HALF.x * LAMP_HALF.y;
    return LAMP_COLOUR * (RoomLamp * saturate(dot(normal, dir)) * saturate(dir.z) * area / (PI * far2 + area));
}

// The light of the wall at `at`, whose seams and lamp have edges `soft` metres wide.
float3 Wall(float3 at, float3 normal, float soft, float3 lamps[LAMPS])
{
    float2 across = abs(normal.x) > 0.5 ? at.zy : abs(normal.y) > 0.5 ? at.xz : at.xy;
    float2 seam = abs(frac(across / PANEL + 0.5) - 0.5) * PANEL;
    float groove = saturate((SEAM - min(seam.x, seam.y)) / max(soft, 1e-5) + 0.5);
    float3 light = RoomBase + RoomGlow * (Lit(at, normal, lamps) + LampLit(at, normal)
                                          + RoomBounce * Bounced(at, normal, lamps));
    light *= METAL * (1.0 - 0.8 * groove);
    if (RoomLamp > 0.0 && normal.z < -0.5)
    {
        float2 out2 = abs(at.xy - LAMP_AT * RoomHalf.xy) - LAMP_HALF;
        float beyond = max(out2.x, out2.y);
        light *= saturate((beyond - LAMP_HOUSING) / max(soft, 1e-5) + 0.5);
        light += LAMP_COLOUR * (RoomLamp * saturate(0.5 - beyond / max(soft, 1e-5)));
    }
    return light;
}
