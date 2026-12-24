// Extra view antialiasing: a view's finished picture blended with the ones before it. Each picture is drawn
// a different part of a pixel off, so what the blend settles on is each pixel's average.

cbuffer Steady : register(b0)
{
    // The half-widths of the view at unit distance, and its size in pixels.
    float2 Tangent;
    float2 Size;
    // The camera's axes in the world.
    float4 Right;
    float4 Up;
    float4 Forward;
    // The X, Y, and W rows that take a place in the world, from the camera, to the last picture's clip
    // space.
    float4 LastX;
    float4 LastY;
    float4 LastW;
    // The share of the new picture in the blend.
    float Share;
    // How far from the average of the pixels about it the old picture may lie, in their deviations.
    float Width;
    float2 Padding;
};

Texture2D<float4> New : register(t0);
Texture2D<float> Distance : register(t1);
Texture2D<float4> Last : register(t2);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

struct Picture
{
    // What the next picture blends with, and the same for whoever shows the view.
    float4 kept : SV_Target0;
    float4 shown : SV_Target1;
};

// Brightness, and two differences of colour, across which neighbouring pixels vary least together.
float3 apart(float3 color)
{
    return float3(
        dot(color, float3(0.25, 0.5, 0.25)),
        dot(color, float3(0.5, 0.0, -0.5)),
        dot(color, float3(-0.25, 0.5, -0.25)));
}

float3 together(float3 split)
{
    return float3(
        split.x + split.y - split.z, split.x + split.z, split.x - split.y - split.z);
}

// The last picture between its pixels, by a cubic curve through them, which stays sharp over many blends.
float3 last_at(float2 uv)
{
    float2 place = uv * Size;
    float2 middle = floor(place - 0.5) + 0.5;
    float2 f = place - middle;
    float2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    float2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    float2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    float2 w3 = f * f * (-0.5 + 0.5 * f);
    float2 w12 = w1 + w2;
    float2 before = (middle - 1.0) / Size;
    float2 within = (middle + w2 / w12) / Size;
    float2 after = (middle + 2.0) / Size;
    float4 sum = 0.0;
    sum += float4(Last.SampleLevel(Linear, float2(within.x, before.y), 0.0).rgb, 1.0) * w12.x * w0.y;
    sum += float4(Last.SampleLevel(Linear, float2(before.x, within.y), 0.0).rgb, 1.0) * w0.x * w12.y;
    sum += float4(Last.SampleLevel(Linear, within, 0.0).rgb, 1.0) * w12.x * w12.y;
    sum += float4(Last.SampleLevel(Linear, float2(after.x, within.y), 0.0).rgb, 1.0) * w3.x * w12.y;
    sum += float4(Last.SampleLevel(Linear, float2(within.x, after.y), 0.0).rgb, 1.0) * w12.x * w3.y;
    return max(sum.rgb / sum.a, 0.0);
}

float3 blended(VSOut i)
{
    int2 pixel = int2(i.position.xy);
    int2 end = int2(Size) - 1;
    float3 color = New.Load(int3(pixel, 0)).rgb;
    // An edge moves with what is nearer.
    float distance = 1e30;
    float3 sum = 0.0;
    float3 squares = 0.0;
    for (int y = -1; y <= 1; ++y)
    {
        for (int x = -1; x <= 1; ++x)
        {
            int3 about = int3(clamp(pixel + int2(x, y), 0, end), 0);
            distance = min(distance, Distance.Load(about));
            float3 split = apart(New.Load(about).rgb);
            sum += split;
            squares += split * split;
        }
    }

    float2 across = float2(i.uv.x * 2.0 - 1.0, 1.0 - i.uv.y * 2.0) * Tangent * distance;
    float4 place = float4(Right.xyz * across.x + Up.xyz * across.y + Forward.xyz * distance, 1.0);
    float3 clip = float3(dot(LastX, place), dot(LastY, place), dot(LastW, place));
    float2 uv = float2(clip.x, -clip.y) / clip.z * 0.5 + 0.5;
    if (clip.z <= 0.0 || any(uv < 0.0) || any(uv > 1.0))
    {
        return color;
    }
    float3 mean = sum / 9.0;
    float3 reach = sqrt(max(squares / 9.0 - mean * mean, 0.0)) * Width;
    float3 last = together(clamp(apart(last_at(uv)), mean - reach, mean + reach));
    return lerp(last, color, Share);
}

Picture main(VSOut i)
{
    Picture picture;
    picture.kept = float4(blended(i), 1.0);
    picture.shown = picture.kept;
    return picture;
}
