#!/bin/sh
# Fails if a Windows API name in the calvados binary binds to a macOS library instead of
# Calvados' own definition. Old Carbon functions share Windows names (GetCurrentThread in
# CoreServices, GetCurrentProcess in ApplicationServices): bound to Apple's, a call made
# for larp-gpu lands in the wrong code. Every name larp-gpu imports must be defined in
# apps/calvados/src/gpu/platform.rs.
set -eu
bin=${1:-target/x86_64-apple-darwin/release/calvados}
bad=$(nm -m "$bin" | awk '/\(undefined\)/ && $3 ~ /^_[A-Z][a-z]/ && $0 !~ /from (AppKit|Foundation|CoreGraphics|Metal|QuartzCore|CoreFoundation|AudioToolbox)\)?$/ {print $3, $NF}' | grep -v -E '^_(CG|MTL|NS|CF)' || true)
if [ -n "$bad" ]; then
    echo "Windows API names bound to macOS libraries (define them in gpu/platform.rs):"
    echo "$bad"
    exit 1
fi
echo "imports ok: no Windows API name binds to a macOS library"
