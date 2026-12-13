#include "ben_common.hpp"

ben::String cli__VERSION() {
  BEN_TRACE_FN("cli__VERSION", "src/cli.ben", 16);
  BEN_TRACE_LINE(17);
  return ben::String("0.1.0");
}

ben::String cli__usage_text() {
  BEN_TRACE_FN("cli__usage_text", "src/cli.ben", 19);
  BEN_TRACE_LINE(20);
  auto u = (ben::String("Hearth Desktop Shell (hearth ") + ben::to_str(cli__VERSION()) + ben::String(", BenLang / BenUI)\n\n"));
  BEN_TRACE_LINE(21);
  u += ben::String("Usage:\n");
  BEN_TRACE_LINE(22);
  u += ben::String("  hearth [OPTIONS]\n");
  BEN_TRACE_LINE(23);
  u += ben::String("  hearth ipc call <target> <method> [args...]\n");
  BEN_TRACE_LINE(24);
  u += ben::String("  hearth-helpers [--list | <helper-name> [args...]]\n");
  BEN_TRACE_LINE(25);
  u += ben::String("  hearth-ai [--state | --make-room <UNIT|BYTES>]\n");
  BEN_TRACE_LINE(26);
  u += ben::String("  hearth-clipboard [--help | --list | copy | paste]\n");
  BEN_TRACE_LINE(27);
  u += ben::String("  hearth-open [--version | --help | <path-or-url>]\n");
  BEN_TRACE_LINE(28);
  u += ben::String("  hearth --greeter [--help]\n\n");
  BEN_TRACE_LINE(29);
  u += ben::String("Shell Options:\n");
  BEN_TRACE_LINE(30);
  u += ben::String("  -h, --help          Show this help message and exit\n");
  BEN_TRACE_LINE(31);
  u += ben::String("  -V, --version       Show version information and exit\n");
  BEN_TRACE_LINE(32);
  u += ben::String("  --greeter           Start in greetd Greeter login screen mode\n");
  BEN_TRACE_LINE(33);
  u += ben::String("  --bar               Open real zwlr_layer_shell_v1 top menu bar surface\n");
  BEN_TRACE_LINE(34);
  u += ben::String("  --dock              Open real zwlr_layer_shell_v1 bottom dock surface\n");
  BEN_TRACE_LINE(35);
  u += ben::String("  --lock              Start with LockScreen active\n");
  BEN_TRACE_LINE(36);
  u += ben::String("  --settings          Open SettingsWindow on startup\n");
  BEN_TRACE_LINE(37);
  u += ben::String("  --search            Open SearchWindow on startup\n");
  BEN_TRACE_LINE(38);
  u += ben::String("  --launchpad         Open LaunchpadWindow on startup\n");
  BEN_TRACE_LINE(39);
  u += ben::String("  --panel             Force classic bottom panel Bar layout\n");
  BEN_TRACE_LINE(40);
  return u;
}

ben::String cli___argv0_name(const ben::String& argv0) {
  BEN_TRACE_FN("cli___argv0_name", "src/cli.ben", 42);
  BEN_TRACE_LINE(43);
  return fs__basename(argv0);
}

