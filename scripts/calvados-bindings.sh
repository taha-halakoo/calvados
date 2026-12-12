#!/bin/sh
# Regenerates Calvados' Windows API bindings for macOS (third-party/calvados-windows and
# third-party/calvados-windows-sys) from Microsoft's metadata with windows-bindgen 0.66, then
# switches every COM method and import to the Microsoft x64 convention ("win64"): the
# convention of Apple's D3DMetal and of Calvados' Win32 host. The items generated are listed
# in each crate's items.txt; windows-bindgen adds what they depend on.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
tool=${TMPDIR:-/tmp}/calvados-bindgen
mkdir -p "$tool/src"
cat > "$tool/Cargo.toml" <<'TOML'
[package]
name = "calvados-bindgen"
version = "0.1.0"
edition = "2021"
[dependencies]
windows-bindgen = "=0.66.0"
[workspace]
TOML
printf 'fn main() {\n    let args: Vec<String> = std::env::args().skip(1).collect();\n    print!("{}", windows_bindgen::bindgen(&args));\n}\n' > "$tool/src/main.rs"
cargo build --release --quiet --manifest-path "$tool/Cargo.toml"
gen() { # crate, extra flags
    items=$(grep -v '^#' "$root/third-party/$1/items.txt" | tr '\n' ' ')
    # shellcheck disable=SC2086
    "$tool/target/release/calvados-bindgen" --out "$tool/$1.rs" --no-comment $2 --filter $items | grep -v '^  ' | grep -v 'rustfmt' || true
    rustfmt --edition 2021 "$tool/$1.rs"
    sed 's/"system"/"win64"/g' "$tool/$1.rs" > "$root/third-party/$1/src/bindings.rs"
}
gen calvados-windows ""
gen calvados-windows-sys "--sys"
echo "regenerated third-party/calvados-windows{,-sys}/src/bindings.rs"
