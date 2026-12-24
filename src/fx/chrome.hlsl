#include "common.hlsli"
// Letra inflada e brilhante, com espessura e reflexos que acompanham o mouse.
float4 main(float2 uv : TEXCOORD) : COLOR
{
    float2 dir = float2(-0.0009 - tilt.x * 0.0011, -0.0042 + tilt.y * 0.0016);
    float body = 0, depth = 0;
    for (int i = 1; i <= 12; i++)
    {
        float a = smoothstep(-1.5, 1.5, dist(uv + dir * i));
        body = max(body, a);
        depth = max(depth, a * (1 - i / 13.0));
    }
    float4 m = tex2D(map, uv);
    float d = (m.r - 0.5) * 128, face = smoothstep(-1.2, 1.2, d);
    float2 n = (m.gb - 0.5) * 2;
    float nz = sqrt(saturate(1 - dot(n, n)));
    float2 r = n * (1 + nz) + tilt * 0.35 + float2(sin(t * 0.4) * 0.12, cos(t * 0.33) * 0.08);
    float key = smoothstep(0.42, 0.6, -r.y + r.x * -0.35) * smoothstep(1.5, 1.05, -r.y);
    float strip = smoothstep(0.5, 0.56, r.y + r.x * 0.2) * smoothstep(0.82, 0.74, r.y + r.x * 0.2);
    float rim = pow(1 - nz, 2.2);
    float3 deep = cold.rgb * 0.42, base = lerp(deep, cold.rgb * 1.08, saturate(0.62 - r.y * 0.55));
    float3 c = base + key * 0.72 + strip * lerp(cold.rgb, float3(1, 1, 1), 0.5) * 0.4 + rim * lerp(hot.rgb, float3(1, 1, 1), 0.3) * 0.75;
    float glint = pow(saturate(1 - length(r - float2(-0.35 + 0.1 * sin(t * 0.7), -0.72))), 9);
    c += glint * 1.6;
    float3 side = lerp(hot.rgb * 0.35, lerp(hot.rgb, float3(1, 1, 1), 0.35), depth);
    float3 glow = lerp(cold.rgb, hot.rgb, 0.35) * exp(-max(-d, 0) / (16 + 18 * pulse)) * (0.32 + 0.5 * pulse) * edge(uv);
    float3 o = lerp(lerp(glow, side, body), c, face);
    return light(o, max(face, body));
}
