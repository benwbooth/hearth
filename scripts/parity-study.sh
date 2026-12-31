#!/usr/bin/env bash
set -euo pipefail

out_png=${1:?usage: parity-study.sh OUT_PNG}
mkdir -p "$(dirname "$out_png")"

work=$(mktemp -d /tmp/hearth-study.XXXXXX)
run=$(mktemp -d /tmp/hs-run.XXXXXX)
chmod 700 "$run"
cleanup() {
  for p in qs arbor dbus; do
    [ -f "$work/$p.pid" ] && kill -- -"$(cat "$work/$p.pid")" 2>/dev/null || true
  done
  sleep 0.2
  for p in qs arbor dbus; do
    [ -f "$work/$p.pid" ] && kill -9 -- -"$(cat "$work/$p.pid")" 2>/dev/null || true
  done
  rm -rf "$work" "$run"
}
trap cleanup EXIT

arbor_bin=/home/ben/.local/state/devloop/arbor/bin/arbor
[ -x "$arbor_bin" ] || arbor_bin=/run/current-system/sw/bin/arbor
grep -qa ARBOR_HEADLESS_OUTPUTS "$(readlink -f "$arbor_bin")" || arbor_bin=/run/current-system/sw/bin/arbor

hearth_bin=/run/current-system/sw/bin/hearth
pkg_dir=$(dirname "$(readlink -f "$hearth_bin")")/..
hearth_shell="$pkg_dir/libexec/hearth-shell"
[ -x "$hearth_shell" ] || hearth_shell="$hearth_bin"

grim_bin=$(command -v grim || ls -1 /nix/store/*-grim-*/bin/grim 2>/dev/null | head -1)

mkdir -p "$work/home/.config/arbor" "$work/home/.cache" "$work/home/.local/share" "$work/home/.local/state" "$work/home/.config/hearth"
cat >"$work/home/.config/hearth/settings.json" <<EOF
{
  "layout": "mac",
  "appearance": { "mode": "dark", "accent": "#007aff", "glass": 0.55, "reduceTransparency": false, "realGlass": true },
  "menubar": { "style": "glass", "logo": "benos" },
  "dock": { "size": 54, "magnify": true, "position": "bottom", "autohide": false }
}
EOF

printf '%s\n' \
  '<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">' \
  "<busconfig><type>session</type><listen>unix:path=$run/bus</listen><auth>EXTERNAL</auth><policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>" \
  >"$work/dbus.conf"
setsid dbus-daemon --nofork --config-file="$work/dbus.conf" >"$work/dbus.log" 2>&1 </dev/null &
echo $! >"$work/dbus.pid"
for _ in $(seq 50); do [ -S "$run/bus" ] && break; sleep 0.05; done

repo=$(cd "$(dirname "$0")/.." && pwd)
sed -e '/^spawn-/d' -e '/hdr {/,/}/d' -e '/variable-refresh-rate/d' "$repo/arbor/config.kdl" >"$work/home/.config/arbor/config.kdl"
cp "$repo/arbor/hearth-layer-rules.kdl" "$work/home/.config/arbor/"

(
  export HOME="$work/home" XDG_CONFIG_HOME="$work/home/.config" XDG_CACHE_HOME="$work/home/.cache" \
    XDG_DATA_HOME="$work/home/.local/share" XDG_STATE_HOME="$work/home/.local/state" XDG_RUNTIME_DIR="$run" \
    DBUS_SESSION_BUS_ADDRESS="unix:path=$run/bus" ARBOR_BACKEND=headless ARBOR_HEADLESS_OUTPUTS=DP-1=1440x900 \
    ARBOR_NO_SUPERVISOR=1 GSETTINGS_BACKEND=memory HEARTH_NO_DDC=1
  [ -e /dev/dri/by-path/pci-0000:03:00.0-render ] && export ARBOR_HEADLESS_RENDER_NODE=/dev/dri/by-path/pci-0000:03:00.0-render
  unset WAYLAND_DISPLAY WAYLAND_SOCKET DISPLAY ARBOR_SOCKET NIRI_SOCKET NOTIFY_SOCKET HYPRLAND_INSTANCE_SIGNATURE
  setsid "$arbor_bin" -c "$work/home/.config/arbor/config.kdl" >"$work/arbor.log" 2>&1 </dev/null &
  echo $! >"$work/arbor.pid"
)
for _ in $(seq 80); do grep -aq "listening on Wayland socket" "$work/arbor.log" 2>/dev/null && break; sleep 0.1; done
wl=$(grep -ao "listening on Wayland socket: [^ ]*" "$work/arbor.log" | head -1 | awk '{print $NF}')
sock=$(ls "$run"/arbor.*.sock 2>/dev/null | head -1)

(
  export HOME="$work/home" XDG_CONFIG_HOME="$work/home/.config" XDG_CACHE_HOME="$work/home/.cache" \
    XDG_DATA_HOME="$work/home/.local/share" XDG_STATE_HOME="$work/home/.local/state" XDG_RUNTIME_DIR="$run" \
    DBUS_SESSION_BUS_ADDRESS="unix:path=$run/bus" WAYLAND_DISPLAY="$wl" ARBOR_SOCKET="$sock" \
    QT_QPA_PLATFORM=wayland HEARTH_POLKIT=0 HEARTH_APPMENU_REGISTRAR=0 HEARTH_SESSION_DRYRUN=1 \
    HEARTH_NOTIFICATIONS=0 HEARTH_KEYRING_PROMPTER=0 HEARTH_PORTAL=0 HEARTH_FPRINT_PROMPT=0 \
    HEARTH_BT_AGENT=0 HEARTH_AI_MANAGE_DRYRUN=1 GSETTINGS_BACKEND=memory HEARTH_NO_DDC=1
  setsid "$hearth_shell" >"$work/qs.log" 2>&1 </dev/null &
  echo $! >"$work/qs.pid"
)
for _ in $(seq 80); do
  ARBOR_SOCKET="$sock" XDG_RUNTIME_DIR="$run" timeout 2 "$arbor_bin" msg layers 2>/dev/null | grep -q hearth-dock && break
  sleep 0.1
done
sleep 1.5
WAYLAND_DISPLAY="$wl" XDG_RUNTIME_DIR="$run" "$grim_bin" "$out_png"
