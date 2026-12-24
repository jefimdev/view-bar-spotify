using System.IO;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using Windows.Media.Control;
using Session = Windows.Media.Control.GlobalSystemMediaTransportControlsSession;
using Manager = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager;
using Status = Windows.Media.Control.GlobalSystemMediaTransportControlsSessionPlaybackStatus;

namespace SpotifyBarWidget;

/// <summary>
/// O que esta tocando, lido uma vez so para todas as barras. O Windows avisa quando algo muda; sem aviso, nada roda.
/// </summary>
static class Media
{
    static readonly Dispatcher Ui = Dispatcher.CurrentDispatcher;
    static readonly DispatcherTimer Soon = new() { Interval = TimeSpan.FromMilliseconds(60) };      // junta avisos seguidos
    static readonly DispatcherTimer Safety = new() { Interval = TimeSpan.FromSeconds(5) };          // caso um aviso se perca
    static readonly DispatcherTimer CoverAgain = new() { Interval = TimeSpan.FromSeconds(1.5) };    // a capa chega depois do titulo
    static Manager? _manager;
    static List<Session> _all = [];
    static bool _busy, _again, _readTrack;
    static string _track = "";
    static string? _id, _owner;                 // player atual; player dono do titulo e da capa guardados
    static volatile bool _list;
    static double _rate = 1;
    static DateTimeOffset _seekAt;

    public static int CoverSize { get; set; } = 192;
    public static Session? Session { get; private set; }
    public static GlobalSystemMediaTransportControlsSessionPlaybackInfo? Info { get; private set; }
    public static bool Playing { get; private set; }
    public static DateTime LastPlay { get; private set; }
    public static string Title { get; private set; } = "";
    public static string Artist { get; private set; } = "";
    public static string Album { get; private set; } = "";
    public static BitmapSource? Cover { get; private set; }
    public static Color? Color { get; private set; }
    public static TimeSpan Position { get; private set; }
    public static TimeSpan End { get; private set; }
    public static DateTimeOffset PositionAt { get; private set; }
    public static bool IsSpotify => _id is null || _id.Contains("spotify", StringComparison.OrdinalIgnoreCase);

    /// <summary>0 a 1: quanto da musica ja tocou agora; 0 quando nao ha duracao (ao vivo).</summary>
    public static double Part => End <= TimeSpan.Zero ? 0
        : Math.Clamp((Position.TotalSeconds + (Playing ? (DateTimeOffset.Now - PositionAt).TotalSeconds * _rate : 0)) / End.TotalSeconds, 0, 1);

    /// <summary>true quando a musica ou a capa mudou; false quando so o estado mudou.</summary>
    public static event Action<bool>? Changed;

    public static async void Start()
    {
        Soon.Tick += (_, _) => { Soon.Stop(); Refresh(); };
        Safety.Tick += (_, _) => Refresh();
        CoverAgain.Tick += (_, _) => { CoverAgain.Stop(); _readTrack = true; Refresh(); };
        while (_manager is null)
        {
            try { _manager = await Manager.RequestAsync(); }
            catch { await Task.Delay(3000); }
        }
        _manager.SessionsChanged += (_, _) => { _list = true; Later(true); };
        Safety.Start();
        Refresh();
    }

    static void Later(bool track) => Ui.BeginInvoke(() =>
    {
        _readTrack |= track;
        Soon.Start();
    });

    static void OnState(Session s, object e) => Later(false);
    static void OnTrack(Session s, object e) => Later(true);

    static bool Spotify(Session s) => s.SourceAppUserModelId.Contains("spotify", StringComparison.OrdinalIgnoreCase);

#if DEBUG
    static bool Ours(Session s) => s.SourceAppUserModelId is "SpotifyTest.exe" or "OtherTest.exe";     // os testes nunca mexem nos players de verdade
#else
    static bool Ours(Session s) => Settings.OtherPlayers || Spotify(s);
#endif

    /// <summary>Um player que fechou no meio da leitura nao pode atrapalhar os outros.</summary>
    static bool Live(Session s) { try { return s.GetPlaybackInfo()?.PlaybackStatus == Status.Playing; } catch { return false; } }

    static void Watch()
    {
        foreach (var s in _all)
        {
            s.PlaybackInfoChanged -= OnState;
            s.TimelinePropertiesChanged -= OnState;
            s.MediaPropertiesChanged -= OnTrack;
        }
        _all = _manager!.GetSessions().ToList();
        foreach (var s in _all)
        {
            s.PlaybackInfoChanged += OnState;
            s.TimelinePropertiesChanged += OnState;
            s.MediaPropertiesChanged += OnTrack;
        }
    }

