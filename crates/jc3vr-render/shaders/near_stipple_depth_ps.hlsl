// The pixel shader of a depth-only draw of the player's geometry while the near-eye stipple is on.
//
// It writes no colour. The payload adds the stipple's discard to it when it creates it
// (`dxbc_stereo::stipple_near_eye`, with the band baked in), so a depth-only draw keeps the pixels
// the colour draws of the same geometry keep, and the world behind the dropped ones is drawn.

void main(float4 position : SV_Position)
{
}
