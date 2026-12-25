// Cabin room vertex shader: a box around the driver, as one strip of triangles. Positions are relative to the eye
// it is drawn for, projected through that eye's translation-free view-projection.

cbuffer Room : register(b0)
{
    row_major float4x4 ViewProjection;
    float3 CentreFromEye;
    float Base;
    float3 Right;         // from the centre to the middle of the right wall
    float Glow;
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

struct VSOut
{
    float4 position : SV_Position;
    float3 p : TEXCOORD0;
};

VSOut main(uint vid : SV_VertexID)
{
    // The corners of a cube in the order of a strip that covers it.
    uint corner = 1u << vid;
    float3 p = float3((0x287a & corner) ? 1.0 : -1.0, (0x02af & corner) ? 1.0 : -1.0, (0x31e3 & corner) ? 1.0 : -1.0);
    VSOut o;
    o.position = mul(float4(CentreFromEye + Right * p.x + Up * p.y + Back * p.z, 1.0), ViewProjection);
    o.p = p;
    return o;
}
