using System.Collections.Concurrent;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Net.Http;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace SpotifyBarWidget;

/// <summary>
/// Acha sozinho o clipe da musica que esta tocando. O Windows informa o nome, mas nao o codigo da faixa; quem informa e o
/// spotify_cli.exe, que vem com o Spotify para Windows. O proprio Spotify diz se ha clipe; se nao houver, vale a previa do
/// clipe no catalogo aberto da Apple, procurada pelo titulo e artista.
/// </summary>
static class Videos
{
    static readonly HttpClient Web = new() { Timeout = TimeSpan.FromSeconds(10) };
    static readonly ConcurrentDictionary<string, string> Known = new();     // musica -> codigo no Spotify, endereco na Apple, ou vazio se nao tem clipe
    static string _asked = "";
    static DateTime _again;
    static bool _busy;
    static int _tries;

    /// <summary>Codigo no Spotify ou endereco (https) do clipe, ou null: ainda nao se sabe, nao tem, ou o player nao e o Spotify.</summary>
    public static string? For(string title, string artist)
    {
        if (title.Length == 0 || !Media.IsSpotify) return null;
        var key = title + "\t" + artist;
        if (Known.TryGetValue(key, out var id)) return id.Length > 0 ? id : null;
        if (key != _asked) (_asked, _tries, _again) = (key, 0, default);
        if (!_busy && DateTime.UtcNow >= _again) Find(key, title, artist);
        return null;
    }

    static async void Find(string key, string title, string artist)
    {
        _busy = true;
        try
        {
            string? id = null;
            try { id = await Task.Run(() => Playing(title)); } catch { }      // programa antigo, sem o comando ou bloqueado: vale a Apple
            bool video = false;
            if (id is not null)
            {
                using var info = await Web.GetAsync("https://open.spotify.com/oembed?url=https://open.spotify.com/track/" + id);
                if (info.StatusCode != System.Net.HttpStatusCode.NotFound)
                {
                    using var json = JsonDocument.Parse(await info.EnsureSuccessStatusCode().Content.ReadAsStringAsync());
                    video = json.RootElement.GetProperty("type").GetString() == "video";
                }
            }
            // o Spotify disse que nao tem, ou nao soube dizer qual e a musica
            if (video) Known[key] = id!;
            else if (id is not null || Tool() is null || _tries >= 5) Known[key] = await Apple(title, artist);
        }
        catch { }           // sem internet, por exemplo: tenta de novo mais tarde
        finally { _busy = false; }
        // na troca de musica o Spotify pode responder ainda com a anterior: insiste logo no comeco e depois aos poucos
        if (key == _asked) _again = DateTime.UtcNow.AddSeconds(++_tries < 6 ? 1 : 30);
    }

    /// <summary>Endereco da previa do clipe na Apple, ou vazio. So aceita o mesmo titulo e o mesmo artista: nada de ao vivo, remix ou outra musica.</summary>
    public static async Task<string> Apple(string title, string artist)
    {
        var country = RegionInfo.CurrentRegion.TwoLetterISORegionName;
        if (country.Length != 2) country = "US";
        var ask = $"https://itunes.apple.com/search?country={country}&media=musicVideo&entity=musicVideo&limit=25&term={Uri.EscapeDataString(Short(title) + " " + artist)}";
        using var found = JsonDocument.Parse(await Web.GetStringAsync(ask));
        string name = Plain(Short(title)), who = Plain(artist);
        if (name.Length == 0 || who.Length == 0) return "";
        // o mesmo clipe pode estar em mais de uma resolucao: fica a maior
        var best = "";
        static int Wide(string url) => url.Length == 0 ? -1 : Regex.Match(url, @"\.(\d{3,4})[wx]") is { Success: true } m ? int.Parse(m.Groups[1].Value) : 0;
        // na segunda volta basta um dos artistas: o Spotify informa todos, a Apple as vezes so o principal
        for (int turn = 0; turn < 2 && best.Length == 0; turn++)
        foreach (var v in found.RootElement.GetProperty("results").EnumerateArray())
        {
            string Get(string key) => v.TryGetProperty(key, out var s) ? s.GetString() ?? "" : "";
            string by = Plain(Get("artistName"));
            if (Plain(Short(Get("trackName"))) != name || by.Length == 0 || !(turn == 0 ? $" {by} ".Contains($" {who} ") : $" {who} ".Contains($" {by} "))) continue;
            if (Uri.TryCreate(Get("previewUrl"), UriKind.Absolute, out var url) && url.Scheme == "https" && url.Host.EndsWith(".apple.com") && Wide(url.AbsoluteUri) > Wide(best)) best = url.AbsoluteUri;
        }
        return best;
    }

    /// <summary>Titulo sem o que nao muda a gravacao: participacoes, "clipe oficial", ano da remasterizacao.</summary>
    static string Short(string s) => Regex.Replace(Regex.Replace(s, @"\s*[\(\[](?![^\)\]]*\b(?:remix|mix|live|ao vivo|acoustic|ac[uú]stic[oa])\b)(?:(?:feat|ft|with|com|part(?!\.?\s*(?:\d|[ivx]+\b))|official|oficial|clipe oficial|v[ií]deo|music video|4k|hd|explicit)\b|(?:\d{4} )?remaster)[^\)\]]*[\)\]]", "", RegexOptions.IgnoreCase), @"\s+-\s+(?:\d{4} )?remaster.*$", "", RegexOptions.IgnoreCase).Trim();

    /// <summary>So letras e numeros, minusculos e sem acento.</summary>
    static string Plain(string s) => Regex.Replace(new string([.. s.ToLowerInvariant().Normalize(NormalizationForm.FormD).Where(c => CharUnicodeInfo.GetUnicodeCategory(c) != UnicodeCategory.NonSpacingMark)]), @"[^\p{L}\p{N}]+", " ").Trim();

    /// <summary>Codigo do que esta tocando no Spotify, se for mesmo esta musica.</summary>
    static async Task<string?> Playing(string title)
    {
        if (Tool() is not { } tool) return null;
        var start = new ProcessStartInfo(tool) { ArgumentList = { "now-playing", "--format", "json" }, UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, StandardOutputEncoding = Encoding.UTF8 };
        using var p = Process.Start(start)!;
        using var end = new CancellationTokenSource(TimeSpan.FromSeconds(5));
        try
        {
            using var json = JsonDocument.Parse(await p.StandardOutput.ReadToEndAsync(end.Token));
            var now = json.RootElement.GetProperty("currently_playing");
            var uri = now.GetProperty("uri").GetString() ?? "";
            const string track = "spotify:track:";
            return Regex.IsMatch(uri, "^spotify:track:[A-Za-z0-9]{22}\\z") && (now.GetProperty("description").GetString() ?? "").StartsWith(title, StringComparison.OrdinalIgnoreCase) ? uri[track.Length..] : null;
        }
        finally { try { if (!p.HasExited) p.Kill(); } catch { } }
    }

    static string? Tool()
    {
#if DEBUG
        if (Environment.GetEnvironmentVariable("SPOTIFY_CLI") is { } fake) return fake;
#endif
        var path = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Spotify", "spotify_cli.exe");
        return File.Exists(path) ? path : null;
    }
}
