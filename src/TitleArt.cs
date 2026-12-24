using System.Text.RegularExpressions;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;

namespace SpotifyBarWidget;

/// <summary>Um efeito da pasta fx, com as entradas de common.hlsli.</summary>
sealed class Fx : ShaderEffect
{
    static DependencyProperty Reg<T>(string name, int slot, T normal) => DependencyProperty.Register(name, typeof(T), typeof(Fx), new UIPropertyMetadata(normal, PixelShaderConstantCallback(slot)));
    public static readonly DependencyProperty InputProperty = RegisterPixelShaderSamplerProperty("Input", typeof(Fx), 0);
    public static readonly DependencyProperty MapProperty = RegisterPixelShaderSamplerProperty("Map", typeof(Fx), 1);
    public static readonly DependencyProperty TimeProperty = Reg("Time", 0, 0.0), PulseProperty = Reg("Pulse", 1, 0.0), ColdProperty = Reg("Cold", 2, Colors.White), HotProperty = Reg("Hot", 3, Colors.White), TiltProperty = Reg("Tilt", 4, new Point());

    public Fx(string file)
    {
        PixelShader = new PixelShader { UriSource = new Uri($"pack://application:,,,/fx/{file}.ps"), ShaderRenderMode = ShaderRenderMode.HardwareOnly };
        foreach (var p in new[] { InputProperty, MapProperty, TimeProperty, PulseProperty, ColdProperty, HotProperty, TiltProperty }) UpdateShaderValue(p);
    }

    public Brush? Map { set => SetValue(MapProperty, value); }

    public void Set(double time, double pulse, Color cold, Color hot, Point tilt)
    {
        SetValue(TimeProperty, time); SetValue(PulseProperty, pulse);
        SetValue(ColdProperty, cold); SetValue(HotProperty, hot); SetValue(TiltProperty, tilt);
    }
}

/// <summary>Transforma o nome da musica no mapa que os efeitos usam: distancia ate a borda e relevo de letra inflada.</summary>
static class TitleArt
{
    public const int W = 1600, H = 480;
    const double Range = 64, Round = 30;

    /// <summary>Tira "(feat. ...)", "- Remastered" e parecidos, que so diminuiriam a letra.</summary>
    static string Short(string title)
    {
        var s = Regex.Replace(title, @"\s*[\(\[].*?[\)\]]|\s+[-–]\s+.*$", "").Trim();
        s = s.Length > 0 ? s : title;
        if (s.Length <= 44) return s;
        int cut = s.LastIndexOf(' ', 43);
        return s[..(cut > 20 ? cut : 43)].TrimEnd(' ', ',', '-') + "…";
    }

    public static async Task<BitmapSource> Make(string title, bool round)
    {
        var ink = Draw(Short(title), round);
        var px = await Task.Run(() => Encode(ink));
        var map = BitmapSource.Create(W, H, 96, 96, PixelFormats.Bgr32, null, px, W * 4);
        map.Freeze();
        return map;
    }

    static byte[] Draw(string text, bool round)
    {
        var face = new Typeface(new FontFamily(round ? "Arial Rounded MT Bold, Segoe UI Black, Segoe UI" : "Segoe UI Black, Arial Black, Segoe UI"), FontStyles.Normal, FontWeights.Black, FontStretches.Normal);
        FormattedText Lay(string s, double size) => new(s, System.Globalization.CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, face, size, Brushes.White, 1) { TextAlignment = TextAlignment.Center, LineHeight = size * 0.98 };
        // uma linha, ou duas divididas no espaco mais perto do meio: vale a que deixar a letra maior
        var words = text.Split(' ');
        var forms = new List<string> { text };
        if (words.Length > 1) forms.Add(Enumerable.Range(1, words.Length - 1).Select(i => string.Join(' ', words[..i]) + "\n" + string.Join(' ', words[i..])).MinBy(s => s.Split('\n').Max(l => l.Length))!);
        const double roomX = W - 260, roomY = H - 170;
        double Fit(string s) { var f = Lay(s, 100); return Math.Min(230, 100 * Math.Min(roomX / f.Width, roomY / f.Height)); }
        var best = forms.MaxBy(Fit)!;
        var t = Lay(best, Fit(best));
        var shape = t.BuildGeometry(new Point(0, 0));
        var b = shape.Bounds;
        var v = new DrawingVisual();
        using (var dc = v.RenderOpen())
        {
            dc.DrawRectangle(Brushes.Black, null, new Rect(0, 0, W, H));
            if (!b.IsEmpty)
            {
                dc.PushTransform(new TranslateTransform((W - b.Width) / 2 - b.X, (H - b.Height) / 2 - b.Y));
                dc.DrawGeometry(Brushes.White, round ? new Pen(Brushes.White, 12) { LineJoin = PenLineJoin.Round } : null, shape);
            }
        }
        var r = new RenderTargetBitmap(W, H, 96, 96, PixelFormats.Pbgra32);
        r.Render(v);
        var px = new byte[W * H * 4];
        r.CopyPixels(px, W * 4, 0);
        return px;
    }

