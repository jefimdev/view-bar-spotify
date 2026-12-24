#include "common.hlsli"
// Fumaca escura iluminada por duas luzes da cor da capa, com poeira brilhante.
float fbm(float2 p)
{
    float v = 0, a = 0.5;
    for (int i = 0; i < 4; i++) { v += a * noise(p); p = p * 2.03 + 17.1; a *= 0.5; }
    return v;
}
float dust(float2 p, float size)
{
    float2 i = floor(p), f = frac(p) - 0.5;
    float h = hash(i);
    float2 o = float2(hash(i + 3.1), hash(i + 7.7)) * 0.7 - 0.35;
    float on = step(0.72, h) * (0.55 + 0.45 * sin(t * (0.6 + h) + h * 40));
    return on * smoothstep(size, 0, length(f - o));
}
float4 main(float2 uv : TEXCOORD) : COLOR
{
    float2 p = float2(uv.x * 1.78, uv.y) - tilt * 0.02;
    float q = fbm(p * 1.6 + float2(t * 0.03, -t * 0.045));
    float s = smoothstep(0.34, 0.86, fbm(p * 2.3 + q * 1.9 + float2(-t * 0.02, t * 0.012)));
    float a = exp(-dot((uv - float2(0.2, 0.14)) * float2(1.5, 1.9), (uv - float2(0.2, 0.14)) * float2(1.5, 1.9)) * 3);
    float b = exp(-dot((uv - float2(0.84, 0.72)) * float2(1.4, 1.6), (uv - float2(0.84, 0.72)) * float2(1.4, 1.6)) * 2.6);
    float mid = exp(-dot((uv - float2(0.5, 0.27)) * float2(1.9, 3.2), (uv - float2(0.5, 0.27)) * float2(1.9, 3.2)));
    float3 c = cold.rgb * 0.022 + s * (hot.rgb * a * 0.42 + cold.rgb * b * 0.6 + cold.rgb * 0.05);
    c += cold.rgb * mid * (0.05 + 0.13 * pulse);
    c += (dust(p * 13 + float2(t * 0.05, t * 0.11), 0.1) * lerp(hot.rgb, 1, 0.4) + dust(p * 24 + float2(-t * 0.06, t * 0.16), 0.13) * cold.rgb * 0.7) * (0.35 + a + b) * (0.6 + 0.6 * pulse);
    c += (hash(uv * 913 + frac(t)) - 0.5) / 200;       // quebra as faixas do degrade
    return float4(saturate(c), 1);
}
