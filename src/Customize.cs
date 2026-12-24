using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Shapes;
using System.Windows.Threading;
using static SpotifyBarWidget.Text;

namespace SpotifyBarWidget;

/// <summary>Janela Personalizar: cada mudanca vai para o settings.ini e o fundo 3D aplica na hora.</summary>
sealed class Customize : Window
{
    static Customize? _open;
    static readonly string[] Colors = ["8B5CF6", "3B82F6", "06B6D4", "22C55E", "EAB308", "F97316", "EF4444", "EC4899"];

    readonly StackPanel _list = new() { Margin = new Thickness(24, 8, 24, 24) };
    readonly DispatcherTimer _save = new() { Interval = TimeSpan.FromMilliseconds(80) };
    readonly Dictionary<string, string?> _wait = [];
    readonly List<Action> _load = [];
    bool _loading;

    public static void Open()
    {
        if (_open is null) { _open = new Customize(); _open.Show(); }
        if (_open.WindowState == WindowState.Minimized) _open.WindowState = WindowState.Normal;
        _open.Activate();
    }

    Customize()
    {
#pragma warning disable WPF0001
        ThemeMode = ThemeMode.System;       // controles do proprio Windows 11, claro ou escuro
#pragma warning restore WPF0001
        Title = T("View Bar Spotify · Customize", "View Bar Spotify · Personalizar");
        var room = SystemParameters.WorkArea;
        (Width, Height, MinWidth, MinHeight) = (460, Math.Min(820, room.Height - 48), 400, 420);
        WindowStartupLocation = WindowStartupLocation.Manual;
        (Left, Top) = (room.Left + 24, room.Top + (room.Height - Height) / 2);
        _save.Tick += (_, _) => Flush();
        Closed += (_, _) => { Flush(); _open = null; };
        Build();
        Content = new ScrollViewer { Content = _list, VerticalScrollBarVisibility = ScrollBarVisibility.Auto };
        Reload();
        // o arrasto do painel e o menu tambem mudam as opcoes
        Activated += (_, _) => Reload();
    }

