using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Windows.Media.Control;
using static SpotifyBarWidget.Text;
using Repeating = Windows.Media.MediaPlaybackAutoRepeatMode;

namespace SpotifyBarWidget;

public partial class MainWindow : Window
{
    const double MaxWide = 220;                 // largura da janela; a pilula se ajusta ao titulo

    enum Level { Full, Compact, Disc }          // tudo; capa e ondas; so a capa

    readonly int _bar;                          // 0 = barra principal
    readonly DispatcherTimer _poll = new() { Interval = TimeSpan.FromMilliseconds(500) };
    readonly DispatcherTimer _frame = new(DispatcherPriority.Render) { Interval = TimeSpan.FromMilliseconds(33) };
    readonly Stopwatch _clock = Stopwatch.StartNew();

    IntPtr _hwnd;
    bool _shown, _expanded;
    int _ticks;
    string _track = "";
    int _scene;                 // cada animacao nova cancela a anterior
    int? _offset;               // distancia ate a bandeja, se o usuario arrastou
    int _x, _y, _w, _h;
    double _small = 30, _wide = MaxWide;        // pilula fechada e aberta
    Look _look;
    string _stamp = "";
    bool _hover;
    int _toast, _leave;
    bool _over, _controls;                      // mouse no widget ou no cartao; controles pedidos no lugar das ondas
    Level _level;
    double _room = double.MaxValue;             // espaco livre ate os icones, em DIP
    (int, int)? _lastScan;
    int _iconsEnd = int.MinValue;
    int? _group;                                // onde comeca o grupo da direita, nas outras barras
    string _fit = "";

    public MainWindow(int index)
    {
        _bar = index;
        InitializeComponent();
        Ring.Source = MakeRing(160);
        for (int i = 0; i < 11; i++)
        {
            var bar = new Rectangle { Width = 2, Height = 2, Margin = new Thickness(1.2, 0, 1.2, 0), Opacity = i % 3 == 1 ? 1 : 0.7 };
            bar.SetResourceReference(Shape.FillProperty, "Accent");
            Eq.Children.Add(bar);
        }
        _offset = Settings.Offset(index);
        ApplyLook();

        foreach (var b in new[] { Prev, CardPrev }) b.Click += (_, _) => Media.Send(s => s.TrySkipPreviousAsync().AsTask());
        foreach (var b in new[] { Next, CardNext }) b.Click += (_, _) => Media.Send(s => s.TrySkipNextAsync().AsTask());
        foreach (var b in new[] { Play, CardPlay }) b.Click += (_, _) => Media.Send(s => s.TryTogglePlayPauseAsync().AsTask());
        Shuffle.Click += (_, _) => Media.Send(s => s.TryChangeShuffleActiveAsync(s.GetPlaybackInfo().IsShuffleActive != true).AsTask());
        Repeat.Click += (_, _) => Media.Send(s => s.TryChangeAutoRepeatModeAsync(s.GetPlaybackInfo().AutoRepeatMode switch
        {
            Repeating.List => Repeating.Track,
            Repeating.Track => Repeating.None,
            _ => Repeating.List,
        }).AsTask());
        Card.MouseEnter += (_, _) => SetOver(true);
        Card.MouseLeave += (_, _) => SetOver(_hover);
        Card.MouseLeftButtonDown += (_, e) => e.Handled = true;     // senao o clique viraria arraste do widget
        MouseEnter += (_, _) => SetHover(true);
        MouseLeave += (_, _) => SetHover(false);
        MouseWheel += (_, e) => { e.Handled = true; if (AppVolume.Wheel(e.Delta) is not 0 and var step) App.Volume(step); };
        SetupSeek();
        Preview.CustomPopupPlacementCallback = (card, pill, _) =>
        [
            new(new Point(pill.Width - card.Width, -card.Height - 6), PopupPrimaryAxis.Vertical),
            new(new Point(pill.Width - card.Width, pill.Height + 6), PopupPrimaryAxis.Vertical),     // barra no topo
        ];
        SetupDrag();
        SetupMenu();
        Prev.ToolTip = CardPrev.ToolTip = T("Previous", "Anterior");
        Play.ToolTip = CardPlay.ToolTip = T("Play / pause", "Tocar / pausar");
        Next.ToolTip = CardNext.ToolTip = T("Next", "Próxima");
        Shuffle.ToolTip = T("Shuffle", "Aleatório");
        // leitor de tela: os botoes so tem desenho, entao o nome e o da dica
        foreach (var b in new[] { Prev, Play, Next, CardPrev, CardPlay, CardNext, Shuffle, Repeat }) b.SetBinding(System.Windows.Automation.AutomationProperties.NameProperty, new System.Windows.Data.Binding(nameof(ToolTip)) { Source = b });
        _poll.Tick += (_, _) => Tick();
        Media.Changed += OnMedia;
        _frame.Tick += (_, _) => Frame();
    }

