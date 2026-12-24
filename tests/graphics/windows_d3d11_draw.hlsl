// SPDX-License-Identifier: MIT
// Shaders of windows_d3d11_draw.c, see build-d3d11-draw.sh.
cbuffer Place : register(b0) { float4 rect; float4 tint; };
Texture2D image : register(t0);
SamplerState nearest : register(s0);
struct Corner { float4 position : SV_Position; float2 uv : TEXCOORD0; };
Corner vertex(float2 at : POSITION)
{
    Corner c;
    c.position = float4(rect.xy + at * rect.zw, 0.0, 1.0);
    c.uv = at;
    return c;
}
float4 pixel(Corner c) : SV_Target
{
    return image.Sample(nearest, c.uv) * tint;
}
