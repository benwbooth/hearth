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
# - Electron AppImages on Wayland start with --disable-gpu-compositing: the
#   Chromium they bundle fails eglCreateImage (0x3009) on its own buffers
#   under Mesa 26, its GPU process restarts in a loop and no window ever maps
#   (54 AppImages in the survey; GitHub Desktop, Deadbolt). With the flag they
#   open and their menus read. HEARTH_ELECTRON_GPU_COMPOSITING=1 skips it.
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
      # An Electron app (its app.asar or chrome-sandbox) on Wayland: no GPU
      # compositing (the bundled Chromium cannot import its own buffers).
      if [ -z "''${HEARTH_ELECTRON_GPU_COMPOSITING:-}" ] && [ -n "''${WAYLAND_DISPLAY:-}" ] \
         && [ "''${ELECTRON_OZONE_PLATFORM_HINT:-auto}" != x11 ] \
         && { [ -e "$APPDIR/chrome-sandbox" ] || [ -e "$APPDIR/resources/app.asar" ]; }; then
        exec "$APPDIR/AppRun" --disable-gpu-compositing "$@"
      fi
      exec "$APPDIR/AppRun" "$@"'
    chmod +x $out/bin/appimage-exec.sh
  '';
in
pkgs.appimage-run.override {
  extraPkgs = import ./appimage-libs.nix;
  appimageTools = pkgs.appimageTools // { inherit appimage-exec; };
}
