# Boots an EFI VM (OVMF -> GRUB -> Plymouth) with hearth's boot themes and
# saves screenshots of the GRUB menu, the boot splash and the password
# prompt to $out. `nix build .#boot-screenshots`.
# Nothing here touches the host's bootloader.
# xres/yres: the monitor's preferred mode (default the LG's 5120x2160; this
# machine's firmware only gets 3440x1440 from it, see README "Boot").
# pictureMenu: hearth.boot.pictureMenu (the antialiased picture menu).
# menuShown: the menu shows with its countdown instead of hidden (then
# grub-hidden.png is the menu before any key).
{ pkgs, module, xres ? 5120, yres ? 2160, pictureMenu ? false, menuShown ? false }:
pkgs.testers.runNixOSTest {
  name = "hearth-boot-screenshots";
  nodes.machine = { pkgs, lib, ... }: {
    imports = [ module ];
    hearth.boot.enable = true;
    hearth.boot.pictureMenu = pictureMenu;
    virtualisation = {
      useBootLoader = true;
      useEFIBoot = true;
      memorySize = 2048;
      # The LG's 5120x2160 as the monitor's preferred mode (EDID), so OVMF
      # offers it and GRUB's own "auto" would fall back to 800x600 as on the
      # real machine; select-mode.cfg has to find 5120x2160 itself.
      qemu.options = [ "-vga none" "-device VGA,edid=on,xres=${toString xres},yres=${toString yres},vgamem_mb=256" ];
    };
    boot.loader.efi.canTouchEfiVariables = false;
    boot.loader.timeout = lib.mkForce 60;
    boot.loader.grub.timeoutStyle = lib.mkIf menuShown (lib.mkForce "menu");
    boot.loader.grub = {
      enable = true;
      efiSupport = true;
      efiInstallAsRemovable = true;
      # Fake entries so the icon row shows what the real machine has.
      extraEntries = ''
        menuentry "Windows Boot Manager" --class windows --class os {
          echo "fake"
        }
        menuentry "UEFI Firmware Settings" --class efi {
          fwsetup
        }
      '';
    };
    boot.initrd.systemd.enable = true;
    boot.initrd.kernelModules = [ "bochs" ];
    # The test VM has a serial console (the real machine has none); without
    # this plymouth falls back to text on every console.
    boot.kernelParams = [ "quiet" "splash" "vt.global_cursor_default=0" "plymouth.ignore-serial-consoles" ];
    # Keep tty1 free for the password prompt test after boot.
    systemd.services."getty@tty1".enable = false;
    systemd.services."autovt@tty1".enable = false;
  };

  testScript = ''
    import time
    machine.start()
    # OVMF, then GRUB, which waits with the menu hidden (the splash only).
    time.sleep(12)
    machine.screenshot("grub-hidden")
    # Esc brings the menu up.
    machine.send_key("esc")
    time.sleep(2)
    machine.screenshot("grub-menu")
    machine.send_key("down")
    time.sleep(1)
    machine.screenshot("grub-windows-selected")
    # All Configurations (the last entry) and back out of it with Esc.
    machine.send_key("down")
    time.sleep(0.5)
    machine.send_key("down")
    time.sleep(1)
    machine.screenshot("grub-submenu-selected")
    machine.send_key("ret")
    time.sleep(2)
    machine.screenshot("grub-all-configurations")
    machine.send_key("esc")
    time.sleep(2)
    machine.screenshot("grub-back")
    for _ in range(3):
        machine.send_key("up")
        time.sleep(0.5)
    time.sleep(1)
    machine.send_key("ret")
    for i in range(16):
        time.sleep(0.5)
        machine.screenshot(f"splash-{i:02d}")
    machine.wait_for_unit("multi-user.target")

    # Password prompt: start a fresh plymouthd on tty1 and ask.
    machine.succeed("chvt 1")
    print(machine.succeed("cat /proc/cmdline; ls -l /dev/dri; journalctl -b -o cat | grep -i plymouth | head -40"))
    machine.succeed("plymouthd --mode=boot --tty=tty1 --pid-file=/run/plymouth-test.pid --debug --debug-file=/tmp/plymouth-debug.log >/dev/null 2>&1")
    machine.succeed("plymouth show-splash")
    time.sleep(2)
    machine.screenshot("splash-running")
    # Esc twice: plymouth's details view and back, which redraws the whole
    # screen, as a display being added does on the real machine (amdgpu,
    # then the iGPU). Sprites that never moved are drawn only then.
    machine.send_key("esc")
    time.sleep(1)
    machine.send_key("esc")
    time.sleep(1)
    machine.screenshot("splash-redrawn")
    machine.succeed("(plymouth ask-for-password --prompt='Please enter passphrase for disk cryptroot' > /tmp/pw &) ")
    time.sleep(2)
    machine.screenshot("password-empty")
    machine.send_chars("hunter2")
    time.sleep(1)
    machine.screenshot("password-typed")
    machine.send_key("ret")
    time.sleep(1)
    machine.screenshot("after-password")
    machine.succeed("plymouth quit")

    # The shutdown screen (logo only, no bar): nothing in the corners.
    machine.wait_until_fails("plymouth --ping")
    machine.succeed("plymouthd --mode=shutdown --tty=tty1 --pid-file=/run/plymouth-test2.pid")
    machine.wait_until_succeeds("plymouth --ping")
    machine.succeed("plymouth show-splash")
    time.sleep(2)
    machine.screenshot("shutdown-splash")
    machine.succeed("plymouth quit")
    print(machine.execute("grep -iv 'ply-terminal\\|keyboard' /tmp/plymouth-debug.log | head -150")[1])
  '';
}
