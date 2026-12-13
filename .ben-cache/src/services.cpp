#include "ben_common.hpp"

ben::String services__arbor_socket_path() {
  BEN_TRACE_FN("services__arbor_socket_path", "src/services.ben", 68);
  BEN_TRACE_LINE(69);
  return arbor_ipc__socket_path();
}

bool services__arbor_dispatch_action(const ben::String& name, const ben::String& args_json) {
  BEN_TRACE_FN("services__arbor_dispatch_action", "src/services.ben", 71);
  BEN_TRACE_LINE(72);
  return arbor_ipc__action(name, args_json);
}

bool services__arbor_focus_workspace(int64_t idx) {
  BEN_TRACE_FN("services__arbor_focus_workspace", "src/services.ben", 74);
  BEN_TRACE_LINE(75);
  return arbor_ipc__action(ben::String("FocusWorkspace"), (ben::String("{\"reference\":{\"Index\":") + ben::to_str(idx) + ben::String("}}")));
}

bool services__arbor_focus_window(int64_t win_id) {
  BEN_TRACE_FN("services__arbor_focus_window", "src/services.ben", 77);
  BEN_TRACE_LINE(78);
  return arbor_ipc__action(ben::String("FocusWindow"), (ben::String("{\"id\":") + ben::to_str(win_id) + ben::String("}")));
}

ArborState services__arbor_query_state() {
  BEN_TRACE_FN("services__arbor_query_state", "src/services.ben", 80);
  BEN_TRACE_LINE(81);
  auto sock = services__arbor_socket_path();
  BEN_TRACE_LINE(82);
  ben::Array<ArborWorkspace> ws;
  BEN_TRACE_LINE(83);
  ben::Array<ArborWindow> wins;
  BEN_TRACE_LINE(84);
  auto connected = false;
  BEN_TRACE_LINE(85);
  auto focused_app = ben::String("Hearth");
  BEN_TRACE_LINE(87);
  auto ws_reply = arbor_ipc__request_raw(ben::String("\"Workspaces\""), static_cast<int64_t>(200LL));
  BEN_TRACE_LINE(88);
  if ((!ws_reply.empty())) {
    connected = true;
    auto ws_arr = arbor_ipc__extract_json_array(ws_reply, ben::String("Workspaces"));
    { auto __ben_iter = arbor_ipc__split_json_objects(ws_arr);
    for (const auto& obj : __ben_iter) {
      auto j = json__parse(obj);
      auto wid = ben::or_else(Json__as_i64(Json__get(j, ben::String("id"))), static_cast<int64_t>(0LL));
      auto widx = ben::or_else(Json__as_i64(Json__get(j, ben::String("idx"))), (__ben_field_or_len(ws) + static_cast<int64_t>(1LL)));
      auto raw_name = ben::or_else(Json__as_str(Json__get(j, ben::String("name"))), ben::String(""));
      auto wname = raw_name;
      if ((wname.empty() || (wname == ben::String("null")))) {
        wname = ben::to_str(widx);
      }
      auto foc = ben::or_else(Json__as_bool(Json__get(j, ben::String("is_focused"))), ben::or_else(Json__as_bool(Json__get(j, ben::String("is_active"))), false));
      ws.push_back(ArborWorkspace{wid, widx, wname, foc, static_cast<int64_t>(0LL)});
    } }
  }
  BEN_TRACE_LINE(102);
  auto win_reply = arbor_ipc__request_raw(ben::String("\"Windows\""), static_cast<int64_t>(200LL));
  BEN_TRACE_LINE(103);
  if ((!win_reply.empty())) {
    connected = true;
    auto win_arr = arbor_ipc__extract_json_array(win_reply, ben::String("Windows"));
    { auto __ben_iter = arbor_ipc__split_json_objects(win_arr);
    for (const auto& obj : __ben_iter) {
      auto j = json__parse(obj);
      auto id = ben::or_else(Json__as_i64(Json__get(j, ben::String("id"))), static_cast<int64_t>(0LL));
      auto title = ben::or_else(Json__as_str(Json__get(j, ben::String("title"))), ben::String(""));
      auto app_id = ben::or_else(Json__as_str(Json__get(j, ben::String("app_id"))), ben::String(""));
      auto ws_id = ben::or_else(Json__as_i64(Json__get(j, ben::String("workspace_id"))), static_cast<int64_t>(1LL));
      auto foc = ben::or_else(Json__as_bool(Json__get(j, ben::String("is_focused"))), false);
      auto mini = ben::or_else(Json__as_bool(Json__get(j, ben::String("is_minimized"))), false);
      auto flt = ben::or_else(Json__as_bool(Json__get(j, ben::String("is_floating"))), false);
      wins.push_back(ArborWindow{id, title, app_id, ws_id, foc, mini, flt});
      if (foc) {
        if ((!app_id.empty())) {
          focused_app = app_id;
        } else {
          if ((!title.empty())) {
            focused_app = title;
          }
        }
      }
    } }
  }
  BEN_TRACE_LINE(123);
  if (((__ben_field_or_len(ws) > static_cast<int64_t>(0LL)) && (__ben_field_or_len(wins) > static_cast<int64_t>(0LL)))) {
    ben::Array<ArborWorkspace> updated_ws;
    { auto __ben_iter = ws;
    for (const auto& w : __ben_iter) {
      int64_t cnt = static_cast<int64_t>(0LL);
      { auto __ben_iter = wins;
      for (const auto& win : __ben_iter) {
        if (((win.workspace == w.id) || (win.workspace == w.idx))) {
          cnt += static_cast<int64_t>(1LL);
        }
      } }
      updated_ws.push_back(ArborWorkspace{w.id, w.idx, w.name, w.focused, cnt});
    } }
    ws = ben::move(updated_ws);
  }
  BEN_TRACE_LINE(134);
  if (((!connected) && ws.empty())) {
    ws = ben::make_arr_or_tup(ArborWorkspace{static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), ben::String("1"), true, static_cast<int64_t>(2LL)}, ArborWorkspace{static_cast<int64_t>(2LL), static_cast<int64_t>(2LL), ben::String("2"), false, static_cast<int64_t>(1LL)}, ArborWorkspace{static_cast<int64_t>(3LL), static_cast<int64_t>(3LL), ben::String("3"), false, static_cast<int64_t>(0LL)});
    wins = ben::make_arr_or_tup(ArborWindow{static_cast<int64_t>(101LL), ben::String("Home — Grove"), ben::String("grove"), static_cast<int64_t>(1LL), true, false, false}, ArborWindow{static_cast<int64_t>(102LL), ben::String("ben@benos:~/src"), ben::String("tessera"), static_cast<int64_t>(1LL), false, false, false}, ArborWindow{static_cast<int64_t>(103LL), ben::String("System Monitor — Treetop"), ben::String("treetop"), static_cast<int64_t>(2LL), false, false, false});
  }
  BEN_TRACE_LINE(146);
  return ArborState{connected, ben::move(sock), ben::move(ws), ben::move(wins), ben::move(focused_app)};
}

