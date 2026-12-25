// Cabin screen vertex shader: the screen's rectangle with its frame. Positions are relative to the eye it is drawn for,
// projected through that eye's translation-free view-projection.

#include "cabin.hlsli"

Texture2D Picture : register(t0);

struct VSOut
{
    float4 position : SV_Position;
    float2 p : TEXCOORD0;  // on the picture, whose edges are at one
    nointerpolation float3 lamps[LAMPS] : LAMP;
};

VSOut main(uint vid : SV_VertexID)
{
    float2 p = float2((vid & 1) ? 1.0 : -1.0, (vid & 2) ? 1.0 : -1.0) * Framed;
    VSOut o;
    o.position = mul(float4(FromEye(ScreenAt + ScreenRight * p.x + ScreenUp * p.y), 1.0), ViewProjection);
    o.p = p;
    ReadLamps(Picture, o.lamps);
    return o;
}
