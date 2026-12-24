using System.Globalization;
using System.IO;
using System.Windows.Media;
using Microsoft.Win32;

namespace SpotifyBarWidget;

/// <summary>Cores, fonte e cantos da barra do WinRust, lidos de %ProgramData%\WinRust (os mesmos arquivos que ela usa).</summary>
record Theme(Color Bg, Color Line, Color Hover, Color Accent, Color Text, Color Dim, bool Square, string Font)
{
    static readonly string Dir = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData), "WinRust");
    static readonly string[] Names = ["bg", "line", "hover", "accent", "text", "dim"];

    // paleta de cada estilo do WinRust: bg, line, hover, accent, text, dim
    static readonly Dictionary<string, string> Palettes = new()
    {
        ["normal"] = "161618 2E2E32 242428 0A84FF F5F5F7 8E8E93",
        ["terminal"] = "080B09 1E3023 101C14 4ADE80 CCE8D4 62846C",
        ["dock"] = "111219 282A38 1D1F2A 7C86FF F0F1F6 8A8EA0",
        ["tiling"] = "101114 26282E 1B1D22 F5B652 E0E2E7 787D8A",
        ["road"] = "F7F5F0 E2DCCF EEE9DE B08634 1C1A16 7C7568",
        ["ruby"] = "1A070D 481624 2E0D18 E83454 FCEEF1 B27E8B",
        ["win98"] = "C0C0C0 808080 D4D0C8 000080 000000 404040",
        ["win7"] = "263E5C 5C7A9E 3A5A80 70C8FF FFFFFF B8C9DE",
        ["win11-light"] = "F3F3F3 E5E5E5 EAEAEA 0067C0 1A1A1A 616161",
        ["win11-dark"] = "202020 3B3B3B 2A2A2A 60CDFF FFFFFF 9D9D9D",
        ["oxid"] = "1E1E20 3E3E42 323236 0A84FF F2F2F7 98989E",
        ["oxid-light"] = "ECEEF2 CCCED4 E0E2E7 007AFF 1C1C1E 62646C",
    };

    static string Read(string file)
    {
        try { return File.ReadAllText(Path.Combine(Dir, file)).Trim(); } catch { return ""; }
    }

    static Color Hex(string s)
    {
        int v = int.Parse(s, NumberStyles.HexNumber, CultureInfo.InvariantCulture);
        return Color.FromRgb((byte)(v >> 16), (byte)(v >> 8), (byte)v);
    }

    static Color Mix(Color a, Color b, double t) => Color.FromRgb((byte)(a.R + (b.R - a.R) * t), (byte)(a.G + (b.G - a.G) * t), (byte)(a.B + (b.B - a.B) * t));

    /// <summary>Muda quando a aparencia da barra muda.</summary>
    public static string Stamp() => string.Join("|", Read("style.txt"), Read("colors.txt"), Read("ui-font.txt"), OxidLight());

    static bool OxidLight()
    {
        var line = Read("glass.txt").Split('\n').Select(l => l.Trim()).FirstOrDefault(l => l.StartsWith("appearance="));
        return line switch
        {
            "appearance=0" => true,
            "appearance=1" => false,
            _ => Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme", 0) is int v && v != 0,
        };
    }

    public static Theme Load()
    {
        var style = Read("style.txt").ToLowerInvariant();
        if (style == "macos") style = "oxid";
        if (!Palettes.ContainsKey(style)) style = "normal";
        bool square = style is "terminal" or "win98";
        var p = Palettes[style == "oxid" && OxidLight() ? "oxid-light" : style].Split(' ').Select(Hex).ToArray();

        var own = new Color?[6];
        foreach (var part in Read("colors.txt").Split('\n', ';'))
        {
            var kv = part.Split('=');
            int i = kv.Length == 2 ? Array.IndexOf(Names, kv[0].Trim()) : -1;
            if (i >= 0 && kv[1].Trim().Length == 6 && int.TryParse(kv[1].Trim(), NumberStyles.HexNumber, null, out _)) own[i] = Hex(kv[1].Trim());
        }
        Color bg = own[0] ?? p[0], text = own[4] ?? p[4];
        bool derive = own[0] is not null || own[4] is not null;   // mesma regra da barra
        Color Pick(int i, double t) => own[i] ?? (derive ? Mix(bg, text, t) : p[i]);

        var custom = Read("ui-font.txt");
        var font = style switch
        {
            "terminal" => "Consolas",
            "win98" => "Tahoma",
            _ => (custom.Length > 0 ? custom + ", " : "") + "Segoe UI Variable Text, Segoe UI",
        };
        return new Theme(bg, Pick(1, 0.12), Pick(2, 0.07), own[3] ?? p[3], text, Pick(5, 0.55), square, font);
    }
}