    public void Start()
    {
        _hwnd = new WindowInteropHelper(this).EnsureHandle();
        Native.MakeOverlay(_hwnd);
        OnMedia(true);          // uma barra criada depois ja encontra a musica tocando
#if DEBUG
        _ = Try();
#endif
    }

#if DEBUG
    /// <summary>Roteiros de teste e de gravacao (--demo), sem mouse de verdade e so com os players falsos.</summary>
    async Task Try()
    {
        bool demo = Environment.GetCommandLineArgs().Contains("--demo");
        if (_bar == 0 && !demo) _offset = 260;          // ao lado do widget instalado
        void Log(string s) { Console.WriteLine($"[{_bar}] {s}"); Console.Out.Flush(); }
        while (!_expanded) await Task.Delay(50);
        if (_bar > 0) return;
        void Press(Button b) => b.RaiseEvent(new RoutedEventArgs(ButtonBase.ClickEvent));
        if (demo)
        {
            await Task.Delay(3200);
            SetHover(true); await Task.Delay(2600); Log("FOTO card");
            Press(Shuffle); await Task.Delay(1100);
            Press(Repeat); await Task.Delay(1100);
            Press(CardNext); await Task.Delay(2200);
            Media.Seek(0.6); await Task.Delay(1300);
            SetHover(false); await Task.Delay(1000);
            App.Volume(-0.05f); await Task.Delay(350); App.Volume(-0.05f); await Task.Delay(350); App.Volume(-0.05f); await Task.Delay(2000);
            Log("FOTO bar"); await Task.Delay(400);
            Settings.Look = Look.Glass; ApplyLook(); await Task.Delay(2600); Log("FOTO glass"); await Task.Delay(400);
            Settings.Look = Look.Padrao; ApplyLook(); Settings.Compact = true; FitWidth(); await Task.Delay(2200); Log("FOTO compact"); await Task.Delay(500);
            Log("GIFFIM");
            Settings.Compact = false; FitWidth();
            ContextMenu.StaysOpen = true; ContextMenu.IsOpen = true; await Task.Delay(900); Log("FOTO menu"); await Task.Delay(400);
            ContextMenu.IsOpen = false;
            Log("FIM");
            return;
        }
        await Task.Delay(2500);
        Log($"player {Media.ProcessName()} spotify {Media.IsSpotify} titulo {SongTitle.Text} quadro {_frame.Interval.TotalMilliseconds} ms");
        Log($"atalhos registrados {Hotkeys.Registered}");
        Log("AGUARDA"); 
        while (Media.ProcessName() != "OtherTest") await Task.Delay(100);
        await Task.Delay(600); Log($"trocou para {Media.ProcessName()}: {SongTitle.Text} nota {NoteLogo.Visibility}");
        await Task.Delay(300); App.Volume(-0.1f); await Task.Delay(500); Log("volume " + Toast.Text);
        Log("FIM");
    }
#endif

    // ---------- o que esta tocando ----------

    /// <summary>Chamado so quando algo muda no player.</summary>
    void OnMedia(bool track)
    {
        if (!Media.Playing && !_shown) return;
        PauseIcon.Visibility = Media.Playing ? Visibility.Visible : Visibility.Collapsed;
        PlayIcon.Visibility = Media.Playing ? Visibility.Collapsed : Visibility.Visible;
        ShowModes(Media.Info);
        // a musica pode ter mudado enquanto o widget estava escondido
        if (track || _track != Media.Title + "\n" + Media.Artist) ShowTrack();
        if (Media.Playing && !_shown) Appear();
        SetPace();
    }

    void ShowTrack()
    {
        var id = Media.Title + "\n" + Media.Artist;
        bool changed = id != _track;
        _track = id;
        SongTitle.Text = BigTitle.Text = Media.Title;
        Artist.Text = BigArtist.Text = Media.Artist;
        BigAlbum.Text = Media.Album;
        SpotifyLogo.Visibility = Media.IsSpotify ? Visibility.Visible : Visibility.Collapsed;
        NoteLogo.Visibility = Media.IsSpotify ? Visibility.Collapsed : Visibility.Visible;
        BigCover.Fill = Media.Cover is null ? (Brush)Resources["Hover"] : new ImageBrush(Media.Cover) { Stretch = Stretch.UniformToFill };
        FillCover();
        ApplyLook();
        FitWidth();
        if (!_expanded) return;
        SwapLogo();
        if (changed) ShowWave();
    }