int64_t cli___dispatch_ipc(const ben::Array<ben::String>& args) {
  BEN_TRACE_FN("cli___dispatch_ipc", "src/cli.ben", 45);
  BEN_TRACE_LINE(46);
  if ((((__ben_field_or_len(args) == static_cast<int64_t>(0LL)) || (ben::get_idx<0>(args) == ben::String("--help"))) || (ben::get_idx<0>(args) == ben::String("-h")))) {
    ben::print(ben::String("hearth-ipc: Quickshell / Hearth / Arbor IPC client\nUsage: hearth ipc call <target> <method> [args...]\n       hearth ipc status | workspaces | windows | arbor <action> [--key val...]"));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(49);
  if ((ben::get_idx<0>(args) == ben::String("status"))) {
    auto arb = services__arbor_query_state();
    ben::print((ben::String("{\"arbor_connected\":") + ben::to_str(arb.connected) + ben::String(",\"workspaces\":") + ben::to_str(__ben_field_or_len(arb.workspaces)) + ben::String(",\"windows\":") + ben::to_str(__ben_field_or_len(arb.windows)) + ben::String(",\"focused_app\":") + ben::to_str(json__quote(arb.focused_app)) + ben::String(",\"quickshell\":") + ben::to_str(json__quote(services__hearth_quickshell_status())) + ben::String("}")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(53);
  if ((ben::get_idx<0>(args) == ben::String("workspaces"))) {
    auto rep = arbor_ipc__request_raw(ben::String("\"Workspaces\""), static_cast<int64_t>(250LL));
    if ((!rep.empty())) {
      ben::print(rep);
      return static_cast<int64_t>(0LL);
    }
    ben::print(ben::String("{\"Err\":\"ARBOR_SOCKET unavailable\"}"));
    return static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(60);
  if ((ben::get_idx<0>(args) == ben::String("windows"))) {
    auto rep = arbor_ipc__request_raw(ben::String("\"Windows\""), static_cast<int64_t>(250LL));
    if ((!rep.empty())) {
      ben::print(rep);
      return static_cast<int64_t>(0LL);
    }
    ben::print(ben::String("{\"Err\":\"ARBOR_SOCKET unavailable\"}"));
    return static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(67);
  if ((ben::get_idx<0>(args) == ben::String("arbor"))) {
    if ((__ben_field_or_len(args) < static_cast<int64_t>(2LL))) {
      ben::print(ben::String("hearth-ipc: usage: ipc arbor <action> [--key val...]"));
      return static_cast<int64_t>(2LL);
    }
    auto ok = arbor_ipc__action_args(ben::ben_slice(args, static_cast<int64_t>(1LL), static_cast<int64_t>(args.size())));
    if (ok) {
      ben::print(ben::String("{\"Ok\":\"Handled\"}"));
      return static_cast<int64_t>(0LL);
    }
    ben::print(ben::String("{\"Err\":\"arbor action failed\"}"));
    return static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(77);
  if ((ben::get_idx<0>(args) == ben::String("call"))) {
    if ((__ben_field_or_len(args) < static_cast<int64_t>(3LL))) {
      ben::print(ben::String("hearth-ipc: usage: ipc call <target> <method> [args...]"));
      return static_cast<int64_t>(2LL);
    }
    auto target = ben::get_idx<1>(args);
    auto method = ben::get_idx<2>(args);
    if ((target == ben::String("arbor"))) {
      if ((method == ben::String("workspaces"))) {
        ben::print(arbor_ipc__request_raw(ben::String("\"Workspaces\""), static_cast<int64_t>(250LL)));
        return static_cast<int64_t>(0LL);
      }
      if ((method == ben::String("windows"))) {
        ben::print(arbor_ipc__request_raw(ben::String("\"Windows\""), static_cast<int64_t>(250LL)));
        return static_cast<int64_t>(0LL);
      }
      (void)(arbor_ipc__action_args(ben::ben_slice(args, static_cast<int64_t>(2LL), static_cast<int64_t>(args.size()))));
      ben::print(ben::String("{\"Ok\":\"Dispatched\"}"));
      return static_cast<int64_t>(0LL);
    }
    auto rest = ben::String("");
    int64_t i = static_cast<int64_t>(3LL);
    while ((i < __ben_field_or_len(args))) {
      if ((!rest.empty())) {
        rest = (ben::to_str(rest) + ben::String(" "));
      }
      rest = (ben::to_str(rest) + ben::to_str(args[i]));
      i += static_cast<int64_t>(1LL);
    }
    auto rdir = config__runtime_hearth_dir();
    auto sock = (ben::to_str(rdir) + ben::String("/ipc.sock"));
    if (fs__path_exists(sock)) {
      auto fd = net__unix_connect(sock, static_cast<int64_t>(200LL));
      if ((fd >= static_cast<int64_t>(0LL))) {
        auto payload = (ben::String("{\"target\":\"") + ben::to_str(target) + ben::String("\",\"method\":\"") + ben::to_str(method) + ben::String("\",\"args\":\"") + ben::to_str(rest) + ben::String("\"}\n"));
        (void)(net__unix_write(fd, payload));
        auto resp = net__net_read(fd, static_cast<int64_t>(4096LL));
        net__unix_close(fd);
        if ((!resp.trim().empty())) {
          ben::print(resp.trim());
          return static_cast<int64_t>(0LL);
        }
      }
    }
    ben::print((ben::String("hearth-ipc: dispatched ipc call ") + ben::to_str(target) + ben::String(".") + ben::to_str(method) + ben::String(" (") + ben::to_str(rest) + ben::String(") via socket ") + ben::to_str(sock) + ben::String(" (quickshell/benui)")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(115);
  ben::print((ben::String("hearth-ipc: unknown subcommand '") + ben::to_str(ben::get_idx<0>(args)) + ben::String("'")));
  BEN_TRACE_LINE(116);
  return static_cast<int64_t>(2LL);
}

int64_t cli___dispatch_helper(const ben::String& name, const ben::Array<ben::String>& args) {
  BEN_TRACE_FN("cli___dispatch_helper", "src/cli.ben", 118);
  BEN_TRACE_LINE(119);
  auto s = config__load_settings();
  BEN_TRACE_LINE(120);
  if ((name == ben::String("hearth-helpers"))) {
    if (((__ben_field_or_len(args) == static_cast<int64_t>(0LL)) || (ben::get_idx<0>(args) == ben::String("--list")))) {
      { auto __ben_iter = services__all_helpers_list();
      for (const auto& h : __ben_iter) {
        ben::print(h);
      } }
      if ((__ben_field_or_len(args) == static_cast<int64_t>(0LL))) {
        return static_cast<int64_t>(2LL);
      }
      return static_cast<int64_t>(0LL);
    }
    auto sub = ben::get_idx<0>(args);
    return cli___dispatch_helper(sub, ben::ben_slice(args, static_cast<int64_t>(1LL), static_cast<int64_t>(args.size())));
  }
  BEN_TRACE_LINE(130);
  if ((name == ben::String("hearth-ai"))) {
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && ((ben::get_idx<0>(args) == ben::String("--help")) || (ben::get_idx<0>(args) == ben::String("-h"))))) {
      ben::print((ben::String("hearth-ai ") + ben::to_str(cli__VERSION()) + ben::String(": AI hub, VRAM arbiter & OpenAI-compatible local API\nUsage: hearth-ai [--state | --make-room <UNIT|BYTES> | --help]")));
      return static_cast<int64_t>(0LL);
    }
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && (ben::get_idx<0>(args) == ben::String("--make-room")))) {
      auto arg = ben::String("4G");
      if ((__ben_field_or_len(args) >= static_cast<int64_t>(2LL))) {
        arg = ben::get_idx<1>(args);
      }
      ben::print(services__ai_make_room(arg, s));
      return static_cast<int64_t>(0LL);
    }
    ben::print(services__ai_state_json(s));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(143);
  if ((name == ben::String("hearth-clipboard"))) {
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && ((ben::get_idx<0>(args) == ben::String("--help")) || (ben::get_idx<0>(args) == ben::String("-h"))))) {
      ben::print((ben::String("hearth-clipboard ") + ben::to_str(cli__VERSION()) + ben::String(": Wayland data-control clipboard history helper\nUsage: hearth-clipboard [--help | --list | list | paste | copy <text> | copy-text <text>]")));
      return static_cast<int64_t>(0LL);
    }
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && (ben::get_idx<0>(args) == ben::String("paste")))) {
      ben::print(clip_store__paste_live());
      return static_cast<int64_t>(0LL);
    }
    if (((__ben_field_or_len(args) >= static_cast<int64_t>(2LL)) && ((ben::get_idx<0>(args) == ben::String("copy")) || (ben::get_idx<0>(args) == ben::String("copy-text"))))) {
      auto txt = string__join(ben::ben_slice(args, static_cast<int64_t>(1LL), static_cast<int64_t>(args.size())), ben::String(" "));
      (void)(clip_store__copy_live(txt));
      (void)(clip_store__store_add_text(txt));
      ben::print(ben::String("stored"));
      return static_cast<int64_t>(0LL);
    }
    { auto __ben_iter = services__live_clipboard_history();
    for (const auto& item : __ben_iter) {
      ben::print((ben::to_str(item.id) + ben::String("\t") + ben::to_str(item.mime) + ben::String("\t") + ben::to_str(item.preview)));
    } }
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(160);
  if ((name == ben::String("hearth-screenshot"))) {
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && ((ben::get_idx<0>(args) == ben::String("--help")) || (ben::get_idx<0>(args) == ben::String("-h"))))) {
      ben::print((ben::String("hearth-screenshot ") + ben::to_str(cli__VERSION()) + ben::String(": Wayland screenshot helper (grim/slurp)\nUsage: hearth-screenshot [--screen | --region] [--output <path>]")));
      return static_cast<int64_t>(0LL);
    }
    auto mode = ben::String("screen");
    auto out_path = ben::String("");
    int64_t i = static_cast<int64_t>(0LL);
    while ((i < __ben_field_or_len(args))) {
      if ((args[i] == ben::String("--region"))) {
        mode = ben::String("region");
      } else {
        if ((args[i] == ben::String("--screen"))) {
          mode = ben::String("screen");
        } else {
          if (((args[i] == ben::String("--output")) && ((i + static_cast<int64_t>(1LL)) < __ben_field_or_len(args)))) {
            out_path = args[(i + static_cast<int64_t>(1LL))];
            i += static_cast<int64_t>(1LL);
          }
        }
      }
      i += static_cast<int64_t>(1LL);
    }
    if (out_path.empty()) {
      auto home = ben::or_else(ben::env_get(ben::String("HOME")), ben::String("/tmp"));
      auto sdir = (ben::to_str(home) + ben::String("/Pictures/Screenshots"));
      (void)(fs__mkdir_p(sdir));
      out_path = (ben::to_str(sdir) + ben::String("/hearth-screenshot.png"));
    }
    auto cmd = (ben::String("grim '") + ben::to_str(out_path) + ben::String("' 2>/dev/null"));
    if ((mode == ben::String("region"))) {
      cmd = (ben::String("grim -g \"$(slurp)\" '") + ben::to_str(out_path) + ben::String("' 2>/dev/null"));
    }
    auto r = process__run_sh(cmd);
    if ((static_cast<bool>(r) && fs__path_exists(out_path))) {
      ben::print((ben::String("{\"ok\":true,\"mode\":") + ben::to_str(json__quote(mode)) + ben::String(",\"path\":") + ben::to_str(json__quote(out_path)) + ben::String("}")));
      return static_cast<int64_t>(0LL);
    }
    ben::print((ben::String("{\"ok\":false,\"mode\":") + ben::to_str(json__quote(mode)) + ben::String(",\"path\":") + ben::to_str(json__quote(out_path)) + ben::String(",\"error\":\"grim/slurp capture failed\"}")));
    return static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(191);
  if ((name == ben::String("hearth-wallpaper"))) {
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && ((ben::get_idx<0>(args) == ben::String("--help")) || (ben::get_idx<0>(args) == ben::String("-h"))))) {
      ben::print((ben::String("hearth-wallpaper ") + ben::to_str(cli__VERSION()) + ben::String(": Wallpaper engine worker\nUsage: hearth-wallpaper [status | set <path-or-source>]")));
      return static_cast<int64_t>(0LL);
    }
    if (((__ben_field_or_len(args) >= static_cast<int64_t>(2LL)) && (ben::get_idx<0>(args) == ben::String("set")))) {
      auto ns = ben::move(s);
      ns.wallpaper_source = ben::get_idx<1>(args);
      (void)(config__save_settings(ns));
      if (fs__path_exists(ben::get_idx<1>(args))) {
        (void)(process__run_sh((ben::String("command -v swww >/dev/null 2>&1 && swww img '") + ben::to_str(ben::get_idx<1>(args)) + ben::String("' >/dev/null 2>&1 || true"))));
      }
      ben::print((ben::String("{\"ok\":true,\"wallpaper\":") + ben::to_str(json__quote(ben::get_idx<1>(args))) + ben::String("}")));
      return static_cast<int64_t>(0LL);
    }
    ben::print((ben::String("{\"ok\":true,\"source\":") + ben::to_str(json__quote(s.wallpaper_source)) + ben::String(",\"appearance\":") + ben::to_str(json__quote(s.appearance_mode)) + ben::String("}")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(206);
  if ((name == ben::String("hearth-launch"))) {
    if ((((__ben_field_or_len(args) == static_cast<int64_t>(0LL)) || (ben::get_idx<0>(args) == ben::String("--help"))) || (ben::get_idx<0>(args) == ben::String("-h")))) {
      ben::print((ben::String("hearth-launch ") + ben::to_str(cli__VERSION()) + ben::String(": Hearth desktop app launcher\nUsage: hearth-launch [--list | <app-id-or-cmd> [args...]]")));
      return static_cast<int64_t>(0LL);
    }
    if ((ben::get_idx<0>(args) == ben::String("--list"))) {
      { auto __ben_iter = config__scan_installed_apps(static_cast<int64_t>(64LL));
      for (const auto& a : __ben_iter) {
        ben::print((ben::to_str(a.id) + ben::String("\t") + ben::to_str(a.name) + ben::String("\t") + ben::to_str(a.exec_cmd)));
      } }
      return static_cast<int64_t>(0LL);
    }
    auto target = ben::get_idx<0>(args);
    auto target_lo = string__to_ascii_lower(target);
    auto launch_cmd = string__join(args, ben::String(" "));
    { auto __ben_iter = config__scan_installed_apps(static_cast<int64_t>(64LL));
    for (const auto& a : __ben_iter) {
      if (((string__to_ascii_lower(a.id) == target_lo) || (string__to_ascii_lower(a.name) == target_lo))) {
        if ((!a.exec_cmd.empty())) {
          launch_cmd = a.exec_cmd;
          break;
        }
      }
    } }
    auto ok = quickshell__quickshell_exec_detached(launch_cmd);
    ben::print((ben::String("{\"ok\":") + ben::to_str(ok) + ben::String(",\"cmd\":") + ben::to_str(json__quote(launch_cmd)) + ben::String("}")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(226);
  if ((((name == ben::String("hearth-open")) || (name == ben::String("xdg-open"))) || (name == ben::String("open")))) {
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && ((ben::get_idx<0>(args) == ben::String("--version")) || (ben::get_idx<0>(args) == ben::String("-V"))))) {
      ben::print((ben::String("hearth-open ") + ben::to_str(cli__VERSION())));
      return static_cast<int64_t>(0LL);
    }
    if ((((__ben_field_or_len(args) == static_cast<int64_t>(0LL)) || (ben::get_idx<0>(args) == ben::String("--help"))) || (ben::get_idx<0>(args) == ben::String("-h")))) {
      ben::print((ben::String("hearth-open ") + ben::to_str(cli__VERSION()) + ben::String(": MIME default app opener\nUsage: hearth-open [--version | --help | <path-or-url>]")));
      return static_cast<int64_t>(0LL);
    }
    auto target = ben::get_idx<0>(args);
    (void)(process__run_cmd(ben::String("xdg-open"), [&]() { auto _v0 = ben::move(target); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(237);
  if ((name == ben::String("hearth-sysinfo"))) {
    auto tel = config__read_telemetry(s);
    auto sys = services__query_live_system_state();
    auto arb = services__arbor_query_state();
    auto hw = sysinfo_hw__hardware_summary_json();
    ben::print((ben::String("{\"load1\":\"") + ben::to_str(tel.load1) + ben::String("\",\"cpu_pct\":") + ben::to_str(tel.cpu_pct) + ben::String(",\"mem_used_gb\":\"") + ben::to_str(tel.mem_used_gb) + ben::String("\",\"mem_total_gb\":\"") + ben::to_str(tel.mem_total_gb) + ben::String("\",\"mem_pct\":") + ben::to_str(tel.mem_pct) + ben::String(",\"uptime\":\"") + ben::to_str(tel.uptime_str) + ben::String("\",\"hardware\":") + ben::to_str(hw) + ben::String(",\"audio\":{\"volume_pct\":") + ben::to_str(sys.audio.volume_pct) + ben::String(",\"muted\":") + ben::to_str(sys.audio.muted) + ben::String("},\"battery\":{\"present\":") + ben::to_str(sys.battery.present) + ben::String(",\"percent\":") + ben::to_str(sys.battery.percent) + ben::String(",\"status\":") + ben::to_str(json__quote(ben::RsValue::field_or_status(sys.battery))) + ben::String("},\"network\":{\"connected\":") + ben::to_str(sys.network.connected) + ben::String(",\"kind\":") + ben::to_str(json__quote(sys.network.kind)) + ben::String(",\"ssid\":") + ben::to_str(json__quote(sys.network.ssid)) + ben::String("},\"bluetooth\":{\"available\":") + ben::to_str(sys.bluetooth.available) + ben::String(",\"powered\":") + ben::to_str(sys.bluetooth.powered) + ben::String(",\"summary\":") + ben::to_str(json__quote(sys.bluetooth.summary)) + ben::String("},\"arbor\":{\"connected\":") + ben::to_str(arb.connected) + ben::String(",\"workspaces\":") + ben::to_str(__ben_field_or_len(arb.workspaces)) + ben::String(",\"windows\":") + ben::to_str(__ben_field_or_len(arb.windows)) + ben::String("}}")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(245);
  if ((name == ben::String("hearth-sys"))) {
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && ((ben::get_idx<0>(args) == ben::String("--help")) || (ben::get_idx<0>(args) == ben::String("-h"))))) {
      ben::print((ben::String("hearth-sys ") + ben::to_str(cli__VERSION()) + ben::String(": SystemD, D-Bus, notifications, power & settings helper")));
      return static_cast<int64_t>(0LL);
    }
    ben::print(ben::String("{\"ok\":true,\"helper\":\"hearth-sys\"}"));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(252);
  if (((name == ben::String("hearth-greeter-info")) || (name == ben::String("hearth-greeter")))) {
    ben::print((ben::String("hearth-greeter ") + ben::to_str(cli__VERSION()) + ben::String(": greetd login shell entrypoint")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(256);
  if ((name == ben::String("hearth-ipc"))) {
    return cli___dispatch_ipc(args);
  }
  BEN_TRACE_LINE(260);
  auto known = false;
  BEN_TRACE_LINE(261);
  { auto __ben_iter = services__all_helpers_list();
  for (const auto& h : __ben_iter) {
    if ((h == name)) {
      known = true;
      break;
    }
  } }
  BEN_TRACE_LINE(265);
  if (known) {
    if (((__ben_field_or_len(args) > static_cast<int64_t>(0LL)) && ((ben::get_idx<0>(args) == ben::String("--version")) || (ben::get_idx<0>(args) == ben::String("-V"))))) {
      ben::print((ben::to_str(name) + ben::String(" ") + ben::to_str(cli__VERSION())));
      return static_cast<int64_t>(0LL);
    }
    ben::print((ben::to_str(name) + ben::String(" ") + ben::to_str(cli__VERSION()) + ben::String(": pure-BenLang hearth helper ready")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(272);
  ben::print((ben::String("hearth-helpers: no helper named '") + ben::to_str(name) + ben::String("'")));
  BEN_TRACE_LINE(273);
  return static_cast<int64_t>(127LL);
}

int64_t cli__try_handle_cli(const ben::Array<ben::String>& args) {
  BEN_TRACE_FN("cli__try_handle_cli", "src/cli.ben", 276);
  BEN_TRACE_LINE(277);
  if ((__ben_field_or_len(args) == static_cast<int64_t>(0LL))) {
    return (-static_cast<int64_t>(1LL));
  }
  BEN_TRACE_LINE(279);
  auto prog = cli___argv0_name(ben::get_idx<0>(args));
  BEN_TRACE_LINE(282);
  if (((((prog != ben::String("hearth")) && (prog != ben::String("hearth_ben"))) && (prog != ben::String("hearth-shell"))) && ((ben::str_starts_with(prog, ben::String("hearth-")) || (prog == ben::String("xdg-open"))) || (prog == ben::String("open"))))) {
    return cli___dispatch_helper(prog, ben::ben_slice(args, static_cast<int64_t>(1LL), static_cast<int64_t>(args.size())));
  }
  BEN_TRACE_LINE(285);
  if ((__ben_field_or_len(args) < static_cast<int64_t>(2LL))) {
    return (-static_cast<int64_t>(1LL));
  }
  BEN_TRACE_LINE(288);
  auto a1 = ben::get_idx<1>(args);
  BEN_TRACE_LINE(289);
  if ((((a1 == ben::String("--help")) || (a1 == ben::String("-h"))) || (a1 == ben::String("help")))) {
    ben::print(cli__usage_text());
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(292);
  if ((((a1 == ben::String("--version")) || (a1 == ben::String("-V"))) || (a1 == ben::String("version")))) {
    ben::print((ben::String("hearth ") + ben::to_str(cli__VERSION()) + ben::String(" (hearth-ben pure-BenLang BenUI)")));
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(295);
  if (((a1 == ben::String("ipc")) || (a1 == ben::String("hearth-ipc")))) {
    return cli___dispatch_ipc(ben::ben_slice(args, static_cast<int64_t>(2LL), static_cast<int64_t>(args.size())));
  }
  BEN_TRACE_LINE(297);
  if (((a1 == ben::String("hearth-helpers")) || (a1 == ben::String("helpers")))) {
    return cli___dispatch_helper(ben::String("hearth-helpers"), ben::ben_slice(args, static_cast<int64_t>(2LL), static_cast<int64_t>(args.size())));
  }
  BEN_TRACE_LINE(299);
  if (ben::str_starts_with(a1, ben::String("hearth-"))) {
    return cli___dispatch_helper(a1, ben::ben_slice(args, static_cast<int64_t>(2LL), static_cast<int64_t>(args.size())));
  }
  BEN_TRACE_LINE(301);
  if ((a1 == ben::String("--greeter"))) {
    if (((__ben_field_or_len(args) >= static_cast<int64_t>(3LL)) && ((ben::get_idx<2>(args) == ben::String("--help")) || (ben::get_idx<2>(args) == ben::String("-h"))))) {
      ben::print((ben::String("hearth-greeter ") + ben::to_str(cli__VERSION()) + ben::String(": greetd greeter login shell\nUsage: hearth --greeter [--help]")));
      return static_cast<int64_t>(0LL);
    }
    return (-static_cast<int64_t>(1LL));
  }
  BEN_TRACE_LINE(307);
  BEN_TRACE_LINE(307);
  return (-static_cast<int64_t>(1LL));
}

