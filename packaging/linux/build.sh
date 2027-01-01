#!/usr/bin/env bash
# Run on Linux with a glibc baseline compatible with Ubuntu 24.04.
set -euo pipefail
cd "$(dirname "$0")/../.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
base=LumaShell-$version-linux-x86_64
out=$(realpath -m "${1:-dist/linux}")
mkdir -p "$out"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || date +%s)}
cargo build --release --locked
sh packaging/linux/install.sh "$stage/$base" "$(realpath "${CARGO_TARGET_DIR:-target}/release/luma-shell")"
install -m644 LINUX.md "$stage/$base/README.md"
install -m644 DESKTOP.md "$stage/$base/DESKTOP.md"
install -m644 GLASS.md "$stage/$base/GLASS.md"
printf '%s\n' '#!/bin/sh' 'cd "$(dirname "$0")"' 'exec ./usr/bin/luma-shell "$@"' > "$stage/$base/luma-shell"
chmod +x "$stage/$base/luma-shell"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" -C "$stage" -czf "$out/$base.tar.gz" "$base"
if command -v dpkg-deb >/dev/null; then
    mkdir "$stage/deb"
    cp -a "$stage/$base/usr" "$stage/deb"
    install -Dm644 packaging/linux/control "$stage/deb/DEBIAN/control"
    grep -q "^Version: $version-1$" "$stage/deb/DEBIAN/control"
    dpkg-deb --root-owner-group -Zxz --build "$stage/deb" "$out/luma-shell_${version}-1_amd64.deb"
fi
sum=$(sha256sum "$out/$base.tar.gz" | cut -d' ' -f1)
sed "s/@SHA256@/$sum/" packaging/linux/PKGBUILD > "$out/PKGBUILD"
if command -v makepkg >/dev/null && [[ $EUID != 0 ]];then
    (cd "$out"; makepkg -f --nodeps)
fi
mkdir -p "$out/plugins"
(cd plugins/desktop && sha256sum --check sha256.txt)
install -m644 plugins/desktop/*.luma "$out/plugins/"
sh plugins/linux/build.sh "$out/plugins" > "$stage/hashes"
diff -u plugins/linux/sha256.txt "$stage/hashes"
rustc --edition=2024 -O plugins/glass.rs -o "$stage/glassgen"
"$stage/glassgen" "$out/plugins/LumaGlass.luma"
test "$(sha256sum "$out/plugins/LumaGlass.luma" | cut -d' ' -f1)" = "$(tr -d '\r\n' < plugins/glass.sha256)"
echo "Packages in $out"
