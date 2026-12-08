# appimage-run with the libraries AppImages expect from a distro
# (appimage-libs.nix), and three fixes to its appimage-exec.sh:
#
# - type 1 (ISO 9660) AppImages extracted from the file rather than a pipe:
#   libarchive 3.8.10 can't detect ISO 9660 on stdin ("Unrecognized archive
#   format"), so `pv "$src" | bsdtar -x -f -` left an empty directory and no
#   AppRun (ImagePlay and every other type 1 image).
# - AppImages whose runtime lacks the "AI\x02" marker (Feather Wallet's and
#   others' static runtimes) but carry a squashfs image right after the ELF
#   runtime are opened as type 2 instead of "Not an AppImage file".
# - uruntime AppImages (a DwarFS image after the runtime; pkgforge's
#   "anylinux" builds) unpacked with dwarfsextract: unsquashfs can't, and
#   run as is they extract themselves and use the bare NixOS root, where
#   sharun's loader finds no libdl/libGL/libX11 (WindWaker HD editor...).
# - The FHS env's libwayland-client preloaded into AppImages that bundle an
#   older one, so the host Mesa's EGL driver loads (see below).
# - Electron AppImages on Wayland whose bundled Chromium fails eglCreateImage
#   (0x3009) on its own buffers under Mesa 26 (its GPU process restarts in a
#   loop, no window ever maps; DeeChat, StreamGrid) are restarted with
#   --disable-gpu-compositing, and remembered in
#   ~/.cache/hearth/electron-no-gpu; the rest keep the GPU (GitHub Desktop).
#   HEARTH_ELECTRON_GPU_COMPOSITING=1 never falls back.
pkgs:
let
  orig = pkgs.appimageTools.appimage-exec;
  appimage-exec = pkgs.runCommand "appimage-exec.sh" { } ''
    mkdir -p $out/bin
    cp ${orig}/bin/appimage-exec.sh $out/bin/appimage-exec.sh
    chmod +w $out/bin/appimage-exec.sh
    substituteInPlace $out/bin/appimage-exec.sh \
      --replace-fail 'pv "$src" | bsdtar -x -C "$out" -f -' 'bsdtar -x -C "$out" -f "$src"' \
      --replace-fail '      unsquashfs -q -d "$out" -o "$offset" "$src"' '      if [ "$(dd if="$src" bs=1 skip="$offset" count=6 status=none 2>/dev/null)" = DWARFS ]; then
        # uruntime (DwarFS) AppImages
        mkdir -p "$out"
        ${pkgs.dwarfs}/bin/dwarfsextract -i "$src" -O "$offset" -o "$out"
      else
        unsquashfs -q -d "$out" -o "$offset" "$src"
        # uruntime puts a stub squashfs first (its AppRun only says "this
        # is a DwarFS AppImage") and the real DwarFS image after it.
        if [ -f "$out/AppRun" ] && [ "$(stat -c %s "$out/AppRun")" -lt 4096 ] \
           && grep -q "DwarFS AppImage" "$out/AppRun" 2>/dev/null; then
          chmod -R u+w "$out"; rm -rf "$out"; mkdir -p "$out"
          ${pkgs.dwarfs}/bin/dwarfsextract -i "$src" -O auto -o "$out"
        fi
      fi' \
      --replace-fail '  # check AppImage signature' '  # No "AI" marker, but squashfs right after the ELF runtime: type 2.
      if [ "$appimageSignature" != "4149" ]; then
        local sqoff
        sqoff=$(LC_ALL=C readelf -h "$src" | awk '"'"'NR==13{e_shoff=$5} NR==18{e_shentsize=$5} NR==19{e_shnum=$5} END{print e_shoff+e_shentsize*e_shnum}'"'"')
        local magic
        magic=$(dd if="$src" bs=1 skip="$sqoff" count=6 status=none 2>/dev/null)
        if [ "''${magic:0:4}" = hsqs ] || [ "$magic" = DWARFS ]; then
          appimageSignature=4149
          appimageType=02
        fi
      fi

      # check AppImage signature' \
      --replace-fail '  exec "$APPDIR/AppRun" "$@"' '  # An AppImage carrying its own (older) libwayland-client: the host Mesa
      # (26.3: wl_fixes_interface, libwayland 1.24) loaded into it fails, and
      # WebKitGTK/Tauri apps abort "Could not create default EGL display:
      # EGL_BAD_PARAMETER" (Pomotroid; 65 in the survey). The FHS env newer
      # copy first: libwayland keeps every older symbol.
      if [ -e /usr/lib64/libwayland-client.so.0 ] && \
         [ -n "$(find "$APPDIR" -name "libwayland-client.so.0*" -print -quit 2>/dev/null)" ]; then
        export LD_PRELOAD="/usr/lib64/libwayland-client.so.0''${LD_PRELOAD:+ $LD_PRELOAD}"
      fi
      # Qt < 5.11 treats QT_QPA_PLATFORM="wayland;xcb" as a single literal
      # plugin name and aborts even though xcb is bundled (86 AppImages in
      # the survey). If the AppImage bundles libqxcb.so without any
      # libqwayland*.so, fall back to xcb so it starts cleanly.
      if [ "''${QT_QPA_PLATFORM:-}" = "wayland;xcb" ] \
         && [ -n "$(find "$APPDIR" -name "libqxcb.so" -print -quit 2>/dev/null)" ] \
         && [ -z "$(find "$APPDIR" -name "libqwayland*.so" -print -quit 2>/dev/null)" ]; then
        export QT_QPA_PLATFORM=xcb
      fi
      # Let GStreamer inside AppImages find the FHS env gst-plugins-*.
      if [ -d /usr/lib/gstreamer-1.0 ]; then
        export GST_PLUGIN_SYSTEM_PATH_1_0="''${GST_PLUGIN_SYSTEM_PATH_1_0:+$GST_PLUGIN_SYSTEM_PATH_1_0:}/usr/lib/gstreamer-1.0"
      fi
      # An Electron app (its app.asar or chrome-sandbox) on Wayland: some
      # bundled Chromiums fail eglCreateImage (0x3009) on their own buffers
      # under Mesa 26, now and then, and their GPU process crash-loops with
      # no window (DeeChat, StreamGrid, GitHub Desktop; one restart is
      # recovered from). It starts with the GPU; on a crash loop
      # it is stopped and started again without GPU compositing, which is
      # remembered for that AppImage (Ben, 2026-12-07: only when needed).
      if [ -z "''${HEARTH_ELECTRON_GPU_COMPOSITING:-}" ] && [ -n "''${WAYLAND_DISPLAY:-}" ] \
         && [ "''${ELECTRON_OZONE_PLATFORM_HINT:-auto}" != x11 ] \
         && { [ -e "$APPDIR/chrome-sandbox" ] || [ -e "$APPDIR/resources/app.asar" ]; }; then
        nogpu="''${XDG_CACHE_HOME:-$HOME/.cache}/hearth/electron-no-gpu"
        key=$(basename "$APPDIR")
        if [ -e "$nogpu/$key" ]; then
          exec "$APPDIR/AppRun" --disable-gpu-compositing "$@"
        fi
        mkdir -p "$nogpu"
        fail="$nogpu/$key.$$"
        rm -f "$fail"
        exec 3<&0
        set -m  # the app in its own process group, to stop all of it
        "$APPDIR/AppRun" "$@" <&3 2> >(n=0; while IFS= read -r l; do
            printf "%s\n" "$l" >&2
            case $l in
              # One GPU process restart is recovered from; the failing ones
              # crash-loop (3+ before Chromium gives up).
              *"GPU process exited unexpectedly"*)
                n=$((n + 1)); [ "$n" -eq 3 ] && : > "$fail" ;;
              *"GPU process isn"?"t usable"*) : > "$fail" ;;
            esac
          done) &
        pid=$!
        set +m
        trap "kill -TERM -- -$pid 2>/dev/null" TERM INT HUP
        for _ in $(seq 120); do
          kill -0 "$pid" 2>/dev/null || break
          if [ -e "$fail" ]; then
            kill -TERM -- "-$pid" 2>/dev/null
            wait "$pid" 2>/dev/null
            mv -f "$fail" "$nogpu/$key"
            echo "hearth: $key: the GPU process crash-loops; restarting without GPU compositing" >&2
            trap - TERM INT HUP
            exec "$APPDIR/AppRun" --disable-gpu-compositing "$@" <&3
          fi
          sleep 0.5
        done
        wait "$pid"
        exit $?
      fi
      exec "$APPDIR/AppRun" "$@"'
    chmod +x $out/bin/appimage-exec.sh
  '';
in
pkgs.appimage-run.override {
  extraPkgs = import ./appimage-libs.nix;
  appimageTools = pkgs.appimageTools // { inherit appimage-exec; };
}
