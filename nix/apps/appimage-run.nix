# appimage-run with the libraries AppImages expect from a distro
# (appimage-libs.nix), and type 1 (ISO 9660) AppImages extracted from the
# file rather than a pipe: libarchive 3.8.10 can't detect ISO 9660 on stdin
# ("Unrecognized archive format"), so `pv "$src" | bsdtar -x -f -` left an
# empty directory and no AppRun (ImagePlay and every other type 1 image).
pkgs:
let
  orig = pkgs.appimageTools.appimage-exec;
  appimage-exec = pkgs.runCommand "appimage-exec.sh" { } ''
    mkdir -p $out/bin
    sed 's|pv "$src" \| bsdtar -x -C "$out" -f -|bsdtar -x -C "$out" -f "$src"|' \
      ${orig}/bin/appimage-exec.sh > $out/bin/appimage-exec.sh
    grep -q 'bsdtar -x -C "$out" -f "$src"' $out/bin/appimage-exec.sh
    chmod +x $out/bin/appimage-exec.sh
  '';
in
pkgs.appimage-run.override {
  extraPkgs = import ./appimage-libs.nix;
  appimageTools = pkgs.appimageTools // { inherit appimage-exec; };
}
