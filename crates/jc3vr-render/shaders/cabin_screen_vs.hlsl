// Cabin screen vertex shader: the screen's rectangle with its frame. Positions are relative to the eye it is drawn for,
// projected through that eye's translation-free view-projection.

cbuffer Screen : register(b0)
{
    row_major float4x4 ViewProjection;
    row_major float4x4 PictureViewProjection;  // the picture's camera's, of a position relative to it
    float3 CentreFromEye;
    float Brightness;
    float3 Right;          // from the centre to the middle of the frame's right edge
    float DepthTolerance;  // metres
    float3 Up;             // from the centre to the middle of the frame's top edge
    float Window;          // 1 for a window, 0 for a flat picture
    float2 DepthScale;     // depth texels per target pixel
    float2 DepthZRow;      // the projection's z row (A, B)
    float2 DepthMax;       // the last depth texel
    float2 PictureShare;   // the share of the framed screen that is the picture
};

struct VSOut
{
    float4 position : SV_Position;
    float2 q : TEXCOORD0;
};

VSOut main(uint vid : SV_VertexID)
{
    float2 q = float2((vid & 1) ? 1.0 : -1.0, (vid & 2) ? 1.0 : -1.0);
    VSOut o;
    o.position = mul(float4(CentreFromEye + Right * q.x + Up * q.y, 1.0), ViewProjection);
    o.q = q;
    return o;
}