    /// <summary>Duas vezes por segundo, so enquanto o widget aparece: lugar, espaco livre e hora de sumir.</summary>
    void Tick()
    {
        if (!Media.Playing)
        {
            int wait = Settings.HideAfter;
            if (wait == 0 && Media.Session is null) wait = 30;      // "nunca" vale enquanto o player esta aberto
            if (wait > 0 && DateTime.UtcNow - Media.LastPlay > TimeSpan.FromSeconds(wait)) { Disappear(); return; }
        }
        if (++_ticks % 4 == 0) ApplyLook();
        if (Allowed() && !App.Hidden) Scan();
        FitWidth();
        Place();
    }

    /// <summary>30 quadros por segundo so quando ha ondas ou anel na tela; a linha de progresso precisa de bem menos.</summary>
    void SetPace()
    {
        bool moving = Media.Playing && (_look == Look.Glass || !_controls || _level != Level.Full);
        var pace = TimeSpan.FromMilliseconds(moving ? 33 : 250);
        if (_frame.Interval != pace) _frame.Interval = pace;
    }

    /// <summary>Aleatorio, repetir e tocar no cartao. Aceso = ligado; apagado = o Spotify nao deixa agora.</summary>
    void ShowModes(GlobalSystemMediaTransportControlsSessionPlaybackInfo? info)
    {
        if (info is null) return;
        CardPlayIcon.Data = (Media.Playing ? PauseIcon : PlayIcon).Data;
        void Light(Button b, bool on, bool can)
        {
            b.IsEnabled = can;
            if (on) b.SetResourceReference(ForegroundProperty, "Accent"); else b.ClearValue(ForegroundProperty);
            if (!can) b.Opacity = 0.3; else if (on) b.Opacity = 1; else b.ClearValue(OpacityProperty);
        }
        Light(Shuffle, info.IsShuffleActive == true, info.Controls.IsShuffleEnabled);
        Light(Repeat, info.AutoRepeatMode is Repeating.List or Repeating.Track, info.Controls.IsRepeatEnabled);
        RepeatIcon.Text = info.AutoRepeatMode == Repeating.Track ? "\uE8ED" : "\uE8EE";
        Repeat.ToolTip = info.AutoRepeatMode switch { Repeating.List => T("Repeat: all", "Repetir: tudo"), Repeating.Track => T("Repeat: this track", "Repetir: esta música"), _ => T("Repeat: off", "Repetir: desligado") };
        foreach (var b in new[] { Prev, CardPrev }) Light(b, false, info.Controls.IsPreviousEnabled);
        foreach (var b in new[] { Next, CardNext }) Light(b, false, info.Controls.IsNextEnabled);
    }

    // ---------- animacoes ----------

    static void To(UIElement e, DependencyProperty p, double v, int ms, int delay = 0) =>
        e.BeginAnimation(p, new DoubleAnimation(v, TimeSpan.FromMilliseconds(ms)) { BeginTime = TimeSpan.FromMilliseconds(delay), EasingFunction = new CubicEase { EasingMode = EasingMode.EaseInOut } });

    static void Fade(UIElement e, double v, int ms, int delay = 0) => To(e, OpacityProperty, v, ms, delay);

    void SwapLogo()
    {
        bool cover = Cover.Fill is not null;
        Fade(Cover, cover ? 1 : 0, 350);
        Fade(Logo, cover ? 0 : 1, 350);
    }

    async void Appear()
    {
        int me = ++_scene;
        _shown = true;
        _poll.Start();
        ApplyLook();
        Scan(true);
        FitWidth();
        Place();
        Fade(Root, 1, 300);
        await Task.Delay(900);
        if (me != _scene) return;
        To(Pill, WidthProperty, _wide, 650);
        Fade(Info, 1, 350, 300);
        await Task.Delay(450);
        if (me != _scene) return;
        _expanded = true;
        SwapLogo();
        ShowWave();
    }

    async void ShowWave()
    {
        if (_over) { ShowControls(true); return; }
        int me = ++_scene;
        ShowControls(false);
        await Task.Delay(2200);
        if (me == _scene) ShowControls(true);
    }

    void ShowControls(bool on)
    {
        _controls = on;
        on &= _level == Level.Full;             // no compacto ficam so as ondas
        Controls.IsHitTestVisible = on;
        Fade(Controls, on ? 1 : 0, 300);
        Fade(Eq, on ? 0 : 1, 300);
        SetPace();
    }

