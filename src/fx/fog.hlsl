#include "common.hlsli"
// Fumaca so nas bordas da tela, na cor do nome da musica; o centro fica limpo.
float fbm(float2 p)
{
    float v = 0, a = 0.5;
    for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= 0.5; }
    return v;
}
float4 main(float2 uv : TEXCOORD) : COLOR
{
    float2 p = float2(uv.x * 1.78, uv.y) - tilt * 0.02, o = (uv - 0.5) * 2;
    float q = fbm(p * 1.5 + float2(t * 0.04, -t * 0.05));
    float s = smoothstep(0.28, 0.8, fbm(p * 2.2 + q * 2.0 + float2(-t * 0.03, t * 0.02)));
    float r = length(o * float2(0.86, 0.92)) + (q - 0.5) * 0.35;      // a borda de dentro ondula com a fumaca
    float ring = smoothstep(0.58, 1.12, r);
    float a = saturate(ring * (0.3 + 0.7 * s) * (0.85 + 0.15 * pulse));
    float3 c = cold.rgb * (0.55 + 0.45 * s) + (hash(uv * 913 + frac(t)) - 0.5) / 120;
    return float4(saturate(c) * a, a);
}
