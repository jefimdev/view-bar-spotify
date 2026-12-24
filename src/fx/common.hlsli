// Entradas iguais em todos os efeitos.
sampler2D src : register(s0);
sampler2D map : register(s1);   // r = distancia ate a borda da letra (0.5 = borda); g,b = relevo
float  t     : register(c0);
float  pulse : register(c1);    // 0 a 1, volume do som agora
float4 cold  : register(c2);
float4 hot   : register(c3);
float2 tilt  : register(c4);

float hash(float2 p) { return frac(sin(dot(p, float2(127.1, 311.7))) * 43758.5453); }
float noise(float2 p)
{
    float2 i = floor(p), f = frac(p);
    f = f * f * (3 - 2 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), f.x), lerp(hash(i + float2(0, 1)), hash(i + float2(1, 1)), f.x), f.y);
}
float dist(float2 uv) { return (tex2Dlod(map, float4(uv, 0, 0)).r - 0.5) * 128; }   // em px; dentro e positivo
// some antes da borda do desenho, para nao aparecer um retangulo
float edge(float2 uv) { float2 e = smoothstep(0, 0.09, uv) * smoothstep(0, 0.09, 1 - uv); return e.x * e.y; }
float4 light(float3 c, float cover) { c = saturate(c); return float4(c, saturate(max(cover, max(c.r, max(c.g, c.b))))); }
