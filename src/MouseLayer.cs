using System.Runtime.InteropServices;

namespace SpotifyBarWidget;

/// <summary>Janela filha invisivel que so recebe o mouse. O WPF nao deixa uma janela dele ser transparente dentro de outra.</summary>
sealed class MouseLayer
{
    public delegate IntPtr Proc(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct WNDCLASS { public uint Style; public Proc Run; public int A, B; public IntPtr Inst, Icon, Cursor, Back; public string? Menu; public string Name; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern ushort RegisterClassW(ref WNDCLASS c);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateWindowExW(int ex, string cls, string title, int style, int x, int y, int w, int h, IntPtr parent, IntPtr menu, IntPtr inst, IntPtr p);
    [DllImport("user32.dll")] static extern IntPtr DefWindowProcW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetLayeredWindowAttributes(IntPtr h, uint key, byte alpha, uint flags);

    readonly Proc _proc;            // guardado aqui para o coletor de lixo nao levar
    public IntPtr Handle { get; }

    /// <summary>run devolve null para o tratamento normal do Windows.</summary>
    public MouseLayer(IntPtr parent, Func<IntPtr, uint, IntPtr, IntPtr, IntPtr?> run)
    {
        _proc = (h, m, w, l) => run(h, m, w, l) ?? DefWindowProcW(h, m, w, l);
        var c = new WNDCLASS { Style = 8, Run = _proc, Name = "ViewBarSpotifyMouse" };
        RegisterClassW(ref c);
        Handle = CreateWindowExW(0x80000, c.Name, "View Bar Spotify mouse", 0x40000000 | 0x04000000, 0, 0, 10, 10, parent, IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        SetLayeredWindowAttributes(Handle, 0, 1, 2);        // 1 de 255: o olho nao ve, o mouse acerta
    }

    public void Close() => DestroyWindow(Handle);
}
