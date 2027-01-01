#!/bin/sh
set -eu
# Gera os .cso com o compilador do Windows SDK. So e preciso depois de mudar o fundo.hlsl.
cd "$(dirname "$0")"
fxc=$(ls "/c/Program Files (x86)/Windows Kits/10/bin/"*/x64/fxc.exe | sort -V | tail -1)
export MSYS2_ARG_CONV_EXCL='*'
"$fxc" /nologo /O3 /Qstrip_debug /Qstrip_reflect /T vs_5_0 /E vs /Fo vs.cso fundo.hlsl
for e in neon flame chrome smoke liquid fog image flat veil face; do
    "$fxc" /nologo /O3 /Qstrip_debug /Qstrip_reflect /T ps_5_0 /E "$e" /Fo "$e.cso" fundo.hlsl
done