    static byte[] Encode(byte[] ink)
    {
        var inside = Distance(ink, i => ink[i * 4] < 128);
        var outside = Distance(ink, i => ink[i * 4] >= 128);
        var height = new float[W * H];
        for (int i = 0; i < height.Length; i++)
        {
            double k = 1 - Math.Min(inside[i] / Round, 1);
            height[i] = (float)(Math.Sqrt(1 - k * k) * Round);
        }
        for (int pass = 0; pass < 3; pass++) height = Soften(height, 4);
        var px = new byte[W * H * 4];
        for (int y = 0; y < H; y++)
            for (int x = 0; x < W; x++)
            {
                int i = y * W + x;
                // a suavizacao do contorno entra na distancia, senao a borda fica em degraus
                double d = ink[i * 4] is > 0 and < 255 and var g ? g / 255.0 - 0.5 : inside[i] > 0 ? inside[i] - 0.5 : 0.5 - outside[i];
                double nx = height[y * W + Math.Max(x - 1, 0)] - height[y * W + Math.Min(x + 1, W - 1)], ny = height[Math.Max(y - 1, 0) * W + x] - height[Math.Min(y + 1, H - 1) * W + x];
                double len = Math.Sqrt(nx * nx + ny * ny + 4);
                static byte B(double v) => (byte)Math.Clamp(Math.Round(v * 255), 0, 255);
                px[i * 4 + 2] = B(0.5 + d / Range / 2);
                px[i * 4 + 1] = B(0.5 + nx / len / 2);
                px[i * 4] = B(0.5 + ny / len / 2);
            }
        return px;
    }

    /// <summary>Distancia exata de cada ponto ate o alvo mais proximo (Felzenszwalb), colunas e depois linhas.</summary>
    static float[] Distance(byte[] ink, Func<int, bool> target)
    {
        var f = new float[W * H];
        for (int i = 0; i < f.Length; i++) f[i] = target(i) ? 0 : 1e9f;
        Parallel.For(0, W, x => Line(f, x, W, H));
        Parallel.For(0, H, y => Line(f, y * W, 1, W));
        for (int i = 0; i < f.Length; i++) f[i] = MathF.Sqrt(f[i]);
        return f;
    }

    static void Line(float[] f, int start, int step, int n)
    {
        var g = new double[n]; var v = new int[n]; var z = new double[n + 1];
        for (int i = 0; i < n; i++) g[i] = f[start + i * step];
        int k = 0;
        (z[0], z[1]) = (double.NegativeInfinity, double.PositiveInfinity);
        for (int q = 1; q < n; q++)
        {
            double s;
            while ((s = (g[q] + (double)q * q - (g[v[k]] + (double)v[k] * v[k])) / (2.0 * q - 2 * v[k])) <= z[k]) k--;
            v[++k] = q; z[k] = s; z[k + 1] = double.PositiveInfinity;
        }
        k = 0;
        for (int q = 0; q < n; q++)
        {
            while (z[k + 1] < q) k++;
            f[start + q * step] = (float)((q - v[k]) * (double)(q - v[k]) + g[v[k]]);
        }
    }

    static float[] Soften(float[] a, int r)
    {
        var b = new float[a.Length]; var c = new float[a.Length];
        Parallel.For(0, H, y => { for (int x = 0; x < W; x++) { float s = 0; for (int i = -r; i <= r; i++) s += a[y * W + Math.Clamp(x + i, 0, W - 1)]; b[y * W + x] = s / (2 * r + 1); } });
        Parallel.For(0, H, y => { for (int x = 0; x < W; x++) { float s = 0; for (int i = -r; i <= r; i++) s += b[Math.Clamp(y + i, 0, H - 1) * W + x]; c[y * W + x] = s / (2 * r + 1); } });
        return c;
    }
}
