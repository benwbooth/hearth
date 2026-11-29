#!/usr/bin/env bash
# Real layer-shell regression: opening with no output used to leave the
# Launchpad logically open but unmapped, holding the Dock out forever.
set -euo pipefail
cd "$(dirname "$0")/.."
rig=scripts/test-session.sh
name=launchpad-recovery-$$
trap '"$rig" stop "$name"' EXIT
RUST_LOG=info "$rig" start "$name"
"$rig" run "$name"
ipc() { "$rig" ipc "$name" call "$@"; }
msg() { "$rig" msg "$name" "$@"; }
mapped() {
  msg -j layers | jq -e 'any(.[]; .namespace == "hearth-launchpad" and .keyboard_interactivity == "Exclusive")' >/dev/null
}
hidden() { ipc dock state | jq -e '.shown == false' >/dev/null; }
no_outputs() { msg -j outputs | jq -e 'length == 0' >/dev/null; }
wait_for() {
  local description=$1; shift
  for _ in $(seq 60); do
    if "$@"; then return; fi
    sleep 0.1
  done
  echo "FAIL: $description" >&2
  msg -j layers >&2
  ipc launchpad state >&2
  ipc dock state >&2
  exit 1
}
close_pad() { ipc launchpad close; wait_for 'dock autohides after close' hidden; }
open_pad() { ipc launchpad open; wait_for 'Launchpad maps and takes keyboard focus' mapped; }
unplug() { msg remove-output headless-1; wait_for 'last output disappears' no_outputs; sleep 0.3; }
plug() { msg create-output headless-1 --size 3840x1620; }

open_pad
close_pad
# The failing sequence: openChanged fires before there is an output, and
# never fires again when the monitor returns.
unplug
ipc launchpad open
sleep 0.3
plug
wait_for 'pending open recovers when the monitor returns' mapped
close_pad
echo 'PASS: open requested with no monitor; Dock autohides afterwards'

open_pad
unplug
plug
wait_for 'open Launchpad survives monitor reconnect' mapped
close_pad
echo 'PASS: reconnect while open'

unplug
plug
open_pad
close_pad
echo 'PASS: reconnect while closed'

open_pad
msg action reload-binary
sleep 1
wait_for 'open Launchpad survives compositor reload' mapped
close_pad
msg action reload-binary
sleep 1
open_pad
close_pad
echo 'PASS: compositor reload while open and closed'
