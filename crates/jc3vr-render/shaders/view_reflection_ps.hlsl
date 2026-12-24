// Extra view reflections: what a view's glossy surfaces mirror of the view itself, by the engine's own
// march (a line in the pixels of the picture, with the depth corrected for the perspective), looked up in
// the picture the view last showed. What the view does not show comes from the eyes' reflections.

cbuffer Reflection : register(b0)
{
    // The half-widths of the view at unit distance, and the size of the surfaces in pixels.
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
    // How far a ray goes and how thick what it meets is, metres.
    float Reach;
    float Thickness;
    // The step in pixels, the share of it taken in the distance, and where the distance begins, metres.
    float Stride;
    float FarStride;
    float FarStrideFrom;
    // The most a ray's start is moved along, in steps, which hides the steps.
    float Jitter;
    // The most steps, and the share of them after which the reflection fades.
    float Steps;
    float FadeFrom;
    float Strength;
    // Added to how far a ray leads away from the camera, below which the reflection fades.
    float TowardsCamera;
    // The least gloss that reflects.
    float LeastGloss;
    float Near;
    float Far;
    float3 Padding;
};

Texture2D<float4> Surfaces : register(t0);
Texture2D<float> Distance : register(t1);
Texture2D<float4> Last : register(t2);
// What the eyes' reflections hold for each surface.
Texture2D<float4> Eyes : register(t3);
SamplerState Linear : register(s0);

struct VSOut
{
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

// The ray through `pixel`, to unit distance: right, up, and forward of the camera.
float3 ray_through(float2 pixel)
{
    float2 uv = pixel / Size;
    return float3((uv.x * 2.0 - 1.0) * Tangent.x, (1.0 - uv.y * 2.0) * Tangent.y, 1.0);
}

float2 pixel_of(float3 place)
{
    float2 ndc = place.xy / (place.z * Tangent);
    return float2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * Size;
}

// The reflected light, already weighted, and the weight.
float4 march(int2 pixel, float2 middle)
{
    float4 surface = Surfaces.Load(int3(pixel, 0));
    float distance = Distance.Load(int3(pixel, 0));
    if (surface.w < LeastGloss || distance >= Far)
    {
        return 0.0;
    }
    float3 ray = ray_through(middle);
    float3 origin = ray * distance;
    float3 normal = float3(
        dot(surface.xyz, Right.xyz), dot(surface.xyz, Up.xyz), dot(surface.xyz, Forward.xyz));
    float3 incoming = normalize(ray);
    float3 reflected = normalize(reflect(incoming, normal));
    float weight = saturate(dot(incoming, reflected) + TowardsCamera);
    if (weight < 0.001)
    {
        return 0.0;
    }

    float reach = origin.z + reflected.z * Reach < Near ? (Near - origin.z) / reflected.z : Reach;
    float3 end = origin + reflected * reach;
    float2 from = pixel_of(origin);
    float2 to = pixel_of(end);
    float2 span = to - from;
    span += dot(span, span) < 0.0001 ? 0.01 : 0.0;
    // March along the longer axis, so that each step crosses a whole pixel of it.
    bool steep = abs(span.x) < abs(span.y);
    float along = steep ? span.y : span.x;
    float stride = max(
        round(lerp(Stride, Stride * FarStride, saturate(origin.z / FarStrideFrom))), 1.0);
    float count = abs(along) / stride;
    float2 step = span / count;
    // One over the distance runs evenly over the pixels.
    float inverse = 1.0 / origin.z;
    float inverse_step = (1.0 / end.z - inverse) / count;
    float jitter = min(frac((pixel.x + pixel.y) * 0.25), Jitter);
    float2 place = from + step * jitter;
    inverse += inverse_step * jitter;

    float before = origin.z;
    float taken = 0.0;
    bool hit = false;
    [loop]
    for (; taken < min(Steps, count); taken += 1.0)
    {
        place += step;
        inverse += inverse_step;
        float ahead = inverse + inverse_step * 0.5;
        if (any(place < 0.0) || any(place >= Size) || ahead <= 0.0)
        {
            break;
        }
        float after = 1.0 / ahead;
        float met = Distance.Load(int3(place, 0));
        if (met < Far && max(before, after) > met && min(before, after) <= met + Thickness)
        {
            hit = true;
            break;
        }
        before = after;
    }
    if (!hit)
    {
        return 0.0;
    }

    float3 found = ray_through(place) / inverse;
    float3 gone = found - origin;
    float near_by = 1.0 - min(dot(gone, gone) / (Reach * Reach), 1.0);
    near_by *= near_by;
    weight *= near_by * near_by;
    weight *= 1.0 - smoothstep(Steps * FadeFrom, Steps, taken);
    weight = saturate(weight * Strength);

    float4 world = float4(Right.xyz * found.x + Up.xyz * found.y + Forward.xyz * found.z, 1.0);
    float3 clip = float3(dot(LastX, world), dot(LastY, world), dot(LastW, world));
    float2 last = float2(clip.x, -clip.y) / clip.z * 0.5 + 0.5;
    if (clip.z <= 0.0 || any(last < 0.0) || any(last > 1.0))
    {
        return 0.0;
    }
    float3 light = Last.SampleLevel(Linear, last, 0.0).rgb;
    // A pixel that is not a number compares false, and would spread through the blur.
    light = light > 0.0 ? min(light, 65504.0) : 0.0;
    return float4(light * weight, weight);
}

float4 main(VSOut i) : SV_Target
{
    int2 pixel = int2(i.position.xy);
    float4 own = march(pixel, i.position.xy);
    return own + Eyes.Load(int3(pixel, 0)) * (1.0 - own.a);
}