    async void Disappear()
    {
        int me = ++_scene;
        _shown = _expanded = false;
        _poll.Stop();
        Controls.IsHitTestVisible = false;
        Preview.IsOpen = false;
        Fade(Info, 0, 250);
        Fade(Cover, 0, 350, 200);
        Fade(Logo, 1, 350, 200);
        To(Pill, WidthProperty, _small, 550);
        Fade(Root, 0, 350, 650);
        await Task.Delay(1050);
        if (me == _scene) Place();
    }

    void Frame()
    {
        if (Media.Playing)
        {
            double t = _clock.Elapsed.TotalSeconds;
            RingTurn.Angle = t * 60 % 360;
            if (Eq.Opacity > 0)
                for (int i = 0; i < Eq.Children.Count; i++)
                {
                    double centre = 1 - Math.Abs(i - 5) / 7.0;
                    double wave = Math.Abs(Math.Sin(t * (4 + i % 4) + i * 1.7));
                    ((Rectangle)Eq.Children[i]).Height = 2 + (_small - 14) * centre * wave;
                }
        }
        else if (Eq.Opacity > 0)
            foreach (Rectangle bar in Eq.Children) bar.Height = 2;
        double part = Media.Part;
        Bar.Width = Track.ActualWidth * part;
        if (Preview.IsOpen)
        {
            static string Clock(TimeSpan t) => t.TotalHours >= 1 ? t.ToString(@"h\:mm\:ss") : t.ToString(@"m\:ss");
            TimeNow.Text = Clock(Media.End * part);
            TimeEnd.Text = Clock(Media.End);
        }
    }

    // ---------- mouse ----------

    void SetHover(bool on)
    {
        _hover = on;
        Fade(HoverFill, on ? 1 : 0, on ? 120 : 180);
        Slide();
        SetOver(on || Card.IsMouseOver);
    }

    /// <summary>Mouse no widget ou no cartao. A saida espera um pouco, para dar tempo de ir de um ao outro.</summary>
    async void SetOver(bool on)
    {
        int me = ++_leave;
        if (on == _over && (!on || Preview.IsOpen)) return;
        if (!on)
        {
            await Task.Delay(350);
            if (me != _leave) return;
            _over = false;
            Preview.IsOpen = false;
            FitWidth();
            return;
        }
        _over = true;
        if (!_expanded) return;
        FitWidth();
        ShowControls(true);
        await Task.Delay(450);
        if (me == _leave && _expanded && !_dragging && !ContextMenu.IsOpen && Settings.Preview) Preview.IsOpen = true;
    }

    /// <summary>Com o mouse em cima, os textos cortados deslizam ate o fim e voltam.</summary>
    void Slide()
    {
        foreach (var t in new[] { SongTitle, Artist })
        {
            var move = (TranslateTransform)t.RenderTransform;
            move.BeginAnimation(TranslateTransform.XProperty, null);
            t.MaxWidth = double.PositiveInfinity;
            double extra = Measure(t) - Texts.Width;
            if (!_hover || extra <= 1) { t.MaxWidth = Texts.Width; continue; }
            double go = Math.Max(0.6, extra / 30), wait = 0.9;      // 30 px por segundo
            var a = new DoubleAnimationUsingKeyFrames { RepeatBehavior = RepeatBehavior.Forever };
            void Key(double v, double at) => a.KeyFrames.Add(new LinearDoubleKeyFrame(v, TimeSpan.FromSeconds(at)));
            Key(0, 0);
            Key(0, wait);
            Key(-extra, wait + go);
            Key(-extra, 2 * wait + go);
            Key(0, 2 * wait + 2 * go);
            move.BeginAnimation(TranslateTransform.XProperty, a);
        }
    }

    public async void ShowVolume(float? v)
    {
        int me = ++_toast;
        bool full = _level == Level.Full;
        Toast.Text = v is null ? (full ? T("No audio", "Sem áudio") : "–") : $"{(full ? "Volume " : "")}{v * 100:0}%";
        Fade(Texts, 0, 80);
        if (!full) Fade(Right, 0, 80);
        Fade(Toast, 1, 80);
        await Task.Delay(1300);
        if (me != _toast) return;
        Fade(Texts, _level == Level.Full ? 1 : 0, 200);
        Fade(Right, 1, 200);
        Fade(Toast, 0, 200);
    }

    void SetupSeek()
    {
        SeekZone.MouseEnter += (_, _) => To(Track, HeightProperty, 4, 100);
        SeekZone.MouseLeave += (_, _) => To(Track, HeightProperty, 2, 150);
        SeekZone.MouseLeftButtonDown += (_, e) =>
        {
            e.Handled = true;                       // nao arrasta nem abre o Spotify
            Media.Seek(e.GetPosition(Track).X / Math.Max(1, Track.ActualWidth));
        };
    }

    // ---------- lugar na barra ----------

