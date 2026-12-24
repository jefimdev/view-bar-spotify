using System.IO;

namespace SpotifyBarWidget;

enum Look { Padrao, Glass }

enum Where { Todos, Principal, Outros }

/// <summary>settings.ini ao lado do programa. O widget aberto percebe a mudanca sozinho.</summary>
static class Settings
{
    static readonly string FilePath = Path.Combine(AppContext.BaseDirectory, "settings.ini");

    static Dictionary<string, string> _cache = [];
    static DateTime _time = DateTime.MinValue;

    static Dictionary<string, string> Read()
    {
        var time = File.GetLastWriteTimeUtc(FilePath);
        if (time != _time) (_time, _cache) = (time, Load());
        return _cache;
    }

    static Dictionary<string, string> Load()
    {
        try { return File.ReadAllLines(FilePath).Select(l => l.Split('=', 2)).Where(p => p.Length == 2).ToDictionary(p => p[0].Trim(), p => p[1].Trim()); }
        catch { return []; }
    }

    static void Set(string key, string? value)
    {
        var all = new Dictionary<string, string>(Load());
        if (value is null) all.Remove(key); else all[key] = value;
        try { File.WriteAllLines(FilePath, all.Select(p => $"{p.Key}={p.Value}")); } catch { }
        _time = DateTime.MinValue;
    }

    public static Look Look
    {
        get => Read().GetValueOrDefault("estilo") == "glass" ? Look.Glass : Look.Padrao;
        set => Set("estilo", value == Look.Glass ? "glass" : "padrao");
    }

    /// <summary>Ondas e progresso na cor da capa.</summary>
    public static bool CoverColor
    {
        get => Read().GetValueOrDefault("cor") != "barra";
        set => Set("cor", value ? "capa" : "barra");
    }

    /// <summary>Cartao com a capa grande ao passar o mouse.</summary>
    public static bool Preview
    {
        get => Read().GetValueOrDefault("previa") != "nao";
        set => Set("previa", value ? "sim" : "nao");
    }

    /// <summary>Segundos sem tocar ate sumir; 0 = nunca.</summary>
    public static int HideAfter
    {
        get => int.TryParse(Read().GetValueOrDefault("sumir"), out var v) && v >= 0 ? v : 30;
        set => Set("sumir", value.ToString());
    }

    /// <summary>Mostrar tambem navegadores e outros players; o Spotify tem prioridade.</summary>
    public static bool OtherPlayers
    {
        get => Read().GetValueOrDefault("outros") != "nao";
        set => Set("outros", value ? "sim" : "nao");
    }

    public static bool Hotkeys
    {
        get => Read().GetValueOrDefault("atalhos") != "nao";
        set => Set("atalhos", value ? "sim" : "nao");
    }

    /// <summary>Combinacao de um atalho: linhas hotkey_toggle, hotkey_volume_up e hotkey_volume_down.</summary>
    public static string Key(string name, string normal) => Read().GetValueOrDefault("hotkey_" + name) ?? normal;

    /// <summary>So a capa e as ondas; abre com o mouse em cima.</summary>
    public static bool Compact
    {
        get => Read().GetValueOrDefault("compacto") == "sim";
        set => Set("compacto", value ? "sim" : "nao");
    }

    /// <summary>Em quais barras o widget aparece.</summary>
    public static Where Where
    {
        get => Enum.TryParse<Where>(Read().GetValueOrDefault("monitores"), true, out var v) ? v : Where.Todos;
        set => Set("monitores", value.ToString().ToLowerInvariant());
    }

    static string OffsetKey(int bar) => bar == 0 ? "posicao" : $"posicao{bar + 1}";

    /// <summary>Distancia ate a bandeja, se o usuario arrastou o widget naquela barra.</summary>
    public static int? Offset(int bar) => int.TryParse(Read().GetValueOrDefault(OffsetKey(bar)), out var v) ? v : null;
    public static void SetOffset(int bar, int? value) => Set(OffsetKey(bar), value?.ToString());
}