    void Build()
    {
        _list.Children.Add(new TextBlock { Text = T("With the 3D backdrop on, changes show on the desktop right away. Minimize other windows to watch them.", "Com o fundo 3D ligado, as mudanças aparecem na hora na área de trabalho. Minimize as outras janelas para acompanhar."), TextWrapping = TextWrapping.Wrap, Opacity = 0.7, Margin = new Thickness(0, 8, 0, 0) });

        Head(T("General", "Geral"));
        Choice(T("3D backdrop", "Fundo 3D"), () => Settings.Backdrop, v => { Settings.Backdrop = v; App.KeepBackdrop(true); }, (T("Off", "Desligado"), Motion.Desligado), (T("Calm", "Calmo"), Motion.Calmo), (T("Strong", "Forte"), Motion.Forte), (T("Still", "Parado"), Motion.Parado));
        ColorRow();
        Push(T("Reset positions", "Voltar tudo ao lugar padrão"), () => Clear("fundo_lugar", "nome_x", "nome_y"));

        Head(T("Background", "Papel de parede"));
        Choice(T("Type", "Tipo"), () => Settings.Scenery, SetScenery, SceneryNames);
        Push(T("Choose picture…", "Escolher imagem…"), () => PickImage());
        Choice(T("Picture size", "Tamanho da imagem"), () => Settings.Pick("fundo_ajuste", Fit.Preencher), v => Later("fundo_ajuste", v.ToString().ToLowerInvariant()), (T("Fill the screen", "Preencher a tela"), Fit.Preencher), (T("Show it whole", "Mostrar inteira"), Fit.Ajustar), (T("Actual size", "Tamanho real"), Fit.Real));
        Number(T("Darken", "Escurecer"), "fundo_escurecer", 0, 0, 90);
        Number(T("Blur", "Desfocar"), "fundo_desfoque", 0, 0, 100);

        Head(T("Track title", "Nome da música"));
        Note(T("With the effect off, the title, ring and spheres are hidden.", "Com o efeito desligado, o nome, o anel e as esferas somem."));
        Choice(T("Effect", "Efeito"), () => Settings.TitleFx, v => Settings.TitleFx = v, (T("Off", "Desligado"), TitleFx.Desligado), ("Neon", TitleFx.Neon), (T("Flame", "Chama"), TitleFx.Chama), (T("Glossy", "Cromado"), TitleFx.Cromado), (T("Change every track", "Trocar a cada música"), TitleFx.Rodizio));
        Number(T("Size", "Tamanho"), "nome_tamanho", 100, 50, 130);
        Number(T("Left / right", "Esquerda / direita"), "nome_x", 0, -50, 50);
        Number(T("Up / down", "Cima / baixo"), "nome_y", 0, -50, 50);
        Number(T("Glow with the music", "Brilho no ritmo"), "ritmo", 100, 0, 150);
        Switch(T("Metal spheres", "Esferas de metal"), "esferas");
        Switch(T("Spinning ring", "Anel girando"), "anel");
        Number(T("Ring speed", "Velocidade do anel"), "anel_velocidade", 100, 0, 300);
        Write(T("Ring text", "Texto do anel"), "anel_texto", T("Empty: artist and album", "Vazio: artista e álbum"), 60);

        Head(T("Music video", "Clipe da música"));
        Note(T("The full video shows here while Spotify plays it: choose Switch to video in Spotify and keep its window open, not minimized. For a sharp picture, Spotify's miniplayer opens by itself and stays out of sight. Otherwise a preview of about 30 seconds plays, from Spotify or Apple Music, when there is one. With the backdrop on Still, no video plays.", "O clipe inteiro aparece aqui enquanto o Spotify o toca: escolha Mudar para vídeo no Spotify e deixe a janela dele aberta, sem minimizar. Para a imagem ficar nítida, o miniplayer do Spotify abre sozinho e fica fora da vista. Sem isso, entra uma prévia de uns 30 segundos, do Spotify ou da Apple Music, quando houver. Com o fundo Parado, nenhum clipe toca."));
        Switch(T("Show videos", "Mostrar clipes"), "clipe");
        Number(T("Darken", "Escurecer"), "clipe_escurecer", 72, 0, 90);
        Number(T("Album color", "Cor da capa"), "clipe_cor", 20, 0, 100);
        Number(T("Edge smoke", "Fumaça nas bordas"), "clipe_fumaca", 80, 0, 100);

        Head(T("Player panel", "Painel do player"));
        Switch(T("Show", "Mostrar"), "painel");
        Number(T("Size", "Tamanho"), "painel_tamanho", 100, 60, 170);
        Number(T("Opacity", "Opacidade"), "painel_solidez", 100, 15, 100);
        Note(T("Drag the panel on the desktop to move it.", "Para mover, arraste o painel na área de trabalho."));

        Head(T("Clock", "Relógio"));
        Choice(T("Corner", "Canto"), () => Settings.Pick("relogio", Corner.InferiorDireito), v => Later("relogio", v.ToString().ToLowerInvariant()), (T("Bottom right", "Inferior direito"), Corner.InferiorDireito), (T("Bottom left", "Inferior esquerdo"), Corner.InferiorEsquerdo), (T("Top right", "Superior direito"), Corner.SuperiorDireito), (T("Top left", "Superior esquerdo"), Corner.SuperiorEsquerdo), (T("Hidden", "Oculto"), Corner.Oculto));
        Number(T("Size", "Tamanho"), "relogio_tamanho", 100, 50, 200);

        var reset = Push(T("Restore defaults", "Restaurar o padrão"), () => Clear(Design.Keys));
        reset.Margin = new Thickness(0, 28, 0, 0);
        Note(T("Keeps your background, your picture and whether videos show.", "Mantém o papel de parede, a sua imagem e a escolha de mostrar clipes."));
    }

    // ---------- fundo, tambem usado pelo menu do widget ----------