    /// <summary>Mede o espaco livre ate os icones. Vale depois de duas leituras iguais, para um aviso passageiro nao contar.</summary>
    void Scan(bool now = false)
    {
        if (_dragging || ContextMenu.IsOpen || Native.FindBar(_bar) is not { Usable: true } bar) return;
        double s = bar.Scale;
        int right = _x + _w, left = IsVisible ? right - (int)(Math.Max(Pill.ActualWidth, _small) * s) - 1 : right;
        int Anchor(int group) => IsVisible ? right : group - (_offset ?? (int)(6 * s));
        if (BarScan.Read(bar, IsVisible ? left : 0, IsVisible ? right + 1 : 0, Anchor) is not { } r) return;
        // o widget pode estar tapando os ultimos icones: se eles continuam ao lado, vale o fim que ja se conhecia
        if (IsVisible && _iconsEnd > left && r.IconsEnd >= left - (int)(40 * s)) r.IconsEnd = _iconsEnd;
        if (!now && _lastScan != r) { _lastScan = r; return; }
        _lastScan = r;
        _iconsEnd = r.IconsEnd;
        if (_bar > 0) _group = r.Group;
        // 20 px de folga: o proximo icone que abrir aparece ali e o widget encolhe antes de cobri-lo
        _room = (Anchor(r.Group) - r.IconsEnd) / s - 20;
    }

    bool Allowed() => Settings.Where switch
    {
        Where.Principal => _bar == 0,
        Where.Outros => _bar > 0 || Native.OtherBars().Count == 0,      // sem outra barra, fica na principal
        _ => true,
    };

    public void Place()
    {
        var bar = _shown && Allowed() && !App.Hidden ? Native.FindBar(_bar) : null;
        bool visible = _shown ? bar is { Usable: true } : _scene != 0 && IsVisible && Root.Opacity > 0.01;
        if (!visible)
        {
            Preview.IsOpen = false;
            if (IsVisible) Hide();
            _frame.Stop();
            return;
        }
        if (bar is not null)
        {
            // a janela tem exatamente a altura da barra: nada consegue aparecer fora dela
            double s = bar.Scale;
            _h = bar.Rect.B - bar.Rect.T;
            _w = (int)(MaxWide * s);
            SetHeight(_h / s);
            if (!_dragging)
            {
                int max = bar.Rect.R - _w;
                _x = Math.Clamp((_group ?? bar.TrayLeft) - (_offset ?? (int)(6 * s)) - _w, bar.Rect.L, Math.Max(bar.Rect.L, max));
                _y = bar.Rect.T;
            }
            Native.Move(_hwnd, _x, _y, _w, _h);
        }
        if (!IsVisible) { Show(); Native.Move(_hwnd, _x, _y, _w, _h); }
        if (bar is not null) Native.KeepAbove(_hwnd, bar.Hwnd);
        if (!_frame.IsEnabled) _frame.Start();
    }

    bool _dragging;

    /// <summary>Arrastar muda o lugar na barra; um clique simples na capa ou no titulo abre o Spotify.</summary>
    void SetupDrag()
    {
        Point down = default;
        int startX = 0;
        bool pressed = false;
        MouseLeftButtonDown += (_, e) =>
        {
            pressed = true;
            down = PointToScreen(e.GetPosition(this));
            startX = _x;
            CaptureMouse();
        };
        MouseMove += (_, e) =>
        {
            if (!pressed) return;
            double dx = PointToScreen(e.GetPosition(this)).X - down.X;
            if (!_dragging && Math.Abs(dx) < 5) return;
            _dragging = true;
            Preview.IsOpen = false;
            _x = startX + (int)dx;
            Native.Move(_hwnd, _x, _y, _w, _h);
        };
        MouseLeftButtonUp += (_, _) =>
        {
            if (pressed) ReleaseMouseCapture();
        };
        LostMouseCapture += (_, _) =>
        {
            if (!pressed) return;       // veio de um botao, nao do arraste
            bool dragged = _dragging;
            pressed = _dragging = false;
            if (dragged)
            {
                if (Native.FindBar(_bar) is { } b)
                    SaveOffset((_group ?? b.TrayLeft) - _x - _w);
                Place();
            }
            else if (_hover) OpenPlayer();
        };
    }

    void SaveOffset(int? v)
    {
        _offset = v;
        Settings.SetOffset(_bar, v);
    }

    static void OpenPlayer()
    {
        if (Media.IsSpotify) OpenLink("spotify:");
        else if (Media.ProcessName() is { } name) Native.Focus(name);
    }

    static void OpenLink(string link)
    {
        try { Process.Start(new ProcessStartInfo(link) { UseShellExecute = true }); } catch { }
    }

