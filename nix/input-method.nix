self:
# Input methods (README "Input sources"): typing Chinese, Japanese, Korean
# and other languages that need more than a keyboard layout, the way macOS
# does it: sources in Settings > Keyboard > Input Sources, the Input menu in
# the menu bar, Control+Space to switch.
#
#   imports = [ hearth.nixosModules.inputMethod ];
#   hearth.inputMethod.enable = true;
#
# The engine is fcitx5 on its Wayland frontend: arbor offers
# input-method-v2 (fcitx5 grabs the keyboard and shows its candidate window
# as an input popup beside the text) and text-input-v3, which GTK 3/4, Qt 6
# and Chromium/Electron (with --enable-wayland-ime) speak natively, so no
# GTK_IM_MODULE: fcitx5's guide says to leave it unset on Wayland, where
# GTK's own text-input module places the candidates right. X11 apps
# (xwayland-satellite) get XIM through XMODIFIERS, and Qt ones the fcitx
# plugin (QT_IM_MODULES tries Wayland's text-input first, then fcitx;
# QT_IM_MODULE is for Qt 5). Tested on a headless arbor: Qt 6, GTK 4, Brave
# and an X11 Qt app with pinyin, Mozc and Hangul (2026-12-02).
#
# hearth owns the per-user side: the sources (fcitx5's profile, through its
# D-Bus controller), the switch keys (~/.config/fcitx5/config), and the
# candidate window's look, a theme it writes from its own colours and accent
# (~/.local/share/fcitx5/themes/hearth). fcitx5's own configuration tool is
# left out: it is built on KDE Frameworks (KIO, KWallet, Plasma), and
# Settings covers what it's used for.
{ config, lib, pkgs, ... }:
let
  cfg = config.hearth.inputMethod;
  fcitx = config.i18n.inputMethod.fcitx5;
  package = pkgs.qt6Packages.fcitx5-with-addons.override {
    inherit (fcitx) addons;
    withConfigtool = cfg.configTool;
  };
in
{
  options.hearth.inputMethod = {
    enable = lib.mkEnableOption "input methods (fcitx5) for Chinese, Japanese, Korean and other languages, managed from Hearth's Settings";
    addons = lib.mkOption {
      type = lib.types.listOf lib.types.package;
      default = [
        pkgs.qt6Packages.fcitx5-chinese-addons # Pinyin, Shuangpin, Wubi, Cangjie...
        pkgs.fcitx5-mozc # Japanese
        pkgs.fcitx5-hangul # Korean
      ];
      defaultText = lib.literalExpression "[ pkgs.qt6Packages.fcitx5-chinese-addons pkgs.fcitx5-mozc pkgs.fcitx5-hangul ]";
      example = lib.literalExpression "[ pkgs.fcitx5-mozc pkgs.fcitx5-rime pkgs.fcitx5-unikey ]";
      description = ''
        fcitx5 engines to install. Each one's input methods can then be added
        in Settings > Keyboard > Input Sources.
      '';
    };
    configTool = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Install fcitx5-configtool for the engines' own options (pinyin
        dictionaries, Mozc's settings). It pulls in KDE Frameworks; Hearth's
        Settings covers sources, switch keys and the look without it.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    i18n.inputMethod = {
      enable = true;
      type = "fcitx5";
      # No configtool (see above); the NixOS module's own build has it.
      package = lib.mkForce package;
      fcitx5 = {
        addons = cfg.addons;
        # No GTK_IM_MODULE / QT_IM_MODULE from the NixOS module: set below.
        waylandFrontend = true;
        # The defaults until Settings writes ~/.config/fcitx5/config (fcitx5
        # reads the first config it finds, the user's before these):
        settings.globalOptions = {
          # One input source for every window, as on a Mac (fcitx5's default
          # keeps one per window).
          Behavior.ShareInputState = "All";
          # Cloud pinyin sends what you type to an online service.
          "Behavior/DisabledAddons"."0" = "cloudpinyin";
          # Control+Space switches to the last source and back, like macOS's
          # "Select the previous input source"; Control+Alt+Space steps
          # through them ("Select next source in Input menu"). The default
          # Super+Space group key is Search's.
          "Hotkey/TriggerKeys" = { "0" = "Control+space"; "1" = "Zenkaku_Hankaku"; "2" = "Hangul"; };
          "Hotkey/EnumerateForwardKeys"."0" = "Control+Alt+space";
          "Hotkey/EnumerateGroupForwardKeys" = { };
          "Hotkey/EnumerateGroupBackwardKeys" = { };
        };
      };
    };

    environment.sessionVariables = {
      XMODIFIERS = "@im=fcitx";
      # Qt 6.7+: Wayland's text-input first (candidates placed by the
      # compositor), fcitx's plugin for X11 windows.
      QT_IM_MODULES = "wayland;fcitx";
      QT_IM_MODULE = "fcitx";
    };

    # fcitx5 as a user service of the session, so Settings can turn it off
    # and on (`input-method-off` is Settings' switch) and it comes back if
    # it crashes. It needs WAYLAND_DISPLAY and DISPLAY, which arbor imports
    # into the user manager before xdg-desktop-autostart.target.
    systemd.user.services.hearth-input-method = {
      description = "Input methods (fcitx5)";
      documentation = [ "https://github.com/benwbooth/hearth#input-sources" ];
      wantedBy = [ "xdg-desktop-autostart.target" ];
      partOf = [ "graphical-session.target" ];
      after = [ "graphical-session.target" ];
      unitConfig.ConditionPathExists = "!%h/.config/hearth/input-method-off";
      serviceConfig = {
        ExecStart = "${package}/bin/fcitx5 --replace";
        Restart = "on-failure";
        RestartSec = 2;
      };
    };
    # fcitx5's own XDG autostart entry would start a second copy: hidden by
    # an entry of the same name earlier in XDG_CONFIG_DIRS.
    environment.etc."xdg/autostart/org.fcitx.Fcitx5.desktop".text = ''
      [Desktop Entry]
      Type=Application
      Name=Fcitx 5
      Hidden=true
    '';

    # Chromium and Electron apps type through text-input-v3 only when told
    # to (hearth-launch's system rules, README "Launch rules"). Only with an
    # input method: without one the flag does nothing useful.
    environment.etc."xdg/hearth/launch/input-method.yaml".text = ''
      schema: hearth-launch/1
      rules:
        # hearth.inputMethod: Chromium/Electron type through the input
        # method (fcitx5) over Wayland's text-input-v3, which arbor speaks.
        - id: chromium-input-method
          match: { toolkit: [electron, chromium] }
          args:
            - --enable-wayland-ime
            - --wayland-text-input-version=3
    '';
  };
}
