#!/bin/sh
# Compiles larp's replacement shaders (shaders/replace/*.hlsl, see its README) for Calvados, into
# ~/Games/calvados/shader-replace (LARP_SHADER_REPLACE), with DXC from D3DMetal's libdxcompiler.dylib
# and larp's flags (apps/larp/build.rs).
#
# CRITICAL: Apple Silicon D3DMetal supports Tier-3 UNCAPPED_VIEWS = 2,097,152 (1 << 21) shader-visible
# descriptors (`probe_view_limit` in crates/larp-gpu/src/descriptor/host.rs), placing:
#   TITLE_LIMIT    = 1,703,934   (2097152 - 2 - 131072 - 262144)
#   HEAP_VIEW_SLOT = 1,703,935   (TITLE_LIMIT + 1)
#   NULL_SLOT      = 2,097,151   (2097152 - 1)
# Upstream shaders/replace/*.hlsl were authored for NVIDIA's 1,000,000-slot view heap (606782u,
# 606783u, 999999u). Compiling them unmodified for a 2,097,152-slot heap causes all 97 lighting/RTGI/
# shadow/reflection compute replacements to clamp every staged/dynamic descriptor (1,703,935..2,097,150)
# to slot 999,999 and read every table CBV from empty slot 606,783, turning all opaque surfaces black.
#
# This script stages patched copies into a temporary directory matching LARP_VIEW_HEAP_SIZE (default
# 2097152 on macOS), passes -DLARP_VIEW_HEAP_SIZE=<N>u to DXC, and stamps $OUT/.view-heap-size.
# Usage: scripts/calvados-shader-replace.sh [path to D3DMetal.framework]
set -e
cd "$(dirname "$0")/.."
FW=${1:-$(ls -d ~/Games/engines/*/d3dmetal/external/D3DMetal.framework ~/Games/engines/*/renderer/d3dmetal/external/D3DMetal.framework 2>/dev/null | sort | tail -1)}
DXC="$FW/Versions/A/Resources/libdxcompiler.dylib"
[ -f "$DXC" ] || { echo "no libdxcompiler.dylib under $FW"; exit 1; }
OUT=~/Games/calvados/shader-replace
TOOL=target/calvados-tools/dxc_compile
VIEW_HEAP_SIZE=${LARP_VIEW_HEAP_SIZE:-2097152}
NULL_SLOT=$((VIEW_HEAP_SIZE - 1))
TITLE_LIMIT=$((VIEW_HEAP_SIZE - 2 - 131072 - 262144))
HEAP_VIEW_SLOT=$((TITLE_LIMIT + 1))

mkdir -p "$OUT" "$(dirname "$TOOL")"
[ "$TOOL" -nt apps/calvados/spikes/dxc_compile.c ] || clang -arch x86_64 -o "$TOOL" apps/calvados/spikes/dxc_compile.c -ldl

STAMP="$OUT/.view-heap-size"
force_rebuild=0
if [ ! -f "$STAMP" ] || [ "$(cat "$STAMP" 2>/dev/null)" != "$VIEW_HEAP_SIZE" ]; then
    force_rebuild=1
fi

STAGE=$(mktemp -d /tmp/calvados-shader-replace.XXXXXX)
trap 'rm -rf "$STAGE" /tmp/calvados-dxc.$$' EXIT

python3 - "$STAGE" "$VIEW_HEAP_SIZE" "$TITLE_LIMIT" "$HEAP_VIEW_SLOT" "$NULL_SLOT" <<'PY'
import glob, os, re, shutil, sys

stage, heap_size, title_limit, heap_slot, null_slot = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4], sys.argv[5]
pat_title = re.compile(r'(?<![\w.])606782u(?![\w.])')
pat_heap  = re.compile(r'(?<![\w.])606783u(?![\w.])')
pat_null  = re.compile(r'(?<![\w.])999999u(?![\w.])')

for src in sorted(glob.glob("shaders/replace/*.hlsl") + glob.glob("shaders/replace/*.hlsli")):
    dst = os.path.join(stage, os.path.basename(src))
    if heap_size == 1000000:
        shutil.copy2(src, dst)
        continue
    with open(src, "r", encoding="utf-8") as f:
        text = f.read()
    # Rewrite hardcoded 1,000,000-slot view heap constants to match the target view heap layout.
    text = pat_title.sub(f"{title_limit}u", text)
    text = pat_heap.sub(f"{heap_slot}u", text)
    text = pat_null.sub(f"{null_slot}u", text)
    with open(dst, "w", encoding="utf-8") as f:
        f.write(text)
    st = os.stat(src)
    os.utime(dst, (st.st_atime, st.st_mtime))
PY

newest_include=$(ls -t shaders/replace/*.hlsli 2>/dev/null | head -1)
ok=0; fail=0; same=0
for src in shaders/replace/*.hlsl; do
    base=$(basename "$src" .hlsl)
    case ${base##*.} in compute) p=cs_6_6;; pixel) p=ps_6_6;; vertex) p=vs_6_6;; mesh) p=ms_6_6;; *) echo "misnamed: $src"; fail=$((fail+1)); continue;; esac
    out="$OUT/$base.dxil"
    if [ "$force_rebuild" -eq 0 ] && [ "$out" -nt "$src" ] && { [ -z "$newest_include" ] || [ "$out" -nt "$newest_include" ]; }; then
        same=$((same+1))
        continue
    fi
    if (cd "$STAGE" && "$OLDPWD/$TOOL" "$DXC" "$base.hlsl" "$p" "$out" "-DLARP_VIEW_HEAP_SIZE=${VIEW_HEAP_SIZE}u" > /tmp/calvados-dxc.$$ 2>&1); then
        ok=$((ok+1))
    else
        fail=$((fail+1))
        echo "FAILED $src:"
        tail -10 /tmp/calvados-dxc.$$
        rm -f "$out"
    fi
done
cp shaders/replace/*.views shaders/replace/*.interface "$OUT"/ 2>/dev/null || true
if [ $fail -eq 0 ]; then
    printf '%s\n' "$VIEW_HEAP_SIZE" > "$STAMP"
fi
echo "replacement shaders (view_heap=$VIEW_HEAP_SIZE title_limit=$TITLE_LIMIT heap_view=$HEAP_VIEW_SLOT null=$NULL_SLOT): $ok compiled, $same up to date, $fail failed, in $OUT"
[ $fail -eq 0 ]
