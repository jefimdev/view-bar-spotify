using System.Runtime.InteropServices;
using System.Text;

namespace SpotifyBarWidget;

/// <summary>Win32: acha a barra, a bandeja e janelas em tela cheia.</summary>
static class Native
{
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] struct MONITORINFO { public int Size; public RECT Monitor, Work; public uint Flags; }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string? title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string? title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
    [DllImport("user32.dll")] static extern bool GetMonitorInfoW(IntPtr m, ref MONITORINFO i);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] static extern int GetWindowLongW(IntPtr h, int i);
    [DllImport("user32.dll")] static extern int SetWindowLongW(IntPtr h, int i, int v);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint flags);

    /// <summary>Barra em uso. Usable = visivel, dentro da tela e sem programa em tela cheia no monitor dela.</summary>
    public record Bar(int Index, IntPtr Hwnd, RECT Rect, int TrayLeft, double Scale, bool AtTop, bool Usable);

    /// <summary>Falso quando a barra na tela e a do Windows.</summary>
    public static bool WinRust => FindWindowW("topbar", null) != IntPtr.Zero;

    /// <summary>Barras dos outros monitores, da esquerda para a direita.</summary>
    public static List<IntPtr> OtherBars()
    {
        var cls = FindWindowW("topbar", null) != IntPtr.Zero ? "topbar_second" : "Shell_SecondaryTrayWnd";
        var all = new List<(int X, int Y, IntPtr H)>();
        for (var h = FindWindowExW(IntPtr.Zero, IntPtr.Zero, cls, null); h != IntPtr.Zero; h = FindWindowExW(IntPtr.Zero, h, cls, null))
            if (GetWindowRect(h, out var r)) all.Add((r.L, r.T, h));
        return all.OrderBy(b => b.X).ThenBy(b => b.Y).Select(b => b.H).ToList();
    }

    /// <summary>0 = barra principal; 1, 2... = as dos outros monitores.</summary>
    public static Bar? FindBar(int index)
    {
        var shell = FindWindowW("Shell_TrayWnd", null);
        var bar = FindWindowW("topbar", null);          // barra do WinRust
        if (bar == IntPtr.Zero) bar = shell;            // senao, a do Windows
        if (index > 0) bar = OtherBars().ElementAtOrDefault(index - 1);
        if (bar == IntPtr.Zero || !GetWindowRect(bar, out var r)) return null;

        double scale = Math.Max(96u, GetDpiForWindow(bar)) / 96.0;
        int tray = r.R - (int)(330 * scale);
        var t = shell == IntPtr.Zero ? IntPtr.Zero : FindWindowExW(shell, IntPtr.Zero, "TrayNotifyWnd", null);
        if (t != IntPtr.Zero && GetWindowRect(t, out var tr) && tr.L > r.L && tr.L < r.R) tray = tr.L;

        var mon = MonitorFromWindow(bar, 2);
        var mi = new MONITORINFO { Size = Marshal.SizeOf<MONITORINFO>() };
        GetMonitorInfoW(mon, ref mi);
        var m = mi.Monitor;
        bool inside = r.T >= m.T - 2 && r.B <= m.B + 2;
        bool top = r.T + r.B < m.T + m.B;
        return new Bar(index, bar, r, tray, scale, top, IsWindowVisible(bar) && inside && r.R - r.L > r.B - r.T && !Fullscreen(mon, m));
    }

    static bool Fullscreen(IntPtr mon, RECT m)
    {
        var f = GetForegroundWindow();
        if (f == IntPtr.Zero || MonitorFromWindow(f, 2) != mon || !GetWindowRect(f, out var r)) return false;
        if (r.L > m.L || r.T > m.T || r.R < m.R || r.B < m.B) return false;
        var c = new StringBuilder(128);
        GetClassNameW(f, c, 128);
        const int caption = 0x00C00000;
        return c.ToString() is not ("Progman" or "WorkerW" or "Shell_TrayWnd" or "Shell_SecondaryTrayWnd" or "topbar" or "topbar_second") && (GetWindowLongW(f, -16) & caption) != caption;
    }

    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);

    /// <summary>Traz para a frente a janela de um programa aberto.</summary>
    public static void Focus(string process)
    {
        foreach (var p in System.Diagnostics.Process.GetProcessesByName(process))
            using (p)
            {
                if (p.MainWindowHandle == IntPtr.Zero) continue;
                if (IsIconic(p.MainWindowHandle)) ShowWindow(p.MainWindowHandle, 9);
                SetForegroundWindow(p.MainWindowHandle);
                return;
            }
    }

    /// <summary>Sem foco e fora do Alt+Tab.</summary>
    public static void MakeOverlay(IntPtr h) => SetWindowLongW(h, -20, GetWindowLongW(h, -20) | 0x08000000 | 0x80);

    /// <summary>So sobe a janela quando a barra passou para a frente dela, para nao cobrir menus.</summary>
    public static void KeepAbove(IntPtr h, IntPtr bar)
    {
        for (var w = GetWindow(h, 3); w != IntPtr.Zero; w = GetWindow(w, 3))
            if (w == bar) { SetWindowPos(h, new IntPtr(-1), 0, 0, 0, 0, 0x0001 | 0x0002 | 0x0010); return; }
    }

    public static void Move(IntPtr h, int x, int y, int w, int hh) => SetWindowPos(h, IntPtr.Zero, x, y, w, hh, 0x0004 | 0x0010);
}