    void SetupMenu()
    {
        var std = new MenuItem { Header = T("Style: match the bar", "Estilo: padrão da barra") };
        std.Click += (_, _) => { Settings.Look = Look.Padrao; ApplyLook(); };
        var glass = new MenuItem { Header = T("Style: Glass", "Estilo: Glass") };
        glass.Click += (_, _) => { Settings.Look = Look.Glass; ApplyLook(); };
        var reset = new MenuItem { Header = T("Reset position", "Voltar à posição padrão") };
        reset.Click += (_, _) => { SaveOffset(null); Place(); };
        var quit = new MenuItem { Header = T("Close widget", "Fechar o widget") };
        quit.Click += (_, _) => Application.Current.Shutdown();
        var credits = new MenuItem { Header = T("View Bar Spotify · by jefimdev", "View Bar Spotify · por jefimdev"), Opacity = 0.7, ToolTip = "github.com/jefimdev" };
        credits.Click += (_, _) => OpenLink("https://github.com/jefimdev");
        var color = new MenuItem { Header = T("Use album color", "Usar a cor da capa") };
        color.Click += (_, _) => { Settings.CoverColor = !Settings.CoverColor; ApplyLook(); };
        var preview = new MenuItem { Header = T("Preview on hover", "Prévia ao passar o mouse") };
        preview.Click += (_, _) => Settings.Preview = !Settings.Preview;
        var compact = new MenuItem { Header = T("Compact mode", "Modo compacto") };
        compact.Click += (_, _) => { Settings.Compact = !Settings.Compact; FitWidth(); };
        var others = new MenuItem { Header = T("Other players", "Outros players") };
        others.Click += (_, _) => { Settings.OtherPlayers = !Settings.OtherPlayers; Media.Refresh(); };
        var keys = new MenuItem { Header = T("Keyboard shortcuts", "Atalhos de teclado") };
        keys.Click += (_, _) => { Settings.Hotkeys = !Settings.Hotkeys; App.SetHotkeys(); };
        MenuItem Choices<T>(string title, Action<T> set, params (string Name, T Value)[] all)
        {
            var menu = new MenuItem { Header = title };
            foreach (var (name, value) in all)
            {
                var row = new MenuItem { Header = name, Tag = value, Style = (Style)Resources["MenuRow"] };
                row.Click += (_, _) => set(value);
                menu.Items.Add(row);
            }
            return menu;
        }
        var hide = Choices(T("Hide when idle for", "Sumir sem tocar após"), v => Settings.HideAfter = v, (T("10 seconds", "10 segundos"), 10), (T("30 seconds", "30 segundos"), 30), (T("1 minute", "1 minuto"), 60), (T("Never", "Nunca"), 0));
        var where = Choices(T("Show on", "Mostrar em"), v => { Settings.Where = v; Place(); }, (T("All monitors", "Todos os monitores"), Where.Todos), (T("Primary only", "Só no principal"), Where.Principal), (T("Others only", "Só nos outros"), Where.Outros));
        var backdrop = Choices(T("3D backdrop", "Fundo 3D"), v => { Settings.Backdrop = v; App.KeepBackdrop(true); }, (T("Off", "Desligado"), Motion.Desligado), (T("Calm", "Calmo"), Motion.Calmo), (T("Strong", "Forte"), Motion.Forte), (T("Still", "Parado"), Motion.Parado));
        var title = Choices(T("Title effect", "Efeito do título"), v => Settings.TitleFx = v, (T("Off", "Desligado"), TitleFx.Desligado), ("Neon", TitleFx.Neon), (T("Flame", "Chama"), TitleFx.Chama), (T("Glossy", "Cromado"), TitleFx.Cromado), (T("Change every track", "Trocar a cada música"), TitleFx.Rodizio));
        var wall = Choices(T("Background", "Papel de parede"), v => { if (v == Scenery.Imagem && Settings.Scenery == v) Customize.PickImage(); else Customize.SetScenery(v); }, Customize.SceneryNames);
        var video = Choices(T("Music video", "Clipe da música"), v => Settings.SetMany(new() { ["clipe"] = v ? null : "nao" }), (T("Show", "Mostrar"), true), (T("Off", "Desligado"), false));
        var custom = new MenuItem { Header = T("Customize…", "Personalizar…") };
        custom.Click += (_, _) => Customize.Open();
        Separator Line() => new() { Style = (Style)Resources["MenuLine"] };
        ContextMenu = new ContextMenu { FontFamily = FontFamily, Style = (Style)Resources["Menu"], Placement = PlacementMode.Top, PlacementTarget = Pill, Items = { std, glass, Line(), color, preview, compact, others, keys, hide, where, Line(), backdrop, wall, title, video, custom, Line(), reset, quit, Line(), credits } };
        foreach (var m in ContextMenu.Items.OfType<MenuItem>()) m.Style = (Style)Resources["MenuRow"];
        ContextMenu.Opened += (_, _) =>
        {
            Preview.IsOpen = false;
            Native.SetForegroundWindow(_hwnd);      // para o menu fechar ao clicar fora
            std.IsChecked = _look == Look.Padrao;
            glass.IsChecked = _look == Look.Glass;
            color.IsChecked = Settings.CoverColor;
            preview.IsChecked = Settings.Preview;
            compact.IsChecked = Settings.Compact;
            others.IsChecked = Settings.OtherPlayers;
            keys.IsChecked = Settings.Hotkeys;
            keys.ToolTip = Hotkeys.Refused.Count == 0 ? null : T("Not available (used by another program?): ", "Não disponível (usado por outro programa?): ") + string.Join(", ", Hotkeys.Refused);
            backdrop.ToolTip = App.HasDesktop ? null : T("Needs the WinRust desktop, which is not running", "Precisa da área de trabalho do WinRust, que não está aberta");
            foreach (MenuItem row in hide.Items) row.IsChecked = (int)row.Tag == Settings.HideAfter;
            foreach (MenuItem row in wall.Items) row.IsChecked = (Scenery)row.Tag == Settings.Scenery;
            video.IsEnabled = wall.IsEnabled = Settings.Backdrop != Motion.Desligado;
            foreach (MenuItem row in video.Items) row.IsChecked = (bool)row.Tag == Settings.Flag("clipe");
            foreach (MenuItem row in title.Items) row.IsChecked = (TitleFx)row.Tag == Settings.TitleFx;
            title.IsEnabled = Settings.Backdrop != Motion.Desligado;
            foreach (MenuItem row in backdrop.Items) row.IsChecked = (Motion)row.Tag == Settings.Backdrop;
            foreach (MenuItem row in where.Items) row.IsChecked = (Where)row.Tag == Settings.Where;
        };
    }

