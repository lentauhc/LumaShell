#!/bin/sh
# Run from any directory with the destination directory as the sole argument.
# The emitted SHA-256 manifest is reviewed and checked in alongside this script.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
out=${1:?supply an output directory}
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
for name in animations windows jelly clicks; do
    {
        printf 'mod %s {\n' "$name"
        sed '/^#!\[crate_type/d; /^#\[unsafe(no_mangle)\]/d' "$here/../$name.rs"
        printf '\n}\n'
    } >> "$temp/main.rs"
done
sed 's%^//!%//%' "$here/generate.rs" >> "$temp/main.rs"
rustc --edition=2024 -O "$temp/main.rs" -o "$temp/generate"
"$temp/generate" "$out"
tr -d '\r' < "$here/Tray.xml" > "$out/LumaTray.luma"
cd "$out"
sha256sum LumaTray.luma LumaAnimations.luma LumaWindows.luma LumaJelly.luma LumaClicks.luma
