#!/bin/sh
# Compiles larp's replacement shaders (shaders/replace/*.hlsl, see its README) for Calvados, into
# ~/Games/calvados/shader-replace (LARP_SHADER_REPLACE), with DXC from D3DMetal's libdxcompiler.dylib
# and larp's flags (apps/larp/build.rs). Only sources newer than their .dxil (or any include) are
# compiled. Usage: scripts/calvados-shader-replace.sh [path to D3DMetal.framework]
set -e
cd "$(dirname "$0")/.."
FW=${1:-$(ls -d ~/Games/engines/*/d3dmetal/external/D3DMetal.framework 2>/dev/null | sort | tail -1)}
DXC="$FW/Versions/A/Resources/libdxcompiler.dylib"
[ -f "$DXC" ] || { echo "no libdxcompiler.dylib under $FW"; exit 1; }
OUT=~/Games/calvados/shader-replace
TOOL=target/calvados-tools/dxc_compile
mkdir -p "$OUT" "$(dirname "$TOOL")"
[ "$TOOL" -nt apps/calvados/spikes/dxc_compile.c ] || clang -arch x86_64 -o "$TOOL" apps/calvados/spikes/dxc_compile.c -ldl
newest_include=$(ls -t shaders/replace/*.hlsli 2>/dev/null | head -1)
ok=0; fail=0; same=0
for src in shaders/replace/*.hlsl; do
    base=$(basename "$src" .hlsl)
    case ${base##*.} in compute) p=cs_6_6;; pixel) p=ps_6_6;; vertex) p=vs_6_6;; mesh) p=ms_6_6;; *) echo "misnamed: $src"; fail=$((fail+1)); continue;; esac
    out="$OUT/$base.dxil"
    if [ "$out" -nt "$src" ] && { [ -z "$newest_include" ] || [ "$out" -nt "$newest_include" ]; }; then same=$((same+1)); continue; fi
    if (cd shaders/replace && "$OLDPWD/$TOOL" "$DXC" "$base.hlsl" $p "$out" > /tmp/calvados-dxc.$$ 2>&1); then ok=$((ok+1)); else fail=$((fail+1)); echo "FAILED $src:"; tail -5 /tmp/calvados-dxc.$$; rm -f "$out"; fi
done
rm -f /tmp/calvados-dxc.$$
cp shaders/replace/*.views shaders/replace/*.interface "$OUT"/ 2>/dev/null || true
echo "replacement shaders: $ok compiled, $same up to date, $fail failed, in $OUT"
[ $fail -eq 0 ]
