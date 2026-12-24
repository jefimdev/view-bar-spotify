namespace SpotifyBarWidget;

/// <summary>Volume do som do player neste instante, para o brilho acompanhar a musica. So le o medidor: nao grava nem guarda som.</summary>
static class Pulse
{
    static volatile float _now;
    static volatile bool _on;
    static Thread? _thread;
    static double _slow, _level;

    public static void Run(bool on)
    {
        _on = on;
        if (!on) { _now = 0; return; }
        if (_thread is { IsAlive: true }) return;
        _thread = new Thread(Loop) { IsBackground = true };
        _thread.SetApartmentState(ApartmentState.MTA);
        _thread.Start();
    }

    static void Loop()
    {
        List<AppVolume.IAudioMeterInformation> meters = [];
        for (int i = 0; _on; i++)
        {
            try
            {
                if (i % 90 == 0) meters = Media.ProcessName() is { } app ? AppVolume.Meters(app) : [];
                float top = 0;
                foreach (var m in meters) if (m.GetPeakValue(out float v) >= 0) top = Math.Max(top, v);
                _now = top;
            }
            catch { meters = []; }
            Thread.Sleep(33);
        }
    }

    /// <summary>0 a 1: quanto o som esta acima da media recente. Sobe rapido e desce devagar, sem piscar.</summary>
    public static double Step(double dt)
    {
        double v = _now;
        _slow += (v - _slow) * (1 - Math.Exp(-dt * 0.9));
        double to = _slow < 0.004 ? 0 : Math.Clamp((v / _slow - 0.75) * 0.9, 0, 1);
        _level += (to - _level) * (1 - Math.Exp(-dt * (to > _level ? 14 : 4)));
        return _level < 0.002 ? _level = 0 : _level;
    }
}
