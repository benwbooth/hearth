# Sourced by the test rigs: arbor on its own headless backend as the
# session's compositor (no host compositor, nothing from KDE). Outputs are
# drawn offscreen on the GPU; screencopy, screenshots and the lock work.
#
#   headless_arbor_bin [BIN]     # prints BIN, devloop's arbor or the one on PATH; fails
#                                # unless it has the headless backend
#   headless_arbor_env OUTPUTS   # exports ARBOR_BACKEND=headless etc. for arbor;
#                                # OUTPUTS: [NAME=]WxH[,...], e.g. DP-1=5120x2160
#
# Without the backend an arbor with no WAYLAND_DISPLAY would start on the
# TTY backend (the real seat), hence the check.

headless_arbor_bin() {
  local bin=${1:-}
  if [[ -z $bin ]]; then
    bin=${XDG_STATE_HOME:-$HOME/.local/state}/devloop/arbor/bin/arbor
    # devloop's build from before the running system (a nixpkgs upgrade it
    # hasn't rebuilt for yet) can't load the new Mesa's EGL ("None of the
    # following EGL extensions is supported": 26.11, 2026-12-02): the
    # system's arbor then. Symlink times, not their store targets'.
    if [[ -x $bin && -L /run/current-system ]] &&
       (( $(stat -c %Y "$(dirname "$bin")" 2>/dev/null || echo 0) < $(stat -c %Y /run/current-system) )); then
      bin=
    fi
    [[ -n $bin && -x $bin ]] || bin=$(command -v arbor) || { echo "no arbor" >&2; return 1; }
  fi
  grep -qa ARBOR_HEADLESS_OUTPUTS "$(readlink -f "$bin")" || {
    echo "$bin has no headless backend (ARBOR_BACKEND=headless); use a newer arbor (--arbor BIN)" >&2
    return 1
  }
  echo "$bin"
}

headless_arbor_env() {
  export ARBOR_BACKEND=headless ARBOR_HEADLESS_OUTPUTS=$1
  # The 7900 XTX (Mesa would pick the Raphael iGPU, ~6x slower).
  local gpu=/dev/dri/by-path/pci-0000:03:00.0-render
  [[ -e $gpu ]] && export ARBOR_HEADLESS_RENDER_NODE=$gpu
  # Nothing in a test session may write the real dconf.
  export GSETTINGS_BACKEND=memory
  # No DDC/CI from a test hearth: the GPU's I2C buses are the real ones
  # (Brightness.qml).
  export HEARTH_NO_DDC=1
}
