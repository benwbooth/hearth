# appimage-run with the libraries AppImages expect from a distro
# (appimage-libs.nix), and two fixes to its appimage-exec.sh:
#
# - type 1 (ISO 9660) AppImages extracted from the file rather than a pipe:
#   libarchive 3.8.10 can't detect ISO 9660 on stdin ("Unrecognized archive
#   format"), so `pv "$src" | bsdtar -x -f -` left an empty directory and no
#   AppRun (ImagePlay and every other type 1 image).
# - AppImages whose runtime lacks the "AI\x02" marker (Feather Wallet's and
#   others' static runtimes) but carry a squashfs image right after the ELF
#   runtime are opened as type 2 instead of "Not an AppImage file".
pkgs:
let
  orig = pkgs.appimageTools.appimage-exec;
  appimage-exec = pkgs.runCommand "appimage-exec.sh" { } ''
    mkdir -p $out/bin
    cp ${orig}/bin/appimage-exec.sh $out/bin/appimage-exec.sh
    chmod +w $out/bin/appimage-exec.sh
    substituteInPlace $out/bin/appimage-exec.sh \
      --replace-fail 'pv "$src" | bsdtar -x -C "$out" -f -' 'bsdtar -x -C "$out" -f "$src"' \
      --replace-fail '  # check AppImage signature' '  # No "AI" marker, but squashfs right after the ELF runtime: type 2.
      if [ "$appimageSignature" != "4149" ]; then
        local sqoff
        sqoff=$(LC_ALL=C readelf -h "$src" | awk '"'"'NR==13{e_shoff=$5} NR==18{e_shentsize=$5} NR==19{e_shnum=$5} END{print e_shoff+e_shentsize*e_shnum}'"'"')
        if [ "$(dd if="$src" bs=1 skip="$sqoff" count=4 status=none 2>/dev/null)" = hsqs ]; then
          appimageSignature=4149
          appimageType=02
        fi
      fi

      # check AppImage signature'
    chmod +x $out/bin/appimage-exec.sh
  '';
in
pkgs.appimage-run.override {
  extraPkgs = import ./appimage-libs.nix;
  appimageTools = pkgs.appimageTools // { inherit appimage-exec; };
}
