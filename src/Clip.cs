using System.IO;
using System.Text;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;
using Microsoft.Web.WebView2.Core;

namespace SpotifyBarWidget;

/// <summary>
/// Clipe oficial no player do proprio Spotify (Embed) ou a previa da Apple, sem login e sem som, desenhado dentro da cena.
/// O navegador so existe enquanto a musica tem clipe.
/// </summary>
sealed class Clip(Canvas box, IntPtr window)
{
    const string Page = "https://view-bar-spotify.invalid/";
    CoreWebView2Environment? _env;
    CoreWebView2CompositionController? _web;
    VisualImage? _image;
    Border? _veil;
    string? _id;
    int _turn, _lost;
    bool _run, _seen = true;

    /// <summary>O video comecou (true), ou nao deu para tocar (false).</summary>
    public Action<bool>? Ready;
#if DEBUG
    public string Last = "";
    public bool Muted => _web?.CoreWebView2?.IsMuted ?? true;
#endif

    public async void Show(string? id)
    {
        if (id == _id) return;
        _id = id;
        int me = ++_turn;
        Close();
        if (id is null) return;
        try
        {
            _env ??= await CoreWebView2Environment.CreateAsync(null, Path.Combine(AppContext.BaseDirectory, "web"), new CoreWebView2EnvironmentOptions("--autoplay-policy=no-user-gesture-required"));
            if (me != _turn) return;
            var env = _env;
            // a pagina e desenhada em 1280x720 (a previa nao tem mais que isso) e ampliada ate cobrir a tela em qualquer formato.
            // os controles ficam pequenos nas bordas, e 12% de sobra os deixa para fora, mais embaixo por causa da legenda
            const double w = 1280, h = 720;
            // o video da Apple vem sem controles e nao precisa da sobra
            bool file = id.StartsWith("https:");
            double grow = Math.Max(box.Width / w, box.Height / h) * (file ? 1 : 1.12);
            var image = _image = new VisualImage((int)w, (int)h);
            var veil = _veil = new Border { Child = new Image { Source = image.Bitmap, Width = w, Height = h }, Opacity = 0, RenderTransformOrigin = new(0.5, 0.5), RenderTransform = new System.Windows.Media.TransformGroup { Children = { new System.Windows.Media.ScaleTransform(grow, grow), new System.Windows.Media.TranslateTransform(0, file ? 0 : grow * h * 0.02) } } };
            Canvas.SetLeft(veil, (box.Width - w) / 2); Canvas.SetTop(veil, (box.Height - h) / 2);
            box.Children.Add(veil);
            var web = await env.CreateCoreWebView2CompositionControllerAsync(window);
            if (me != _turn) { web.Close(); return; }
            _web = web;
            web.RootVisualTarget = image.Visual;
            web.BoundsMode = CoreWebView2BoundsMode.UseRawPixels;
            web.ShouldDetectMonitorScaleChanges = false;
            web.RasterizationScale = 1;
            web.Bounds = new System.Drawing.Rectangle(0, 0, (int)w, (int)h);
            web.ZoomFactor = 1.0 / 3;
            web.DefaultBackgroundColor = System.Drawing.Color.Black;
            var core = web.CoreWebView2;
            core.IsMuted = true;                    // o som e o do Spotify que ja esta tocando
            core.Settings.AreDefaultContextMenusEnabled = core.Settings.AreDevToolsEnabled = core.Settings.IsStatusBarEnabled = core.Settings.IsZoomControlEnabled = core.Settings.AreBrowserAcceleratorKeysEnabled = false;
            core.PermissionRequested += (_, e) => e.State = CoreWebView2PermissionState.Deny;     // ninguem ve a pagina para responder
            core.DownloadStarting += (_, e) => e.Cancel = true;
            core.AddWebResourceRequestedFilter(Page + "*", CoreWebView2WebResourceContext.Document);
            core.WebResourceRequested += (_, e) => { if (e.Request.Uri == Page) e.Response = env.CreateWebResourceResponse(new MemoryStream(Encoding.UTF8.GetBytes(file ? File(id, _run) : Html(id, _run))), 200, "OK", "Content-Type: text/html; charset=utf-8"); };
            core.NavigationStarting += (_, e) => { if (e.Uri != Page) e.Cancel = true; };        // so esta pagina
            core.NewWindowRequested += (_, e) => e.Handled = true;
            core.WebMessageReceived += (_, e) =>
            {
                var m = e.TryGetWebMessageAsString();
#if DEBUG
                Last = m;
#endif
                if (me != _turn) return;
                if (m == "tocando") { Fade(1); Ready?.Invoke(true); }
                // parado, o player mostra os botoes no meio do video
                if (m == "parou") { Fade(0); Ready?.Invoke(false); }
                if (m == "erro") { Fade(0); Ready?.Invoke(false); }
            };
            core.ProcessFailed += (_, _) => box.Dispatcher.BeginInvoke(() => { if (me == _turn) { Close(); Ready?.Invoke(false); } });
            web.IsVisible = _seen;
            core.Navigate(Page);
        }
        catch                       // sem WebView2 no Windows, por exemplo
        {
            if (me == _turn) { Close(); Ready?.Invoke(false); }
        }
    }

