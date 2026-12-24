using System.Diagnostics;
using System.Runtime.InteropServices;

namespace SpotifyBarWidget;

/// <summary>Volume so do player atual: a mesma barra dele no Mixer de volume do Windows.</summary>
static class AppVolume
{
    static int _wheel;

    /// <summary>Passo de volume da roda: 5% por clique. Touchpad e roda fina mandam pedacos, que somam ate dar 1%.</summary>
    public static float Wheel(int delta)
    {
        _wheel += delta;
        int n = _wheel / 24;
        _wheel -= n * 24;
        return n * 0.01f;
    }

    /// <summary>Soma o passo ao volume atual e devolve o novo (0 a 1), ou null se o player nao tem som aberto.</summary>
    public static float? Change(string app, float step)
    {
        float? result = null;
        foreach (var s in Sessions(app))
        {
            var v = (ISimpleAudioVolume)s;
            if (result is null)
            {
                v.GetMasterVolume(out float now);
                result = Math.Clamp((float)Math.Round(now + step, 2), 0, 1);
            }
            var ctx = Guid.Empty;
            v.SetMasterVolume(result.Value, ref ctx);
        }
        return result;
    }

    /// <summary>Medidores de som do player, um por saida.</summary>
    public static List<IAudioMeterInformation> Meters(string app) => Sessions(app).OfType<IAudioMeterInformation>().ToList();

    static IEnumerable<object> Sessions(string app)
    {
        var pids = Process.GetProcessesByName(app).Select(p => { using (p) return (uint)p.Id; }).ToHashSet();
        if (pids.Count == 0) yield break;
        var devices = (IMMDeviceEnumerator)new MMDeviceEnumerator();
        devices.EnumAudioEndpoints(0, 1, out var list);     // saidas de som ativas
        list.GetCount(out uint n);
        for (uint d = 0; d < n; d++)
        {
            list.Item(d, out var device);
            var iid = typeof(IAudioSessionManager2).GUID;
            if (device.Activate(ref iid, 23, IntPtr.Zero, out var o) != 0) continue;
            ((IAudioSessionManager2)o).GetSessionEnumerator(out var sessions);
            sessions.GetCount(out int count);
            for (int i = 0; i < count; i++)
            {
                sessions.GetSession(i, out var s);
                if (s is not IAudioSessionControl2 c || c.GetProcessId(out uint pid) < 0 || !pids.Contains(pid)) continue;
                yield return s;
            }
        }
    }

    [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumerator;

    [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDeviceEnumerator { [PreserveSig] int EnumAudioEndpoints(int flow, int mask, out IMMDeviceCollection list); }

    [ComImport, Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDeviceCollection
    {
        [PreserveSig] int GetCount(out uint n);
        [PreserveSig] int Item(uint i, out IMMDevice d);
    }

    [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IMMDevice { [PreserveSig] int Activate(ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); }

    [ComImport, Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioSessionManager2
    {
        [PreserveSig] int GetAudioSessionControl(IntPtr a, int b, IntPtr c);
        [PreserveSig] int GetSimpleAudioVolume(IntPtr a, int b, IntPtr c);
        [PreserveSig] int GetSessionEnumerator(out IAudioSessionEnumerator e);
    }

    [ComImport, Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioSessionEnumerator
    {
        [PreserveSig] int GetCount(out int n);
        [PreserveSig] int GetSession(int i, [MarshalAs(UnmanagedType.IUnknown)] out object s);
    }

    [ComImport, Guid("BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IAudioSessionControl2
    {
        // os 11 primeiros metodos nao sao usados: estao aqui so para manter a ordem da interface
        [PreserveSig] int M0(); [PreserveSig] int M1(); [PreserveSig] int M2(); [PreserveSig] int M3();
        [PreserveSig] int M4(); [PreserveSig] int M5(); [PreserveSig] int M6(); [PreserveSig] int M7();
        [PreserveSig] int M8(); [PreserveSig] int M9(); [PreserveSig] int M10();
        [PreserveSig] int GetProcessId(out uint pid);
    }

    [ComImport, Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    public interface IAudioMeterInformation { [PreserveSig] int GetPeakValue(out float v); }

    [ComImport, Guid("87CE5498-68D6-44E5-9215-6DA47EF883D8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface ISimpleAudioVolume
    {
        [PreserveSig] int SetMasterVolume(float v, ref Guid ctx);
        [PreserveSig] int GetMasterVolume(out float v);
    }
}
