#include "common.hlsli"
// Capa desfocada que escorre devagar, com luz que acompanha a musica.
float4 main(float2 uv : TEXCOORD) : COLOR
{
    float2 p = float2(uv.x * 1.78, uv.y);
    float2 a = float2(noise(p * 1.3 + float2(t * 0.06, t * 0.04)), noise(p * 1.3 + float2(7.3 - t * 0.05, 2.1 + t * 0.06))) - 0.5;
    float2 b = float2(noise(p * 2.1 + a * 2.4 + float2(-t * 0.07, 4.7)), noise(p * 2.1 + a * 2.4 + float2(9.2, t * 0.08))) - 0.5;
    float2 q = clamp(uv + a * 0.75 + b * 0.35 - tilt * 0.015, 0.03, 0.97);
    float3 c = tex2Dlod(map, float4(q, 0, 0)).rgb;
    float fold = noise(p * 1.7 + b * 3 + t * 0.05);
    c *= 0.5 + 0.45 * fold + 0.22 * pulse;
    float2 v = uv - 0.5;
    c *= 1 - dot(v, v) * 1.1;
    c += (hash(uv * 913 + frac(t)) - 0.5) / 160;
    return float4(saturate(c), 1);
}
