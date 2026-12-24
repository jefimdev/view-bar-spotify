using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Threading;
using static SpotifyBarWidget.Text;

namespace SpotifyBarWidget;

/// <summary>
/// Fundo 3D atras dos icones, num processo proprio ("--fundo"): so ele usa a placa de video, e a memoria volta quando e desligado.
/// Duas janelas dentro da area de trabalho: a cena, do tamanho do monitor, e uma invisivel sobre o painel, que recebe o mouse
/// (o WinRust entrega cliques a janelas menores que o monitor e deixa o resto para os icones).
/// </summary>
sealed class Backdrop
{
    [StructLayout(LayoutKind.Sequential)] struct PT { public int X, Y; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string? title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string? title);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr result);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h, ref PT p);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out PT p);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(PT p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint flags);
    [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
    [DllImport("user32.dll")] static extern IntPtr SetCapture(IntPtr h);
    [DllImport("user32.dll")] static extern bool ReleaseCapture();
    [DllImport("user32.dll")] static extern IntPtr LoadCursorW(IntPtr inst, IntPtr id);
    [DllImport("user32.dll")] static extern IntPtr SetCursor(IntPtr c);
    [DllImport("user32.dll")] static extern IntPtr OpenInputDesktop(uint flags, bool inherit, uint access);
    [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr h);

    const int Child = 0x40000000, Siblings = 0x04000000;

    readonly DispatcherTimer _frame = new(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(30) };
    readonly DispatcherTimer _check = new() { Interval = TimeSpan.FromMilliseconds(500) };
    readonly Stopwatch _clock = Stopwatch.StartNew();
    readonly Process? _parent;
    IntPtr _desktop, _host;
    HwndSource _picture = null!;
    MouseLayer _mouse = null!;
    Scene _scene = null!;
    Clip _clip = null!;
    Mirror _mirror = null!;
    int _wide, _high, _scale, _ticks, _frames;
    double _dpi = 1, _last;
    Motion _motion;
    PT _origin;                 // canto do monitor principal dentro da area de trabalho
    Point _down, _grab;
    Action? _target;
    bool _pressed, _dragging, _covered;

    public Backdrop(int parent)
    {
        try { _parent = Process.GetProcessById(parent); } catch { }
    }

    /// <summary>false quando nao ha area de trabalho do WinRust; o widget tenta de novo em alguns segundos.</summary>
    public bool Start()
    {
#if DEBUG
        if (Environment.GetCommandLineArgs().Contains("--en")) System.Globalization.CultureInfo.CurrentCulture = new("en-US");
#endif
        _desktop = FindWindowW("Progman", "rs-desktop");
        if (_desktop == IntPtr.Zero) return false;
        Refresh();
        _host = FindWindowExW(_desktop, IntPtr.Zero, "WorkerW", null);
        if (_host == IntPtr.Zero) return false;

        (_wide, _high, _scale) = (GetSystemMetrics(0), GetSystemMetrics(1), Mirror.MainDpi);
        ScreenToClient(_host, ref _origin);
        Media.CoverSize = 300;
        _picture = new HwndSource(new HwndSourceParameters("View Bar Spotify backdrop") { ParentWindow = _host, WindowStyle = Child | Siblings, PositionX = _origin.X, PositionY = _origin.Y, Width = _wide, Height = _high });
        _picture.CompositionTarget.BackgroundColor = Colors.Black;
        _dpi = _picture.CompositionTarget.TransformToDevice.M11;
        _scene = new Scene(_wide / _dpi, _high / _dpi);
        _scene.Middle = !IsWindowVisible(FindWindowExW(_desktop, IntPtr.Zero, "SysListView32", null));       // sem icones, fica no meio
        _scene.Apply(_design = Design.Load(), _dpi);
        _motion = Settings.Backdrop;
        _picture.RootVisual = _scene;

        _mouse = new MouseLayer(_host, Mouse);
        _clip = new Clip(_scene.ClipBox, _picture.Handle) { Ready = _scene.ShowClip };
        _mirror = new Mirror(_desktop, _wide, _high);
        _picture.Disposed += (_, _) => Application.Current?.Shutdown();      // a area de trabalho foi reiniciada

        Media.Changed += _ => { bool had = _scene.HasPanel; _scene.ShowMedia(_covered || _motion == Motion.Parado); if (had != _scene.HasPanel) PlaceMouse(); ShowClip(); };
        _frame.Tick += (_, _) => Frame();
        _check.Tick += (_, _) => Check();
        SetWindowPos(_picture.Handle, new IntPtr(1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010 | 0x0040);
        PlaceMouse();
        Media.Start();
        _check.Start();
        _frame.Start();
#if DEBUG
        Log($"camada de video {RenderCapability.Tier >> 16}");
#endif
        return true;
    }

    public void Stop()
    {
        _frame.Stop(); _check.Stop();
        // um erro num passo nao impede os outros
        foreach (var step in new Action[] { () => _mirror?.Dispose(), () => _clip?.Close(), () => _mouse?.Close(), () => _picture?.Dispose(), Refresh })
            try { step(); } catch (Exception e) { ErrorLog.Write("backdrop: stop", e); }
    }

    /// <summary>Pede ao WinRust para olhar de novo quais janelas estao no fundo.</summary>
    void Refresh() => SendMessageTimeoutW(_desktop, 0x052C, 0xD, 1, 2, 1000, out _);

    void PlaceMouse()
    {
        var r = _scene.Area;
        int x = Math.Max(0, (int)(r.X * _dpi)), y = Math.Max(0, (int)(r.Y * _dpi));
        int w = Math.Min(_wide, (int)(r.Right * _dpi)) - x, h = Math.Min(_high, (int)(r.Bottom * _dpi)) - y;
        SetWindowPos(_mouse.Handle, IntPtr.Zero, _origin.X + x, _origin.Y + y, w, h, 0x0010u | (_scene.HasPanel ? 0x0040u : 0x0080u));
        _corner = new(x, y);
        Refresh();
    }

    Point _corner;

    /// <summary>
    /// O clipe inteiro, se o Spotify estiver mostrando o video; senao a previa, se houver. Pausa junto com a musica e quando ninguem ve.
    /// </summary>
    void ShowClip()
    {
        bool want = _design.Clip && _motion != Motion.Parado && Media.Session is not null && Media.IsSpotify;
        _mirror.Want(want && !NoMirror);
        _mirror.Look(want && !_covered && !NoMirror && (Media.Playing || _mirror.On));      // em pausa nao procura: varrer o Spotify custa caro
        if (!_covered)
        {
            var track = Media.Title + "\t" + Media.Artist;
            if (track != _track) (_track, _since) = (track, DateTime.UtcNow);
            if (Mirrored(want)) return;
            // a previa so entra se o video do Spotify nao aparecer logo
            var id = want && DateTime.UtcNow - _since > TimeSpan.FromSeconds(4) ? Videos.For(Media.Title, Media.Artist) : null;
            if (id != _video)
            {
                _video = id;
                _scene.ShowClip(false);
            }
            _clip.Run(Media.Playing, true);
            _clip.Show(id);
        }
        else _clip.Run(false, false);
    }

#if DEBUG
    static readonly bool NoMirror = Environment.GetEnvironmentVariable("SEM_ESPELHO") is not null;
#else
    const bool NoMirror = false;
#endif

    /// <summary>Poe ou tira o video do Spotify de tras da cena. true enquanto ele esta la.</summary>
    bool Mirrored(bool want)
    {
        if (want && _mirror.Found is not null)
        {
            if (_mirror.On && _mirror.Follow()) return true;
            if (!_mirror.On)
            {
                _clip.Show(_video = null);
                _picture.RootVisual = null;
                _scene.Over(true);
                if (_mirror.Open(_scene, _dpi)) { Log("ESPELHO entrou"); return true; }
            }
        }
        if (_picture.RootVisual is null)
        {
            _mirror.Close();
            _scene.Over(false);
            _picture.RootVisual = _scene;
            Log("ESPELHO saiu");
        }
        return false;
    }

    string _track = "";
    DateTime _since;
    string? _video;
    Design _design = null!;

    /// <summary>Le as opcoes de novo e so mexe na cena se alguma mudou.</summary>
    void Apply()
    {
        var d = Design.Load();
        if (d == _design || _pressed) return;
        _scene.Apply(_design = d, _dpi);
        PlaceMouse();
    }

    // ---------- quadros ----------

    void Frame()
    {
        double now = _clock.Elapsed.TotalSeconds, dt = Math.Min(0.1, now - _last);
        _last = now;
        if (++_frames % 4 == 0) Apply();         // a janela Personalizar mostra a mudanca enquanto arrasta
        _clip.Step();
        _mirror.Step(dt);
        GetCursorPos(out var p);
        bool inside = p.X >= 0 && p.Y >= 0 && p.X < _wide && p.Y < _high;
        _scene.Step(dt, inside ? p.X * 2.0 / _wide - 1 : 0, inside ? p.Y * 2.0 / _high - 1 : 0, _motion switch { Motion.Forte => 2.2, Motion.Parado => 0, _ => 1 });
#if DEBUG
        _count++;
#endif
    }

    /// <summary>Duas vezes por segundo: coberto por janelas? configuracao mudou? o widget ainda esta aberto?</summary>
    void Check()
    {
        if (_parent is null or { HasExited: true } || Settings.Backdrop == Motion.Desligado || !IsWindow(_host) || GetSystemMetrics(0) != _wide || GetSystemMetrics(1) != _high || Mirror.MainDpi != _scale || _picture.CompositionTarget.TransformToDevice.M11 != _dpi || Scene.Stale)
        {
            Application.Current.Shutdown();
            return;
        }
        bool covered = !Seen();
        if (covered != _covered)
        {
            _covered = covered;
            _last = _clock.Elapsed.TotalSeconds;
            ShowClip();
            if (covered) _frame.Stop(); else { _scene.ShowTime(); _frame.Start(); }
#if DEBUG
            Log(covered ? "COBERTO, parou" : "VISIVEL, voltou");
#endif
        }
        Pulse.Run(!_covered && _scene.HasFx && Media.Playing && _motion != Motion.Parado);      // sem musica, ninguem le o som
        if (_covered) return;
        if (_motion != Settings.Backdrop) _motion = Settings.Backdrop;
        ShowClip();
        if (Media.Playing) _scene.ShowTime();
        if (++_ticks % 2 == 0) _scene.ShowClock();
        GetCursorPos(out var p);
        if (!_pressed && WindowFromPoint(p) != _mouse.Handle) _scene.Hover(null);
    }

    /// <summary>Alguma parte do monitor ainda mostra a area de trabalho?</summary>
    bool Seen()
    {
#if DEBUG
        if (Forced is { } f) return f;
#endif
        // bloqueado, a area de trabalho em uso e outra: ninguem ve
        var desk = OpenInputDesktop(0, false, 0x0100);
        if (desk == IntPtr.Zero) return false;
        CloseDesktop(desk);
        for (int y = 0; y < 6; y++)
            for (int x = 0; x < 9; x++)
            {
                var h = WindowFromPoint(new PT { X = (2 * x + 1) * _wide / 18, Y = (2 * y + 1) * (_high - 40) / 12 });
                if (h != IntPtr.Zero && GetAncestor(h, 2) == _desktop) return true;
            }
        return false;
    }

    // ---------- mouse ----------

    IntPtr? Mouse(IntPtr h, uint msg, IntPtr w, IntPtr l)
    {
        Point Here() => new((_corner.X + (short)((long)l & 0xffff)) / _dpi, (_corner.Y + (short)(((long)l >> 16) & 0xffff)) / _dpi);
        switch (msg)
        {
            case 0x0021: return 3;                          // nao tira o foco do programa em uso
            case 0x0020: SetCursor(LoadCursorW(IntPtr.Zero, _hand ? 32649 : 32512)); return 1;
            case 0x0200:
                var p = Here();
                if (_pressed && _target is null && (_dragging || (p - _down).Length > 5))
                {
                    _dragging = true;
                    _scene.MoveTo(_grab + (p - _down));
                }
                else if (!_pressed) _hand = _scene.Hover(p) || _scene.Target(p) is not null;
                break;
            case 0x0201:
            case 0x0203:
                (_down, _grab, _pressed, _dragging) = (Here(), _scene.Centre, true, false);
                _target = _scene.Target(_down);
                SetCapture(h);
                break;
            case 0x0202:
                if (!_pressed) break;
                bool click = !_dragging;
                Drop();
                ReleaseCapture();
                if (click && _target is { } run && (Here() - _down).Length < 25) run();
                break;
            case 0x0215: Drop(); break;                     // perdeu o mouse no meio (Alt+Tab, tela de senha): solta o painel
            case 0x0205:
                try { using var ask = EventWaitHandle.OpenExisting(App.AskName(_parent!.Id)); ask.Set(); } catch { }
                break;
            case 0x020A: if (AppVolume.Wheel((short)((long)w >> 16)) is not 0 and var step) Volume(step); break;
            default: return null;
        }
        return IntPtr.Zero;
    }

    void Drop()
    {
        _pressed = false;
        if (!_dragging) return;
        _dragging = false;
        Settings.BackdropPlace = ((int)(_scene.Centre.X * _dpi), (int)(_scene.Centre.Y * _dpi));
        PlaceMouse();
    }

    bool _hand;

    async void Volume(float step)
    {
        float? v = null;
        var app = Media.ProcessName();
        try { if (app is not null) v = await Task.Run(() => AppVolume.Change(app, step)); } catch { }
        _scene.Toast(v is null ? T("No audio", "Sem áudio") : $"Volume {v:P0}");
    }

    [Conditional("DEBUG")]
    static void Log(string s) { Console.WriteLine(s); Console.Out.Flush(); }

#if DEBUG
    public static bool? Forced;
    int _count;

    /// <summary>Comandos do teste pela entrada padrao.</summary>
    public void Listen() => Task.Run(() =>
    {
        while (Console.ReadLine() is { } line)
            Application.Current.Dispatcher.Invoke(() =>
            {
                if (line == "ver") Forced = true;
                if (line == "cobrir") Forced = false;
                if (line == "normal") Forced = null;
                if (line == "quadros") { Log($"QUADROS {_count / _clock.Elapsed.TotalSeconds:0.0}"); _count = 0; _clock.Restart(); _last = 0; }
                if (line == "pontos") Log("PONTOS " + string.Join(";", _scene.Spots().Select(p => FormattableString.Invariant($"{p.Key}={p.Value.X * _dpi - _corner.X:0},{p.Value.Y * _dpi - _corner.Y:0}"))));
                if (line.StartsWith("apple ")) _ = Videos.Apple(line[6..].Split('|')[0], line.Split('|')[1]).ContinueWith(r => Log($"APPLE {line[6..]} => {(r.IsFaulted ? r.Exception!.InnerException!.Message : r.Result)}"));
                if (line == "estado") Log($"ESTADO {Media.Title} | tocando {Media.Playing} | aleatorio {Media.Info?.IsShuffleActive} | repetir {Media.Info?.AutoRepeatMode} | pos {(Media.Position / (Media.End == default ? TimeSpan.FromSeconds(1) : Media.End)):0.00} | fundo {Settings.Scenery} | centro {_scene.Centre.X:0},{_scene.Centre.Y:0} | {_scene.FxNow} | clipe {_video} {_clip.Last} mudo {_clip.Muted}");
            });
    });
#endif
}
