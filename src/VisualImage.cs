using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Windows.Graphics;
using Windows.Graphics.Capture;
using Windows.Graphics.DirectX;
using Windows.Graphics.DirectX.Direct3D11;
using Windows.UI.Composition;
using ContainerVisual = Windows.UI.Composition.ContainerVisual;

namespace SpotifyBarWidget;

/// <summary>
/// Leva para o WPF, quadro a quadro, o que o navegador desenha em um visual do Windows.
/// Nao usa D3DImage (nem o controle pronto do WebView2, que depende dele): ali o WPF segura uma textura por quadro, 110 MB de memoria de video por segundo.
/// </summary>
sealed unsafe class VisualImage : IDisposable
{
    [DllImport("d3d11.dll")] static extern int D3D11CreateDevice(IntPtr adapter, int type, IntPtr soft, uint flags, IntPtr levels, uint n, uint sdk, out IntPtr device, out int level, out IntPtr context);
    [DllImport("d3d11.dll")] static extern int CreateDirect3D11DeviceFromDXGIDevice(IntPtr dxgi, out IntPtr device);
    [DllImport("CoreMessaging.dll")] static extern int CreateDispatcherQueueController(QueueOptions o, out IntPtr controller);
    struct QueueOptions { public int Size, Thread, Apartment; }
    struct Mapped { public byte* Data; public uint Row, Depth; }

    static readonly Guid Dxgi = new("54ec77fa-1377-44e6-8c32-88fd5f44c84c"), Access = new("A9B3D012-3DF2-4EE3-B8D1-8695F457D3C1"), Texture = new("6f15aaf2-d208-4e89-9ab4-489535d34f9c");

    static IntPtr _queue;
    static Compositor? _compositor;

    /// <summary>Onde o navegador desenha.</summary>
    public ContainerVisual Visual { get; }
    /// <summary>O que o WPF mostra.</summary>
    public WriteableBitmap Bitmap { get; }

    readonly int _w, _h;
    IntPtr _d11, _ctx, _copy;
    IDirect3DDevice? _device;
    Direct3D11CaptureFramePool? _pool;
    GraphicsCaptureSession? _session;
    bool _waiting;

    static void* Slot(IntPtr o, int i) => (*(void***)o)[i];
    static void Try(int hr) => Marshal.ThrowExceptionForHR(hr);
    static void Drop(ref IntPtr p) { if (p != IntPtr.Zero) Marshal.Release(p); p = IntPtr.Zero; }

    public VisualImage(int w, int h)
    {
        (_w, _h) = (w, h);
        Bitmap = new(w, h, 96, 96, PixelFormats.Bgr32, null);
        if (_compositor is null)
        {
            if (Windows.System.DispatcherQueue.GetForCurrentThread() is null) Try(CreateDispatcherQueueController(new() { Size = 12, Thread = 2, Apartment = 2 }, out _queue));
            _compositor = new Compositor();
        }
        Visual = _compositor.CreateContainerVisual();
        Visual.Size = new(w, h);
        try { Open(); }
        catch { Dispose(); throw; }
    }

    void Open()
    {
        // sem placa de video (maquina virtual, por exemplo), o Windows desenha pelo processador
        if (D3D11CreateDevice(0, 1, 0, 0x20, 0, 0, 7, out _d11, out _, out _ctx) < 0) Try(D3D11CreateDevice(0, 5, 0, 0x20, 0, 0, 7, out _d11, out _, out _ctx));
        Try(Marshal.QueryInterface(_d11, in Dxgi, out var dxgi));
        try
        {
            Try(CreateDirect3D11DeviceFromDXGIDevice(dxgi, out var abi));
            _device = WinRT.MarshalInterface<IDirect3DDevice>.FromAbi(abi);
            Marshal.Release(abi);
        }
        finally { Marshal.Release(dxgi); }

        // copia BGRA que o processador pode ler
        uint* desc = stackalloc uint[] { (uint)_w, (uint)_h, 1, 1, 87, 1, 0, 3, 0, 0x20000, 0 };
        IntPtr copy;
        Try(((delegate* unmanaged<IntPtr, uint*, IntPtr, IntPtr*, int>)Slot(_d11, 5))(_d11, desc, 0, &copy));
        _copy = copy;

        _pool = Direct3D11CaptureFramePool.CreateFreeThreaded(_device, DirectXPixelFormat.B8G8R8A8UIntNormalized, 1, new SizeInt32(_w, _h));
        _session = _pool.CreateCaptureSession(GraphicsCaptureItem.CreateFromVisual(Visual));
        _session.StartCapture();
    }

    /// <summary>Um quadro da cena: mostra a copia pedida no quadro anterior (assim ninguem espera a placa) e pede a proxima.</summary>
    public void Step()
    {
        if (_d11 != 0) Try(((delegate* unmanaged<IntPtr, int>)Slot(_d11, 39))(_d11));       // a placa de video reiniciou
        using var frame = _pool?.TryGetNextFrame();
        if (_waiting)
        {
            Mapped m;
            Try(((delegate* unmanaged<IntPtr, IntPtr, uint, int, uint, Mapped*, int>)Slot(_ctx, 14))(_ctx, _copy, 0, 1, 0, &m));
            try { Bitmap.WritePixels(new Int32Rect(0, 0, _w, _h), (IntPtr)m.Data, (int)m.Row * _h, (int)m.Row); }
            finally { ((delegate* unmanaged<IntPtr, IntPtr, uint, void>)Slot(_ctx, 15))(_ctx, _copy, 0); }
            _waiting = false;
        }
        if (frame is null) return;
        using var surface = frame.Surface;
        Try(Marshal.QueryInterface(((WinRT.IWinRTObject)surface).NativeObject.ThisPtr, in Access, out var access));
        IntPtr tex;
        var id = Texture;
        int hr = ((delegate* unmanaged<IntPtr, Guid*, IntPtr*, int>)Slot(access, 3))(access, &id, &tex);
        Marshal.Release(access);
        Try(hr);
        ((delegate* unmanaged<IntPtr, IntPtr, IntPtr, void>)Slot(_ctx, 47))(_ctx, _copy, tex);
        ((delegate* unmanaged<IntPtr, void>)Slot(_ctx, 111))(_ctx);
        Marshal.Release(tex);
        _waiting = true;
    }

    public void Dispose()
    {
        _session?.Dispose(); _session = null;
        _pool?.Dispose(); _pool = null;
        Visual.Dispose();
        _device?.Dispose(); _device = null;
        Drop(ref _copy); Drop(ref _ctx); Drop(ref _d11);
    }
}
