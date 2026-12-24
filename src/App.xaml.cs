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
    static DateTime _opened, _next;
    static int _quick;
    bool _ready, _failed;
    readonly long _born = Environment.TickCount64;

    [System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string? title);
    /// <summary>O fundo 3D mora na area de trabalho do WinRust; sem ela nao ha onde abrir.</summary>
    public static bool HasDesktop => FindWindowW("Progman", "rs-desktop") != IntPtr.Zero;

    /// <summary>Escondido pelo atalho, ate usar o atalho de novo.</summary>
    public static bool Hidden { get; private set; }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        int f = Array.IndexOf(e.Args, "--fundo");
        AppDomain.CurrentDomain.UnhandledException += (_, x) => ErrorLog.Write("fatal", x.ExceptionObject as Exception);
        // seguir em frente deixaria relogios do WPF parados para sempre: fecha em ordem e abre de novo.
        // O fundo devolve o miniplayer e o widget abre outro; o widget so se reabre se ja durou 1 min, para nao virar um ciclo
        DispatcherUnhandledException += (_, x) =>
        {
            ErrorLog.Write(f >= 0 ? "backdrop" : "widget", x.Exception);
            x.Handled = true;
            if (_failed) return;
            _failed = true;
            if (f < 0 && _ready && Environment.TickCount64 - _born > 60_000) try { System.Diagnostics.Process.Start(Environment.ProcessPath!); } catch { }
            Shutdown(1);
        };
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
            try { if (EventWaitHandle.TryOpenExisting(Single + ".close", out var open)) using (open) open.Set(); }
            catch (UnauthorizedAccessException) { ErrorLog.Write("close: the widget is running as administrator"); }
            Shutdown();
            return;
        }
        // "--style glass" / "--style bar": usado pelos comandos do mod
        int i = Array.IndexOf(e.Args, "--style");
        if (i >= 0 && i + 1 < e.Args.Length) Settings.Look = e.Args[i + 1] == "glass" ? Look.Glass : Look.Padrao;
        _single = new Mutex(true, Single, out bool first);
        // "viewbar off" e logo "viewbar": espera o anterior terminar de sair
        try { first = first || _single.WaitOne(5000); } catch (AbandonedMutexException) { first = true; }
        if (!first) { Shutdown(); return; }
        _close = new EventWaitHandle(false, EventResetMode.AutoReset, Single + ".close");       // antes de tudo, para nenhum "viewbar off" se perder

        // janelas pequenas e transparentes: a placa de video so gastaria memoria
        RenderOptions.ProcessRenderMode = RenderMode.SoftwareOnly;

        // um widget por barra; um monitor ligado depois ganha o dele em ate 10 s
        MakeBars();
        var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(10) };
        timer.Tick += (_, _) => { MakeBars(); KeepBackdrop(); };
        timer.Start();
        KeepBackdrop();
        if (Settings.Backdrop == Motion.Desligado) System.Threading.Tasks.Task.Run(Mirror.Rescue);
        SetHotkeys();
        Media.Start();
        ThreadPool.RegisterWaitForSingleObject(_close, (_, _) => Dispatcher.BeginInvoke(() => Shutdown()), null, -1, true);
        // o botao direito no painel do fundo 3D pede esta janela
        _ask = new EventWaitHandle(false, EventResetMode.AutoReset, AskName(Environment.ProcessId));
        ThreadPool.RegisterWaitForSingleObject(_ask, (_, _) => Dispatcher.BeginInvoke(Customize.Open), null, -1, false);
        _ready = true;
#if DEBUG
        if (e.Args.Contains("--personalizar")) Customize.Open();
#endif
    }

    /// <summary>Abre o fundo 3D quando ligado, e de novo se a area de trabalho reiniciar. Ele fecha sozinho ao ser desligado.</summary>
    public static void KeepBackdrop(bool now = false)
    {
        if (Settings.Backdrop == Motion.Desligado || _backdrop is { HasExited: false }) return;
        if (_backdrop is not null)
        {
            // fechou logo depois de abrir: tenta em 10 s, 20 s, 40 s... ate 5 min
            _quick = DateTime.UtcNow - _opened < TimeSpan.FromSeconds(30) ? _quick + 1 : 0;
            _next = _quick == 0 ? default : DateTime.UtcNow.AddSeconds(Math.Min(300, 5 << Math.Min(_quick, 6)));
            if (_quick == 3) ErrorLog.Write("backdrop closes right after opening");
            _backdrop.Dispose();
            _backdrop = null;
        }
        if (now) (_quick, _next) = (0, default);
        if (DateTime.UtcNow < _next) return;
        if (!HasDesktop) { ErrorLog.Write("backdrop: no WinRust desktop"); return; }
        _opened = DateTime.UtcNow;
        try { _backdrop = System.Diagnostics.Process.Start(Environment.ProcessPath!, ["--fundo", Environment.ProcessId.ToString()]); }
        catch (Exception e) { ErrorLog.Write("backdrop: start", e); }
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
        (Settings.Key("toggle", Hotkeys.Types(System.Windows.Input.Key.S) ? "Ctrl+Alt+Home" : "Ctrl+Alt+S"), Toggle),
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