LiveSystemState services__query_live_system_state() {
  BEN_TRACE_FN("services__query_live_system_state", "src/services.ben", 153);
  BEN_TRACE_LINE(154);
  auto aud = quickshell__pipewire_audio_state();
  BEN_TRACE_LINE(155);
  auto bat = quickshell__upower_battery();
  BEN_TRACE_LINE(156);
  auto nw = quickshell__network_state();
  BEN_TRACE_LINE(157);
  auto bt = quickshell__bluetooth_state();
  BEN_TRACE_LINE(158);
  auto players = quickshell__mpris_players();
  BEN_TRACE_LINE(159);
  auto mp_name = ben::String("");
  BEN_TRACE_LINE(160);
  auto mp_status = ben::String("Stopped");
  BEN_TRACE_LINE(161);
  auto mp_title = ben::String("Nothing Playing");
  BEN_TRACE_LINE(162);
  auto mp_artist = ben::String("");
  BEN_TRACE_LINE(163);
  if ((__ben_field_or_len(players) > static_cast<int64_t>(0LL))) {
    auto p0 = ben::get_idx<0>(players);
    mp_name = p0.identity;
    mp_status = ben::RsValue::field_or_status(p0);
    if ((!p0.title.empty())) {
      mp_title = p0.title;
    }
    mp_artist = p0.artist;
  }
  BEN_TRACE_LINE(170);
  return LiveSystemState{ben::move(aud), ben::move(bat), ben::move(nw), ben::move(bt), ben::move(mp_name), ben::move(mp_status), ben::move(mp_title), ben::move(mp_artist)};
}