    /// <summary>Toca ou pausa. Coberto, o navegador tambem para de desenhar.</summary>
    public void Run(bool on, bool seen)
    {
        bool run = on && seen;
        if (run == _run && seen == _seen) return;
        (_run, _seen) = (run, seen);
        if (_web is null) return;
        try { _web.IsVisible = seen; _ = _web.CoreWebView2?.ExecuteScriptAsync($"window.want={(run ? "true" : "false")};window.go&&go()"); } catch { }
    }

    void Fade(double to) => _veil?.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(to, TimeSpan.FromSeconds(to > 0 ? 0.8 : 0.15)));

    /// <summary>Um quadro da cena: traz a imagem nova do video.</summary>
    public void Step()
    {
        try { _image?.Step(); }
        catch                       // a placa de video reiniciou: comeca de novo, ate tres vezes, em vez de ficar com a imagem parada
        {
            _turn++;
            Close();
            Ready?.Invoke(false);
            if (_lost++ < 3) _id = null;
        }
    }

    public void Close()
    {
        box.Children.Clear();
        try { _web?.Close(); } catch { }
        try { _image?.Dispose(); } catch { }
        (_web, _image, _veil) = (null, null, null);
    }

    /// <summary>So o video, em ciclo. Em pausa a imagem fica parada.</summary>
    static string File(string url, bool want) => $$"""
        <!doctype html><meta charset="utf-8"><style>html,body{margin:0;height:100%;background:#000;overflow:hidden}video{display:block;width:100%;height:100%;object-fit:cover}</style>
        <video id="v" muted loop playsinline preload="auto"></video>
        <script>
        const say = m => chrome.webview.postMessage(m), v = document.getElementById('v');
        let shown = false;
        window.want = {{(want ? "true" : "false")}};
        window.go = () => want ? v.play().catch(() => {}) : v.pause();
        v.onplaying = () => { if (!shown) { shown = true; say('tocando'); } };
        v.onerror = () => say('erro');
        v.src = {{System.Text.Json.JsonSerializer.Serialize(url)}};
        go();
        setInterval(() => say('pos ' + Math.round(v.currentTime * 1000) + '/' + Math.round(v.duration * 1000) + (v.paused ? ' pausa' : '')), 1000);
        </script>
        """;

    static string Html(string id, bool want) => $$"""
        <!doctype html><meta charset="utf-8"><style>html,body{margin:0;height:100%;background:#000;overflow:hidden}iframe{display:block;border:0}</style><div id="v"></div>
        <script>
        const say = m => chrome.webview.postMessage(m);
        let c, seen = false, paused = true, at = 0, end = 0, stuck = 0, shown = false;
        window.want = {{(want ? "true" : "false")}};
        window.go = () => { if (!c) return; if (!want && shown) { shown = false; say('parou'); } if (want && paused) c.play(); if (!want && !paused) c.pause(); };
        window.onSpotifyIframeApiReady = api => api.createController(document.getElementById('v'), { uri: 'spotify:track:{{id}}', width: '100%', height: '100%', theme: 'dark' }, e => {
          e.addListener('ready', () => { c = e; go(); });
          e.addListener('playback_update', ({ data: d }) => {
            paused = d.isPaused;
            if (!paused && d.position > 0) { seen = true; if (!shown) { shown = true; setTimeout(() => shown && say('tocando'), 500); } }
            if (paused && shown) { shown = false; say('parou'); }
            [at, end] = [d.position, d.duration];
            say('pos ' + d.position + '/' + d.duration + (paused ? ' pausa' : ''));
          });
        });
        // a previa acaba em uns 30 s: volta ao comeco um pouco antes, sem o convite do final. Se o player nao obedecer, carrega a faixa de novo
        setInterval(() => {
          if (!c || !want || !seen || !end || at < end - 1500) { stuck = 0; return; }
          stuck++;
          if (stuck === 1) { c.seek(0); c.play(); say('volta 1'); }
          else if (stuck === 6) { paused = true; at = 0; c.loadUri('spotify:track:{{id}}'); setTimeout(() => want && c.play(), 900); say('volta 2'); }
        }, 300);
        setTimeout(() => seen || !want || say('erro'), 15000);
        </script>
        <script src="https://open.spotify.com/embed/iframe-api/v1" async onerror="chrome.webview.postMessage('erro')"></script>
        """;
}
