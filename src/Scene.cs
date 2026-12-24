using File = System.IO.File;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Media.Media3D;
using System.Windows.Shapes;
using Repeating = Windows.Media.MediaPlaybackAutoRepeatMode;
using static SpotifyBarWidget.Text;

namespace SpotifyBarWidget;

/// <summary>O desenho do fundo 3D: paisagem em camadas, painel inclinado, capa em bloco e relogio.</summary>
sealed class Scene : Canvas
{
    const double PW = 884, PH = 446, Near = 1500, Bar = 48;      // painel, distancia da camera e barra de tarefas, em unidades do desenho
    static readonly FontFamily Face = new("Segoe UI Variable Display, Segoe UI");
    static readonly Brush White = Brushes.White, Soft = Alpha(200), Faint = Alpha(26), Line = Alpha(56);

    readonly double _k, _w, _h;
    readonly SolidColorBrush _a = new(), _m = new(), _d = new(), _edge = new(), _hill = new(), _solid = new();
    readonly List<(GradientStop Stop, Func<Color> Of)> _stops = [];
    readonly List<(TranslateTransform Move, double Depth)> _layers = [];
    readonly Canvas _land = new(), _picture = new();
    readonly Image _image = new() { Stretch = Stretch.UniformToFill };
    readonly Rectangle _dim = new() { Fill = Brushes.Black };
    readonly Viewport3D _view = new() { ClipToBounds = false };
    readonly Model3DGroup _cube = new();
    readonly GeometryModel3D[] _faces = new GeometryModel3D[2];
    readonly AxisAngleRotation3D _tiltY = new(new(0, 1, 0), 0), _tiltX = new(new(1, 0, 0), 0), _turn = new(new(0, 1, 0), 0);
    readonly TranslateTransform3D _float = new(), _lift = new();
    readonly StackPanel _clock = new();
    readonly TextBlock _hour = Words(72, White, FontWeights.Light), _day = Words(20, Soft);
    readonly TextBlock _state = Words(21, Soft), _title = Words(44, White, FontWeights.SemiBold), _artist = Words(25, Soft), _now = Words(19, Soft), _end = Words(19, Soft);
    readonly Ellipse _dot = new() { Width = 11, Height = 11, Margin = new Thickness(0, 4, 11, 0) };
    readonly Wave _wave = new() { Width = 440, Height = 60 };
    readonly Grid _seek = new() { Width = 440, Height = 60, Background = Brushes.Transparent };
    readonly Rectangle _done = Pill(0, White);
    readonly TranslateTransform _knob = new();
    readonly Border _shuffle, _prev, _play, _next, _repeat;
    readonly Path _playIcon, _repeatOne;
    readonly List<BitmapCache> _caches = [];
    readonly List<UIElement> _rings = [], _balls = [];
    readonly ScaleTransform _heroScale = new(), _clockScale = new();
    readonly Rectangle _shade = new() { Fill = Brushes.Black, Opacity = 0 };

    // ---------- efeitos ----------
    static readonly (TitleFx Kind, string File)[] Looks = [(TitleFx.Neon, "neon"), (TitleFx.Chama, "flame"), (TitleFx.Cromado, "chrome")];
    const double HeroW = 1560, HeroH = 468;
    readonly Fx _smoke = new("smoke"), _fog = new("fog");
    Border _fogBox = null!;
    readonly Fx[] _heroFx = [.. Looks.Select(l => new Fx(l.File))];
    readonly Fx _liquid = new("liquid");
    readonly Canvas _smokeBox = new(), _liquidBox = new(), _hero = new();
    /// <summary>Onde o clipe e desenhado: na frente do fundo e atras do nome e do painel.</summary>
    public Canvas ClipBox { get; } = new() { ClipToBounds = true, IsHitTestVisible = false };
    readonly Rectangle _night = new() { Fill = Brushes.Black, Opacity = 0 }, _tint = new() { Opacity = 0 }, _frame = new() { Opacity = 0 };
    double _veil;
    readonly Canvas _back = new();

    /// <summary>Com o video do proprio Spotify atras, a cena fica transparente: so o efeito, o nome, o painel e o relogio.</summary>
    public void Over(bool on)
    {
        Background = on ? null : Brushes.Black;
        _back.Visibility = ClipBox.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        _clip = on;
    }
    bool _clip;
    readonly Rectangle _word = new() { Fill = Brushes.Black, Visibility = Visibility.Hidden };      // preto ate o primeiro nome ficar pronto
    readonly List<(TranslateTransform Move, double Speed, double Reach, double Depth)> _orbs = [];
    readonly AxisAngleRotation3D _orbit = new(new(0, 1, 0), 0), _heroX = new(new(1, 0, 0), 0), _heroY = new(new(0, 1, 0), 0);
    readonly SkewTransform _lean = new();
    readonly TranslateTransform _heroMove = new();
    Color _warm;
    TitleFx _fx = (TitleFx)(-1);
    int _look, _art;
    double _heroAge = 9, _pulse;
    static readonly bool CanFx = RenderCapability.IsPixelShaderVersionSupported(3, 0);
    /// <summary>A placa de video entrou ou saiu (area de trabalho remota, driver): so um processo novo desenha certo.</summary>
    public static bool Stale => CanFx != RenderCapability.IsPixelShaderVersionSupported(3, 0);
    public bool HasFx => CanFx && _fx is not TitleFx.Desligado;

    Color _from, _to;
    double _fade = 1, _x, _y, _t, _live, _spin, _spinTo, _amp;
    string _track = "?";
    BitmapSource? _cover;
    DateTime _toast;
    Border? _hot;

    /// <summary>Centro do painel, em pixels do desenho na tela.</summary>
    public Point Centre { get; private set; }
    public Rect Area => new(Centre.X - (PW / 2 + 26) * _p, Centre.Y - (PH / 2 + 26) * _p, (PW + 52) * _p, (PH + 52) * _p);
    public bool HasPanel => _view.Visibility == Visibility.Visible;