void services__sync_live_system_into_settings(HearthSettings& s, const LiveSystemState& sys) {
  BEN_TRACE_FN("services__sync_live_system_into_settings", "src/services.ben", 180);
  BEN_TRACE_LINE(181);
  s.volume_pct = sys.audio.volume_pct;
  BEN_TRACE_LINE(182);
  if ((s.volume_pct > static_cast<int64_t>(100LL))) {
    s.volume_pct = static_cast<int64_t>(100LL);
  }
  BEN_TRACE_LINE(184);
  s.volume_muted = sys.audio.muted;
  BEN_TRACE_LINE(185);
  s.wifi_enabled = sys.network.connected;
  BEN_TRACE_LINE(186);
  s.bt_enabled = sys.bluetooth.powered;
}

ben::String services__hearth_quickshell_status() {
  BEN_TRACE_FN("services__hearth_quickshell_status", "src/services.ben", 188);
  BEN_TRACE_LINE(189);
  auto cap = quickshell__quickshell_capabilities();
  BEN_TRACE_LINE(190);
  auto aud = quickshell__pipewire_audio_state();
  BEN_TRACE_LINE(191);
  auto bat = quickshell__upower_battery();
  BEN_TRACE_LINE(192);
  auto nw = quickshell__network_state();
  BEN_TRACE_LINE(193);
  auto bt = quickshell__bluetooth_state();
  BEN_TRACE_LINE(194);
  return (ben::String("quickshell-ben: dbus=") + ben::to_str(cap.dbus_available) + ben::String(" pw=") + ben::to_str(cap.pipewire_available) + ben::String(" pam=") + ben::to_str(cap.pam_available) + ben::String(" vol=") + ben::to_str(aud.volume_pct) + ben::String("% bat=") + ben::to_str(bat.percent) + ben::String("% net=") + ben::to_str(nw.kind) + ben::String(":") + ben::to_str(nw.ssid) + ben::String(" bt=") + ben::to_str(bt.summary));
}

