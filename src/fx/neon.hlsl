#include "common.hlsli"
// Contorno de neon com calor passando pelas bordas de cima.
float4 main(float2 uv : TEXCOORD) : COLOR
{
    float4 m = tex2D(map, uv);
    float d = (m.r - 0.5) * 128;
    float up = saturate(0.35 - (m.b - 0.5) * 2.2);
    float wave = smoothstep(0.42, 0.72, noise(uv * float2(5, 2.5) + float2(t * 0.35, -t * 0.5)));
    float heat = saturate(up * wave * (1 + pulse));
    float rise = 0;
    for (int i = 1; i <= 16; i++)
    {
        float2 p = uv + float2(0, i * 0.0065);
        float e = dist(p);
        rise = max(rise, exp(-e * e / 60) * (1 - i / 17.0) * smoothstep(0.45, 0.75, noise(p * float2(5, 2.5) + float2(t * 0.35, -t * 0.5))));
    }
    float core = exp(-d * d / 14);
    float halo = exp(-abs(d) / (10 + 16 * pulse)) * (d < 0 ? 1 : 0.4);
    float3 warm = lerp(hot.rgb * 1.2, float3(1, 0.95, 0.75), 0.45);
    float3 c = cold.rgb * halo * (0.75 + 0.5 * pulse) + lerp(cold.rgb * 1.25 + 0.12, warm, heat) * core * 1.25 + cold.rgb * rise * 0.55;
    return light(c * edge(uv), smoothstep(-1, 2, d) * 0.82);
}
