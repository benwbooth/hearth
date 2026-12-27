{
  description = "hearth: a Quickshell desktop shell for arbor";

  # /etc/nixos sets `inputs.nixpkgs.follows`, so Quickshell links the same Qt
  # as the system's Qt plugins (the xdgdesktopportal platform theme, image
  # formats); a second Qt would fail to load them.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
  inputs.quickshell-src = {
    url = "https://git.outfoxxed.me/quickshell/quickshell/archive/refs/tags/v0.3.2.tar.gz";
    flake = false;
  };

  outputs = { self, nixpkgs, quickshell-src }: let
    system = "x86_64-linux";
    pkgs = nixpkgs.legacyPackages.${system};
    lib = pkgs.lib;

    # 26.05 ships 0.3.0; 0.3.2 adds the NativeTextRendering pragma.
    quickshell = pkgs.quickshell.overrideAttrs (old: {
      version = "0.3.2";
      src = quickshell-src;
      # The shell never goes through Qt's Wayland reconnect (Quickshell's own
      # protocol objects don't survive it: it crashed in handleScreenRemoved);
      # apps it launches still get QT_WAYLAND_RECONNECT. See bin/hearth below.
      # Screencopy (screenshot editor, previews) bound a second wl_output with
      # Qt's own wrapper class; a wl_surface.enter for it crashed Qt
      # (QWaylandSurface::oldestEnteredScreen).
      patches = (old.patches or [ ]) ++ [
        ./nix/quickshell-child-reconnect.patch
        ./nix/quickshell-screencopy-output.patch
        ./nix/quickshell-toplevel-capture-gone.patch
        # An app's IconThemePath is a hicolor tree, not a flat folder:
        # canopy's tray icon came out as Quickshell's missing-icon checker.
        ./nix/quickshell-icon-theme-path.patch
      ];
    });

    # Search's indexer (nix/recoll.nix): recoll without its GUI.
    recoll = pkgs.callPackage ./nix/recoll.nix { };
    # llama.cpp for the AI hub's managed server (hearth-llama-server, helpers-rs):
    # the Vulkan build, which is in the binary cache and runs well on RDNA 3.
    llama-cpp = pkgs.llama-cpp-vulkan;

    # The helpers (helpers-rs/): one Rust multicall binary, symlinked under
    # each helper's name into share/hearth/helpers (CLAUDE.md). Its own
    # derivation from helpers-rs/ alone, so QML-only commits don't rebuild it;
    # cargo runs in the persistent /var/tmp/cargo-nix target dir (the system
    # flake exposes it to the sandbox), so a change recompiles only itself.
    helpersCargoDeps = pkgs.rustPlatform.importCargoLock { lockFile = ./helpers-rs/Cargo.lock; };
    hearth-helpers = pkgs.rustPlatform.buildRustPackage {
      pname = "hearth-helpers";
      version = "0.1.0";
      src = lib.cleanSourceWith {
        src = lib.cleanSource ./helpers-rs;
        filter = path: _type: baseNameOf path != "target";
      };
      cargoDeps = helpersCargoDeps;
      # pipewire-sys: bindgen over libpipewire's headers (pw_audio.rs).
      nativeBuildInputs = [ pkgs.rsync pkgs.mold pkgs.pkg-config pkgs.rustPlatform.bindgenHook ];
      # libvips in process (helpers/src/vips.rs): wallpaper crops, thumbnails.
      # zstd + xz: backhand (AppImages' squashfs); NixOS 26.11's cargo hook makes
      # zstd-sys use the system library.
      buildInputs = [ pkgs.pipewire pkgs.vips pkgs.glib pkgs.zstd pkgs.xz pkgs.systemd pkgs.ffmpeg-headless pkgs.tesseract pkgs.leptonica ];
      CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-C link-arg=-fuse-ld=mold";
      # hearth-kokoro loads onnxruntime at run time (the other helpers never
      # do); the path is built in, which also keeps it in the closure.
      HEARTH_ONNXRUNTIME = "${pkgs.onnxruntime}/lib/libonnxruntime.so";
      # PCI/USB names (hearth_common::hwids), as lspci/lsusb print them.
      HEARTH_HWDATA = "${pkgs.hwdata}/share/hwdata";
      # hearth-sysinfo loads the Vulkan loader itself (no vulkaninfo).
      HEARTH_VULKAN_LOADER = "${pkgs.vulkan-loader}/lib/libvulkan.so.1";
      buildPhase = ''
        runHook preBuild
        # leptonica 1.87's headers (tesseract crate): plain int for l_atomic,
        # bindgen's clang doesn't see C11 atomics (same size, same ABI).
        export BINDGEN_EXTRA_CLANG_ARGS="''${BINDGEN_EXTRA_CLANG_ARGS:-} -D__STDC_NO_ATOMICS__"
        workDir=$TMPDIR/cargo-nix
        if [ -w /var/tmp/cargo-nix ]; then workDir=/var/tmp/cargo-nix/hearth-helpers; fi
        # The store vendor copy only changes with Cargo.lock; a per-build copy
        # gets new mtimes, which would rebuild every dependency.
        sed -i "s|^directory = .*|directory = \"${helpersCargoDeps}\"|" "$NIX_BUILD_TOP/.cargo/config.toml"
        (
          # Writable by everyone: each build may run as a different nixbld user.
          umask 000
          mkdir -p "$workDir/src" "$workDir/target"
          rsync -rc --no-times --no-perms --chmod=a+rwX --delete ./ "$workDir/src/"
          export NIX_ENFORCE_PURITY=0
          cd "$workDir/src"
          # Build-script outputs another nixbld user left read-only (libz-sys
          # copies headers out of the store; fs::copy over them then fails
          # with EPERM, 2026-12-04): rerun those scripts. Writable ones owned
          # by another user: copy over themselves so this user owns them
          # (fs::copy chmods its destination). Same as graft's flake.
          for d in "$workDir"/target/*/build/*; do
            [ -d "$d/out" ] || continue
            if [ -n "$(find "$d/out" -type f ! -writable -print -quit 2>/dev/null)" ]; then
              rm -rf "$d" "$(dirname "$(dirname "$d")")/.fingerprint/$(basename "$d")"
            fi
          done
          find "$workDir"/target -path '*/build/*/out/*' -type f ! -user "$(id -u)" -print0 2>/dev/null |
            while IFS= read -r -d "" f; do
              cp -p "$f" "$f.own" 2>/dev/null && mv -f "$f.own" "$f" || rm -f "$f.own"
            done
          find "$workDir"/target -path '*/build/*/out/*' -type f -user "$(id -u)" ! -perm -u+w \
            -exec chmod a+rwX {} + 2>/dev/null || true
          CARGO_HOME="$NIX_BUILD_TOP/.cargo" CARGO_TARGET_DIR="$workDir/target" \
            cargo build --release --offline --locked -j "$NIX_BUILD_CORES"
          find "$workDir/target" -mindepth 1 -user "$(id -u)" ! -perm -o+w -exec chmod a+rwX {} + 2>/dev/null || true
        )
        install -Dm755 "$workDir/target/release/hearth-helpers" target/hearth-helpers
        runHook postBuild
      '';
      installPhase = ''
        runHook preInstall
        install -Dm755 target/hearth-helpers $out/bin/hearth-helpers
        # One link per helper name, for hearth's helpers/ dir.
        mkdir -p $out/share/hearth-helpers
        for n in $($out/bin/hearth-helpers --list); do
          ln -s $out/bin/hearth-helpers $out/share/hearth-helpers/$n
        done
        runHook postInstall
      '';
      doCheck = false;
    };

    # Everything the shell's widgets shell out to.
    runtimeDeps = with pkgs; [
      quickshell
      wl-clipboard   # satty's copy-command (nix/home.nix); hearth itself copies in process
      libnotify xdg-utils   # libnotify: notify-send for your own shortcut commands
      wlogout satty
      pipewire wireplumber
      systemd procps coreutils gnugrep gawk util-linux iproute2
      tesseract # hearth_ocr_menu: popups no accessibility tree shows (Qt Quick menus), read off the screen
      # Portal backend (hearth-portal, helpers-rs): `gio mime` / `gio launch`
      # for the mail app (dconf is read and written in process; dconf-service
      # comes with programs.dconf).
      glib
      # Wallpaper engine (hearth-wallpaper, helpers-rs, desktop/Background.qml):
      # Wallpaper Engine projects, macOS .heic dynamic desktops, video
      # posters, Shadertoy compiles (qsb). (HEIC frames, API keys: in process.)
      linux-wallpaperengine ffmpeg-headless
      kdePackages.qtshadertools
      # Search (hearth-search (helpers-rs), hearth-indexer): the index. (The
      # calculator, conversions and previews run in process.)
      recoll
      # Voice assistant (hearth-voice, hearth-kokoro (helpers-rs)): spoken replies, the
      # listening sounds
      # come from sound-theme-freedesktop (HEARTH_SOUND_DIR below).
      piper-tts
      espeak-ng # hearth-kokoro: pronunciation (IPA) for Kokoro
      llama-cpp
      # About This Computer (hearth-sysinfo, helpers-rs).
      usbutils vulkan-tools
      # Bluetooth settings (bar/indicators/Bluetooth.qml), in tessera.
      bluetuith
      # Cloud drives (hearth-rclone, helpers-rs, Settings > Accounts).
      rclone
    ];

    # QtMultimedia for video wallpapers. (Kirigami and the org.kde.desktop
    # Controls style left with Plasma's `kde` platform theme, 2026-11-23.)
    qmlPath = lib.makeSearchPath "lib/qt-6/qml" [ pkgs.kdePackages.qtmultimedia ];
    # QtMultimedia's FFmpeg backend (video wallpapers, VA-API decoding).
    pluginPath = "${pkgs.kdePackages.qtmultimedia}/lib/qt-6/plugins";
    # GNOME's light/dark wallpaper pairs, listed under Dynamic.
    backgroundDirs = "${pkgs.gnome-backgrounds}/share/gnome-background-properties";

    # Inter: the shell font when Apple's SF Pro isn't installed (SF Pro is
    # Apple-licensed, so never shipped). Theme.qml loads it from here with a
    # FontLoader, so it works without a system-wide install.
    fontDir = "${pkgs.inter}/share/fonts/truetype";

    # Global menus for plain GtkMenuBars (README "Global menu").
    appmenu-gtk-module = pkgs.callPackage ./nix/appmenu-gtk-module.nix { };
    # GTK 2 only while nixpkgs still builds it: NixOS 26.11 marks gtk2 broken
    # (removal by 27.05), so there are no GTK 2 apps to give menus to.
    withGtk2 = !(pkgs.gtk2.meta.broken or false);
    appmenu-gtk2-module = pkgs.callPackage ./nix/appmenu-gtk-module.nix { gtk = pkgs.gtk2; gtkVersion = "2"; };
    # Global menus for Java Swing apps (README "Global menu"): the AT-SPI
    # bridge JAVA_TOOL_OPTIONS (arbor/config.kdl) loads into every JVM.
    java-atk-wrapper = pkgs.callPackage ./nix/java-atk-wrapper.nix { };

    # Settings > Accounts > Cloud Drives: each kind's logo (Papirus's app
    # icons, Simple Icons (CC0) for the rest; shell/popups/settings/
    # CloudIcons.js lists them), built here so neither set is copied in.
    simpleIcons = pkgs.fetchzip {
      url = "https://registry.npmjs.org/simple-icons/-/simple-icons-16.38.1.tgz";
      hash = "sha256-lgGCUbWHukYDvxqXnZQNoeKpRu/sSGpGfP7L4sEQ0mM=";
    };
    cloudIcons = pkgs.runCommand "hearth-cloud-icons" { nativeBuildInputs = [ pkgs.python3 ]; } ''
      python3 ${./nix/cloud-icons.py} ${./shell/popups/settings/CloudIcons.js} \
        ${pkgs.papirus-icon-theme}/share/icons/Papirus/64x64/apps ${simpleIcons} $out
    '';

    # Shown in About This Computer: the commit this build came from.
    # Without menu-survey/ (the global-menu survey's tooling and data, never
    # part of the shell): a commit that only touches it builds the same
    # package, so devloop neither smoke-tests nor restarts the live shell.
    hearthSrc = lib.cleanSourceWith {
      src = lib.cleanSource ./.;
      filter = path: _type: !(lib.hasPrefix (toString ./menu-survey) path)
        && !(lib.hasPrefix (toString ./helpers-rs) path);
    };
    # Named after the sources' content, not the commit: the same shell keeps
    # the same id (and package) across survey-only commits.
    hearthVersion = "0.1.0 (${builtins.substring 11 8 (toString hearthSrc)})";

    hearth = pkgs.stdenvNoCC.mkDerivation {
      pname = "hearth";
      version = "0.1.0";
      src = hearthSrc;
      nativeBuildInputs = [ pkgs.makeWrapper ];
      installPhase = ''
        runHook preInstall
        mkdir -p $out/share/hearth $out/bin
        # arbor/: the arbor config devloop installs live into
        # ~/.config/hearth/arbor/ with each new hearth (no nixos-rebuild).
        cp -r shell wlogout arbor menus launch $out/share/hearth/
        # Built-in user pictures (avatars/CREDITS.md), for Settings > Users &
        # Accounts and the login screen: $out/share/hearth/avatars.
        cp -r avatars $out/share/hearth/
        # hearth Settings and About This Computer as apps (Dock, Search,
        # Launchpad), replacing KDE's System Settings and Info Center.
        mkdir -p $out/share/applications
        cp applications/*.desktop $out/share/applications/
        # The helpers (helpers-rs/), each a link to the one Rust binary.
        mkdir -p $out/share/hearth/helpers
        for l in ${hearth-helpers}/share/hearth-helpers/*; do
          ln -sfn ${hearth-helpers}/bin/hearth-helpers $out/share/hearth/helpers/"$(basename "$l")"
        done
        # hearth-launch: apps started with their launch rules (launch/,
        # README "Launch rules"), on a stable path for the desktop entries
        # it writes: libdbusmenu for Electron's native menu bar, unsquashfs to
        # look inside AppImages.
        makeWrapper $out/share/hearth/helpers/hearth-launch $out/bin/hearth-launch \
          --set-default HEARTH_LIBDBUSMENU ${pkgs.libdbusmenu}/lib
        # hearth-open: xdg-open and open in process (default apps, desktop
        # entries and so launch rules).
        makeWrapper $out/share/hearth/helpers/hearth-open $out/bin/hearth-open
        # Apps launched from the dock inherit the bar's working directory;
        # start in $HOME so a bar run from a since-deleted directory doesn't
        # hand every app a dangling cwd.
        mkdir -p $out/libexec
        # HEARTH_SHELL_DIR: run another copy of shell/ (devloop's fast path:
        # a commit that only changes QML runs this package on that commit's
        # shell/, with no package build).
        makeWrapper ${quickshell}/bin/quickshell $out/libexec/hearth-shell \
          --run 'cd "$HOME"' \
          --run 'if [ -n "''${QT_WAYLAND_RECONNECT+x}" ]; then export QS_CHILD_QT_WAYLAND_RECONNECT="$QT_WAYLAND_RECONNECT"; unset QT_WAYLAND_RECONNECT; fi' \
          --add-flags "-p \"\''${HEARTH_SHELL_DIR:-$out/share/hearth/shell}\"" \
          --prefix PATH : ${lib.makeBinPath runtimeDeps}:$out/share/hearth/helpers \
          --prefix QML_IMPORT_PATH : ${qmlPath} \
          --prefix QT_PLUGIN_PATH : ${pluginPath} \
          --set-default HEARTH_BACKGROUND_DIRS ${backgroundDirs} \
          --set-default HEARTH_AVATAR_DIR $out/share/hearth/avatars \
          --set-default HEARTH_FONT_DIR ${fontDir} \
          --set-default HEARTH_CLOUD_ICONS ${cloudIcons} \
          --set-default HEARTH_VERSION "${hearthVersion}" \
          --set-default HEARTH_EMOJI_TEST ${pkgs.unicode-emoji}/share/unicode/emoji/emoji-test.txt \
          --set-default HEARTH_EMOJI_NAMES ${pkgs.cldr-annotations}/share/unicode/cldr/common/annotations/en.xml \
          --set-default HEARTH_SOUND_DIR ${pkgs.sound-theme-freedesktop}/share/sounds/freedesktop/stereo \
          --set-default HEARTH_XKB_RULES ${pkgs.xkeyboard_config}/share/X11/xkb/rules/evdev.lst \
          --set-default HEARTH_ATSPI_TYPELIB ${pkgs.at-spi2-core}/lib/girepository-1.0:${pkgs.gobject-introspection}/lib/girepository-1.0
        # hearth runs the shell and starts it again when arbor restarts in
        # place (`arbor msg action reload-binary`, or after a crash): the shell
        # quits with 75 when arbor's event stream drops (ArborBackend.qml), or
        # Qt ends it with 255 when the Wayland connection breaks (it never
        # reconnects: the patch above). At most 5 restarts a minute.
        cat > $out/bin/hearth <<EOF
        #!${pkgs.bash}/bin/bash
        export HEARTH_RESTARTER=1
        child=
        recent=()
        # Why the shell (re)starts, for its "Hearth restarted" notification
        # (popups/RestartNotice.qml reads and removes restart-reason): an
        # update (devloop writes "update" before swapping builds), a crash
        # (the last launcher never stopped cleanly: "running" is left from
        # this same arbor session), or nothing at login.
        rdir="\''${XDG_RUNTIME_DIR:-/run/user/\$(id -u)}/hearth"
        mkdir -p "\$rdir"
        sess="\''${ARBOR_SOCKET:-\''${WAYLAND_DISPLAY:-}}"
        # One hearth per Wayland display (two meant two menu bars, two docks
        # and two of every popup, 2026-12-01). Key the lock on WAYLAND_DISPLAY
        # rather than ARBOR_SOCKET: ARBOR_SOCKET embeds arbor's PID, so if
        # arbor crashes and restarts on the same WAYLAND_DISPLAY (wayland-1),
        # a surviving devloop-hearth with the old ARBOR_SOCKET would otherwise
        # lock a different file and spawn a second bar (2026-12-27).
        # The shell and what it starts don't inherit fd 9. A second one:
        # - arbor's login fallback (HEARTH_FALLBACK=1, arbor/config.kdl)
        #   leaves the running hearth alone and exits;
        # - any other (devloop's, a manual start) replaces it: TERM, then up
        #   to 10 s for it to let go. devloop stops its old one first anyway.
        lock_key="\''${WAYLAND_DISPLAY:-\''${ARBOR_SOCKET:-}}"
        lockf="\$rdir/launcher-\$(printf '%s' "\$lock_key" | ${pkgs.coreutils}/bin/tr -c 'A-Za-z0-9._-' _).lock"
        exec 9>>"\$lockf"
        if ! ${pkgs.util-linux}/bin/flock -n 9; then
          if [ -n "\''${HEARTH_FALLBACK:-}" ]; then
            echo "hearth: already running in this session; the fallback isn't needed" >&2
            exit 0
          fi
          old=\$(cat "\$lockf.pid" 2>/dev/null)
          echo "hearth: replacing the one already running in this session (pid \$old)" >&2
          [ -n "\$old" ] && kill -TERM "\$old" 2>/dev/null
          if ! ${pkgs.util-linux}/bin/flock -w 10 9; then
            echo "hearth: the running one didn't stop; not starting another" >&2
            exit 1
          fi
        fi
        echo \$\$ >"\$lockf.pid"
        if [ -e "\$rdir/running" ]; then
          if [ "\$(cat "\$rdir/running")" = "\$sess" ]; then
            [ -e "\$rdir/restart-reason" ] || printf 'crash\\nIt stopped unexpectedly and was started again.\\n' >"\$rdir/restart-reason"
          else
            rm -f "\$rdir/restart-reason"
          fi
        fi
        printf '%s\\n' "\$sess" >"\$rdir/running"
        # Asked to stop: TERM the shell, KILL it if it hasn't gone in 4 s.
        # devloop KILLs this wrapper after 5 s, which would orphan a
        # lingering shell; one still holding the session lock then refused
        # the next hearth's lock (2026-11-21).
        # Each shell runs in its own process group (setsid), and when it ends
        # however it ends, so does the group: its long-lived helpers
        # (udisksctl/nmcli monitor, hearth-badges, hearth-accounts, ...) never
        # notice a dead parent and piled up by the hundred (2026-11-23). Apps
        # aren't in the group: the dock starts them with systemd-run and
        # execDetached gives each its own session.
        reap() {
          [ -n "\$child" ] || return 0
          kill -TERM -- "-\$child" 2>/dev/null || return 0
          for _ in \$(seq 20); do kill -0 -- "-\$child" 2>/dev/null || return 0; sleep 0.1; done
          kill -KILL -- "-\$child" 2>/dev/null
        }
        stop() {
          if [ -n "\$child" ]; then
            # The whole group at once: devloop KILLs this wrapper after 5 s.
            kill -TERM -- "-\$child" 2>/dev/null
            for _ in \$(seq 40); do kill -0 -- "-\$child" 2>/dev/null || break; sleep 0.1; done
            kill -KILL -- "-\$child" 2>/dev/null
            wait "\$child"
          fi
          rm -f "\$rdir/running"
          exit 143
        }
        trap stop TERM INT HUP
        while :; do
          ${pkgs.util-linux}/bin/setsid $out/libexec/hearth-shell "\$@" 9>&- &
          child=\$!
          wait "\$child"; rc=\$?
          reap
          case \$rc in 75|255) ;; *) exit "\$rc" ;; esac
          now=\$(date +%s); keep=()
          for t in "\''${recent[@]}"; do (( now - t < 60 )) && keep+=("\$t"); done
          recent=("\''${keep[@]}" "\$now")
          (( \''${#recent[@]} > 5 )) && { echo "hearth: the shell keeps ending; giving up" >&2; exit "\$rc"; }
          if [ "\$rc" = 75 ]; then echo "hearth: the shell asked to be restarted (exit 75); starting it again" >&2
          else echo "hearth: arbor restarted (exit \$rc); starting the shell again" >&2
            # 75 follows arbor's own restart (it says so itself); 255 is the
            # shell losing its display connection: a crash.
            printf 'crash\\nIt lost its connection to the display (exit %s) and was started again.\\n' "\$rc" >"\$rdir/restart-reason"
          fi
          sleep 0.3
        done
        EOF
        chmod +x $out/bin/hearth
        # Talk to the running hearth whichever build started it: quickshell
        # matches instances by config path, so after a rebuild (or a bar
        # started from another build) `-p` finds nothing and every keybind
        # through hearth-ipc silently fails. Pick the newest hearth by pid.
        cat > $out/bin/hearth-ipc <<EOF
        #!${pkgs.runtimeShell}
        # The newest running instance of an installed hearth (or devloop's
        # fast-path copy: a package's hearth on a commit's shell/ in
        # ~/.local/state/devloop/hearth/fast/<rev>, which every shortcut
        # missed after a login, 2026-12-01), as Quickshell lists them: only
        # real shell instances (not Quickshell's own helper process, which
        # has the same command line and is always newer) and
        # only this login's runtime dir (not smoke tests or nested test
        # sessions, which run with their own). A test shell that shares the
        # runtime dir anyway (HEARTH_SESSION_DRYRUN=1, or another Wayland
        # display) is skipped: it took Super+L and every shortcut once.
        # When no shell is on our WAYLAND_DISPLAY, the newest non-test one is
        # used: apps started as user services get the user manager's
        # WAYLAND_DISPLAY, which a test session had once left pointing at its
        # own display (the Settings app then never opened).
        pid="" any=""
        for p in \$(${quickshell}/bin/quickshell list --all --json 2>/dev/null | ${pkgs.jq}/bin/jq -r '[.[] | select(.config_path | test("(^/nix/store/[^/]*-hearth-[^/]*/share/hearth/shell|/devloop/hearth/fast/[^/]*/shell)/shell.qml\$"))] | sort_by(.launch_time) | reverse | .[].pid'); do
          env=\$(tr '\\0' '\\n' < /proc/\$p/environ 2>/dev/null) || continue
          case "\$env" in *HEARTH_SESSION_DRYRUN=1*) continue ;; esac
          [ -z "\$any" ] && any=\$p
          if [ -n "\$WAYLAND_DISPLAY" ] && ! printf '%s\\n' "\$env" | grep -qx "WAYLAND_DISPLAY=\$WAYLAND_DISPLAY"; then continue; fi
          pid=\$p; break
        done
        [ -z "\$pid" ] && pid=\$any
        if [ -n "\$pid" ]; then exec ${quickshell}/bin/quickshell ipc --pid "\$pid" "\$@"; fi
        exec ${quickshell}/bin/quickshell ipc -p $out/share/hearth/shell "\$@"
        EOF
        chmod +x $out/bin/hearth-ipc
        # The login screen (README "Login screen", nix/greeter.nix): the
        # greeter config of the same shell, run by greetd's arbor.
        makeWrapper ${quickshell}/bin/quickshell $out/bin/hearth-greeter \
          --add-flags "-p $out/share/hearth/shell/greeter.qml" \
          --prefix PATH : ${lib.makeBinPath runtimeDeps}:$out/share/hearth/helpers \
          --prefix QML_IMPORT_PATH : ${qmlPath} \
          --prefix QT_PLUGIN_PATH : ${pluginPath} \
          --set HEARTH_GREETER 1 \
          --set-default HEARTH_AVATAR_DIR $out/share/hearth/avatars \
          --set-default QT_QPA_PLATFORM wayland \
          --set-default HEARTH_FONT_DIR ${fontDir} \
          --set-default HEARTH_XKB_RULES ${pkgs.xkeyboard_config}/share/X11/xkb/rules/evdev.lst
        # Search's indexer and the AI hub's llama.cpp server, for the
        # systemd user units in nixosModules.ai; hearth-askpass, the system's
        # SUDO_ASKPASS / SSH_ASKPASS (hearth's password dialog).
        # hearth-appmenu: arbor starts its registrar first in a session (--registrar-only).
        # hearth-ai for model units' `ExecStartPre=hearth-ai --make-room %n`.
        for t in hearth-indexer hearth-llama-server hearth-accounts hearth-portal hearth-askpass hearth-appmenu hearth-ai; do
          makeWrapper $out/share/hearth/helpers/$t $out/bin/$t \
            --prefix PATH : ${lib.makeBinPath runtimeDeps}:$out/share/hearth/helpers
        done
        # Accounts (Settings > Accounts): the service apps ask for passwords
        # and sign-in tokens, started on demand by the session bus.
        mkdir -p $out/share/dbus-1/services
        cat > $out/share/dbus-1/services/io.github.benwbooth.Accounts.service <<EOF
        [D-BUS Service]
        Name=io.github.benwbooth.Accounts
        Exec=$out/bin/hearth-accounts serve
        EOF
        # hearth's desktop portal backend (hearth-portal, helpers-rs): colour
        # scheme, notifications, permissions, Open With, print, web apps,
        # email. xdg-desktop-portal starts it on demand; route interfaces to
        # it with xdg.portal.config.<desktop> = { default = [ "hearth" ]; }
        # and add hearth to xdg.portal.extraPortals.
        cat > $out/share/dbus-1/services/org.freedesktop.impl.portal.desktop.hearth.service <<EOF
        [D-BUS Service]
        Name=org.freedesktop.impl.portal.desktop.hearth
        Exec=$out/bin/hearth-portal serve
        EOF
        mkdir -p $out/share/xdg-desktop-portal/portals
        cat > $out/share/xdg-desktop-portal/portals/hearth.portal <<EOF
        [portal]
        DBusName=org.freedesktop.impl.portal.desktop.hearth
        Interfaces=org.freedesktop.impl.portal.Settings;org.freedesktop.impl.portal.Notification;org.freedesktop.impl.portal.Lockdown;org.freedesktop.impl.portal.Account;org.freedesktop.impl.portal.Access;org.freedesktop.impl.portal.AppChooser;org.freedesktop.impl.portal.DynamicLauncher;org.freedesktop.impl.portal.Email;org.freedesktop.impl.portal.Print;
        EOF
        # From a text console when the lock screen is stuck (README: Lock screen).
        ln -s $out/share/hearth/helpers/hearth-recover-lock $out/bin/hearth-recover-lock
        # GTK_MODULES=appmenu-gtk-module (arbor/config.kdl) finds it through
        # GTK_PATH's /run/current-system/sw/lib/gtk-3.0 with hearth installed.
        mkdir -p $out/lib/gtk-3.0/modules
        ln -s ${appmenu-gtk-module}/lib/gtk-3.0/modules/libappmenu-gtk-module.so $out/lib/gtk-3.0/modules/
        # The same for GTK 2 apps (same module name, GTK 2's own folder).
        mkdir -p $out/lib/gtk-2.0/modules
        ${pkgs.lib.optionalString withGtk2 "ln -s ${appmenu-gtk2-module}/lib/gtk-2.0/modules/libappmenu-gtk-module.so $out/lib/gtk-2.0/modules/"}
        # GTK 2 has no built-in accessibility: GTK_MODULES' gail (in each
        # app's own GTK 2) and atk-bridge (here) put its windows on AT-SPI.
        ln -s ${pkgs.at-spi2-core}/lib/gtk-2.0/modules/libatk-bridge.so $out/lib/gtk-2.0/modules/
        # JAVA_TOOL_OPTIONS (arbor/config.kdl) loads the Java accessibility
        # bridge from /run/current-system/sw/lib/java-atk-wrapper.
        ln -s ${java-atk-wrapper}/lib/java-atk-wrapper $out/lib/java-atk-wrapper
        runHook postInstall
      '';
      meta.mainProgram = "hearth";
    };

    # Boot visuals ("Boot" in README.md): Plymouth splash and
    # GRUB menu themes, plus a VM test that screenshots both.
    boot = import ./boot { inherit pkgs; };
  in {
    packages.${system} = {
      default = hearth;
      inherit hearth hearth-helpers quickshell appmenu-gtk-module java-atk-wrapper recoll;
      inherit (boot) plymouth-theme-hearth grub-theme-hearth;
      boot-screenshots = import ./boot/vm-test.nix { inherit pkgs; module = self.nixosModules.boot; };
    } // pkgs.lib.optionalAttrs withGtk2 { inherit appmenu-gtk2-module; };

    # The login screen (README "Login screen"): greetd + arbor + hearth-greeter.
    nixosModules.greeter = import ./nix/greeter.nix self;
    # The global menu's system side (README "Global menu"): the
    # accessibility bus, the Flatpak guard for the Java bridge.
    nixosModules.global-menu = import ./nix/global-menu.nix self;
    # For app wrappers: Electron builds the accessibility tree hearth's
    # global menu reads (menus it doesn't export) only with these flags.
    lib.globalMenu.electronFlags = [ "--force-renderer-accessibility=basic" ];
    # Search's indexer and the AI hub's llama.cpp server as user units
    # (README "Search", "AI").
    nixosModules.ai = import ./nix/ai.nix self;
    # Apps start once hearth's tray, notifications and global menu are up.
    nixosModules.session = import ./nix/session.nix self;
    # The boot menu and splash (README "Boot").
    nixosModules.boot = import ./nix/boot.nix self;
    # Hearth's changes to other apps, one file per app (nix/apps).
    nixosModules.apps = import ./nix/apps self;
    # The portal table: hearth's backend, arbor's, a file chooser, oo7's.
    nixosModules.portal = import ./nix/portal.nix self;
    # The oo7 keyring, gcr's SSH agent and hearth's password dialogs.
    nixosModules.keyring = import ./nix/keyring.nix self;
    # The Hearth look for Qt, GTK and Flatpak apps.
    nixosModules.appearance = import ./nix/appearance.nix self;
    # The time zone from Settings > Date & Time (README "Date & Time").
    nixosModules.datetime = import ./nix/datetime.nix self;
    # Input methods (fcitx5) for Chinese, Japanese, Korean... (README
    # "Input sources").
    nixosModules.inputMethod = import ./nix/input-method.nix self;
    # Per-user glue (home-manager): arbor's config include, satty,
    # hyprlock, the GTK font.
    homeManagerModules.default = import ./nix/home.nix self;

    # `nix develop`, then `quickshell -p shell` runs straight from the
    # checkout and hot-reloads on every save.
    devShells.${system}.default = pkgs.mkShell {
      packages = runtimeDeps ++ [ pkgs.kdePackages.qtdeclarative pkgs.cargo pkgs.rustc pkgs.jq ];
      # scripts/build-helpers.sh: what hearth-helpers' own build needs
      # (pkg-config + libclang for pipewire-sys).
      inputsFrom = [ hearth-helpers ];
      shellHook = ''
        # The Rust helpers: scripts/build-helpers.sh builds and links them.
        export PATH="$PWD/helpers-rs/target/links:$PATH"
        export BINDGEN_EXTRA_CLANG_ARGS="''${BINDGEN_EXTRA_CLANG_ARGS:-} -D__STDC_NO_ATOMICS__"
        export HEARTH_HWDATA=${pkgs.hwdata}/share/hwdata
        export HEARTH_VULKAN_LOADER=${pkgs.vulkan-loader}/lib/libvulkan.so.1
        export HEARTH_FONT_DIR=''${HEARTH_FONT_DIR:-${fontDir}}
        export QML_IMPORT_PATH=${qmlPath}''${QML_IMPORT_PATH:+:$QML_IMPORT_PATH}
        export QT_PLUGIN_PATH=${pluginPath}''${QT_PLUGIN_PATH:+:$QT_PLUGIN_PATH}
        export HEARTH_BACKGROUND_DIRS=''${HEARTH_BACKGROUND_DIRS:-${backgroundDirs}}
      '';
    };
  };
}
