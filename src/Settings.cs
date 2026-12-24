using System.IO;

namespace SpotifyBarWidget;

enum Look { Padrao, Glass }

enum Where { Todos, Principal, Outros }

/// <summary>Fundo 3D: desligado ou quanto ele se mexe.</summary>
enum Motion { Desligado, Calmo, Forte, Parado }

/// <summary>Efeito no nome da musica, no fundo 3D. Rodizio troca a cada musica.</summary>
enum TitleFx { Desligado, Neon, Chama, Cromado, Rodizio }

enum Scenery { Paisagem, Imagem, Capa, Original }

/// <summary>settings.ini ao lado do programa. O widget aberto percebe a mudanca sozinho.</summary>
static class Settings
{
    static readonly string FilePath = Path.Combine(AppContext.BaseDirectory, "settings.ini");

    static Dictionary<string, string> _cache = [];
    static DateTime _time = DateTime.MinValue;
    static long _seen;

    static Dictionary<string, string> Read()
    {
        // o fundo le umas 25 opcoes de cada vez: olha o disco uma vez so
        if (_time != DateTime.MinValue && Environment.TickCount64 - _seen < 50) return _cache;
        _seen = Environment.TickCount64;
        var time = File.GetLastWriteTimeUtc(FilePath);
        if (time != _time && Load() is { } all) (_time, _cache) = (time, all);
        return _cache;
    }

    /// <summary>null quando o arquivo existe mas esta ocupado: quem chama fica com o que ja sabia.</summary>
    static Dictionary<string, string>? Load()
    {
        try
        {
            var all = new Dictionary<string, string>();
            foreach (var p in File.ReadAllLines(FilePath).Select(l => l.Split('=', 2)).Where(p => p.Length == 2)) all[p[0].Trim()] = p[1].Trim();
            return all;
        }
        catch (FileNotFoundException) { return []; }
        catch { return null; }
    }

    static void Set(string key, string? value) => SetMany(new() { [key] = value });

    /// <summary>O widget e o fundo gravam o mesmo arquivo: um de cada vez, e o arquivo novo entra inteiro no lugar do antigo.</summary>
    public static void SetMany(Dictionary<string, string?> values)
    {
        Mutex? turn = null;
        bool mine = false, saved = false;
        Exception? why = null;
        try
        {
            // sem acesso: outra copia roda como administrador; grava mesmo assim
            try { turn = new Mutex(false, "SpotifyBarWidget.settings"); mine = turn.WaitOne(1000); } catch (AbandonedMutexException) { mine = true; } catch (UnauthorizedAccessException) { }
            for (int i = 0; (mine || turn is null) && i < 10; i++, Thread.Sleep(15))
            {
                if (Load() is not { } all) continue;
                foreach (var (key, value) in values) if (value is null) all.Remove(key); else all[key] = value.ReplaceLineEndings(" ");
                try
                {
                    File.WriteAllLines(FilePath + ".novo", all.Select(p => $"{p.Key}={p.Value}"));
                    File.Move(FilePath + ".novo", FilePath, true);
                    saved = true;
                    break;
                }
                catch (Exception e) { why = e; }
            }
        }
        finally { if (mine) turn!.ReleaseMutex(); turn?.Dispose(); }
        if (!saved) ErrorLog.Write("settings.ini was not saved", why);
        _time = DateTime.MinValue;
    }

    public static string Text(string key) => Read().GetValueOrDefault(key) ?? "";
    public static bool Flag(string key) => Text(key) != "nao";
    public static int Num(string key, int normal, int min, int max) => int.TryParse(Text(key), out var v) ? Math.Clamp(v, min, max) : normal;
    public static T Pick<T>(string key, T normal) where T : struct, Enum => Enum.TryParse<T>(Text(key), true, out var v) && Enum.IsDefined(v) ? v : normal;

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
        get => Pick("monitores", Where.Todos);
        set => Set("monitores", value.ToString().ToLowerInvariant());
    }

    public static Motion Backdrop
    {
        get => Pick("fundo", Motion.Desligado);
        set => Set("fundo", value.ToString().ToLowerInvariant());
    }

    /// <summary>O que aparece atras do painel. O papel de parede do Windows nunca e trocado.</summary>
    public static Scenery Scenery
    {
        get => Pick("fundo_tipo", Scenery.Paisagem);
        set => Set("fundo_tipo", value.ToString().ToLowerInvariant());
    }

    public static TitleFx TitleFx
    {
        get => Pick("fundo_efeito", TitleFx.Rodizio);
        set => Set("fundo_efeito", value.ToString().ToLowerInvariant());
    }

    public static string? SceneryFile
    {
        get => Read().GetValueOrDefault("fundo_imagem");
        set => Set("fundo_imagem", value);
    }

    /// <summary>Centro do painel no monitor, se o usuario arrastou.</summary>
    public static (int X, int Y)? BackdropPlace
    {
        get => Read().GetValueOrDefault("fundo_lugar")?.Split(',') is [var x, var y] && int.TryParse(x, out var a) && int.TryParse(y, out var b) ? (a, b) : null;
        set => Set("fundo_lugar", value is { } v ? $"{v.X},{v.Y}" : null);
    }

    static string OffsetKey(int bar) => bar == 0 ? "posicao" : $"posicao{bar + 1}";

    /// <summary>Distancia ate a bandeja, se o usuario arrastou o widget naquela barra.</summary>
    public static int? Offset(int bar) => int.TryParse(Read().GetValueOrDefault(OffsetKey(bar)), out var v) ? v : null;
    public static void SetOffset(int bar, int? value) => Set(OffsetKey(bar), value?.ToString());
}
