#!/bin/sh
# The package staging tree has no post-install hooks or default-app changes.
set -eu
cd "$(dirname "$0")"
root=${1:?usage: install.sh DESTDIR EXECUTABLE}
binary=${2:?supply luma-shell}
install -Dm755 "$binary" "$root/usr/bin/luma-shell"
install -Dm755 luma-session "$root/usr/bin/luma-session"
for name in luma-shell luma-finder luma-settings; do
    install -Dm644 "$name.desktop" "$root/usr/share/applications/$name.desktop"
done
install -Dm644 luma-shell.svg "$root/usr/share/icons/hicolor/scalable/apps/luma-shell.svg"
install -Dm644 luma.desktop "$root/usr/share/xsessions/luma.desktop"
install -Dm644 luma-wayland.desktop "$root/usr/share/wayland-sessions/luma-wayland.desktop"
install -Dm644 luma-mimeapps.list "$root/usr/share/applications/luma-mimeapps.list"
for file in openbox.xml picom.conf sway.conf; do
    install -Dm644 "$file" "$root/usr/share/luma-shell/$file"
done
for file in openbox-3/*; do
    install -Dm644 "$file" "$root/usr/share/themes/LumaShell/$file"
done
install -Dm755 keys "$root/usr/share/luma-shell/keys"
install -Dm755 helpers "$root/usr/share/luma-shell/helpers"
for file in ../../assets/LUCIDE-LICENSE ../../THIRD-PARTY-NOTICES.txt ../../LINUX-NOTICES.txt; do
    install -Dm644 "$file" "$root/usr/share/licenses/luma-shell/$(basename "$file")"
done
install -Dm644 ../../DESKTOP.md "$root/usr/share/doc/luma-shell/DESKTOP.md"
install -Dm644 ../../GLASS.md "$root/usr/share/doc/luma-shell/GLASS.md"
install -Dm644 ../../LINUX.md "$root/usr/share/doc/luma-shell/README.md"
