# Compila os .hlsl em .ps com o compilador que ja vem no Windows. Rodar so depois de mudar um .hlsl.
import ctypes as C, pathlib, re, sys
here = pathlib.Path(__file__).parent
D = C.WinDLL('d3dcompiler_47.dll')
def text(blob):
    v = C.cast(blob, C.POINTER(C.POINTER(C.c_void_p))).contents
    p = C.WINFUNCTYPE(C.c_void_p, C.c_void_p)(v[3])(blob); n = C.WINFUNCTYPE(C.c_size_t, C.c_void_p)(v[4])(blob)
    return C.string_at(p, n)
common = (here / 'common.hlsli').read_text('utf-8')
for f in sorted(here.glob('*.hlsl')):
    src = f.read_text('utf-8').replace('#include "common.hlsli"', common).encode()
    code, err = C.c_void_p(), C.c_void_p()
    hr = D.D3DCompile(src, C.c_size_t(len(src)), f.name.encode(), None, None, b'main', b'ps_3_0', 1 << 15, 0, C.byref(code), C.byref(err))
    if hr: print(f.name, text(err).decode()); sys.exit(1)
    f.with_suffix('.ps').write_bytes(text(code)); print(f.stem, len(text(code)), 'bytes')
