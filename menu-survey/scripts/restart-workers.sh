#!/usr/bin/env bash
# Restart the probe workers on devloop's current arbor + hearth, re-queueing
# every app that isn't a full menu bar yet (the engine changed since).
set -u
cd "$(dirname "$0")/.."
systemctl --user stop hearth-menu-probe-w0 hearth-menu-probe-w1 hearth-menu-probe-w2 hearth-menu-probe-w3 hearth-menu-probe-w4 hearth-menu-probe-w5 hearth-menu-probe-w6 hearth-menu-probe-w7 hearth-menu-probe-w10 hearth-menu-probe-w11 hearth-menu-probe-w12 2>/dev/null
sleep 4
[ "${NOREQUEUE:-}" ] || python3 -I - <<'PY'
import glob, json, importlib.util
_spec = importlib.util.spec_from_file_location("build_db", "scripts/build_db.py")
_b = importlib.util.module_from_spec(_spec); _spec.loader.exec_module(_b)
OUTCOME = _b.outcome
n = 0
for fn in glob.glob("data/probe*.jsonl"):
    rows = [json.loads(l) for l in open(fn) if l.strip()]
    def full(r):  # build_db's outcome() (a bar of unread "…" menus isn't)
        return OUTCOME(r) == "full"
    good = {r["attr"] for r in rows if r.get("variant") == "session" and full(r)}
    skip = {r["attr"] for r in rows if r.get("variant") == "build"}
    keep = [r for r in rows if r["attr"] in good or r["attr"] in skip]
    n += len({r["attr"] for r in rows}) - len({r["attr"] for r in keep})
    open(fn, "w").write("".join(json.dumps(r) + "\n" for r in keep))
print(n, "requeued")
PY
for d in "" 1 2 3 4 5 6 7 10 11 12; do MENU_RIG_DIR=$XDG_RUNTIME_DIR/menu-rig-survey$d scripts/menu-rig.sh stop 2>/dev/null; done
start() { u=$1; W=$2; shift 2
  for i in $(seq 30); do systemctl --user list-units --all --plain --no-legend "hearth-menu-probe-$u.service" | grep -q . || break; sleep 2; done
  systemd-run --user --quiet --unit=hearth-menu-probe-$u --collect -p Slice=menusurvey.slice \
    -p Nice=5 -p CPUWeight=idle -p IOWeight=1 -p AllowedCPUs=0-7,12-19 -p MemoryMax=4G \
    -p StandardOutput=append:$PWD/data/probe$W.log -p StandardError=append:$PWD/data/probe$W.log --working-directory=$PWD \
    -E PATH="$PATH" -E HOME="$HOME" -E XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR" -E DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
    -E MENU_PROBE_WORKER=$W -E MENU_PROBE_DEVLOOP=1 python3 -I scripts/menu-probe.py --count 5000 --keep-rig "$@"
  # The whole survey (workers, their rigs, every probed app's scope) in one
  # slice: 8 GB in all, whatever any one app does (Ben, 2026-11-26: 11
  # workers once held 40 GB).
  systemctl --user set-property --runtime menusurvey.slice MemoryHigh=6G MemoryMax=8G TasksMax=2048 CPUWeight=idle IOWeight=1 2>/dev/null || true; }
# Six workers (each skips what any worker measured already).
start w0 "" --sources nixpkgs
start w2 2 --sources flathub,nixpkgs-uncached,nixpkgs-unfree --stride 2 --offset 0
start w3 3 --sources flathub,nixpkgs-uncached,nixpkgs-unfree --stride 2 --offset 1
# Apps installed on this machine (installed_apps.py): run from Ben's own copies.
start w4 4 --sources installed
# AppImages from AppImageHub and AM (fetch_appimages.py), sandboxed (Ben's OK, 2026-11-24).
start w5 5 --sources appimage --stride 2 --offset 0
start w10 10 --sources appimage --stride 2 --offset 1
systemctl --user list-units 'hearth-menu-probe-*' --no-pager --plain --no-legend | awk '{print $1,$3,$4}'
