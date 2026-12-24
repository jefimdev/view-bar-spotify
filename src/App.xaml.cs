using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;

namespace SpotifyBarWidget;

public partial class App : Application
{
#if DEBUG
    const string Single = "SpotifyBarWidget.teste";
#else
    const string Single = "SpotifyBarWidget.single";
#endif
    static readonly List<MainWindow> Bars = [];
    Mutex? _single;
    EventWaitHandle? _ask, _close;
    public static string AskName(int pid) => $"SpotifyBarWidget.personalizar.{pid}";
    static System.Diagnostics.Process? _backdrop;

    /// <summary>Escondido pelo atalho, ate usar o atalho de novo.</summary>
    public static bool Hidden { get; private set; }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        int f = Array.IndexOf(e.Args, "--fundo");
        if (f >= 0)
        {
            var b = new Backdrop(f + 1 < e.Args.Length && int.TryParse(e.Args[f + 1], out var pid) ? pid : 0);
            Exit += (_, _) => b.Stop();
            if (!b.Start()) Shutdown();
#if DEBUG
            b.Listen();
#endif
            return;
        }
        // "viewbar off": pede ao widget aberto para sair; o fundo 3D sai junto e devolve o miniplayer do Spotify
        if (e.Args.Contains("--close"))
        {
            if (EventWaitHandle.TryOpenExisting(Single + ".close", out var open)) using (open) open.Set();
            Shutdown();
            return;
        }
        // "--style glass" / "--style bar": usado pelos comandos do mod
        int i = Array.IndexOf(e.Args, "--style");
        if (i >= 0 && i + 1 < e.Args.Length) Settings.Look = e.Args[i + 1] == "glass" ? Look.Glass : Look.Padrao;
        _single = new Mutex(true, Single, out bool first);
        if (!first) { Shutdown(); return; }

        // janelas pequenas e transparentes: a placa de video so gastaria memoria
        RenderOptions.ProcessRenderMode = RenderMode.SoftwareOnly;

        // um widget por barra; um monitor ligado depois ganha o dele em ate 10 s
        MakeBars();
        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(10) };
        timer.Tick += (_, _) => { MakeBars(); KeepBackdrop(); };
        timer.Start();
        KeepBackdrop();
        SetHotkeys();
        Media.Start();
        _close = new EventWaitHandle(false, EventResetMode.AutoReset, Single + ".close");
        ThreadPool.RegisterWaitForSingleObject(_close, (_, _) => Dispatcher.BeginInvoke(() => Shutdown()), null, -1, true);
        // o botao direito no painel do fundo 3D pede esta janela
        _ask = new EventWaitHandle(false, EventResetMode.AutoReset, AskName(Environment.ProcessId));
        ThreadPool.RegisterWaitForSingleObject(_ask, (_, _) => Dispatcher.BeginInvoke(Customize.Open), null, -1, false);
#if DEBUG
        if (e.Args.Contains("--personalizar")) Customize.Open();
#endif
    }

    /// <summary>Abre o fundo 3D quando ligado, e de novo se a area de trabalho reiniciar. Ele fecha sozinho ao ser desligado.</summary>
    public static void KeepBackdrop()
    {
        if (Settings.Backdrop == Motion.Desligado || _backdrop is { HasExited: false }) return;
        try { _backdrop = System.Diagnostics.Process.Start(Environment.ProcessPath!, ["--fundo", Environment.ProcessId.ToString()]); } catch { }
    }

    static void MakeBars()
    {
        for (int n = Math.Min(4, 1 + Native.OtherBars().Count); Bars.Count < n;)
        {
            var w = new MainWindow(Bars.Count);
            Bars.Add(w);
            w.Start();
        }
    }

    public static void SetHotkeys() => Hotkeys.Start(
        (Settings.Key("toggle", "Ctrl+Alt+S"), Toggle),
        (Settings.Key("volume_up", "Ctrl+Alt+Up"), () => Volume(0.05f)),
        (Settings.Key("volume_down", "Ctrl+Alt+Down"), () => Volume(-0.05f)));

    static void Toggle()
    {
        Hidden = !Hidden;
        foreach (var b in Bars) b.Place();
    }

    public static async void Volume(float step)
    {
        float? v = null;
        var app = Media.ProcessName();
        try { if (app is not null) v = await Task.Run(() => AppVolume.Change(app, step)); } catch { }
        foreach (var b in Bars) b.ShowVolume(v);
    }
}
