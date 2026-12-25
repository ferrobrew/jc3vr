// Cabin room vertex shader: a box around the driver, as one strip of triangles. Positions are relative to the eye
// it is drawn for, projected through that eye's translation-free view-projection.

#include "cabin.hlsli"

Texture2D Picture : register(t0);

struct VSOut
{
    float4 position : SV_Position;
    float3 p : TEXCOORD0;
    nointerpolation float3 lamps[LAMPS] : LAMP;
};

VSOut main(uint vid : SV_VertexID)
{
    // The corners of a cube in the order of a strip that covers it.
    uint corner = 1u << vid;
    float3 p = float3((0x287a & corner) ? 1.0 : -1.0, (0x02af & corner) ? 1.0 : -1.0, (0x31e3 & corner) ? 1.0 : -1.0);
    VSOut o;
    o.position = mul(float4(FromEye(RoomHalf * p), 1.0), ViewProjection);
    o.p = p;
    ReadLamps(Picture, o.lamps);
    return o;
}