    public static (string, Scenery)[] SceneryNames => [(T("Scenery", "Paisagem"), Scenery.Paisagem), (T("Picture…", "Imagem…"), Scenery.Imagem), (T("Album art", "Capa"), Scenery.Capa), ("Original", Scenery.Original)];

    /// <summary>"Imagem" sem arquivo escolhido abre a escolha.</summary>
    public static void SetScenery(Scenery v)
    {
        if (v == Scenery.Imagem && !System.IO.File.Exists(Settings.SceneryFile)) PickImage();
        else Settings.Scenery = v;
        _open?.Reload();
    }

    public static void PickImage()
    {
        var d = new Microsoft.Win32.OpenFileDialog { Title = T("Choose a picture", "Escolha uma imagem"), Filter = T("Pictures", "Imagens") + "|*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif;*.tif;*.tiff" };
        if ((_open is null ? d.ShowDialog() : d.ShowDialog(_open)) == true)
        {
            Settings.SceneryFile = d.FileName;
            Settings.Scenery = Scenery.Imagem;
        }
        _open?.Reload();
    }

    // ---------- gravar e ler ----------

    void Later(string key, string? value)
    {
        if (_loading) return;
        _wait[key] = value;
        if (!_save.IsEnabled) _save.Start();
    }

    void Flush()
    {
        _save.Stop();
        if (_wait.Count == 0) return;
        Settings.SetMany(_wait);
        _wait.Clear();
    }

    void Clear(params string[] keys)
    {
        _wait.Clear();
        Settings.SetMany(keys.ToDictionary(k => k, _ => (string?)null));
        Reload();
    }

    void Reload()
    {
        Flush();
        _loading = true;
        foreach (var f in _load) f();
        _loading = false;
    }

    // ---------- linhas ----------

    void Head(string text) => _list.Children.Add(new TextBlock { Text = text, FontSize = 17, FontWeight = FontWeights.SemiBold, Margin = new Thickness(0, 28, 0, 4) });

