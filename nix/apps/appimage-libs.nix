# Libraries AppImages expect from the host that appimage-run's FHS env lacks,
# tallied from the menu survey's "cannot open shared object" logs (9,622
# AppImages; 2026-11-25, 2026-12-01). Used by hearth.apps.appimage (the
# desktop) and menu-survey/appimage-run.nix (the survey), so both run the
# same AppImages.
#
#   appimage-run.override { extraPkgs = import ./appimage-libs.nix; }
#
# Each is picked by name and skipped when a nixpkgs lacks or has removed it.
p:
let
  pick = names: builtins.concatMap (n:
    let r = builtins.tryEval (let v = p.${n} or (p.xorg.${n} or null); in
      if v == null then null else builtins.seq v.outPath v);
    in if r.success && r.value != null then [ r.value ] else [ ]) names;
in
pick [
  "libepoxy" "libxshmfence" "zstd" "libxcrypt-legacy" "libva" "elfutils" "lz4"
  "webkitgtk_4_1" "webkitgtk_6_0" "nghttp2" "keybinder3" "gtk2" "glibmm_2_4" "libpng"
  "libcdio" "avahi" "mpv-unwrapped" "libgcrypt" "libgpg-error" "libsecret" "libnotify"
  "libayatana-appindicator" "libappindicator-gtk3" "libdbusmenu-gtk3"
  # Qt's xcb platform plugin (Qt 5 and 6 AppImages that bundle only xcb)
  "xcb-util-cursor" "xcbutilwm" "xcbutilimage" "xcbutilkeysyms" "xcbutilrenderutil" "libxkbcommon"
  # 2026-12-01: Tauri 2 (libsoup 3), GTK 4/libadwaita apps, the rest by count
  "libsoup_3" "gtk4" "libadwaita" "libffi" "libxkbfile" "libayatana-indicator" "libdecor"
  "gobject-introspection" "libXv" "libXau" "gnutls" "libtasn1" "libidn2" "libunwind" "pam" "libbsd"
  "pcre2" "sqlite" "graphite2" "libjpeg8" "ocl-icd" "bluez" "lame" "libvlc"
]