    // ---------- aparencia ----------

    /// <summary>Le o estilo escolhido e as cores da barra; so mexe em algo quando mudaram.</summary>
    void ApplyLook()
    {
        var look = Settings.Look;
        var cover = Settings.CoverColor ? Media.Color : null;
        var stamp = look + "|" + cover + Theme.Stamp();
        if (stamp == _stamp) return;
        (_stamp, _look) = (stamp, look);
        var t = Theme.Load();
        void Set(string key, Color c) { var b = new SolidColorBrush(c); b.Freeze(); Resources[key] = b; }
        Set("Bg", t.Bg);
        Set("Line", t.Line);
        Set("Hover", t.Hover);
        Set("Accent", cover is { } c ? CoverColor.Readable(c, t.Bg) : t.Accent);
        Set("Text", t.Text);
        Set("Dim", t.Dim);
        FontFamily = new FontFamily(t.Font);
        if (ContextMenu is not null) ContextMenu.FontFamily = FontFamily;
        bool glass = look == Look.Glass;
        GlassFill.Visibility = Ring.Visibility = glass ? Visibility.Visible : Visibility.Collapsed;
        HoverFill.Visibility = glass ? Visibility.Collapsed : Visibility.Visible;
        _square = t.Square;
        SetPace();
        Card.CornerRadius = new CornerRadius(t.Square ? 0 : 10);
        BigCover.RadiusX = BigCover.RadiusY = t.Square ? 0 : 6;
        SetShape();
        FitWidth();
    }

    bool _square;

    void SetHeight(double bar)
    {
        double small = Math.Clamp(bar - 6, 18, 56); // 3 px livres em cima e embaixo, como os botoes da barra; numa barra de varias linhas o texto precisa caber
        if (small == _small && Pill.Height == small) return;
        _small = small;
        SetShape();
        FitWidth();
        Pill.BeginAnimation(WidthProperty, null);
        Pill.Width = _expanded ? _wide : _small;
    }

    void FillCover() => Cover.Fill = Media.Cover is null ? null
        : new ImageBrush(SmallCover.Make(Media.Cover, (int)Math.Round(Cover.Width * VisualTreeHelper.GetDpi(this).DpiScaleX))) { Stretch = Stretch.UniformToFill };

