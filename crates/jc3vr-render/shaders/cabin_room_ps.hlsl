// Cabin room pixel shader: dark metal panels lit by the screen, wherever nothing in the room is before them.

#include "cabin.hlsli"

Texture2D<float> SceneDepth : register(t1);

struct VSOut
{
    float4 position : SV_Position;
    float3 p : TEXCOORD0;
    nointerpolation float3 lamps[LAMPS] : LAMP;
};

float4 main(VSOut i) : SV_Target
{
    // The face is the axis the point is at the end of.
    float3 end = abs(i.p);
    float3 normal = end.x >= end.y && end.x >= end.z ? float3(-sign(i.p.x), 0.0, 0.0)
                  : end.y >= end.z ? float3(0.0, -sign(i.p.y), 0.0)
                  : float3(0.0, 0.0, -sign(i.p.z));
    float3 at = i.p * RoomHalf;
    float soft = length(fwidth(at));

    float wallDistance = mul(float4(FromEye(at), 1.0), ViewProjection).w;
    if (wallDistance > SceneDistance(SceneDepth, i.position.xy))
    {
        discard;
    }
    return float4(Encoded(Wall(at, normal, soft, i.lamps)), 1.0);
}
