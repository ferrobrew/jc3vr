// Extra view depth: the corner of the scene's depth a view was drawn into, as the distance from the
// camera's plane in metres. The view's own effects read it, some of them from its smaller levels.

cbuffer Depth : register(b0)
{
    // The distance is one over the reverse-Z depth times `Scale`, plus `Bias`.
    float Scale;
    float Bias;
    float2 Padding;
};

Texture2D<float> SceneDepth : register(t0);

float main(float4 position : SV_Position) : SV_Target
{
    return 1.0 / (SceneDepth.Load(int3(position.xy, 0)) * Scale + Bias);
}
