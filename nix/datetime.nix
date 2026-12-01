self:
# Date & Time: the time zone set in Settings > Date & Time instead of in
# the system configuration (README "Date & Time"):
#
#   imports = [ hearth.nixosModules.datetime ];
#   hearth.dateTime = { enable = true; defaultTimeZone = "America/Los_Angeles"; };
#
# NixOS fixes the zone when `time.timeZone` is set (systemd-timedated then
# refuses to change it), so this leaves it unset: timedated keeps it in
# /etc/localtime, which Settings changes with `timedatectl set-timezone`
# (an administrator's password or fingerprint; polkit's own rule). The
# first time, and whenever /etc/localtime is missing, it starts as
# `defaultTimeZone`, so turning this on never leaves the machine on UTC.
{ config, lib, pkgs, ... }:
let
  cfg = config.hearth.dateTime;
in
{
  options.hearth.dateTime = {
    enable = lib.mkEnableOption "choosing the time zone in Hearth's Settings (Date & Time) instead of time.timeZone";
    defaultTimeZone = lib.mkOption {
      type = lib.types.str;
      default = "UTC";
      example = "America/Los_Angeles";
      description = "The time zone until one is chosen in Settings (an IANA name, as in /etc/zoneinfo).";
    };
  };

  config = lib.mkIf cfg.enable {
    time.timeZone = null;
    system.activationScripts.hearthTimeZone = {
      deps = [ "etc" ];
      text = ''
        # hearth.dateTime: a starting zone when there is none (or a dangling one).
        if [ ! -e /etc/localtime ]; then
          ln -sfn /etc/zoneinfo/${cfg.defaultTimeZone} /etc/localtime
        fi
      '';
    };
  };
}
