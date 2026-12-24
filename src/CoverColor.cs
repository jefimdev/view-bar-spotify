using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace SpotifyBarWidget;

/// <summary>Cor mais viva da capa, clareada ou escurecida para aparecer bem sobre a barra.</summary>
static class CoverColor
{
    /// <summary>null quando a capa e cinza, preta ou branca: ai vale a cor da barra.</summary>
    public static Color? Of(BitmapSource img)
    {
        var small = new FormatConvertedBitmap(new TransformedBitmap(img, new ScaleTransform(40.0 / img.PixelWidth, 40.0 / img.PixelHeight)), PixelFormats.Bgr32, null, 0);
        int w = small.PixelWidth, h = small.PixelHeight;
        var px = new byte[w * h * 4];
        small.CopyPixels(new Int32Rect(0, 0, w, h), px, w * 4, 0);
        var bins = new double[24, 4];               // por matiz: peso, r, g, b
        for (int i = 0; i < px.Length; i += 4)
        {
            double b = px[i], g = px[i + 1], r = px[i + 2], max = Math.Max(r, Math.Max(g, b)), min = Math.Min(r, Math.Min(g, b)), d = max - min;
            if (max < 40 || d / max < 0.25) continue;
            double hue = max == r ? ((g - b) / d + 6) % 6 : max == g ? (b - r) / d + 2 : (r - g) / d + 4;
            int k = (int)(hue * 4) % 24;
            double weight = d / max * max / 255;
            bins[k, 0] += weight; bins[k, 1] += r * weight; bins[k, 2] += g * weight; bins[k, 3] += b * weight;
        }
        int best = Enumerable.Range(0, 24).MaxBy(k => bins[k, 0]);
        double t = bins[best, 0];
        return t < w * h * 0.02 ? null : Color.FromRgb((byte)(bins[best, 1] / t), (byte)(bins[best, 2] / t), (byte)(bins[best, 3] / t));
    }

    static double Light(Color c) => (0.299 * c.R + 0.587 * c.G + 0.114 * c.B) / 255;

    public static Color Readable(Color c, Color bg)
    {
        bool dark = Light(bg) < 0.5;
        for (int i = 0; i < 12 && (dark ? Light(c) < 0.45 : Light(c) > 0.45); i++)
        {
            byte Step(byte v) => (byte)(dark ? v + (255 - v) * 0.12 : v * 0.88);
            c = Color.FromRgb(Step(c.R), Step(c.G), Step(c.B));
        }
        return c;
    }
}
