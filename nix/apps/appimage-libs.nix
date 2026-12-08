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
  # Kept for AppImages though nixpkgs marks them broken (unstable's gtk2:
  # "will be removed", 2026; 49 AppImages in the survey still link it).
  # attr -> package name, for nixpkgs' problems handlers.
  keepBroken = { gtk2 = "gtk+"; };
  # The check runs on any access, overrideAttrs included: when the package
  # itself is refused, it comes from a nixpkgs whose problem handlers let
  # it through (a nixpkgs where it isn't refused never takes this path).
  allowed = n: (import p.path {
    system = p.stdenv.hostPlatform.system;
    config.problems.handlers.${keepBroken.${n}}.broken = "ignore";
  }).${n};
  get = n: let v = p.${n} or (p.xorg.${n} or null); in
    if v != null && keepBroken ? ${n} && !(builtins.tryEval v.outPath).success then allowed n else v;
  pick = names: builtins.concatMap (n:
    let r = builtins.tryEval (let v = get n; in
      if v == null then null else builtins.seq v.outPath v);
    in if r.success && r.value != null then [ r.value ] else [ ]) names;
  # Links like ncurses' libtinfo.so.6 -> libncursesw.so.6: ldconfig indexes
  # the target's SONAME (libncursesw.so.6) only, so an AppImage asking for
  # libtinfo.so.6 through the ld.so cache isn't given it (MicroEmacs, echo;
  # 2026-12-07). A copy per such link, carrying the link's name as its
  # SONAME. Only links to another library (a different name before .so);
  # version links (libfoo.so.6 -> libfoo.so.6.6) are what ldconfig expects.
  aliasSonames = ps: p.lib.hiPrio (p.runCommand "alias-sonames" { nativeBuildInputs = [ p.patchelf ]; } ''
    mkdir -p $out/lib
    for d in ${p.lib.concatMapStringsSep " " (x: "${p.lib.getLib x}/lib ${x}/lib") ps}; do
      [ -d "$d" ] || continue
      for f in "$d"/lib*.so.*; do
        [ -L "$f" ] || continue
        n=''${f##*/}
        [ -e "$out/lib/$n" ] && continue
        s=$(patchelf --print-soname "$f" 2>/dev/null) || continue
        [ -n "$s" ] && [ "''${s%%.so*}" != "''${n%%.so*}" ] || continue
        cp -L "$f" "$out/lib/$n"
        chmod u+w "$out/lib/$n"
        patchelf --set-soname "$n" "$out/lib/$n"
      done
    done
  '');
in
# libcurl.so.4 as Debian and Ubuntu ship it: the OpenSSL build, versioned
# CURL_OPENSSL_4. appimageTools' default list carries curlWithGnuTls, whose
# libcurl.so.4 (CURL_GNUTLS_4) won the FHS merge: "version `CURL_OPENSSL_4'
# not found" (7 AppImages, 2026-12-02).
[ (p.lib.hiPrio p.curl.out) ] ++
# Debian's library names where nixpkgs' SONAME differs: the FHS env's
# ld.so.cache (ldconfig at start) indexes libraries by SONAME, so a link named
# libbz2.so.1.0 to nixpkgs' libbz2 (SONAME libbz2.so.1) is never found ("cannot
# open shared object", 5 AppImages, 2026-12-04). A copy carrying Debian's
# SONAME is.
[ (p.lib.hiPrio (p.runCommand "debian-sonames" { nativeBuildInputs = [ p.patchelf ]; } ''
    mkdir -p $out/lib
    cp -L ${p.bzip2.out}/lib/libbz2.so.1 $out/lib/libbz2.so.1.0
    chmod u+w $out/lib/libbz2.so.1.0
    patchelf --set-soname libbz2.so.1.0 $out/lib/libbz2.so.1.0
    # xdotool 4's libxdo under the name Debian/Ubuntu 22.04-24.04 ship
    # (libxdo.so.3; 2 AppImages, 2026-12-07)
    cp -L ${p.xdotool}/lib/libxdo.so.4 $out/lib/libxdo.so.3
    chmod u+w $out/lib/libxdo.so.3
    patchelf --set-soname libxdo.so.3 $out/lib/libxdo.so.3
    # Debian/Ubuntu's GnuTLS curl variant (libcurl-gnutls.so.4; BenTo)
    cp -L ${p.curlWithGnuTls.out}/lib/libcurl.so.4 $out/lib/libcurl-gnutls.so.4
    chmod u+w $out/lib/libcurl-gnutls.so.4
    patchelf --set-soname libcurl-gnutls.so.4 $out/lib/libcurl-gnutls.so.4
  '')) ] ++
(let picked = pick [
  "libepoxy" "libxshmfence" "zstd" "libxcrypt-legacy" "libva" "elfutils" "lz4"
  "webkitgtk_4_1" "webkitgtk_6_0" "nghttp2" "keybinder3" "gtk2" "glibmm_2_4" "libpng"
  "libcdio" "avahi" "mpv-unwrapped" "libgcrypt" "libgpg-error" "libsecret" "libnotify"
  "libayatana-appindicator" "libappindicator-gtk3" "libdbusmenu-gtk3"
  # Qt's xcb platform plugin (Qt 5 and 6 AppImages that bundle only xcb)
  "xcb-util-cursor" "xcbutilwm" "xcbutilimage" "xcbutilkeysyms" "xcbutilrenderutil" "libxkbcommon"
  # 2026-12-01: Tauri 2 (libsoup 3), GTK 4/libadwaita apps, the rest by count
  "libsoup_3" "gtk4" "libadwaita" "libffi" "libxkbfile" "libayatana-indicator" "libdecor"
  "gobject-introspection" "libXv" "libXau" "gnutls" "libtasn1" "libidn2" "libunwind" "pam" "libbsd"
  "pcre2" "sqlite" "graphite2" "libjpeg8" "ocl-icd" "bluez" "lame" "libvlc" "lcms2"
  "graphene" "libgudev" "bzip2" "libdeflate" "file"
  # 2026-12-02: the next ones by count (2+ AppImages, then cheap singles)
  "ayatana-ido" "libXdmcp" "libpsl" "xdotool" "sdl3" "openal" "gtk-layer-shell"
  "libwebp" "glfw" "lzo" "libXres" "md4c" "rtmpdump" "fftwFloat" "sndio"
  # .NET apps (osu!, Duplicati...: 111) load ICU at runtime, "Couldn't find a
  # valid ICU package"
  "icu"
  # 2026-12-04: the last ones more than one AppImage or a common stack asks for
  "json-glib" "gtksourceview5" "libmd" "libXpm" "libsndfile" "sane-backends" "pcsclite"
  "gtk4-layer-shell" "sdl3-image" "fftw" "taglib" "libusb-compat-0_1" "libopus"
  # 2026-12-07: the survey's remaining "cannot open shared object" names
  # that a nixpkgs package carries at the same SONAME (libxml2.so.2 is
  # 2.13; 2.14+ is libxml2.so.16). Qt only fills what an AppImage didn't
  # bundle: its own copies come first on LD_LIBRARY_PATH.
  "libgee" "giflib" "nettle" "openblas" "sdl3-ttf" "libssh" "libXpresent" "libXaw"
  "capstone_4" "libdvdnav" "libxcrypt" "acl" "libarchive" "libinput" "libselinux"
  "ffmpeg_7" "ffmpeg_6" "ffmpeg_4" "tk" "libxml2_13" "ncurses" "libqt5pas"
  # and the next library each of those then asked for
  "cjson" "libvpl" "openldap" "slang" "libdvdread" "geoclue2" "tcl" "fuse3" "libfontenc"
  "game-music-emu" "libopenmpt" "poppler" "soapysdr" "librsvg" "chromaprint"
  # A python3 in the FHS env's /usr/bin: AppImages that run their bundled
  # wheels on "the system Python" (Saccade) otherwise found the user's Nix
  # python on PATH, whose loader ignores the FHS ld.so cache ("libstdc++.so.6:
  # cannot open"; 2026-12-07).
  "python3"
]
# Qt 5 and 6 for AppImages that leave Qt to the system (6 in the survey).
++ (let q = p.qt6 or null; in
  if q == null then [ ] else builtins.filter (x: x != null) [ (q.qtbase or null) (q.qtdeclarative or null) (q.qtwayland or null) (q.qtwebchannel or null) (q.qtwebengine or null) ])
++ (let q = p.libsForQt5 or null; in if q == null then [ ] else builtins.filter (x: x != null) [ q.qtbase (q.qtserialport or null) ])
# KF6 Config (KDE apps packaged without it; 1 in the survey)
++ (let k = p.kdePackages or null; in if k == null || !(k ? kconfig) then [ ] else [ k.kconfig (k.kcoreaddons or k.kconfig) (k.kwidgetsaddons or k.kconfig) ])
# libgfortran.so.5 (numerical apps built with gfortran)
++ (let g = p.gfortran or null; in if g == null then [ ] else [ g.cc.lib ])
# GStreamer plugins (gst-plugins-base/good/bad; Paperboy, Portunus)
++ (let g = p.gst_all_1 or null; in if g == null then [ ] else builtins.filter (x: x != null) [ (g.gst-plugins-base or null) (g.gst-plugins-good or null) (g.gst-plugins-bad or null) ]);
in picked ++ [ (aliasSonames picked) ])