    /// <summary>Tamanhos e cantos para a altura da barra e o estilo.</summary>
    void SetShape()
    {
        bool glass = _look == Look.Glass;
        double h = _small, round = glass ? h / 2 : _square ? 0 : 8;
        Pill.Height = Disc.Width = Disc.Height = h;
        GlassFill.CornerRadius = HoverFill.CornerRadius = new CornerRadius(round);
        Ring.Width = Ring.Height = h - 2;
        Cover.Width = Cover.Height = glass ? h - 7 : h - 6;
        Cover.RadiusX = Cover.RadiusY = glass ? h : _square ? 0 : 4;
        FillCover();
        LogoBox.Width = LogoBox.Height = glass ? h * 0.5 : h * 0.62;
        // barra baixa: so o titulo
        ArtistRow.Visibility = h >= 28 ? Visibility.Visible : Visibility.Collapsed;
        Texts.Margin = new Thickness(h + 5, 0, 0, (h >= 28 ? 3 : 2) + (glass ? 1 : 0));
        Toast.Margin = Texts.Margin;
        Track.Margin = SeekZone.Margin = new Thickness(h + 5, 0, glass ? h / 2 : 6, glass ? 3 : 1);
        Right.Margin = new Thickness(0, 0, glass ? 8 : 2, 2);
    }

    static double Measure(TextBlock t)
    {
        t.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        return t.DesiredSize.Width;
    }

    /// <summary>Tamanho da pilula conforme o titulo, o modo compacto e o espaco livre na barra.</summary>
    void FitWidth()
    {
        // com o fundo 3D, ele aparece atraves da barra e parece um monte de icones: a medida do espaco nao vale.
        // la o player grande ja esta na tela, entao aqui fica o compacto, nunca so a capa
        bool wall = _bar == 0 && Settings.Backdrop != Motion.Desligado;
        bool wantCompact = (Settings.Compact || wall) && !_over;
        var key = $"{SongTitle.Text}|{Artist.Text}|{_small}|{_look}|{FontFamily.Source}|{wantCompact}|{wall}|{_room:0}";
        if (key == _fit) return;
        _fit = key;

        SongTitle.MaxWidth = Artist.MaxWidth = double.PositiveInfinity;
        double rest = _small + 5 + 8 + 62 + Right.Margin.Right, compact = _small + 4 + 62 + Right.Margin.Right;
        double want = Math.Max(Measure(SongTitle), ArtistRow.Visibility == Visibility.Visible ? Measure(Artist) : 0) + 1;
        double text = Math.Clamp(want, 50, MaxWide - rest);
        if (rest + text > _room) text = Math.Max(50, _room - rest);     // primeiro encurta o texto
        _level = !wantCompact && rest + text <= _room ? Level.Full : wall || compact <= _room ? Level.Compact : Level.Disc;
#if DEBUG
        Console.WriteLine($"[{_bar}] NIVEL {_level} espaco {_room:0} mouse {_over}"); Console.Out.Flush();
#endif

        SongTitle.MaxWidth = Artist.MaxWidth = Texts.Width = text;
        _wide = _level switch { Level.Full => rest + text, Level.Compact => compact, _ => _small };
        bool full = _level == Level.Full;
        Info.Width = _wide;
        Right.Visibility = _level == Level.Disc ? Visibility.Hidden : Visibility.Visible;
        Fade(Texts, full ? 1 : 0, 200);
        Fade(Track, full ? 1 : 0, 200);
        SeekZone.IsHitTestVisible = full;
        Slide();
        if (_expanded)
        {
            To(Pill, WidthProperty, _wide, 300);
            ShowControls(_controls);
        }
    }

    /// <summary>Anel arco-iris: o WPF nao tem gradiente conico, entao ele e pintado pixel a pixel.</summary>
    static BitmapSource MakeRing(int n)
    {
        var px = new byte[n * n * 4];
        double c = (n - 1) / 2.0, outer = n / 2.0 - 1, inner = outer * 0.87;
        for (int y = 0; y < n; y++)
            for (int x = 0; x < n; x++)
            {
                double d = Math.Sqrt((x - c) * (x - c) + (y - c) * (y - c));
                double a = Math.Clamp(outer - d + 0.5, 0, 1) * Math.Clamp(d - inner + 0.5, 0, 1);
                if (a <= 0) continue;
                double h = (Math.Atan2(y - c, x - c) / (2 * Math.PI) + 1) % 1 * 6;
                double Ch(double k) => Math.Clamp(Math.Abs((h + k) % 6 - 3) - 1, 0, 1) * 0.8 + 0.2;
                int i = (y * n + x) * 4;
                px[i] = (byte)(255 * a * Ch(2));
                px[i + 1] = (byte)(255 * a * Ch(4));
                px[i + 2] = (byte)(255 * a * Ch(0));
                px[i + 3] = (byte)(255 * a);
            }
        var b = BitmapSource.Create(n, n, 96, 96, PixelFormats.Pbgra32, null, px, n * 4);
        b.Freeze();
        return b;
    }
}
