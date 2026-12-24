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

    /// <summary>Escondido pelo atalho, ate usar o atalho de novo.</summary>
    public static bool Hidden { get; private set; }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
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
        timer.Tick += (_, _) => MakeBars();
        timer.Start();
        SetHotkeys();
        Media.Start();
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
