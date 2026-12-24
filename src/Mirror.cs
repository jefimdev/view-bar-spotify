using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Interop;
using System.Windows.Media;

namespace SpotifyBarWidget;

/// <summary>
/// Clipe inteiro, no tempo da musica: o Windows mostra ao vivo, na tela toda, o pedaco da janela do Spotify onde o video toca
/// (o mesmo recurso das miniaturas do Alt+Tab). Nada e gravado nem copiado; quem toca o video e o Spotify.
/// O Windows so faz isso em janela solta, entao sao duas logo acima da area de trabalho, que deixam o mouse passar:
/// a do video e, por cima, uma transparente com o nome e o painel.
/// Para a imagem ficar nitida, o video vai para o miniplayer do proprio Spotify, aumentado e guardado fora da tela.
/// </summary>
sealed class Mirror : IDisposable
{
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct Thumb { public uint Flags; public RECT To, From; public byte Opacity; public int Visible, ClientOnly; }
    delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("dwmapi.dll")] static extern int DwmRegisterThumbnail(IntPtr to, IntPtr from, out IntPtr id);
    [DllImport("dwmapi.dll")] static extern int DwmUnregisterThumbnail(IntPtr id);
    [DllImport("dwmapi.dll")] static extern int DwmUpdateThumbnailProperties(IntPtr id, ref Thumb p);
    [DllImport("dwmapi.dll")] static extern int DwmExtendFrameIntoClientArea(IntPtr h, ref RECT margins);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int i);
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
    [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern int SetWindowLongW(IntPtr h, int i, int v);
    [DllImport("user32.dll")] static extern bool SetLayeredWindowAttributes(IntPtr h, uint key, byte alpha, uint flags);

    const int Popup = unchecked((int)0x80000000), Pass = 0x80000 | 0x20 | 0x80 | 0x08000000;     // em camadas, mouse atravessa, fora do Alt+Tab, sem foco

    /// <summary>Janela do Spotify e o lugar do video dentro dela.</summary>
    public sealed record Spot(IntPtr Window, int X, int Y, int W, int H);

    readonly IntPtr _desktop;
    readonly int _w, _h;
    readonly CancellationTokenSource _end = new();
    volatile bool _look, _want;
    volatile Spot? _spot;
    HwndSource? _video, _over;
    IntPtr _thumb;
    Spot? _now;
    double _light;

    public Mirror(IntPtr desktop, int w, int h)
    {
        (_desktop, _w, _h) = (desktop, w, h);
        new Thread(Search) { IsBackground = true, Name = "video do Spotify" }.Start();
    }

    /// <summary>Onde o video esta agora, ou null: sem clipe, em modo audio, minimizado ou fora da vista.</summary>
    public Spot? Found => _spot;
    /// <summary>Procura so quando alguem ve; parado, o ultimo lugar continua valendo.</summary>
    public void Look(bool on) => _look = on;
    /// <summary>O clipe esta ligado, visivel ou nao. Desligado, o miniplayer volta ao normal.</summary>
    public void Want(bool on) => _want = on;
    public bool On => _over is not null;

    // ---------- achar o video ----------

    void Search()
    {
        AutomationElement? box = null;
        IntPtr window = IntPtr.Zero;
        int lost = 9, idle = 0;
        bool tried = false;
        for (int n = 0; !_end.Token.WaitHandle.WaitOne(500); n++)
        {
            idle = _want ? 0 : idle + 1;
            if (idle == 6) { GiveBack(); (box, tried) = (null, false); }
            if (!_look) continue;
            Spot? spot = null;
            try
            {
                if (box is not null) spot = Measure(window, box);
                // a procura completa custa uns 80 ms: logo que o video some e, depois, a cada 2 s
                if (spot is null && (lost < 4 || n % 4 == 0))
                {
                    box = null;
                    var all = Windows();
                    var mini = all.FirstOrDefault(IsMini);
                    if (mini != IntPtr.Zero) Adopt(mini);
                    foreach (var h in mini != IntPtr.Zero ? [mini] : all)
                        if ((h == mini ? MiniBox(h) : Box(h)) is { } b && Measure(h, b) is { } s) { (window, box, spot) = (h, b, s); break; }
                }
                // uma vez por video: se a pessoa fechar o miniplayer, fica fechado
                if (spot is not null && !tried) { tried = true; if (!IsMini(window) && Enlarge(window)) box = null; }
            }
            catch { box = null; }           // a pagina do Spotify mudou no meio da leitura
            // na troca de musica o quadro some por um instante
            lost = spot is null ? lost + 1 : 0;
            if (spot is not null || lost > 2) _spot = spot;
            if (lost == 8) tried = false;
        }
        GiveBack();
        _done.Set();
    }

    // ---------- miniplayer grande ----------

    const int Sliver = 10;          // o que sobra na tela: sem nada a vista, o Spotify para de desenhar. Quase tudo e a borda invisivel da janela
    readonly ManualResetEventSlim _done = new();
    IntPtr _mini;
    RECT _was;

    /// <summary>Janela do Spotify sem os botoes de minimizar e maximizar, e com a pagina do miniplayer dentro.</summary>
    static bool IsMini(IntPtr h) => (GetWindowLongW(h, -16) & 0x30000) == 0 && MiniPage(h) is not null;

    static AutomationElement? MiniPage(IntPtr h) => AutomationElement.FromHandle(h).FindFirst(TreeScope.Descendants, new PropertyCondition(AutomationElement.NameProperty, "Spotify MiniPlayer"));

    static AutomationElement? MiniBox(IntPtr h)
    {
        static AutomationElement? Go(AutomationElement e, int deep)
        {
            if (e.Current.ClassName.Contains("VideoPlayer")) return e;
            if (deep == 0) return null;
            for (var c = TreeWalker.RawViewWalker.GetFirstChild(e); c is not null; c = TreeWalker.RawViewWalker.GetNextSibling(c))
                if (Go(c, deep - 1) is { } found) return found;
            return null;
        }
        return MiniPage(h) is { } page ? Go(page, 6) : null;
    }

    static int Right => GetSystemMetrics(76) + GetSystemMetrics(78);

    /// <summary>Aperta o botao de miniplayer do Spotify e guarda a janela que abre.</summary>
    bool Enlarge(IntPtr main)
    {
        var buttons = AutomationElement.FromHandle(main).FindAll(TreeScope.Descendants, new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button));
        foreach (AutomationElement b in buttons)
        {
            if (!Regex.IsMatch(b.Current.Name, "mini.?(player|r?rep|lect)", RegexOptions.IgnoreCase) || !b.TryGetCurrentPattern(InvokePattern.Pattern, out var press)) continue;
            var front = GetForegroundWindow();
            var before = Windows();        // menus e avisos ja abertos nao sao o miniplayer
            ((InvokePattern)press).Invoke();
            for (int i = 0; i < 120 && !_end.Token.WaitHandle.WaitOne(25); i++)
            {
                var h = Windows().FirstOrDefault(w => !before.Contains(w) && (GetWindowLongW(w, -16) & 0x30000) == 0);
                if (h == IntPtr.Zero) continue;
                GetWindowRect(h, out _was);
                _mini = h;
                Park();
                // o miniplayer nasce com o foco; ele volta para onde a pessoa estava
                for (int k = 0; k < 20 && !_end.Token.WaitHandle.WaitOne(25); k++) if (GetForegroundWindow() == h) Focus(front, h);
                return true;
            }
            return false;
        }
        return false;
    }

    static void Focus(IntPtr to, IntPtr from)
    {
        uint me = GetCurrentThreadId(), it = GetWindowThreadProcessId(from, out _);
        AttachThreadInput(me, it, true);
        SetForegroundWindow(to);
        AttachThreadInput(me, it, false);
    }

    /// <summary>Miniplayer ja aberto: so mexe se foi este fundo que o guardou, agora ou antes de reiniciar.</summary>
    void Adopt(IntPtr h)
    {
        if (!GetWindowRect(h, out var r)) return;
        if (_mini != h && r.L >= Right - Sliver) { _mini = h; _was = default; }
        if (_mini == h) Park();
    }

    void Park()
    {
        // 77 e 24: rodape e margens do miniplayer em volta do video
        int w = (_h - 77) * 16 / 9 + 24, x = Right - Sliver;
        if (GetWindowRect(_mini, out var r) && r.L == x && r.R - r.L == w && r.B - r.T == _h) return;
        SetWindowPos(_mini, 1, x, 0, w, _h, 0x0010 | 0x0400);       // 0x400: sem isso o Spotify limita o tamanho
    }

    /// <summary>Devolve o miniplayer ao tamanho de antes e o fecha; o video volta para a janela do Spotify.</summary>
    void GiveBack()
    {
        var h = _mini;
        (_mini, _spot) = (IntPtr.Zero, null);
        if (h == IntPtr.Zero || !IsWindow(h)) return;
        var r = _was.R > _was.L ? _was : new RECT { L = _w - 360, T = _h - 400, R = _w - 40, B = _h - 90 };
        SetWindowPos(h, 1, r.L, r.T, r.R - r.L, r.B - r.T, 0x0010 | 0x0400);
        PostMessageW(h, 0x10, IntPtr.Zero, IntPtr.Zero);
    }

    static List<IntPtr> Windows()
    {
        var ids = Process.GetProcessesByName("Spotify").Select(p => { using (p) return p.Id; }).ToHashSet();
        var all = new List<IntPtr>();
        if (ids.Count == 0) return all;
        EnumWindows((h, _) =>
        {
            GetWindowThreadProcessId(h, out int pid);
            if (!ids.Contains(pid) || !IsWindowVisible(h) || IsIconic(h)) return true;
            var name = new StringBuilder(64); GetClassNameW(h, name, 64);
            if (name.ToString() == "Chrome_WidgetWin_1") all.Add(h);
            return true;
        }, IntPtr.Zero);
        return all;
    }

    /// <summary>O quadro do video e o que envolve os botoes desenhados sobre a imagem e tem formato de video; com a capa ele e quadrado.</summary>
    static AutomationElement? Box(IntPtr h)
    {
        var ask = new CacheRequest { AutomationElementMode = AutomationElementMode.Full };
        ask.Add(AutomationElement.ClassNameProperty);
        AutomationElementCollection buttons;
        using (ask.Activate())
            buttons = AutomationElement.FromHandle(h).FindAll(TreeScope.Descendants, new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button));
        foreach (AutomationElement b in buttons)
        {
            if (!b.Cached.ClassName.Contains("over-media")) continue;
            var e = b;
            for (int i = 0; i < 7 && (e = TreeWalker.RawViewWalker.GetParent(e)) is not null; i++)
            {
                var r = e.Current.BoundingRectangle;
                if (!r.IsEmpty && r.Width >= 200 && r.Width / r.Height is > 1.6 and < 1.95) return e;
            }
        }
        return null;
    }

    static Spot? Measure(IntPtr h, AutomationElement box)
    {
        if (!IsWindowVisible(h) || IsIconic(h) || !GetWindowRect(h, out var w)) return null;
        var r = box.Current.BoundingRectangle;
        if (r.IsEmpty || r.Width < 200 || r.Width / r.Height is < 1.6 or > 1.95) return null;
        // rolado para fora da vista: o que se veria no lugar e outra coisa
        var seen = r;
        for (var e = TreeWalker.RawViewWalker.GetParent(box); e is not null && e != AutomationElement.RootElement; e = TreeWalker.RawViewWalker.GetParent(e))
            if (e.Current.BoundingRectangle is { IsEmpty: false } p && p.Height > 60) seen.Intersect(p);
        if (seen.IsEmpty || seen.Height < r.Height - 3) return null;
        const int edge = 4;         // cantos arredondados
        return new(h, (int)r.X - w.L + edge, (int)r.Y - w.T + edge, (int)r.Width - 2 * edge, (int)r.Height - 2 * edge);
    }

    // ---------- mostrar ----------

    HwndSource Make(string name, Color back)
    {
        var s = new HwndSource(new HwndSourceParameters(name) { WindowStyle = Popup, ExtendedWindowStyle = Pass & ~0x80000, PositionX = 0, PositionY = 0, Width = _w, Height = _h });
        s.CompositionTarget.BackgroundColor = back;
        // o WPF tira "em camadas" das janelas dele, e sem isso o mouse nao atravessa: o aviso de troca de estilo nao chega ate ele
        s.AddHook((IntPtr h, int m, IntPtr w, IntPtr l, ref bool done) =>
        {
            if (m is not (0x7C or 0x7D)) return IntPtr.Zero;
            done = true;
            if (m == 0x7C && w == -20) Marshal.WriteInt32(l, 4, Marshal.ReadInt32(l, 4) | Pass);
            return IntPtr.Zero;
        });
        SetWindowLongW(s.Handle, -20, Pass);
        SetLayeredWindowAttributes(s.Handle, 0, 255, 2);
        return s;
    }

    /// <summary>Abre as janelas com a cena por cima do video. false se o Windows recusar.</summary>
    public bool Open(Visual scene)
    {
        _video = Make("View Bar Spotify video", Colors.Black);
        _over = Make("View Bar Spotify over video", Colors.Transparent);
        var all = new RECT { L = -1, T = -1, R = -1, B = -1 };
        DwmExtendFrameIntoClientArea(_over.Handle, ref all);        // o transparente do WPF passa a deixar ver o que ha atras
        _light = 0;
        _over.RootVisual = scene;
        if (Follow()) return true;
        Close();
        return false;
    }

    /// <summary>Acompanha o video quando a janela do Spotify muda e mantem as duas janelas coladas na area de trabalho.</summary>
    public bool Follow()
    {
        if (_video is null || _over is null || Found is not { } s) return false;
        if (_thumb == IntPtr.Zero || _now?.Window != s.Window)
        {
            if (_thumb != IntPtr.Zero) DwmUnregisterThumbnail(_thumb);
            _thumb = IntPtr.Zero;
            if (DwmRegisterThumbnail(_video.Handle, s.Window, out _thumb) != 0) return false;
        }
        if (s != _now) { _now = s; Draw(); }
        var above = GetWindow(_desktop, 3);
        if (above != _video.Handle || GetWindow(_video.Handle, 3) != _over.Handle)
        {
            while (above != IntPtr.Zero && (above == _video.Handle || above == _over.Handle)) above = GetWindow(above, 3);
            const uint flags = 0x0001 | 0x0002 | 0x0010 | 0x0040 | 0x0200;
            SetWindowPos(_over.Handle, above, 0, 0, 0, 0, flags);
            SetWindowPos(_video.Handle, _over.Handle, 0, 0, 0, 0, flags);
        }
        return true;
    }

    /// <summary>Um quadro da cena: o video entra aos poucos.</summary>
    public void Step(double dt)
    {
        if (_thumb == IntPtr.Zero || _light >= 1) return;
        _light = Math.Min(1, _light + dt / 0.8);
        Draw();
    }

    void Draw()
    {
        if (_now is not { } s) return;
        // cobre a tela em qualquer formato, cortando o que sobra
        double grow = Math.Max((double)_w / s.W, (double)_h / s.H), w = _w / grow, h = _h / grow, x = s.X + (s.W - w) / 2, y = s.Y + (s.H - h) / 2;
        var p = new Thumb { Flags = 1 | 2 | 4 | 8 | 16, To = new() { R = _w, B = _h }, From = new() { L = (int)x, T = (int)y, R = (int)(x + w), B = (int)(y + h) }, Opacity = (byte)(255 * _light), Visible = 1, ClientOnly = 0 };
        DwmUpdateThumbnailProperties(_thumb, ref p);
    }

    public void Close()
    {
        if (_thumb != IntPtr.Zero) DwmUnregisterThumbnail(_thumb);
        (_thumb, _now) = (IntPtr.Zero, null);
        if (_over is not null) _over.RootVisual = null;
        _over?.Dispose(); _video?.Dispose();
        (_over, _video) = (null, null);
    }

    public void Dispose() { _end.Cancel(); Close(); _done.Wait(1500); }
}
