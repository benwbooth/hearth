#!/usr/bin/env bash
# Verify the compositor frame and service isolation without touching a real seat.
set -euo pipefail
arbor=$(realpath -e "${1:?pass Arbor and Hearth binaries}")
hearth=$(realpath -e "${2:?pass Arbor and Hearth binaries}")
rt=$(mktemp -d)
trap 'rm -rf -- "$rt"' EXIT
env -i HOME="$rt" PATH="$PATH" XDG_RUNTIME_DIR="$rt" ARBOR_SOCKET="$rt/arbor.sock" \
    ARBOR_WAYLAND_DISPLAY=wayland-test HEARTH_GREETER=1 HEARTH_GREETER_STATE_DIR="$rt" \
    BEN_NO_CRASH_UI=1 dbus-run-session -- bash -seu -- "$arbor" "$hearth" <<'INNER'
cd "$HOME"
ulimit -c 0
export HEARTH_GREETER_SESSIONS="$HOME/sessions"
mkdir "$HEARTH_GREETER_SESSIONS"
ln -s "$2" "$HOME/hearth-greeter-info"
export PATH="$HOME:$PATH"
cat >sessions/benos-arbor.desktop <<'SESSION'
[Desktop Entry]
Name=benOS (Arbor + Hearth)
Comment=Pure BenLang Wayland desktop session
Exec=/ben/store/test/bin/benos-session
Type=Application
DesktopNames=arbor;Hearth
[Desktop Action Another]
Exec=/other
SESSION
printf '[Desktop Entry]\nHidden=true\nExec=/hidden\n' >sessions/hidden.desktop
printf 'Exec=/broken\n' >sessions/broken.desktop
info=$(timeout -k 1 6 hearth-greeter-info)
[[ $info == *'"id":"benos-arbor"'* && $info == *'"exec":"/ben/store/test/bin/benos-session"'* ]]
[[ $info == *'"desktopNames":["arbor","Hearth"]'* && $info != *'/hidden'* && $info != *'/broken'* ]]
timeout -k 1 18 "$1" --headless --screenshot "$HOME/frame.png" >arbor.log 2>&1 &
apid=$!
cleanup() {
    if [[ -n ${hpid:-} ]]; then kill "$hpid" 2>/dev/null || true; fi
    kill "$apid" 2>/dev/null || true
    wait || true
}
trap cleanup EXIT
export WAYLAND_DISPLAY=$ARBOR_WAYLAND_DISPLAY
for _ in {1..100}; do [[ -S $WAYLAND_DISPLAY ]] && break; sleep .03; done
[[ -S $WAYLAND_DISPLAY ]]
timeout -k 1 12 "$2" --greeter >hearth.log 2>&1 &
hpid=$!
for _ in {1..100}; do [[ -f hearth-greeter-drawn ]] && break; sleep .06; done
[[ -f hearth-greeter-drawn ]]
if grep -Eq "qml: (TypeError|ReferenceError|Unable to assign|greeter: bad info|SyntaxError)" hearth.log; then
    grep -E "qml: (TypeError|ReferenceError|Unable to assign)" hearth.log >&2
    exit 1
fi
sleep 1
layers=$("$1" msg layers)
windows=$("$1" msg windows)
[[ $layers == *hearth-greeter* && $layers != *hearth-dock* ]]
[[ $windows == *'"Windows":[]'* ]]
services=$(busctl --user --no-pager --acquired list)
[[ $services != *org.freedesktop.Notifications* && $services != *com.canonical.AppMenu.Registrar* ]]
"$1" msg action quit --skip-confirmation
wait "$apid"
[[ -s frame.png ]]
[[ $(identify -format '%k' frame.png) -gt 1 ]]
echo "Greeter frame and service isolation passed"
INNER
