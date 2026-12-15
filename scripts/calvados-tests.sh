#!/bin/sh
# Builds the Windows test programs in apps/calvados/tests/pe with MinGW-w64
# (x86_64-w64-mingw32-gcc) and runs each through Calvados; a test passes when it prints
# its "... PASSED" line. Optional arguments: names of tests to run (default: all).
#   scripts/calvados-tests.sh            all
#   scripts/calvados-tests.sh core xmem  two of them
# CALVADOS_TRACE=1 in the environment runs them with call tracing.
# One more check, "metalconvert" (run with all of them, or by name): larp-shader
# translates a program with the high-word multiplies, and D3DMetal's converter to
# Metal (the D3DMetal Calvados loads) converts its DXIL; it aborts on DXIL's
# two-output multiply, as it did GTA VI. And "convertguard": Calvados' convert check
# (gpu/convert_check.rs) refuses a pipeline D3DMetal aborts making (tests/dxil/umul.dxil,
# larp-shader's multiply before the fix) instead of ending the process, from four
# threads too, and makes the fixed one, with and without a root signature.
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/apps/calvados/tests/pe"
out="$root/target/calvados-tests"
bin="$root/target/x86_64-apple-darwin/release/calvados"
mkdir -p "$out"
[ -x "$bin" ] || { echo "build calvados first: cargo build --release -p calvados --target x86_64-apple-darwin"; exit 2; }
command -v x86_64-w64-mingw32-gcc >/dev/null || { echo "x86_64-w64-mingw32-gcc (MinGW-w64) is needed"; exit 2; }
for def in "$src"/*.def; do
    x86_64-w64-mingw32-dlltool -d "$def" -l "$out/lib$(basename "$def" .def).a"
done
tests=${*:-$(cd "$src" && ls *.c | sed 's/\.c$//') metalconvert convertguard}
pass=0; fail=0

# The converter of the D3DMetal Calvados loads (gpu/d3dmetal.rs: CALVADOS_D3DMETAL,
# then ~/Games/engines newest first, then the Game Porting Toolkit).
converter() {
    for fw in ${CALVADOS_D3DMETAL:+"$(dirname "$CALVADOS_D3DMETAL")"} \
        $(ls -d "$HOME"/Games/engines/*/renderer/d3dmetal/external/D3DMetal.framework \
            "$HOME"/Games/engines/*/d3dmetal/external/D3DMetal.framework 2>/dev/null | sort -r) \
        "/Applications/Game Porting Toolkit.app/Contents/Resources/wine/lib/external/D3DMetal.framework"; do
        for r in "$fw/Versions/A/Resources" "$fw/Resources"; do
            [ -f "$r/libmetalirconverter.dylib" ] && { echo "$r/libmetalirconverter.dylib"; return; }
        done
    done
}

metalconvert() {
    lib=$(converter)
    [ -n "$lib" ] || { echo "  FAIL metalconvert: no D3DMetal with libmetalirconverter.dylib"; return 1; }
    clang -arch x86_64 -o "$out/metal_ir_convert" "$root/apps/calvados/spikes/metal_ir_convert.c" 2>"$out/metalconvert.build.txt" ||
        { echo "  FAIL metalconvert (build: $out/metalconvert.build.txt)"; return 1; }
    (cd "$root" && LARP_MUL_HI_DXIL="$out/mul_hi.dxil" cargo test -q --release -p larp-shader \
        --target x86_64-apple-darwin --test mul_hi) >"$out/metalconvert.txt" 2>&1 ||
        { echo "  FAIL metalconvert: larp-shader's mul_hi test (output: $out/metalconvert.txt)"; return 1; }
    "$out/metal_ir_convert" "$out/mul_hi.dxil" "$lib" >>"$out/metalconvert.txt" 2>&1
    line=$(grep -E "CONVERTED|CONVERT FAILED|Fatal" "$out/metalconvert.txt" | tail -1)
    case "$line" in
        CONVERTED*) echo "  ok   metalconvert: $line" ;;
        *) echo "  FAIL metalconvert: ${line:-no result} (output: $out/metalconvert.txt)"; return 1 ;;
    esac
}

convertguard() {
    [ -f "$out/mul_hi.dxil" ] || metalconvert >/dev/null || { echo "  FAIL convertguard: no translated shader"; return 1; }
    rm -rf -- "${out:?}/convert-check"
    # No root signature: D3DMetal converts when it makes the pipeline, and aborts on umul.dxil.
    CALVADOS_CONVERT_CHECK_TEST_ROOT=none CALVADOS_CONVERT_CHECK_DIR="$out/convert-check" perl -e 'alarm 300; exec @ARGV' \
        "$bin" --convert-check-test "$root/apps/calvados/tests/dxil/umul.dxil" "$out/mul_hi.dxil" >"$out/convertguard.txt" 2>&1
    # A root signature: the helper makes it again from its bytes.
    CALVADOS_CONVERT_CHECK_DIR="$out/convert-check" perl -e 'alarm 300; exec @ARGV' \
        "$bin" --convert-check-test "$out/mul_hi.dxil" >"$out/convertguard-root.txt" 2>&1
    refused=$(grep -c "umul.dxil: .*(refused)" "$out/convertguard.txt")
    passed=$(grep "mul_hi.dxil: " "$out/convertguard.txt" | grep -vc "(refused)")
    if [ "$refused" = 2 ] && [ "$passed" = 2 ] && grep -q "concurrent (4 threads): 12 made, 12 refused" "$out/convertguard.txt" &&
        grep -q "the process survived" "$out/convertguard.txt" && grep -q "root signature: made" "$out/convertguard-root.txt" &&
        [ "$(grep "mul_hi.dxil: " "$out/convertguard-root.txt" | grep -c "hr=0x00000000")" = 2 ] &&
        grep -q "the process survived" "$out/convertguard-root.txt" &&
        [ -x "$out/convert-check/helpers/calvados-convert-check-0" ]; then
        echo "  ok   convertguard: the aborting pipeline refused (2 ways, 4 threads), the fixed one made, also with a root signature; helpers under their own names"
    else
        echo "  FAIL convertguard (output: $out/convertguard.txt, $out/convertguard-root.txt)"; return 1
    fi
}

for t in $tests; do
    if [ "$t" = convertguard ]; then
        if convertguard; then pass=$((pass + 1)); else fail=$((fail + 1)); fi
        continue
    fi
    if [ "$t" = metalconvert ]; then
        if metalconvert; then pass=$((pass + 1)); else fail=$((fail + 1)); fi
        continue
    fi
    if ! x86_64-w64-mingw32-gcc -O1 -o "$out/$t.exe" "$src/$t.c" -L"$out" -ld3d12_xs -lxmem -lacphal -lxapu -lchad -lxaudio2_9 -lmfplat -lmfreadwrite -lole32 2>"$out/$t.build.txt"; then
        echo "  FAIL $t (build: $out/$t.build.txt)"; fail=$((fail + 1)); continue
    fi
    (cd "$out" && CALVADOS_CONSOLE="${CALVADOS_CONSOLE:-series-x}" perl -e 'alarm 120; exec @ARGV' "$bin" "./$t.exe" >"$t.txt" 2>&1)
    line=$(grep -E "TEST (PASSED|FAILED)|SELF-TEST" "$out/$t.txt" | tail -1)
    case "$line" in
        *PASSED*) echo "  ok   $t: $line"; pass=$((pass + 1)) ;;
        *) echo "  FAIL $t: ${line:-no result} (output: $out/$t.txt)"; fail=$((fail + 1)) ;;
    esac
done
echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
