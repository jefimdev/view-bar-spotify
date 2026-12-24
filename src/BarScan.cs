using System.Runtime.InteropServices;

namespace SpotifyBarWidget;

/// <summary>
/// Acha os icones da barra pela imagem dela na tela, porque a barra nao informa onde eles terminam.
/// Uma coluna de pixels "tem algo" quando varia bastante de cima a baixo; o fundo da barra quase nao varia.
/// So a faixa da barra e lida, e nada e guardado.
/// </summary>
static class BarScan
{
    [StructLayout(LayoutKind.Sequential)]
    struct BITMAPINFO { public int Size, W, H; public short Planes, Bits; public int Compression, Image, Xp, Yp, Used, Important, Color; }

    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
    [DllImport("gdi32.dll")] static extern IntPtr CreateDIBSection(IntPtr dc, ref BITMAPINFO bi, uint use, out IntPtr bits, IntPtr sec, uint off);
    [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
    [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, uint op);

    /// <summary>Colunas ocupadas da barra; as do proprio widget (de skipL a skipR, em pixels da tela) contam como livres.</summary>
    static bool[]? Columns(Native.RECT r, int skipL, int skipR)
    {
        int w = r.R - r.L, h = r.B - r.T, inset = h / 6;
        var screen = GetDC(IntPtr.Zero);
        var mem = CreateCompatibleDC(screen);
        var bi = new BITMAPINFO { Size = 40, W = w, H = -h, Planes = 1, Bits = 32 };
        var bmp = CreateDIBSection(mem, ref bi, 0, out var bits, IntPtr.Zero, 0);
        try
        {
            if (bmp == IntPtr.Zero) return null;
            var old = SelectObject(mem, bmp);
            bool ok = BitBlt(mem, 0, 0, w, h, screen, r.L, r.T, 0x00CC0020);
            var px = new byte[w * h * 4];
            if (ok) Marshal.Copy(bits, px, 0, px.Length);
            SelectObject(mem, old);
            if (!ok) return null;
            return Used(px, w, h, inset, skipL - r.L, skipR - r.L);
        }
        finally
        {
            if (bmp != IntPtr.Zero) DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(IntPtr.Zero, screen);
        }
    }

    /// <summary>
    /// O fundo de cada linha e o tom do meio dela: so conta a coluna com varios pixels longe dele.
    /// Assim o degrade do estilo Windows 7 e os riscos finos do White road nao parecem icones.
    /// </summary>
    internal static bool[] Used(byte[] px, int w, int h, int inset, int skipL, int skipR)
    {
        int Tone(int x, int y) { int i = (y * w + x) * 4; return (px[i] * 29 + px[i + 1] * 150 + px[i + 2] * 77) >> 8; }
        var back = new int[h];
        for (int y = inset; y < h - inset; y++)
        {
            var count = new int[256];
            for (int x = 0; x < w; x++) count[Tone(x, y)]++;
            for (int sum = count[0]; sum <= w / 2;) sum += count[++back[y]];
        }
        var used = new bool[w];
        for (int x = 0; x < w; x++)
        {
            int min = 255, max = 0, far = 0;
            if (x < skipL || x >= skipR)
                for (int y = inset; y < h - inset; y++)
                {
                    int v = Tone(x, y);
                    (min, max) = (Math.Min(min, v), Math.Max(max, v));
                    if (Math.Abs(v - back[y]) > 30) far++;
                }
            used[x] = max - min > 30 && far > h / 12;
        }
        // poucas colunas e nada por perto: risco solto do fundo
        for (int x = 0; x < w; x++)
        {
            if (!used[x]) continue;
            int last = x, n = 0;
            for (int i = x; i < w && i - last <= 10; i++) if (used[i]) { last = i; n++; }
            if (n < h / 8) Array.Clear(used, x, last - x + 1);
            x = last;
        }
        return used;
    }

    /// <summary>Onde comeca o grupo da direita (relogio e bandeja) e onde terminam os icones a esquerda de anchor(grupo).</summary>
    public static (int Group, int IconsEnd)? Read(Native.Bar bar, int skipL, int skipR, Func<int, int> anchor)
    {
        var r = bar.Rect;
        if (Columns(r, skipL, skipR) is not { } used) return null;
        int group = bar.TrayLeft;
        if (bar.Index > 0)
        {
            // as outras barras nao publicam a bandeja: vai da direita ate o primeiro vao grande
            int gap = 0, limit = (int)(40 * bar.Scale);
            group = r.R;
            for (int x = used.Length - 1; x >= 0 && gap <= limit; x--)
                if (used[x]) { group = r.L + x; gap = 0; } else gap++;
            if (group < r.R) group -= (int)(6 * bar.Scale);
        }
        int from = Math.Min(anchor(group), skipL < skipR ? skipL : int.MaxValue) - r.L - 1;
        int end = r.L;
        for (int x = Math.Min(from, used.Length - 1); x >= 0; x--)
            if (used[x]) { end = r.L + x + 1; break; }
        return (group, end);
    }
}