ben::String services__arbor_sync_config(const HearthSettings& s) {
  BEN_TRACE_FN("services__arbor_sync_config", "src/services.ben", 196);
  BEN_TRACE_LINE(197);
  auto dir = config__config_dir();
  BEN_TRACE_LINE(198);
  (void)(fs__mkdir_p(dir));
  BEN_TRACE_LINE(199);
  auto gaps = s.docking_gaps;
  BEN_TRACE_LINE(200);
  if ((gaps < static_cast<int64_t>(0LL))) {
    gaps = static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(202);
  auto kdl = (ben::String("// Generated by hearth-ben ArborConfig\nlayout {\n  gaps ") + ben::to_str(gaps) + ben::String("\n}\n"));
  BEN_TRACE_LINE(203);
  auto p = (ben::to_str(dir) + ben::String("/arbor-rules.kdl"));
  BEN_TRACE_LINE(204);
  (void)(fs__write_text(p, kdl));
  BEN_TRACE_LINE(205);
  return p;
}

GpuVramInfo services__read_gpu_vram() {
  BEN_TRACE_FN("services__read_gpu_vram", "src/services.ben", 207);
  BEN_TRACE_LINE(208);
  int64_t total_mb = static_cast<int64_t>(24576LL);
  BEN_TRACE_LINE(209);
  int64_t used_mb = static_cast<int64_t>(1840LL);
  BEN_TRACE_LINE(210);
  auto name = ben::String("AMD Radeon GPU");
  BEN_TRACE_LINE(211);
  auto cards = fs__list_dir(ben::String("/sys/class/drm"));
  BEN_TRACE_LINE(212);
  { auto __ben_iter = cards;
  for (const auto& c : __ben_iter) {
    if ((ben::str_starts_with(c, ben::String("card")) && (!ben::contains_any(c, ben::String("-"))))) {
      auto tot_p = (ben::String("/sys/class/drm/") + ben::to_str(c) + ben::String("/device/mem_info_vram_total"));
      auto used_p = (ben::String("/sys/class/drm/") + ben::to_str(c) + ben::String("/device/mem_info_vram_used"));
      if (fs__path_exists(tot_p)) {
        auto tb = string__parse_i64(ben::or_else(fs__read_text(tot_p), ben::String("0")).trim(), static_cast<int64_t>(0LL));
        auto ub = string__parse_i64(ben::or_else(fs__read_text(used_p), ben::String("0")).trim(), static_cast<int64_t>(0LL));
        if ((tb > static_cast<int64_t>(0LL))) {
          total_mb = (tb / static_cast<int64_t>(1048576LL));
          used_mb = (ub / static_cast<int64_t>(1048576LL));
          break;
        }
      }
    }
  } }
  BEN_TRACE_LINE(223);
  auto free_mb = (total_mb - used_mb);
  BEN_TRACE_LINE(224);
  if ((free_mb < static_cast<int64_t>(0LL))) {
    free_mb = static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(226);
  return GpuVramInfo{ben::move(name), total_mb, used_mb, ben::move(free_mb)};
}

ben::String services__ai_state_json(const HearthSettings& s) {
  BEN_TRACE_FN("services__ai_state_json", "src/services.ben", 232);
  BEN_TRACE_LINE(233);
  auto vram = services__read_gpu_vram();
  BEN_TRACE_LINE(234);
  auto rdir = config__runtime_hearth_dir();
  BEN_TRACE_LINE(235);
  auto api_file = (ben::to_str(rdir) + ben::String("/ai-api.json"));
  BEN_TRACE_LINE(236);
  auto api_addr = ben::String("127.0.0.1:11435");
  BEN_TRACE_LINE(237);
  if (fs__path_exists(api_file)) {
    auto raw = ben::or_else(fs__read_text(api_file), ben::String(""));
    auto a = Json__get(json__parse(raw), ben::String("address"));
    auto astr = ben::or_else(Json__as_str(a), ben::String(""));
    if ((!astr.empty())) {
      api_addr = ben::move(astr);
    }
  }
  BEN_TRACE_LINE(243);
  auto ollama_up = false;
  BEN_TRACE_LINE(244);
  auto r_ol = process__run_sh(ben::String("curl -sf --max-time 0.4 http://127.0.0.1:11434/api/tags 2>/dev/null || true"));
  BEN_TRACE_LINE(245);
  auto models_json = (ben::String("[{\"id\":\"") + ben::to_str(s.ai_model) + ben::String("\",\"provider\":\"ollama\",\"loaded\":false,\"vram_mb\":2800}]"));
  BEN_TRACE_LINE(246);
  if (static_cast<bool>(r_ol)) {
    auto out = r_ol.value_or(ben::String("")).trim();
    if (ben::contains_any(out, ben::String("models"))) {
      ollama_up = true;
      models_json = ben::move(out);
    }
  }
  BEN_TRACE_LINE(251);
  auto ol_str = ben::String("false");
  BEN_TRACE_LINE(252);
  if (ollama_up) {
    ol_str = ben::String("true");
  }
  BEN_TRACE_LINE(254);
  return (ben::String("{\"type\":\"state\",\"arbiter\":{\"reserve_mb\":") + ben::to_str(s.ai_vram_reserve_mb) + ben::String(",\"allow_cloud\":") + ben::to_str(s.ai_allow_cloud) + ben::String("},\"gpu\":{\"name\":\"") + ben::to_str(vram.gpu_name) + ben::String("\",\"total_mb\":") + ben::to_str(vram.total_mb) + ben::String(",\"used_mb\":") + ben::to_str(vram.used_mb) + ben::String(",\"free_mb\":") + ben::to_str(vram.free_mb) + ben::String("},\"vram\":{\"total_mb\":") + ben::to_str(vram.total_mb) + ben::String(",\"free_mb\":") + ben::to_str(vram.free_mb) + ben::String("},\"ollama\":{\"running\":") + ben::to_str(ol_str) + ben::String(",\"url\":\"http://127.0.0.1:11434\"},\"api\":{\"address\":\"") + ben::to_str(api_addr) + ben::String("\"},\"models\":") + ben::to_str(models_json) + ben::String("}"));
}

ben::String services__ai_make_room(const ben::String& target, const HearthSettings& s) {
  BEN_TRACE_FN("services__ai_make_room", "src/services.ben", 256);
  BEN_TRACE_LINE(257);
  auto vram = services__read_gpu_vram();
  BEN_TRACE_LINE(258);
  int64_t need_mb = static_cast<int64_t>(4096LL);
  BEN_TRACE_LINE(259);
  if ((ben::str_ends_with(target, ben::String("G")) || ben::str_ends_with(target, ben::String("g")))) {
    auto n = string__parse_i64(ben::ben_slice(target, static_cast<int64_t>(0LL), (__ben_field_or_len(target) - static_cast<int64_t>(1LL))), static_cast<int64_t>(4LL));
    need_mb = (n * static_cast<int64_t>(1024LL));
  } else {
    if ((ben::str_ends_with(target, ben::String("M")) || ben::str_ends_with(target, ben::String("m")))) {
      need_mb = string__parse_i64(ben::ben_slice(target, static_cast<int64_t>(0LL), (__ben_field_or_len(target) - static_cast<int64_t>(1LL))), static_cast<int64_t>(4096LL));
    }
  }
  BEN_TRACE_LINE(264);
  return (ben::String("hearth-ai: ") + ben::to_str(vram.free_mb) + ben::String(" MiB free of ") + ben::to_str(need_mb) + ben::String(" MiB needed (") + ben::to_str(s.ai_vram_reserve_mb) + ben::String(" MiB kept for desktop)"));
}

ben::Array<NotificationItem> services__default_notifications() {
  BEN_TRACE_FN("services__default_notifications", "src/services.ben", 266);
  BEN_TRACE_LINE(267);
  return ben::make_arr_or_tup(NotificationItem{static_cast<int64_t>(1LL), ben::String("Hearth Shell"), ben::String("Liquid Glass Desktop Active"), ben::String("Arbor compositor, global menu, and BenUI Vulkan renderer running."), ben::String("now"), false}, NotificationItem{static_cast<int64_t>(2LL), ben::String("hearth-ai"), ben::String("VRAM Arbiter Ready"), ben::String("Model standby reserve configured for local inference."), ben::String("2m ago"), false}, NotificationItem{static_cast<int64_t>(3LL), ben::String("Cairn Backup"), ben::String("Snapshot Verified"), ben::String("Hourly Btrfs snapshot completed on /home."), ben::String("18m ago"), false});
}

ben::Array<ClipboardEntry> services__default_clipboard_history() {
  BEN_TRACE_FN("services__default_clipboard_history", "src/services.ben", 273);
  BEN_TRACE_LINE(274);
  return ben::make_arr_or_tup(ClipboardEntry{static_cast<int64_t>(1LL), ben::String("hearth-ipc call settings open"), ben::String("text/plain"), ben::String("1m")}, ClipboardEntry{static_cast<int64_t>(2LL), ben::String("ARBOR_SOCKET=/run/user/1000/arbor.wayland-1.sock"), ben::String("text/plain"), ben::String("5m")}, ClipboardEntry{static_cast<int64_t>(3LL), ben::String("ben lang emit-cpp src/main.ben /tmp/hearth-ben.cpp"), ben::String("text/plain"), ben::String("12m")}, ClipboardEntry{static_cast<int64_t>(4LL), ben::String("~/.config/hearth/settings.json"), ben::String("text/uri-list"), ben::String("24m")});
}

ben::Array<ClipboardEntry> services__live_clipboard_history() {
  BEN_TRACE_FN("services__live_clipboard_history", "src/services.ben", 281);
  BEN_TRACE_LINE(282);
  ben::Array<ClipboardEntry> out;
  BEN_TRACE_LINE(284);
  auto live_txt = clip_store__paste_live();
  BEN_TRACE_LINE(285);
  if ((!live_txt.trim().empty())) {
    auto lmime = clip_store__sniff_mime(live_txt);
    auto prev = clip_store__make_preview(live_txt, lmime);
    out.push_back(ClipboardEntry{static_cast<int64_t>(0LL), ben::move(prev), ben::move(lmime), ben::String("live")});
  }
  BEN_TRACE_LINE(290);
  auto stored = clip_store__store_list(static_cast<int64_t>(12LL));
  BEN_TRACE_LINE(291);
  { auto __ben_iter = stored;
  for (const auto& item : __ben_iter) {
    if (((__ben_field_or_len(out) == static_cast<int64_t>(0LL)) || (ben::get_idx<0>(out).preview != item.preview))) {
      out.push_back(ClipboardEntry{item.id, item.preview, item.mime, ben::String("saved")});
    }
  } }
  BEN_TRACE_LINE(294);
  if (out.empty()) {
    return services__default_clipboard_history();
  }
  BEN_TRACE_LINE(296);
  return out;
}

ben::Array<NotificationItem> services__live_notifications() {
  BEN_TRACE_FN("services__live_notifications", "src/services.ben", 298);
  BEN_TRACE_LINE(299);
  auto home = ben::or_else(ben::env_get(ben::String("HOME")), ben::String("/tmp"));
  BEN_TRACE_LINE(300);
  auto hist_path = (ben::to_str(home) + ben::String("/.local/state/hearth/notifications.tsv"));
  BEN_TRACE_LINE(301);
  ben::Array<NotificationItem> out;
  BEN_TRACE_LINE(302);
  if (fs__path_exists(hist_path)) {
    auto raw = ben::or_else(fs__read_text(hist_path), ben::String(""));
    int64_t nid = static_cast<int64_t>(1LL);
    { auto __ben_iter = string__split(raw, ben::String("\n"));
    for (const auto& ln : __ben_iter) {
      auto t = ln.trim();
      if (t.empty()) {
        continue;
      }
      auto parts = string__split(t, ben::String("\t"));
      if ((__ben_field_or_len(parts) >= static_cast<int64_t>(3LL))) {
        auto tm = ben::String("recent");
        if ((__ben_field_or_len(parts) >= static_cast<int64_t>(4LL))) {
          tm = ben::get_idx<3>(parts);
        }
        out.push_back(NotificationItem{nid, ben::get_idx<0>(parts), ben::get_idx<1>(parts), ben::get_idx<2>(parts), tm, false});
        nid += static_cast<int64_t>(1LL);
      }
    } }
  }
  BEN_TRACE_LINE(316);
  if (out.empty()) {
    return services__default_notifications();
  }
  BEN_TRACE_LINE(318);
  return out;
}

ben::Array<ben::String> services__settings_panes() {
  BEN_TRACE_FN("services__settings_panes", "src/services.ben", 320);
  BEN_TRACE_LINE(321);
  return ben::make_arr_or_tup(ben::String("users:Users & Accounts"), ben::String("accounts:Internet Accounts"), ben::String("passwords:Passwords & Keys"), ben::String("appearance:Appearance"), ben::String("menubar:Menu Bar"), ben::String("dock:Desktop & Dock"), ben::String("layout:Layout"), ben::String("docking:Docking"), ben::String("wallpaper:Wallpaper"), ben::String("lockscreen:Lock Screen"), ben::String("datetime:Date & Time"), ben::String("hotcorners:Hot Corners"), ben::String("bluetooth:Bluetooth"), ben::String("displays:Displays"), ben::String("printers:Printers"), ben::String("keyboard:Keyboard"), ben::String("shortcuts:Keyboard Shortcuts"), ben::String("mouse:Mouse & Touchpad"), ben::String("windowrules:Window Rules"), ben::String("power:Sleep & Power"), ben::String("night:Night Light"), ben::String("sound:Sound"), ben::String("notifications:Notifications"), ben::String("search:Search"), ben::String("ai:AI"), ben::String("voice:Voice Assistant"), ben::String("clipboard:Clipboard"), ben::String("screenshots:Screenshots"));
}

ben::Array<ben::String> services__all_helpers_list() {
  BEN_TRACE_FN("services__all_helpers_list", "src/services.ben", 352);
  BEN_TRACE_LINE(353);
  return ben::make_arr_or_tup(ben::String("hearth-accounts"), ben::String("hearth-badges"), ben::String("hearth-bt-agent"), ben::String("hearth-calendar"), ben::String("hearth-file-chooser"), ben::String("hearth-fprint-watch"), ben::String("hearth-greeter-info"), ben::String("hearth-keyring"), ben::String("hearth-keyring-prompter"), ben::String("hearth-kokoro"), ben::String("hearth-search"), ben::String("hearth-sysinfo"), ben::String("hearth-askpass"), ben::String("hearth-color-scheme"), ben::String("hearth-portal"), ben::String("hearth-printers"), ben::String("hearth-rclone"), ben::String("hearth-camera-users"), ben::String("hearth-tray-pids"), ben::String("hearth-user"), ben::String("hearth-ai"), ben::String("hearth-clipboard"), ben::String("hearth-indexer"), ben::String("hearth-llama-server"), ben::String("hearth-open"), ben::String("hearth-recover-lock"), ben::String("hearth-session"), ben::String("hearth-launch"), ben::String("hearth-wallpaper"), ben::String("hearth-appmenu"), ben::String("hearth-atspi-menu"), ben::String("hearth-voice"), ben::String("hearth-sys"), ben::String("hearth-network"), ben::String("hearth-drives"), ben::String("hearth-screenshot"), ben::String("hearth-record"), ben::String("hearth-gamma"), ben::String("hearth-idle"), ben::String("hearth-benos"));
}

