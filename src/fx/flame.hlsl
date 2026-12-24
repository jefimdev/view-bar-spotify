#include "common.hlsli"
// A letra deixa um rastro de calor que sobe de um lado e desce do outro.
float4 main(float2 uv : TEXCOORD) : COLOR
{
    float side = clamp(sin(uv.x * 4.4 + t * 0.32) * 2.6, -1, 1);
    float lick = 0.65 + 0.7 * noise(float2(uv.x * 16, t * 0.9)) + 0.25 * pulse;
    float h = 0;
    for (int i = 0; i < 30; i++)
    {
        float s = i / 30.0;
        float2 p = uv - float2(0.05 * s * s * sin(t * 0.5 + uv.y * 3), side * s * 0.36 * lick);
        float e = dist(p);
        // a profundidade na letra diz onde o rastro entrou nela, entre um passo e outro: sem isso ele sai em degraus
        h = max(h, smoothstep(-3, 2, e) * (1 - s + clamp(e, 0, 5.8 * lick) / (173 * lick)));
    }
    h = saturate(h * (0.94 + 0.12 * noise(uv * 9 + t)));
    float3 pale = lerp(cold.rgb, float3(1, 1, 1), 0.72);
    float3 c = cold.rgb * smoothstep(0, 0.32, h);
    c = lerp(c, pale, smoothstep(0.3, 0.52, h));
    c = lerp(c, hot.rgb * 1.25, smoothstep(0.52, 0.68, h));
    c = lerp(c, hot.rgb * 0.12, smoothstep(0.76, 0.98, h));
    float d = dist(uv);
    c = lerp(c, cold.rgb * 0.16, smoothstep(1, 5, d));
    c += pale * exp(-d * d / 9) * 0.95 + cold.rgb * exp(-abs(d) / 15) * 0.35 * (1 + pulse);
    return light(c * edge(uv), max(smoothstep(0.02, 0.5, h) * edge(uv), smoothstep(-1, 2, d)));
}
