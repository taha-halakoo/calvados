#!/bin/sh
# Builds the Windows test programs in apps/calvados/tests/pe with MinGW-w64
# (x86_64-w64-mingw32-gcc) and runs each through Calvados; a test passes when it prints
# its "... PASSED" line. Optional arguments: names of tests to run (default: all).
#   scripts/calvados-tests.sh            all
#   scripts/calvados-tests.sh core xmem  two of them
# CALVADOS_TRACE=1 in the environment runs them with call tracing.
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
tests=${*:-$(cd "$src" && ls *.c | sed 's/\.c$//')}
pass=0; fail=0
for t in $tests; do
    if ! x86_64-w64-mingw32-gcc -O1 -o "$out/$t.exe" "$src/$t.c" -L"$out" -ld3d12_xs -lxmem -lacphal -lxapu -lchad 2>"$out/$t.build.txt"; then
        echo "  FAIL $t (build: $out/$t.build.txt)"; fail=$((fail + 1)); continue
    fi
    (cd "$out" && perl -e 'alarm 120; exec @ARGV' "$bin" "./$t.exe" >"$t.txt" 2>&1)
    line=$(grep -E "TEST (PASSED|FAILED)|SELF-TEST" "$out/$t.txt" | tail -1)
    case "$line" in
        *PASSED*) echo "  ok   $t: $line"; pass=$((pass + 1)) ;;
        *) echo "  FAIL $t: ${line:-no result} (output: $out/$t.txt)"; fail=$((fail + 1)) ;;
    esac
done
echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
