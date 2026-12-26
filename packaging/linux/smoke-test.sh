#!/usr/bin/env bash
# Test the real release binary on a private X server, bus and profile.
# Requires Xvfb, xauth, dbus-run-session, wmctrl, xdotool, openbox and xterm.
set -euo pipefail
export LUMA_BIN=$(realpath "${1:-${CARGO_TARGET_DIR:-target}/release/luma-shell}")
export LUMA_FILES=$(realpath "$(dirname "$0")")
test -x "$LUMA_BIN"
for cmd in xvfb-run dbus-run-session wmctrl xdotool xprop openbox xterm; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 1; }
done
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
export HOME=$sandbox XDG_CONFIG_HOME=$sandbox/config XDG_DATA_HOME=$sandbox/data
export XDG_RUNTIME_DIR=$sandbox/run XDG_CACHE_HOME=$sandbox/cache
export XDG_CURRENT_DESKTOP=Luma GDK_BACKEND=x11 XDG_SESSION_TYPE=x11
export LUMA_SESSION=1 LUMA_NO_UPDATE_CHECK=1 NO_AT_BRIDGE=1
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS SESSION_MANAGER
mkdir -p "$HOME/Desktop" "$HOME/.themes/LumaShell" "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
cp -r "$LUMA_FILES/openbox-3" "$HOME/.themes/LumaShell/"
export PATH="$(dirname "$LUMA_BIN"):$PATH"
xvfb-run -a -s '-screen 0 1600x900x24 -nolisten tcp' dbus-run-session -- bash -seu <<'LUMA_TEST'
set -o pipefail
openbox --sm-disable --config-file "$LUMA_FILES/openbox.xml" >"$HOME/wm.log" 2>&1 &
wm=$!
trap 'kill "$wm" ${app:-} ${term:-} 2>/dev/null || true' EXIT
wait_for() {
    local n
    for ((n=0;n<90;n++)); do
        if "$@"; then return; fi
        sleep .1
    done
    echo "Timed out: $*" >&2
    wmctrl -lGx >&2 || true
    cat "$HOME"/*.log >&2
    exit 1
}
ready() { wmctrl -m 2>/dev/null | grep -q Openbox; }
window() { wmctrl -l | grep -F "$1" >/dev/null; }
absent() { ! window "$1"; }
panels() { window 'Luma Shell · Top' && window 'Luma Shell · Dock'; }
no_panels() { absent 'Luma Shell · Top' && absent 'Luma Shell · Dock'; }
wait_for ready
"$LUMA_BIN" --session >"$HOME/shell.log" 2>&1 &
app=$!
wait_for panels
xdotool key Super_L
wait_for window 'Luma Shell · Overlay'
xdotool key Escape
wait_for absent 'Luma Shell · Overlay'
xdotool key Super_L+e
wait_for window 'Finder'
xdotool key Super_L+i
wait_for window 'Системные настройки'
xdotool mousemove 48 200 click 1
sleep .15
xdotool key alt+F4
wait_for window 'Завершение сеанса'
xdotool key Escape
wait_for absent 'Завершение сеанса'
xterm -T LumaTest -e sleep 60 >"$HOME/terminal.log" 2>&1 &
term=$!
wait_for window LumaTest
win=$(xdotool search --name '^LumaTest$' | head -n1)
wmctrl -ir "$win" -b add,maximized_vert,maximized_horz
sleep .5
xprop -id "$win" _NET_WM_STATE | grep MAXIMIZED_VERT
panels
wmctrl -ir "$win" -b add,fullscreen
wait_for no_panels
wmctrl -ir "$win" -b remove,fullscreen
wait_for panels
"$LUMA_BIN" --quit
wait_for absent 'Luma Shell · Desktop'
wait "$app"
echo 'Passed: X11 shell, launcher, Finder, Settings, power dialog and fullscreen'
LUMA_TEST
