using System.Runtime.InteropServices;
using System.Windows.Interop;

namespace SpotifyBarWidget;

/// <summary>Atalhos globais. As combinacoes ficam no settings.ini; uma que outro programa ja usa e ignorada.</summary>
static class Hotkeys
{
    [DllImport("user32.dll")] static extern bool RegisterHotKey(IntPtr h, int id, uint mods, uint vk);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(IntPtr h, int id);

    [DllImport("user32.dll")] static extern int GetKeyboardLayoutList(int n, IntPtr[]? list);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ToUnicodeEx(uint vk, uint scan, byte[] keys, [Out] char[] text, int n, uint flags, IntPtr layout);

    /// <summary>Ctrl+Alt e o AltGr: em alguns teclados (polones, tcheco...) ele escreve uma letra com esta tecla, e um atalho a bloquearia.</summary>
    public static bool Types(System.Windows.Input.Key key)
    {
        var all = new IntPtr[GetKeyboardLayoutList(0, null)];
        GetKeyboardLayoutList(all.Length, all);
        var held = new byte[256];
        held[0x11] = held[0x12] = held[0xA2] = held[0xA5] = 0x80;
        uint vk = (uint)System.Windows.Input.KeyInterop.VirtualKeyFromKey(key);
        return all.Any(l => ToUnicodeEx(vk, 0, held, new char[8], 8, 4, l) != 0);
    }

    static HwndSource? _window;
    static readonly List<Action> Actions = [];
    public static int Registered { get; private set; }
    /// <summary>Atalhos que o Windows recusou: ja usados por outro programa ou mal escritos.</summary>
    public static readonly List<string> Refused = [];

    public static void Start(params (string Keys, Action Run)[] all)
    {
        Stop();
        Refused.Clear();
        if (!Settings.Hotkeys) return;
        _window = new HwndSource(new HwndSourceParameters("View Bar Spotify hotkeys") { ParentWindow = new IntPtr(-3), WindowStyle = 0 });
        _window.AddHook(Hook);
        foreach (var (keys, run) in all)
        {
            Actions.Add(run);
            if (Parse(keys) is { } k && RegisterHotKey(_window.Handle, Actions.Count, k.Mods, k.Key)) Registered++; else Refused.Add(keys);
        }
    }

    public static void Stop()
    {
        if (_window is null) return;
        for (int i = 1; i <= Actions.Count; i++) UnregisterHotKey(_window.Handle, i);
        Actions.Clear();
        Registered = 0;
        _window.Dispose();
        _window = null;
    }

    static IntPtr Hook(IntPtr h, int msg, IntPtr w, IntPtr l, ref bool handled)
    {
        if (msg != 0x0312 || (int)w < 1 || (int)w > Actions.Count) return IntPtr.Zero;
        handled = true;
        Actions[(int)w - 1]();
        return IntPtr.Zero;
    }

    /// <summary>"Ctrl+Alt+Up"; precisa de ao menos um modificador.</summary>
    static (uint Mods, uint Key)? Parse(string text)
    {
        uint mods = 0, key = 0;
        foreach (var part in text.Split('+', StringSplitOptions.TrimEntries))
            switch (part.ToLowerInvariant())
            {
                case "alt": mods |= 1; break;
                case "ctrl": mods |= 2; break;
                case "shift": mods |= 4; break;
                case "win": mods |= 8; break;
                default:
                    if (!Enum.TryParse<System.Windows.Input.Key>(part is [>= '0' and <= '9'] ? "D" + part : part, true, out var k)) return null;
                    key = (uint)System.Windows.Input.KeyInterop.VirtualKeyFromKey(k);
                    break;
            }
        return mods != 0 && key != 0 ? (mods, key) : null;
    }
}
