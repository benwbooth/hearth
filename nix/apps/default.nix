self:
# Hearth's changes to other people's apps, one file per app, so each fix
# has a home, a reason written next to it, and an on/off switch:
#
#   imports = [ hearth.nixosModules.apps ];
#   hearth.apps.libreoffice.enable = true;
#
# Most apps need none: Electron and Chromium-based apps (their global menu,
# Wayland, the keyring) get theirs at launch from launch/rules.yaml through
# hearth-launch, however they were installed (README "Launch rules"). These
# are the fixes a launch rule can't make.
#
# Hearth is the desktop (shell, session, apps); arbor is its window
# manager. A change belongs here when an app needs it to work right on the
# Hearth desktop (Wayland, the side area, global menu, theme), rather than
# being a personal preference of one machine.
{ ... }:
{
  imports = [
    (import ./appimage.nix self)
    (import ./craftapps.nix self)
    (import ./libreoffice.nix self)
  ];
}