    public static async void Refresh()
    {
        if (_manager is null) return;
        if (_busy) { _again = true; return; }
        _busy = true;
        bool track = false;
        try
        {
            var now = _manager.GetSessions();
            if (!now.Select(s => s.SourceAppUserModelId).SequenceEqual(_all.Select(s => s.SourceAppUserModelId)) || Info is null || _list) { _list = false; Watch(); }

            // Spotify tocando; outro player tocando; o que tocou por ultimo; Spotify parado
            var mine = _all.Where(Ours).ToList();
            var live = mine.Where(Live).ToList();
            var last = _id;
            var next = live.FirstOrDefault(Spotify) ?? live.FirstOrDefault(s => s.SourceAppUserModelId == last) ?? live.FirstOrDefault()
                ?? mine.FirstOrDefault(s => s.SourceAppUserModelId == last) ?? mine.FirstOrDefault(Spotify);
            var id = next?.SourceAppUserModelId;
            if (id != last) (_readTrack, _seekAt) = (true, default);
            // o titulo e a capa de um player nunca ficam no lugar dos de outro
            if (id is not null && id != _owner) (_owner, _track, Title, Artist, Album, Cover, Color) = (id, "", "", "", "", null, null);
            (Session, _id) = (next, id);
            Info = next?.GetPlaybackInfo();
            Playing = Info?.PlaybackStatus == Status.Playing;
            _rate = Info?.PlaybackRate is > 0 and var r ? r : 1;
            if (Playing) LastPlay = DateTime.UtcNow;
            if (next is not null)
            {
                var t = next.GetTimelineProperties();
                // logo depois de avancar, a posicao antiga ainda pode chegar: ignora
                if (t.LastUpdatedTime >= _seekAt || DateTimeOffset.Now - _seekAt > TimeSpan.FromSeconds(3))
                    (Position, End, PositionAt) = (t.Position, t.EndTime, t.LastUpdatedTime);
                if (_readTrack)
                {
                    _readTrack = false;
                    try { track = await ReadTrack(next); } catch { _readTrack = true; }      // sem titulo agora: tenta de novo no proximo aviso
                }
            }
        }
        catch { Session = null; _id = null; Info = null; Playing = false; }      // o player fechou no meio da leitura
        finally { _busy = false; }
        // um erro ao desenhar nao pode fechar o programa nem parar as outras barras
        foreach (Action<bool> show in Changed?.GetInvocationList() ?? []) try { show(track); } catch (Exception e) { ErrorLog.Write("media: changed", e); }
        if (_again) { _again = false; Refresh(); }
    }

    static readonly TimeSpan Limit = TimeSpan.FromSeconds(3);       // um player que fechou pode nunca responder

    static async Task<bool> ReadTrack(Session s)
    {
        var p = await s.TryGetMediaPropertiesAsync().AsTask().WaitAsync(Limit);
        if (p is null || string.IsNullOrEmpty(p.Title)) return false;
        var id = p.Title + "\n" + p.Artist;
        if (id != _track) { CoverAgain.Stop(); CoverAgain.Start(); }
        _track = id;
        (Title, Artist, Album) = (p.Title, p.Artist, p.AlbumTitle);
        try { Cover = await ReadCover(p).WaitAsync(Limit); } catch (TimeoutException) { Cover = null; }
        Color = Cover is null ? null : CoverColor.Of(Cover);
        return true;
    }

    static async Task<BitmapSource?> ReadCover(GlobalSystemMediaTransportControlsSessionMediaProperties p)
    {
        try
        {
            if (p.Thumbnail is null) return null;
            using var ras = await p.Thumbnail.OpenReadAsync();
            using var ms = new MemoryStream();
            await ras.AsStreamForRead().CopyToAsync(ms);
            ms.Position = 0;
            var b = new BitmapImage();
            b.BeginInit();
            b.CacheOption = BitmapCacheOption.OnLoad;
            b.DecodePixelHeight = CoverSize;
            b.StreamSource = ms;
            b.EndInit();
            b.Freeze();
            return b;
        }
        catch { return null; }
    }

    public static async void Send(Func<Session, Task<bool>> action)
    {
        try { if (Session is { } s) await action(s); } catch { }
        Later(false);
    }

    public static void Seek(double part)
    {
        if (End <= TimeSpan.Zero || Info?.Controls.IsPlaybackPositionEnabled != true) return;
        var to = End * Math.Clamp(part, 0, 1);
        Send(async s =>
        {
            bool ok = await s.TryChangePlaybackPositionAsync(to.Ticks);
            if (ok) (Position, PositionAt, _seekAt) = (to, DateTimeOffset.Now, DateTimeOffset.Now);
            return ok;
        });
    }

    /// <summary>Nome do processo do player atual, para o volume e para trazer a janela; null se nao der para saber.</summary>
    public static string? ProcessName()
    {
        if (_id is not { } id) return null;
#if !DEBUG
        if (IsSpotify) return "Spotify";
#endif
        foreach (var (key, name) in new[] { ("opera", "opera"), ("chrome", "chrome"), ("edge", "msedge"), ("brave", "brave"), ("firefox", "firefox"), ("308046B0AF4A39CB", "firefox"), ("vivaldi", "vivaldi"), ("ZuneMusic", "Microsoft.Media.Player") })
            if (id.Contains(key, StringComparison.OrdinalIgnoreCase)) return name;
        return id.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? System.IO.Path.GetFileNameWithoutExtension(id) : null;
    }
}