    static SolidColorBrush Alpha(byte a) { var b = new SolidColorBrush(Color.FromArgb(a, 255, 255, 255)); b.Freeze(); return b; }
    static TextBlock Words(double size, Brush color, FontWeight? weight = null) => new() { FontFamily = Face, FontSize = size, Foreground = color, FontWeight = weight ?? FontWeights.Normal, TextTrimming = TextTrimming.CharacterEllipsis };
    static Rectangle Pill(double width, Brush fill) => new() { Width = width, Height = 6, RadiusX = 3, RadiusY = 3, Fill = fill, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 17, 0, 0) };
    static Color Mix(Color a, Color b, double t) => Color.FromRgb((byte)(a.R + (b.R - a.R) * t), (byte)(a.G + (b.G - a.G) * t), (byte)(a.B + (b.B - a.B) * t));
    static Color See(Color c, double a) => Color.FromArgb((byte)(a * 255), c.R, c.G, c.B);

    public Scene(double width, double height)
    {
        (_w, _h) = (width, height);
        _k = Math.Min(width / 1920, height / 1080);
        (Width, Height, ClipToBounds, Background) = (width, height, true, Brushes.Black);
        TextOptions.SetTextFormattingMode(this, TextFormattingMode.Ideal);
        _dot.Fill = new SolidColorBrush(Color.FromRgb(61, 220, 132));

        MakeLand();
        _picture.Children.Add(_image);
        (_dim.Width, _dim.Height) = (width, height);
        _picture.Children.Add(_dim);
        var move = new TranslateTransform();
        _image.RenderTransform = move;
        _layers.Add((move, 14));
        (_image.Width, _image.Height) = (width * 1.04, height * 1.04);
        SetLeft(_image, -width * 0.02); SetTop(_image, -height * 0.02);
        MakeSmoke();
        foreach (var layer in new UIElement[] { _land, _smokeBox, _liquidBox, _picture, _shade }) _back.Children.Add(layer);
        Children.Add(_back);
        (_shade.Width, _shade.Height) = (width, height);
        RenderOptions.SetBitmapScalingMode(_image, BitmapScalingMode.HighQuality);
        // efeito do clipe: um pouco mais escuro, com a cor da capa e as bordas fechadas, para o nome e o painel lerem bem
        _fogBox = new Border { Opacity = 0, IsHitTestVisible = false, CacheMode = new BitmapCache(0.4 / Math.Max(1, _k)), Child = new Rectangle { Width = width, Height = height, Fill = Brushes.Black, Effect = _fog } };
        foreach (var r in new FrameworkElement[] { ClipBox, _night, _tint, _frame, _fogBox }) { (r.Width, r.Height) = (width, height); Children.Add(r); }
        _tint.Fill = Shade(new(0, 0), new(1, 1), (0, () => See(_a.Color, 0.75)), (0.5, () => See(_m.Color, 0.3)), (1, () => See(_warm, 0.45)));
        _frame.Fill = new RadialGradientBrush { RadiusX = 0.78, RadiusY = 0.82, GradientStops = { new(Color.FromArgb(0, 0, 0, 0), 0.45), new(Color.FromArgb(170, 0, 0, 0), 1) } };
        MakeHero();
        Children.Add(_hero);

        // ---------- painel ----------
        _playIcon = Icon("M7,5 H10 V19 H7Z M14,5 H17 V19 H14Z", true, 34);
        _repeatOne = Icon("M11,10.5 L12.5,9.500 V14.5", false, 28);
        _shuffle = Button(() => Media.Send(s => s.TryChangeShuffleActiveAsync(s.GetPlaybackInfo().IsShuffleActive != true).AsTask()), Icon("M3,7 H7 L16,17 H21 M3,17 H7 L16,7 H21 M18,4 L21,7 L18,10 M18,14 L21,17 L18,20", false, 28));
        _prev = Button(() => Media.Send(s => s.TrySkipPreviousAsync().AsTask()), Icon("M19,5 V19 L8,12Z M5,5 V19", true, 28));
        _play = Button(() => Media.Send(s => s.TryTogglePlayPauseAsync().AsTask()), _playIcon, 84);
        _next = Button(() => Media.Send(s => s.TrySkipNextAsync().AsTask()), Icon("M5,5 V19 L16,12Z M19,5 V19", true, 28));
        _repeat = Button(() => Media.Send(s => s.TryChangeAutoRepeatModeAsync(s.GetPlaybackInfo().AutoRepeatMode switch { Repeating.List => Repeating.Track, Repeating.Track => Repeating.None, _ => Repeating.List }).AsTask()),
            new Grid { Children = { Icon("M4,12 V9 Q4,6 7,6 H20 M17,3 L20,6 L17,9 M20,12 V15 Q20,18 17,18 H4 M7,15 L4,18 L7,21", false, 28), _repeatOne } });
        MakePanel();

        _clock.Children.Add(_hour); _clock.Children.Add(_day);
        _hour.LineHeight = 76; _hour.LineStackingStrategy = LineStackingStrategy.BlockLineHeight;
        _clock.LayoutTransform = _clockScale;
        Children.Add(_view); Children.Add(_clock);
        Paint(_from = _to = Color.FromRgb(0xA9, 0x28, 0xFF));
        ShowClock();
    }

    /// <summary>Mais viva: a media da capa costuma sair apagada para uma tela inteira.</summary>
    static Color Vivid(Color c)
    {
        double g = (c.R + c.G + c.B) / 3.0;
        byte V(byte v) => (byte)Math.Clamp(g + (v - g) * 1.45, 0, 255);
        return Color.FromRgb(V(c.R), V(c.G), V(c.B));
    }

    // ---------- fundo ----------

    void MakeLand()
    {
        double s = Math.Max(_w / 1600, _h / 900) * 1.1;
        var fit = new TransformGroup { Children = { new ScaleTransform(s, s), new TranslateTransform((_w - 1600 * s) / 2, (_h - 900 * s) / 2) } };
        void Layer(double depth, Shape shape)
        {
            var move = new TranslateTransform();
            shape.RenderTransform = new TransformGroup { Children = { fit, move } };
            shape.CacheMode = new BitmapCache(s);       // desenha uma vez e depois so desloca
            _layers.Add((move, depth));
            _land.Children.Add(shape);
        }
        _land.Children.Add(new Rectangle { Width = _w, Height = _h, Fill = Shade(new Point(0, 0), new Point(0, 1), (0, () => _d.Color), (0.75, () => Mix(_m.Color, _d.Color, 0.25)), (1, () => Mix(_a.Color, _d.Color, 0.35))) });
        var planet = new RadialGradientBrush { Center = new(0.5, 0), GradientOrigin = new(0.5, 0), RadiusX = 1, RadiusY = 1 };
        Stop(planet, 0, () => _m.Color); Stop(planet, 0.45, () => _d.Color);
        Layer(12, new Path { Data = new EllipseGeometry(new Point(820, 560), 500, 500), Fill = planet, Stroke = _a, StrokeThickness = 3 });
        Layer(24, new Path { Data = Geometry.Parse("M0,900 V560 L110,470 L230,610 L340,560 L480,690 L620,610 L760,700 L900,720 L1080,620 L1200,690 L1350,540 L1470,610 L1600,500 V900Z"), Fill = _hill });
        Layer(46, new Path { Data = Geometry.Parse("M0,900 V690 L160,640 L330,760 L520,800 L800,830 L1100,790 L1290,730 L1430,660 L1600,720 V900Z"), Fill = _d });
    }

    void Stop(GradientBrush b, double at, Func<Color> of)
    {
        var stop = new GradientStop(Colors.Black, at);
        b.GradientStops.Add(stop);
        _stops.Add((stop, of));
    }

    LinearGradientBrush Shade(Point from, Point to, params (double At, Func<Color> Of)[] stops)
    {
        var b = new LinearGradientBrush { StartPoint = from, EndPoint = to };
        foreach (var (at, of) in stops) Stop(b, at, of);
        return b;
    }

    void ShowScenery(bool again)
    {
        if (!again) return;
        var (kind, file) = (_o.Scenery, _o.File);
        BitmapSource? img = kind switch
        {
            Scenery.Imagem => Load(file, (int)_w),
            Scenery.Original => Load(Microsoft.Win32.Registry.GetValue(@"HKEY_CURRENT_USER\Control Panel\Desktop", "WallPaper", "") as string ?? "", (int)_w)
                ?? Load(System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), @"Microsoft\Windows\Themes\TranscodedWallpaper"), (int)_w),       // como o WinRust: destaque do Windows, slides ou arquivo apagado
            Scenery.Capa when Media.Cover is not null => Blur(SmallCover.Make(Media.Cover, 64)),
            _ => null,
        };
        if (img is not null && kind is Scenery.Imagem or Scenery.Original && _o.Blur > 0 && img is not null) img = Blur(new TransformedBitmap(img, Shrink(img, 640 - 5.6 * _o.Blur)));
        var fit = kind == Scenery.Imagem ? _o.Fit : Fit.Preencher;
        double grow = fit == Fit.Preencher ? 1.04 : 1;       // sobra para o movimento nao mostrar a borda
        _image.Stretch = fit switch { Fit.Ajustar => Stretch.Uniform, Fit.Real when _o.Blur == 0 => Stretch.None, Fit.Real => Stretch.Uniform, _ => Stretch.UniformToFill };
        (_image.Width, _image.Height) = (_w * grow, _h * grow);
        SetLeft(_image, _w * (1 - grow) / 2); SetTop(_image, _h * (1 - grow) / 2);
        bool land = kind == Scenery.Paisagem || (img is null && kind != Scenery.Original);
        _land.Visibility = land && !HasFx ? Visibility.Visible : Visibility.Collapsed;
        _smokeBox.Visibility = land && HasFx ? Visibility.Visible : Visibility.Collapsed;
        bool liquid = kind == Scenery.Capa && img is not null && CanFx;
        if (liquid) { var b = new ImageBrush(img); b.Freeze(); _liquid.Map = b; }
        _liquidBox.Visibility = liquid ? Visibility.Visible : Visibility.Collapsed;
        _picture.Visibility = land || liquid ? Visibility.Collapsed : Visibility.Visible;
        _image.Source = img;
        _dim.Fill = img is null ? _solid : Brushes.Black;
        _dim.Opacity = img is null ? 1 : kind == Scenery.Capa ? 0.35 : 0;
        // sem imagem, o Windows usa uma cor lisa
        var rgb = (Microsoft.Win32.Registry.GetValue(@"HKEY_CURRENT_USER\Control Panel\Colors", "Background", "0 0 0") as string ?? "0 0 0").Split(' ').Select(v => byte.TryParse(v, out var n) ? n : (byte)0).ToArray();
        if (rgb.Length == 3) _solid.Color = Color.FromRgb(rgb[0], rgb[1], rgb[2]);
    }

    // ---------- efeitos ----------

    void MakeSmoke()
    {
        // desenhada menor e esticada: fumaca nao tem detalhe fino, e custa bem menos
        var small = new Rectangle { Width = _w, Height = _h, Fill = Brushes.Black, Effect = _smoke };
        double cut = 1 / Math.Max(1, _k);       // em tela maior que 1920x1080, o mesmo numero de pixels
        _smokeBox.Children.Add(new Border { Child = small, CacheMode = new BitmapCache(0.6 * cut) });
        _liquidBox.Children.Add(new Border { Child = new Rectangle { Width = _w, Height = _h, Fill = Brushes.Black, Effect = _liquid }, CacheMode = new BitmapCache(0.4 * cut) });
    }

    /// <summary>Nome da musica com o efeito, um anel 3D girando por tras e pela frente dele e esferas soltas em volta.</summary>
    void MakeHero()
    {
        (_hero.Width, _hero.Height) = (HeroW, HeroH);
        _hero.RenderTransform = new TransformGroup { Children = { _heroScale, _heroMove } };
        var ring = Ring();
        // o mesmo anel desenhado duas vezes: a camera de tras so ve a metade de la, a da frente so a de ca
        Viewport3D Half(bool front) => new()
        {
            Width = HeroW, Height = HeroH, ClipToBounds = false,
            Camera = new PerspectiveCamera(new Point3D(0, 0, Near), new Vector3D(0, 0, -1), new Vector3D(0, 1, 0), 2 * Math.Atan(HeroW / 2 / Near) * 180 / Math.PI) { NearPlaneDistance = front ? 100 : Near, FarPlaneDistance = front ? Near : 4000 },
            Children = { new ModelVisual3D { Content = new AmbientLight(Colors.White) }, new ModelVisual3D { Content = new GeometryModel3D(ring, Ink(front ? 1 : 0.5)) { BackMaterial = Ink(front ? 1 : 0.5) }, Transform = new Transform3DGroup { Children = { new RotateTransform3D(_orbit), new RotateTransform3D(_heroX), new RotateTransform3D(_heroY) } } } },
        };
        (_word.Width, _word.Height) = (HeroW, HeroH);
        _word.RenderTransformOrigin = new(0.5, 0.5);
        _word.RenderTransform = _lean;
        _rings.AddRange([Half(false), Half(true)]);
        _hero.Children.Add(_rings[0]);
        _hero.Children.Add(_word);
        _hero.Children.Add(_rings[1]);
        foreach (var (x, y, size, speed, reach, depth) in new[] { (150.0, 84.0, 40.0, 0.8, 13.0, 26.0), (1492.0, 424.0, 54.0, 0.62, 17.0, 38.0), (1424.0, 66.0, 20.0, 1.05, 10.0, 18.0), (74.0, 410.0, 24.0, 0.9, 11.0, 20.0) })
        {
            var move = new TranslateTransform();
            var orb = Orb(size); orb.RenderTransform = move;
            SetLeft(orb, x - size); SetTop(orb, y - size);
            _orbs.Add((move, speed, reach, depth));
            _balls.Add(orb);
            _hero.Children.Add(orb);
        }
    }

    /// <summary>Esfera de metal com halo.</summary>
    Canvas Orb(double size)
    {
        var glow = new RadialGradientBrush();
        Stop(glow, 0.3, () => See(_a.Color, 0.5)); Stop(glow, 1, () => See(_a.Color, 0));
        var metal = new RadialGradientBrush { GradientOrigin = new(0.34, 0.26), Center = new(0.5, 0.5), RadiusX = 0.56, RadiusY = 0.56 };
        Stop(metal, 0, () => Colors.White); Stop(metal, 0.16, () => Mix(_a.Color, Colors.White, 0.55)); Stop(metal, 0.45, () => Mix(_a.Color, Colors.Black, 0.72)); Stop(metal, 0.74, () => Color.FromRgb(10, 9, 14)); Stop(metal, 0.93, () => Mix(_warm, Colors.Black, 0.15)); Stop(metal, 1, () => Mix(_warm, Colors.White, 0.5));
        var ball = new Ellipse { Width = size, Height = size, Fill = metal };
        SetLeft(ball, size / 2); SetTop(ball, size / 2);
        return new Canvas { Width = size * 2, Height = size * 2, CacheMode = new BitmapCache(Math.Max(1, _k)), Children = { new Ellipse { Width = size * 2, Height = size * 2, Fill = glow }, ball } };
    }

    static MeshGeometry3D Ring()
    {
        const int n = 96; const double r = 640, high = 27;
        var m = new MeshGeometry3D();
        for (int i = 0; i <= n; i++)
        {
            double a = 2 * Math.PI * i / n;
            foreach (int s in new[] { 1, -1 })
            {
                m.Positions.Add(new(r * Math.Sin(a), s * high, r * Math.Cos(a)));
                m.TextureCoordinates.Add(new((double)i / n, s > 0 ? 0 : 1));
            }
            if (i == n) break;
            int o = i * 2;
            foreach (int v in new[] { 0, 1, 3, 0, 3, 2 }) m.TriangleIndices.Add(o + v);
        }
        m.Freeze();
        return m;
    }

    readonly List<(ImageBrush Brush, double Light)> _inks = [];

    Material Ink(double light)
    {
        var b = new ImageBrush { Opacity = light, Stretch = Stretch.Fill, ViewportUnits = BrushMappingMode.Absolute };
        _inks.Add((b, light));
        return new DiffuseMaterial(b);
    }

    /// <summary>Faixa de texto do anel: artista e album repetidos ate dar a volta.</summary>
    void WriteRing()
    {
        const int wide = 4020, high = 54;
        var one = Media.Artist.Length > 0 ? Media.Artist : Media.Title;
        if (Media.Album.Length > 0 && Media.Album != Media.Title) one += "  ★  " + Media.Album;
        if (_o.RingText.Length > 0) one = _o.RingText;
        one = one.ToUpperInvariant() + "  ★  ";
        var color = new SolidColorBrush(Mix(_hotTo, Colors.White, 0.35));
        FormattedText Lay(string s) => new(s, System.Globalization.CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, new Typeface(new FontFamily("Segoe UI Black, Segoe UI"), FontStyles.Normal, FontWeights.Black, FontStretches.Normal), 40, color, 1);
        double w = Lay(one.Replace(' ', ' ')).WidthIncludingTrailingWhitespace;
        int times = Math.Max(1, (int)Math.Round(wide / w));
        var v = new DrawingVisual();
        using (var dc = v.RenderOpen())
            for (int i = 0; i < times; i++)
            {
                // cada repeticao ocupa uma fatia igual, para a emenda da volta nao aparecer
                double slot = (double)wide / times;
                dc.PushTransform(new MatrixTransform(Math.Min(slot / w, 1.25), 0, 0, 1, i * slot, 0));
                dc.DrawText(Lay(one), new Point(0, 0));
                dc.Pop();
            }
        var img = new RenderTargetBitmap(wide, high, 96, 96, PixelFormats.Pbgra32);
        img.Render(v); img.Freeze();
        foreach (var (b, _) in _inks) b.ImageSource = img;
    }

    Color _hotTo;

    /// <summary>Cor de contraste: a mesma vivacidade, do outro lado do circulo de cores.</summary>
    static Color Opposite(Color c)
    {
        double max = Math.Max(c.R, Math.Max(c.G, c.B)), min = Math.Min(c.R, Math.Min(c.G, c.B)), d = max - min;
        double h = d == 0 ? 0 : max == c.R ? ((c.G - c.B) / d + 6) % 6 : max == c.G ? (c.B - c.R) / d + 2 : (c.R - c.G) / d + 4;
        h = (h + 2.6) % 6;
        const double s = 0.86;
        double F(double n) { double k = (n + h) % 6; return 255 * (1 - s * Math.Max(0, Math.Min(Math.Min(k, 4 - k), 1))); }
        return Color.FromRgb((byte)F(5), (byte)F(3), (byte)F(1));
    }

    async void MakeWord()
    {
        int me = ++_art;
        if (!HasFx || Media.Title.Length == 0) return;
        if (_fx == TitleFx.Rodizio) _look = (_look + 1) % Looks.Length;
        else _look = Array.FindIndex(Looks, l => l.Kind == _fx);
        int look = _look;
        var map = await TitleArt.Make(Media.Title, Looks[look].Kind == TitleFx.Cromado);
        if (me != _art) return;
        var brush = new ImageBrush(map); RenderOptions.SetBitmapScalingMode(brush, BitmapScalingMode.Linear); brush.Freeze();
        _heroFx[look].Map = brush;
        _word.Effect = _heroFx[look];
        _word.Visibility = Visibility.Visible;
        _heroAge = 0;
    }

    Design _o = new();
    bool _made;
    double _p, _n, _dpi = 1, _ring;
    public bool Middle;

    /// <summary>Poe na tela as escolhas do usuario. So refaz o que mudou.</summary>
    public void Apply(Design d, double dpi)
    {
        var old = _made ? _o : null;
        (_o, _dpi, _made) = (d, dpi, true);
        // 100% = painel com um terco da largura da tela e nome com dois tercos
        (_p, _n) = (_k * 0.7 * d.PanelSize / 100, _k * 0.85 * d.NameSize / 100);
        (_view.Width, _view.Height) = (1500 * _p, 800 * _p);
        foreach (var c in _caches) c.RenderAtScale = _p * 1.25;
        _heroScale.ScaleX = _heroScale.ScaleY = _n;
        _clockScale.ScaleX = _clockScale.ScaleY = _k * d.ClockSize / 100;
        _shade.Opacity = d.Dim / 100.0;
        foreach (var r in _rings) r.Visibility = d.Ring ? Visibility.Visible : Visibility.Collapsed;
        foreach (var o in _balls) o.Visibility = d.Orbs ? Visibility.Visible : Visibility.Collapsed;
        if (old?.PanelSolid != d.PanelSolid) Paint(_a.Color);
        if (old is not null && old.Color != d.Color) Recolor(false);
        if (_fx != d.Fx)
        {
            _fx = d.Fx;
            Pulse.Run(HasFx);
            MakeWord();
        }
        if (old?.RingText != d.RingText) WriteRing();
        ShowScenery(old is null || (old.Scenery, old.File, old.Fit, old.Blur, old.Fx) != (d.Scenery, d.File, d.Fit, d.Blur, d.Fx));
        ShowParts();
        Arrange();
    }

    void ShowParts()
    {
        bool music = Media.Session is not null && Media.Title.Length > 0;
        _view.Visibility = music && _o.Panel ? Visibility.Visible : Visibility.Collapsed;
        _hero.Visibility = music && HasFx ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>O clipe comecou ou saiu: o efeito sobre ele aparece ou some aos poucos.</summary>
    public void ShowClip(bool on)
    {
        if (on == _clip) return;
        _clip = on;
    }

    /// <summary>
    /// Nome e painel num eixo so, com o conjunto centrado na altura livre. Margem das bordas: 64; entre os dois: 56.
    /// Com icones na tela, o eixo vai para a direita.
    /// </summary>
    void Arrange()
    {
        double edge = 64 * _k, free = _h - Bar * _k;
        double top = 70 * _n, name = HasFx ? ((_o.Ring ? 484 : 360) - 70) * _n : 0, panel = _o.Panel ? PH * _p : 0;
        double gap = name > 0 && panel > 0 ? 56 * _k : 0, y = Math.Max(edge / 2, (free - name - gap - panel) / 2);
        double axis = Middle ? _w / 2 : _w - edge - Math.Max(HasFx ? 715 * _n : 0, PW / 2 * _p);
        SetLeft(_hero, axis - HeroW / 2 * _n + _w * _o.NameX / 100); SetTop(_hero, y - top + _h * _o.NameY / 100);
        MoveTo(_o.Place is { } at ? new(at.X / _dpi, at.Y / _dpi) : new(axis, y + name + gap + PH * _p / 2));
        PlaceClock();
    }

    void PlaceClock()
    {
        _clock.Visibility = _o.Clock == Corner.Oculto ? Visibility.Collapsed : Visibility.Visible;
        bool right = _o.Clock is Corner.InferiorDireito or Corner.SuperiorDireito, low = _o.Clock is Corner.InferiorDireito or Corner.InferiorEsquerdo;
        _hour.TextAlignment = _day.TextAlignment = right ? TextAlignment.Right : TextAlignment.Left;
        _clock.Measure(new Size(double.PositiveInfinity, double.PositiveInfinity));
        double edge = 64 * _k;
        SetLeft(_clock, right ? _w - edge - _clock.DesiredSize.Width : edge);
        SetTop(_clock, low ? _h - Bar * _k - edge - _clock.DesiredSize.Height : edge);
    }

    void Recolor(bool still)
    {
        (_from, _to, _fade) = (_a.Color, CoverColor.Readable(_o.Color ?? (Media.Color is { } c ? Vivid(c) : Color.FromRgb(0xA9, 0x28, 0xFF)), Colors.Black), still ? 0.999 : 0);
        if (still) { Paint(_to); _fade = 1; }
        _hotTo = Opposite(_to);
        WriteRing();
    }

    static BitmapSource? Load(string file, int width)
    {
        try
        {
            if (!File.Exists(file)) return null;
            var b = new BitmapImage();
            b.BeginInit();
            b.CacheOption = BitmapCacheOption.OnLoad;
            using (var f = File.OpenRead(file))
                if (BitmapDecoder.Create(f, BitmapCreateOptions.DelayCreation, BitmapCacheOption.None).Frames[0].PixelWidth > width * 1.1) b.DecodePixelWidth = (int)(width * 1.1);
            b.UriSource = new Uri(file);
            b.EndInit();
            b.Freeze();
            return b;
        }
        catch { return null; }
    }

    /// <summary>Capa em 64x64 bem desfocada; a placa de video estica sem custo por quadro.</summary>
    static ScaleTransform Shrink(BitmapSource img, double wide) { double s = Math.Min(1, wide / img.PixelWidth); return new(s, s); }

    static BitmapSource Blur(BitmapSource img)
    {
        const int r = 7;
        var small = new FormatConvertedBitmap(img, PixelFormats.Bgr32, null, 0);
        int w = small.PixelWidth, h = small.PixelHeight;
        var a = new byte[w * h * 4]; var b = new byte[a.Length];
        small.CopyPixels(a, w * 4, 0);
        for (int pass = 0; pass < 6; pass++)
        {
            // soma que desliza: entra um pixel e sai outro, em vez de somar os 15 de novo
            var (n, step, lines, next) = pass % 2 == 0 ? (w, 4, h, w * 4) : (h, w * 4, w, 4);
            for (int l = 0; l < lines; l++)
                for (int c = 0; c < 3; c++)
                {
                    int at = l * next + c, sum = 0;
                    for (int i = -r; i <= r; i++) sum += a[at + Math.Clamp(i, 0, n - 1) * step];
                    for (int i = 0; i < n; i++)
                    {
                        b[at + i * step] = (byte)(sum / (2 * r + 1));
                        sum += a[at + Math.Min(i + r + 1, n - 1) * step] - a[at + Math.Max(i - r, 0) * step];
                    }
                }
            (a, b) = (b, a);
        }
        var o = BitmapSource.Create(w, h, 96, 96, PixelFormats.Bgr32, null, a, w * 4);
        o.Freeze();
        return o;
    }

    // ---------- painel ----------

    static Path Icon(string data, bool fill, double size) => new() { Data = Geometry.Parse(data), Width = size, Height = size, Stretch = Stretch.None, StrokeThickness = 2, StrokeLineJoin = PenLineJoin.Round, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round, Stroke = White, Fill = fill ? White : null, LayoutTransform = Transform.Identity, RenderTransformOrigin = new(0, 0), RenderTransform = new ScaleTransform(size / 24, size / 24) };

    static Border Button(Action run, UIElement icon, double size = 62) => new() { Width = size, Height = size, CornerRadius = new CornerRadius(size > 70 ? size / 2 : 19), Background = Faint, BorderBrush = Line, BorderThickness = new Thickness(1), Tag = run, Child = new Grid { HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center, Children = { icon } }, RenderTransformOrigin = new(0.5, 0.5), RenderTransform = new ScaleTransform() };

    double Solid => _made ? _o.PanelSolid / 100.0 : 1;

    void MakePanel()
    {
        _view.Camera = new PerspectiveCamera(new Point3D(0, 0, Near), new Vector3D(0, 0, -1), new Vector3D(0, 1, 0), 2 * Math.Atan(750 / Near) * 180 / Math.PI);
        var panel = new ContainerUIElement3D { Transform = new Transform3DGroup { Children = { new RotateTransform3D(_tiltX), new RotateTransform3D(_tiltY), _float } } };
        _view.Children.Add(new ModelVisual3D { Content = new AmbientLight(Colors.White) });
        _view.Children.Add(panel);

        Visual3D Quad(FrameworkElement inner, double x, double y, double w, double h, double z, double turn = 0)
        {
            // fundo transparente do tamanho todo: sem ele, o 3D estica so a parte desenhada.
            // folga em volta: a textura se repete, e um lado vazaria no outro
            const double pad = 6;
            var e = new Border { Width = w + 2 * pad, Height = h + 2 * pad, Padding = new Thickness(pad), Background = Brushes.Transparent, Child = inner };
            double x0 = w / 2 + pad, y0 = h / 2 + pad;
            var cache = new BitmapCache();
            _caches.Add(cache);
            var m = new DiffuseMaterial { Brush = Brushes.White };
            Viewport2DVisual3D.SetIsVisualHostMaterial(m, true);
            return new Viewport2DVisual3D
            {
                Geometry = new MeshGeometry3D { Positions = [new(-x0, y0, 0), new(-x0, -y0, 0), new(x0, -y0, 0), new(x0, y0, 0)], TextureCoordinates = [new(0, 0), new(0, 1), new(1, 1), new(1, 0)], TriangleIndices = [0, 1, 2, 0, 2, 3] },
                Material = m, Visual = e, CacheMode = cache,
                Transform = new Transform3DGroup { Children = { new RotateTransform3D(new AxisAngleRotation3D(new(0, 1, 0), turn)), new TranslateTransform3D(x + w / 2 - PW / 2, PH / 2 - y - h / 2, z) } },
            };
        }

        // de tras para a frente: o 3D do WPF mistura transparencia nessa ordem
        var shadow = new RadialGradientBrush { GradientStops = { new(Color.FromArgb(170, 0, 0, 0), 0.35), new(Color.FromArgb(0, 0, 0, 0), 1) } };
        panel.Children.Add(Quad(new Rectangle { Fill = shadow }, -40, 40, PW + 80, PH + 60, -70));
        panel.Children.Add(Quad(new Border { CornerRadius = new CornerRadius(44), Background = Shade(new(0, 0), new(1, 1), (0, () => See(_m.Color, 0.75 * Solid)), (1, () => See(_m.Color, 0.55 * Solid))), BorderBrush = Shade(new(0, 0), new(0, 1), (0, () => See(_a.Color, 0.2)), (1, () => See(_a.Color, 0.7))), BorderThickness = new Thickness(1.5) }, 0, 0, PW, PH, -34));
        panel.Children.Add(Quad(new Border { CornerRadius = new CornerRadius(44), Background = Shade(new(0, 0), new(1, 1), (0, () => See(Mix(_m.Color, _d.Color, 0.35), 0.95 * Solid)), (0.45, () => See(_d.Color, 0.95 * Solid)), (1, () => See(Mix(_m.Color, _d.Color, 0.7), 0.93 * Solid))), BorderBrush = Line, BorderThickness = new Thickness(1.5) }, 0, 0, PW, PH, 0));

        // margem de 56 dos lados e 44 em cima e embaixo; capa e controles com o mesmo respiro
        const double X = 388;
        _title.Margin = new Thickness(0, 2, 0, 0);
        panel.Children.Add(Quad(new StackPanel { Children = { new StackPanel { Orientation = Orientation.Horizontal, Children = { _dot, _state } }, _title, _artist } }, X, 44, 440, 134, 52));
        panel.Children.Add(Quad(_wave, X, 180, 440, 60, 44));
        _wave.Fill = _a;
        var knob = new Ellipse { Width = 18, Height = 18, Fill = White, HorizontalAlignment = HorizontalAlignment.Left, VerticalAlignment = VerticalAlignment.Top, Margin = new Thickness(0, 11, 0, 0), RenderTransform = _knob };
        _now.VerticalAlignment = _end.VerticalAlignment = VerticalAlignment.Bottom;
        _end.HorizontalAlignment = HorizontalAlignment.Right;
        foreach (var e in new UIElement[] { Pill(440, Line), _done, knob, _now, _end }) _seek.Children.Add(e);
        panel.Children.Add(Quad(_seek, X, 246, 440, 62, 40));
        _play.Background = Shade(new(0, 0), new(0, 1), (0, () => See(_a.Color, 0.4)), (1, () => See(_a.Color, 0.3)));
        _play.BorderBrush = _a; _play.BorderThickness = new Thickness(2.5);
        var bar = new Grid { Margin = new Thickness(4, 0, 4, 0) };
        foreach (var (b, i) in new[] { _shuffle, _prev, _play, _next, _repeat }.Select((b, i) => (b, i)))
        {
            b.HorizontalAlignment = HorizontalAlignment.Left;
            b.Margin = new Thickness(new[] { 0, 87, 174, 283, 370 }[i], 0, 0, 0);
            bar.Children.Add(b);
        }
        panel.Children.Add(Quad(bar, X, 316, 440, 88, 50));

        MakeCube();
        panel.Children.Add(new ModelUIElement3D { Model = _cube, Transform = new Transform3DGroup { Children = { new RotateTransform3D(new AxisAngleRotation3D(new(1, 0, 0), 3)), new RotateTransform3D(_turn), new ScaleTransform3D(0.86, 0.86, 0.86), new TranslateTransform3D(-244, 0, 60), _lift } } });
    }

    /// <summary>Bloco de cantos redondos: laterais na cor da capa e uma capa em cada face.</summary>
    void MakeCube()
    {
        const double half = 152, r = 28, deep = 27;
        var rim = new List<Point>();
        foreach (var (cx, cy, from) in new[] { (1, 1, 0), (-1, 1, 90), (-1, -1, 180), (1, -1, 270) })
            for (int i = 0; i <= 10; i++)
            {
                double a = (from + i * 9) * Math.PI / 180;
                rim.Add(new(cx * (half - r) + r * Math.Cos(a), cy * (half - r) + r * Math.Sin(a)));
            }
        int n = rim.Count;
        var side = new MeshGeometry3D();
        for (int i = 0; i < n; i++)
        {
            Point p = rim[i], q = rim[(i + 1) % n];
            int o = side.Positions.Count;
            foreach (var v in new Point3D[] { new(p.X, p.Y, deep), new(p.X, p.Y, -deep), new(q.X, q.Y, -deep), new(q.X, q.Y, deep) }) side.Positions.Add(v);
            foreach (int v in new[] { 0, 1, 2, 0, 2, 3 }) side.TriangleIndices.Add(o + v);
        }
        _cube.Children.Add(new GeometryModel3D(side, new DiffuseMaterial(_edge)));
        var shine = new LinearGradientBrush(Color.FromArgb(62, 255, 255, 255), Color.FromArgb(0, 255, 255, 255), new Point(0, 0), new Point(0.5, 0.35));
        shine.Freeze();
        for (int f = 0; f < 2; f++)
        {
            int dir = f == 0 ? 1 : -1;
            var mesh = new MeshGeometry3D { Positions = [new(0, 0, deep * dir)], TextureCoordinates = [new(0.5, 0.5)] };
            foreach (var p in rim) { mesh.Positions.Add(new(p.X * dir, p.Y, deep * dir)); mesh.TextureCoordinates.Add(new(0.5 + p.X / half / 2, 0.5 - p.Y / half / 2)); }
            // cantos do retangulo inteiro como referencia, para a textura nao depender do contorno
            for (int i = 0; i < n; i++) foreach (int v in new[] { 0, i + 1, (i + 1) % n + 1 }) mesh.TriangleIndices.Add(v);
            _faces[f] = new GeometryModel3D(mesh, null) { Material = new MaterialGroup { Children = { new DiffuseMaterial(Brushes.Black), new DiffuseMaterial(shine) } } };
            _cube.Children.Add(_faces[f]);
        }
    }

    void SetFace(int f)
    {
        Brush b = _cover is null ? Shade(new(0, 0), new(0, 1), (0, () => _d.Color), (1, () => _a.Color)) : new ImageBrush(_cover) { Stretch = Stretch.UniformToFill, ViewportUnits = BrushMappingMode.Absolute };
        ((MaterialGroup)_faces[f].Material).Children[0] = new DiffuseMaterial(b);
    }

    // ---------- estado ----------

    /// <summary>Cores a partir de uma so: viva, media e escura.</summary>
    void Paint(Color c)
    {
        _a.Color = c;
        _m.Color = Mix(c, Color.FromRgb(8, 6, 20), 0.58);
        _d.Color = Mix(c, Color.FromRgb(6, 5, 14), 0.91);
        _edge.Color = Mix(c, Colors.White, 0.35);
        _hill.Color = Mix(_d.Color, _m.Color, 0.45);
        _warm = Opposite(c);
        foreach (var (stop, of) in _stops) stop.Color = of();
    }

    public void MoveTo(Point centre)
    {
        double x = (PW / 2 + 10) * _p, y = (PH / 2 + 10) * _p;
        Centre = new(Math.Clamp(centre.X, x, Math.Max(x, _w - x)), Math.Clamp(centre.Y, y, Math.Max(y, _h - y - Bar * _k)));
        SetLeft(_view, Centre.X - _view.Width / 2); SetTop(_view, Centre.Y - _view.Height / 2);
    }

    public void ShowClock()
    {
        var n = DateTime.Now;
        _hour.Text = n.ToString("t"); _day.Text = $"{n:dddd}, " + n.ToString("M");
        if (_made) PlaceClock();
        if (!Media.Playing || _toast != default) ShowState();
    }

    void ShowState()
    {
        if (DateTime.UtcNow < _toast) return;
        _toast = default;
        _state.Text = Media.Playing ? T("Now playing", "Tocando agora") : T("Paused", "Em pausa");
        _dot.Opacity = Media.Playing ? 1 : 0.3;
    }

    public void Toast(string text) { _state.Text = text; _toast = DateTime.UtcNow.AddSeconds(1.5); }

    /// <summary>Le o player atual. Com animacao, a capa gira para a musica nova.</summary>
    public void ShowMedia(bool still)
    {
        ShowParts();
        ShowState();
        ShowTime();
        if (Media.Info is { } info)
        {
            _playIcon.Data = Geometry.Parse(Media.Playing ? "M7,5 H10 V19 H7Z M14,5 H17 V19 H14Z" : "M8,5 V19 L19,12Z");
            void Light(Border b, bool on, bool can)
            {
                b.IsEnabled = can;
                b.Opacity = can ? 1 : 0.35;
                foreach (var p in Paths(b)) { p.Stroke = on ? _a : White; }
            }
            Light(_shuffle, info.IsShuffleActive == true, info.Controls.IsShuffleEnabled);
            Light(_repeat, info.AutoRepeatMode is Repeating.List or Repeating.Track, info.Controls.IsRepeatEnabled);
            Light(_prev, false, info.Controls.IsPreviousEnabled);
            Light(_next, false, info.Controls.IsNextEnabled);
            _repeatOne.Visibility = info.AutoRepeatMode == Repeating.Track ? Visibility.Visible : Visibility.Hidden;
        }
        var id = Media.Title + "\n" + Media.Artist;
        bool song = id != _track, cover = !ReferenceEquals(_cover, Media.Cover);
        if (!song && !cover) return;
        (_track, _cover) = (id, Media.Cover);
        (_title.Text, _artist.Text) = (Media.Title, Media.Artist);
        if (song) { _spinTo += 180; if (still) _spin = _spinTo; }
        SetFace((int)Math.Round(_spinTo / 180) % 2);
        Recolor(still);
        if (song) MakeWord();
        if (_o.Scenery == Scenery.Capa) ShowScenery(true);
    }

    static IEnumerable<Path> Paths(DependencyObject o)
    {
        if (o is Path p) yield return p;
        foreach (var c in LogicalTreeHelper.GetChildren(o).OfType<DependencyObject>()) foreach (var x in Paths(c)) yield return x;
    }

    public void ShowTime()
    {
        double part = Media.Part;
        static string Clock(TimeSpan t) => t.TotalHours >= 1 ? t.ToString(@"h\:mm\:ss") : t.ToString(@"m\:ss");
        (_now.Text, _end.Text) = (Clock(Media.End * part), Clock(Media.End));
        _done.Width = Math.Round(440 * part, 1);
        _knob.X = Math.Clamp(_done.Width - 9, 0, 422);
    }

    /// <summary>Um quadro. mx e my vao de -1 a 1; force 0 = parado. Sem musica, tudo assenta e o desenho para de gastar.</summary>
    public void Step(double dt, double mx, double my, double force)
    {
        static double Near(double v, double to, double by) => Math.Abs(to - v) < 0.0008 ? to : v + (to - v) * by;
        double slow = 1 - Math.Exp(-dt * 3.2);
        _live = Near(_live, Media.Playing && force > 0 ? 1 : 0, slow);
        if (_live > 0) _t += dt;
        _x = Near(_x, force > 0 ? mx : 0, slow); _y = Near(_y, force > 0 ? my : 0, slow);
        _spin = force > 0 ? Near(_spin, _spinTo, 1 - Math.Exp(-dt * 4.5)) : _spinTo;
        if (_spin == _spinTo && _spin >= 360) { _spin -= 360; _spinTo -= 360; }
        double sway = force * _live;
        _tiltY.Angle = _x * 3.6 * force + Math.Sin(_t * 0.32) * 1.3 * sway;
        _tiltX.Angle = _y * 2.6 * force + Math.Cos(_t * 0.27) * 0.8 * sway;
        _float.OffsetY = Math.Sin(_t * 0.55) * 5 * sway;
        _turn.Angle = 34 + _spin + Math.Sin(_t * 0.45) * 4 * sway;
        _lift.OffsetY = Math.Sin(_t * 0.7 + 1) * 4 * sway;
        _lift.OffsetZ = Math.Abs(Math.Sin(_spin * Math.PI / 180)) * 95;        // sobe ao girar, para nao entrar no painel
        foreach (var (move, depth) in _layers) { move.X = -_x * depth * Math.Min(force, 1.6); move.Y = -_y * depth * 0.45 * Math.Min(force, 1.6); }
        if (_fade < 1) { _fade = Math.Min(1, _fade + dt * 1.6); Paint(Mix(_from, _to, _fade)); }
        if (HasFx)
        {
            _pulse = force > 0 ? Pulse.Step(dt) * Math.Min(1, 0.6 + force * 0.3) * _o.Beat / 100 : 0;
            _heroAge += dt;
            double come = 1 - Math.Pow(1 - Math.Min(1, _heroAge / 0.9), 3);
            var lean = new Point(_x * Math.Min(force, 1.6), _y * Math.Min(force, 1.6));
            if (_veil < 0.99) _smoke.Set(_t, _pulse, _a.Color, _warm, lean);
            if (_word.Effect is Fx f) f.Set(_t, _pulse, _a.Color, _warm, lean);
            _word.Opacity = come;
            _hero.Opacity = 0.35 + 0.65 * come;
            _lean.AngleY = _x * 1.6 * force; _lean.AngleX = Math.Sin(_t * 0.3) * 0.8 * sway;
            _heroMove.X = _x * 12 * force; _heroMove.Y = (Math.Sin(_t * 0.5) * 6 * sway + (1 - come) * 26 + _y * 6 * force) * _k;
            if (_live > 0) _ring = (_ring + dt * 9 * _o.RingSpeed / 100) % 360;
            _orbit.Angle = -_ring;
            _heroX.Angle = 10.5 + _y * 3 * Math.Min(force, 1) + Math.Sin(_t * 0.4) * 1.2 * sway; _heroY.Angle = _x * 6 * force;
            foreach (var (move, speed, reach, depth) in _orbs) { move.Y = Math.Sin(_t * speed + depth) * reach + _y * depth * force; move.X = _x * depth * force; }
        }
        double veil = Near(_veil, _clip ? 1 : 0, force > 0 ? 1 - Math.Exp(-dt * 3) : 1);
        if (veil > 0 || _veil > 0)
        {
            _veil = veil;
            _night.Opacity = veil * _o.ClipDim / 100;
            _tint.Opacity = veil * _o.ClipTint / 100 * (0.8 + 0.5 * _pulse);
            _frame.Opacity = veil * Math.Min(1, _o.ClipDim / 50.0);
            _fogBox.Opacity = CanFx ? veil * _o.ClipSmoke / 100 : 0;      // sem placa, o efeito viraria um retangulo preto sobre o video
            _fogBox.Visibility = _fogBox.Opacity > 0 ? Visibility.Visible : Visibility.Collapsed;
            if (_fogBox.Opacity > 0) _fog.Set(_t, _pulse, _a.Color, _warm, new Point(_x * Math.Min(force, 1.6), _y * Math.Min(force, 1.6)));
        }
        if (_liquidBox.IsVisible && _veil < 0.99) _liquid.Set(_t, _pulse, _a.Color, _warm, new Point(_x * Math.Min(force, 1.6), _y * Math.Min(force, 1.6)));
        double amp = Near(_amp, Media.Playing && force > 0 ? 1 : 0, 1 - Math.Exp(-dt * 4));
        if (amp > 0 || _amp > 0) { _amp = amp; _wave.Show(_t, _amp); }
    }

    // ---------- mouse ----------

    Border? At(Point p)
    {
        for (var o = InputHitTest(p) as DependencyObject; o is not null; o = VisualTreeHelper.GetParent(o))
            if (o is Border { Tag: Action, IsEnabled: true } b) return b;
        return null;
    }

    public bool Hover(Point? p)
    {
        var b = p is { } q ? At(q) : null;
        if (b == _hot) return b is not null;
        Raise(_hot, false); Raise(b, true);
        _hot = b;
        return b is not null;
    }

    void Raise(Border? b, bool on)
    {
        if (b is null) return;
        if (b.RenderTransform is ScaleTransform s) { s.ScaleX = s.ScaleY = on ? 1.1 : 1; if (b != _play) b.Background = on ? Alpha(62) : Faint; }
    }

    /// <summary>O que esta embaixo do ponteiro: um botao, a linha do tempo ou nada (arrastar o painel).</summary>
    public Action? Target(Point p)
    {
        if (At(p) is { } b) return (Action)b.Tag;
        for (var o = InputHitTest(p) as DependencyObject; o is not null; o = VisualTreeHelper.GetParent(o))
            if (o == _seek) { double part = TranslatePoint(p, _seek).X / 440; return () => Media.Seek(part); }
        return null;
    }

#if DEBUG
    public string FxNow => $"{_fx}/{Looks[_look].File} brilho {_pulse:0.00}";
    /// <summary>Onde cada controle aparece na tela, para o teste clicar no lugar certo.</summary>
    public Dictionary<string, Point> Spots()
    {
        Point P(FrameworkElement e, double fx = 0.5, double fy = 0.5) => e.TranslatePoint(new(e.ActualWidth * fx, e.ActualHeight * fy), this);
        return new() { ["aleatorio"] = P(_shuffle), ["anterior"] = P(_prev), ["tocar"] = P(_play), ["proxima"] = P(_next), ["repetir"] = P(_repeat), ["linha"] = P(_seek, 0.75, 0.32) };
    }
#endif

    sealed class Wave : FrameworkElement
    {
        double _t, _amp;
        public Brush? Fill;
        public void Show(double t, double amp) { (_t, _amp) = (t, amp); InvalidateVisual(); }
        protected override void OnRender(DrawingContext dc)
        {
            const int n = 34;
            for (int i = 0; i < n; i++)
            {
                double centre = 1 - Math.Abs(i - 16.5) / 24, wave = 0.5 + 0.5 * Math.Sin(_t * (1.6 + i % 5 * 0.35) + i * 1.1);
                double h = ActualHeight * (0.08 + (0.16 + 0.76 * wave) * centre * _amp);
                dc.DrawRoundedRectangle(Fill, null, new Rect(i * (ActualWidth - 6) / (n - 1), (ActualHeight - h) / 2, 6, h), 3, 3);
            }
        }
    }
}
