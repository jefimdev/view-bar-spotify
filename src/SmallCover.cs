using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace SpotifyBarWidget;

/// <summary>Capa reduzida ao tamanho exato da barra, pela media dos pixels: sem isso, desenhos finos ficam serrilhados.</summary>
static class SmallCover
{
    public static BitmapSource Make(BitmapSource img, int size)
    {
        var src = new FormatConvertedBitmap(img, PixelFormats.Bgr32, null, 0);
        int side = Math.Min(src.PixelWidth, src.PixelHeight);       // corta o centro quando nao e quadrada
        if (size < 1 || side <= size) return img;
        int left = (src.PixelWidth - side) / 2, top = (src.PixelHeight - side) / 2, stride = src.PixelWidth * 4;
        var from = new byte[stride * src.PixelHeight];
        src.CopyPixels(from, stride, 0);
        var to = new byte[size * size * 4];
        for (int y = 0; y < size; y++)
            for (int x = 0; x < size; x++)
            {
                int x0 = x * side / size, x1 = (x + 1) * side / size, y0 = y * side / size, y1 = (y + 1) * side / size;
                for (int c = 0; c < 3; c++)
                {
                    int sum = 0;
                    for (int v = y0; v < y1; v++)
                        for (int u = x0; u < x1; u++) sum += from[(top + v) * stride + (left + u) * 4 + c];
                    to[(y * size + x) * 4 + c] = (byte)(sum / ((x1 - x0) * (y1 - y0)));
                }
            }
        var b = BitmapSource.Create(size, size, 96, 96, PixelFormats.Bgr32, null, to, size * 4);
        b.Freeze();
        return b;
    }
}