    void Note(string text) => _list.Children.Add(new TextBlock { Text = text, Opacity = 0.7, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 8, 0, 0) });

    void Row(string name, FrameworkElement control)
    {
        var g = new Grid { MinHeight = 32, Margin = new Thickness(0, 8, 0, 0), ColumnDefinitions = { new ColumnDefinition { Width = new GridLength(148) }, new ColumnDefinition() } };
        g.Children.Add(new TextBlock { Text = name, TextWrapping = TextWrapping.Wrap, VerticalAlignment = VerticalAlignment.Center });
        control.VerticalAlignment = VerticalAlignment.Center;
        System.Windows.Automation.AutomationProperties.SetName(control, name);
        Grid.SetColumn(control, 1);
        g.Children.Add(control);
        _list.Children.Add(g);
    }

    void Choice<V>(string name, Func<V> get, Action<V> set, params (string Name, V Value)[] all) where V : struct
    {
        var box = new ComboBox { HorizontalAlignment = HorizontalAlignment.Stretch };
        foreach (var (n, _) in all) box.Items.Add(n);
        _load.Add(() => box.SelectedIndex = Array.FindIndex(all, a => a.Value.Equals(get())));
        box.SelectionChanged += (_, _) => { if (!_loading && box.SelectedIndex >= 0) set(all[box.SelectedIndex].Value); };
        // a roda do mouse rola a janela; nao troca a opcao sem querer
        box.PreviewMouseWheel += (_, e) => { if (box.IsDropDownOpen) return; e.Handled = true; _list.RaiseEvent(new System.Windows.Input.MouseWheelEventArgs(e.MouseDevice, e.Timestamp, e.Delta) { RoutedEvent = MouseWheelEvent }); };
        Row(name, box);
    }

    void Number(string name, string key, int normal, int min, int max)
    {
        var bar = new Slider { Minimum = min, Maximum = max, SmallChange = 1, LargeChange = 5, IsSnapToTickEnabled = true, TickFrequency = 1, IsMoveToPointEnabled = true, VerticalAlignment = VerticalAlignment.Center };
        var text = new TextBlock { Width = 46, TextAlignment = TextAlignment.Right, VerticalAlignment = VerticalAlignment.Center, Opacity = 0.7 };
        System.Windows.Automation.AutomationProperties.SetName(bar, name);
        bar.ValueChanged += (_, _) => { text.Text = $"{bar.Value:0}%"; Later(key, (int)bar.Value == normal ? null : $"{bar.Value:0}"); };
        _load.Add(() => { bar.Value = Settings.Num(key, normal, min, max); text.Text = $"{bar.Value:0}%"; });
        DockPanel.SetDock(text, Dock.Right);
        Row(name, new DockPanel { Children = { text, bar } });
    }

    void Switch(string name, string key)
    {
        var box = new CheckBox { HorizontalAlignment = HorizontalAlignment.Left };
        _load.Add(() => box.IsChecked = Settings.Flag(key));
        box.Checked += (_, _) => Later(key, null);
        box.Unchecked += (_, _) => Later(key, "nao");
        Row(name, box);
    }

    void Write(string name, string key, string hint, int max)
    {
        var box = new TextBox { MaxLength = max, ToolTip = hint };
        _load.Add(() => { if (!box.IsKeyboardFocused) box.Text = Settings.Text(key); });
        box.TextChanged += (_, _) => Later(key, box.Text.Trim() is { Length: > 0 } s ? s : null);
        Row(name, box);
        Note(hint);
    }

    Button Push(string name, Action run)
    {
        var b = new Button { Content = name, HorizontalAlignment = HorizontalAlignment.Stretch, Margin = new Thickness(0, 12, 0, 0) };
        b.Click += (_, _) => run();
        _list.Children.Add(b);
        return b;
    }

    /// <summary>Da capa, oito cores prontas ou um codigo #RRGGBB.</summary>
    void ColorRow()
    {
        var auto = new CheckBox { Content = T("From the album art", "A cor da capa"), HorizontalAlignment = HorizontalAlignment.Left };
        var dots = new UniformGrid { Rows = 1, Margin = new Thickness(0, 4, 0, 0) };
        var code = new TextBox { MaxLength = 7, ToolTip = T("Color code, such as #8B5CF6", "Código da cor, como #8B5CF6"), Margin = new Thickness(0, 8, 0, 0) };
        System.Windows.Automation.AutomationProperties.SetName(code, T("Color code", "Código da cor"));
        var marks = new List<(string Hex, Ellipse Dot)>();
        void Mark(string now)
        {
            auto.IsChecked = now.Length == 0;
            foreach (var (hex, dot) in marks) dot.StrokeThickness = hex.Equals(now, StringComparison.OrdinalIgnoreCase) ? 3 : 0;
        }
        void Set(string hex) { Mark(hex); Later("fundo_cor", hex.Length > 0 ? hex : null); }
        foreach (var hex in Colors)
        {
            var dot = new Ellipse { Width = 24, Height = 24, Fill = new SolidColorBrush(Design.Hex(hex)!.Value), Cursor = System.Windows.Input.Cursors.Hand, HorizontalAlignment = HorizontalAlignment.Left };
            dot.SetResourceReference(Shape.StrokeProperty, "TextFillColorPrimaryBrush");
            dot.MouseLeftButtonUp += (_, _) => { code.Text = "#" + hex; Set(hex); };
            marks.Add((hex, dot));
            dots.Children.Add(dot);
        }
        auto.Click += (_, _) => { if (auto.IsChecked == true) { code.Text = ""; Set(""); } else { code.Text = "#" + Colors[0]; Set(Colors[0]); } };
        code.TextChanged += (_, _) => { if (!_loading && Design.Hex(code.Text) is not null) Set(code.Text.TrimStart('#')); };
        _load.Add(() => { var now = Settings.Text("fundo_cor"); if (!code.IsKeyboardFocused) code.Text = now.Length > 0 ? "#" + now : ""; Mark(now); });
        Row(T("Color", "Cor"), new StackPanel { Children = { auto, dots, code } });
    }

#if DEBUG
    public static Customize? Now => _open;
#endif
}
