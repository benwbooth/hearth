#include "ben_common.hpp"

ben::String quickshell___sh_q(const ben::String& s) {
  BEN_TRACE_FN("quickshell___sh_q", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 110);
  BEN_TRACE_LINE(111);
  return (ben::String("'") + ben::to_str(string__replace(s, ben::make_arr_or_tup(ben::String("'"), ben::String("'\\''")))) + ben::String("'"));
}

int64_t quickshell___parse_int_or(const ben::String& s, int64_t defv) {
  BEN_TRACE_FN("quickshell___parse_int_or", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 113);
  BEN_TRACE_LINE(114);
  auto t = s.trim();
  BEN_TRACE_LINE(115);
  if (t.empty()) {
    return defv;
  }
  BEN_TRACE_LINE(117);
  int64_t v = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(118);
  auto any = false;
  BEN_TRACE_LINE(119);
  int64_t i = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(120);
  while ((i < __ben_field_or_len(t))) {
    auto b = ben::str_byte_at(t, i);
    if (((b >= static_cast<int64_t>(48LL)) && (b <= static_cast<int64_t>(57LL)))) {
      v = ((v * static_cast<int64_t>(10LL)) + (b - static_cast<int64_t>(48LL)));
      any = true;
    } else {
      if (any) {
        break;
      }
    }
    i += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(128);
  if ((!any)) {
    return defv;
  }
  BEN_TRACE_LINE(130);
  return v;
}

int64_t quickshell___dlopen_any(const ben::Array<ben::String>& names) {
  BEN_TRACE_FN("quickshell___dlopen_any", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 132);
  BEN_TRACE_LINE(133);
  {
    { auto __ben_iter = names;
    for (const auto& nm : __ben_iter) {
      auto h = ben::ffi_dlopen(nm);
      if ((h != static_cast<int64_t>(0LL))) {
        return h;
      }
    } }
  }
  BEN_TRACE_LINE(138);
  return static_cast<int64_t>(0LL);
}

QsCapabilities quickshell__quickshell_capabilities() {
  BEN_TRACE_FN("quickshell__quickshell_capabilities", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 141);
  BEN_TRACE_LINE(142);
  auto db = dbus__dbus_probe();
  BEN_TRACE_LINE(143);
  auto pw_ok = (quickshell___dlopen_any(ben::make_arr_or_tup(ben::String("libpipewire-0.3.so.0"), ben::String("libpipewire-0.3.so"))) != static_cast<int64_t>(0LL));
  BEN_TRACE_LINE(144);
  auto pam_ok = (quickshell___dlopen_any(ben::make_arr_or_tup(ben::String("libpam.so.0"), ben::String("libpam.so"))) != static_cast<int64_t>(0LL));
  BEN_TRACE_LINE(145);
  auto gd_sock = env__get_env_or(ben::String("GREETD_SOCK"), ben::String(""));
  BEN_TRACE_LINE(146);
  auto wl_disp = env__get_env_or(ben::String("WAYLAND_DISPLAY"), ben::String(""));
  BEN_TRACE_LINE(147);
  return QsCapabilities{(!wl_disp.empty()), db.available, ben::move(pw_ok), ben::move(pam_ok), (!gd_sock.empty())};
}

QsPanelConfig quickshell__panel_menubar(int64_t height) {
  BEN_TRACE_FN("quickshell__panel_menubar", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 156);
  BEN_TRACE_LINE(157);
  return QsPanelConfig{ben::String("hearth-menubar"), static_cast<int64_t>(2LL), true, false, true, true, height, static_cast<int64_t>(0LL), height, static_cast<int64_t>(0LL)};
}

QsPanelConfig quickshell__panel_dock(int64_t height) {
  BEN_TRACE_FN("quickshell__panel_dock", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 170);
  BEN_TRACE_LINE(171);
  return QsPanelConfig{ben::String("hearth-dock"), static_cast<int64_t>(2LL), false, true, false, false, height, static_cast<int64_t>(0LL), height, static_cast<int64_t>(0LL)};
}

QsPanelConfig quickshell__panel_overlay(const ben::String& ns) {
  BEN_TRACE_FN("quickshell__panel_overlay", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 184);
  BEN_TRACE_LINE(185);
  return QsPanelConfig{ns, static_cast<int64_t>(3LL), true, true, true, true, (-static_cast<int64_t>(1LL)), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL)};
}

ben::Array<QsScreen> quickshell__quickshell_screens() {
  BEN_TRACE_FN("quickshell__quickshell_screens", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 198);
  BEN_TRACE_LINE(199);
  ben::Array<QsScreen> out;
  BEN_TRACE_LINE(200);
  auto r = process__run_sh(ben::String("arbor msg outputs 2>/dev/null || true"));
  BEN_TRACE_LINE(201);
  if (static_cast<bool>(r)) {
    auto txt = r.value_or(ben::String(""));
    if (ben::contains_any(txt, ben::String("Output"))) {
      out.push_back(QsScreen{ben::String("primary"), static_cast<int64_t>(1920LL), static_cast<int64_t>(1080LL), static_cast<int64_t>(1LL), static_cast<int64_t>(120LL)});
    }
  }
  BEN_TRACE_LINE(205);
  if (out.empty()) {
    out.push_back(QsScreen{ben::String("default"), static_cast<int64_t>(1920LL), static_cast<int64_t>(1080LL), static_cast<int64_t>(1LL), static_cast<int64_t>(60LL)});
  }
  BEN_TRACE_LINE(207);
  return out;
}

ben::Array<QsToplevel> quickshell__quickshell_toplevels() {
  BEN_TRACE_FN("quickshell__quickshell_toplevels", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 209);
  BEN_TRACE_LINE(210);
  ben::Array<QsToplevel> out;
  BEN_TRACE_LINE(211);
  auto r = process__run_sh(ben::String("arbor msg windows 2>/dev/null || true"));
  BEN_TRACE_LINE(212);
  if ((!static_cast<bool>(r))) {
    return out;
  }
  BEN_TRACE_LINE(214);
  auto txt = r.value_or(ben::String(""));
  BEN_TRACE_LINE(215);
  auto cur_id = ben::String("");
  BEN_TRACE_LINE(216);
  auto cur_app = ben::String("");
  BEN_TRACE_LINE(217);
  auto cur_title = ben::String("");
  BEN_TRACE_LINE(218);
  auto cur_foc = false;
  BEN_TRACE_LINE(219);
  { auto __ben_iter = string__split(txt, ben::String("\n"));
  for (const auto& ln : __ben_iter) {
    auto t = ln.trim();
    if (ben::str_starts_with(t, ben::String("Window ID "))) {
      if ((!cur_id.empty())) {
        out.push_back(QsToplevel{cur_id, cur_app, cur_title, ben::move(cur_foc)});
      }
      cur_id = ben::ben_slice(t, static_cast<int64_t>(10LL), static_cast<int64_t>(t.size()));
      cur_app = ben::String("");
      cur_title = ben::String("");
      cur_foc = ben::contains_any(t, ben::String("(focused)"));
    } else {
      if (ben::str_starts_with(t, ben::String("Title: "))) {
        auto raw_t = ben::ben_slice(t, static_cast<int64_t>(7LL), static_cast<int64_t>(t.size()));
        cur_title = raw_t.replacen(ben::String("\""), ben::String(""), static_cast<int64_t>(64LL));
      } else {
        if (ben::str_starts_with(t, ben::String("App ID: "))) {
          auto raw_a = ben::ben_slice(t, static_cast<int64_t>(8LL), static_cast<int64_t>(t.size()));
          cur_app = raw_a.replacen(ben::String("\""), ben::String(""), static_cast<int64_t>(64LL));
        }
      }
    }
  } }
  BEN_TRACE_LINE(234);
  if ((!cur_id.empty())) {
    out.push_back(QsToplevel{ben::move(cur_id), ben::move(cur_app), ben::move(cur_title), cur_foc});
  }
  BEN_TRACE_LINE(236);
  return out;
}

ben::Array<QsDesktopEntry> quickshell__quickshell_desktop_entries(int64_t max_items) {
  BEN_TRACE_FN("quickshell__quickshell_desktop_entries", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 239);
  BEN_TRACE_LINE(240);
  ben::Array<QsDesktopEntry> out;
  BEN_TRACE_LINE(241);
  auto home = env__get_env_or(ben::String("HOME"), ben::String("/tmp"));
  BEN_TRACE_LINE(242);
  auto dirs = ben::make_arr_or_tup((ben::to_str(home) + ben::String("/.local/share/applications")), ben::String("/run/current-system/sw/share/applications"), ben::String("/usr/share/applications"));
  BEN_TRACE_LINE(247);
  { auto __ben_iter = dirs;
  for (const auto& d : __ben_iter) {
    if ((!fs__path_exists(d))) {
      continue;
    }
    auto r = process__run_sh((ben::String("ls -1 ") + ben::to_str(quickshell___sh_q(d)) + ben::String("/*.desktop 2>/dev/null || true")));
    if ((!static_cast<bool>(r))) {
      continue;
    }
    { auto __ben_iter = string__split(r.value_or(ben::String("")), ben::String("\n"));
    for (const auto& p : __ben_iter) {
      auto pt = p.trim();
      if ((pt.empty() || (__ben_field_or_len(out) >= max_items))) {
        continue;
      }
      auto body = ben::or_else(fs__read_text(pt), ben::String(""));
      if ((body.empty() || ben::contains_any(body, ben::String("NoDisplay=true")))) {
        continue;
      }
      auto name = ben::String("");
      auto exec_s = ben::String("");
      auto icon = ben::String("");
      auto cats = ben::String("");
      { auto __ben_iter = string__split(body, ben::String("\n"));
      for (const auto& ln : __ben_iter) {
        if ((name.empty() && ben::str_starts_with(ln, ben::String("Name=")))) {
          name = ben::ben_slice(ln, static_cast<int64_t>(5LL), static_cast<int64_t>(ln.size())).trim();
        } else {
          if ((exec_s.empty() && ben::str_starts_with(ln, ben::String("Exec=")))) {
            exec_s = ben::ben_slice(ln, static_cast<int64_t>(5LL), static_cast<int64_t>(ln.size())).trim();
          } else {
            if ((icon.empty() && ben::str_starts_with(ln, ben::String("Icon=")))) {
              icon = ben::ben_slice(ln, static_cast<int64_t>(5LL), static_cast<int64_t>(ln.size())).trim();
            } else {
              if ((cats.empty() && ben::str_starts_with(ln, ben::String("Categories=")))) {
                cats = ben::ben_slice(ln, static_cast<int64_t>(11LL), static_cast<int64_t>(ln.size())).trim();
              }
            }
          }
        }
      } }
      if ((!name.empty())) {
        out.push_back(QsDesktopEntry{pt, name, exec_s, icon, cats, pt});
      }
    } }
  } }
  BEN_TRACE_LINE(275);
  return out;
}

bool quickshell__quickshell_exec_detached(const ben::String& cmd) {
  BEN_TRACE_FN("quickshell__quickshell_exec_detached", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 277);
  BEN_TRACE_LINE(278);
  auto r = process__run_sh((ben::String("nohup sh -c ") + ben::to_str(quickshell___sh_q(cmd)) + ben::String(" >/dev/null 2>&1 &")));
  BEN_TRACE_LINE(279);
  return static_cast<bool>(r);
}

QsFileView quickshell__file_view_open(const ben::String& path) {
  BEN_TRACE_FN("quickshell__file_view_open", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 282);
  BEN_TRACE_LINE(283);
  if (fs__path_exists(path)) {
    return QsFileView{path, ben::or_else(fs__read_text(path), ben::String("")), true};
  }
  BEN_TRACE_LINE(285);
  return QsFileView{path, ben::String(""), false};
}

bool quickshell__file_view_reload(QsFileView& fv) {
  BEN_TRACE_FN("quickshell__file_view_reload", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 287);
  BEN_TRACE_LINE(288);
  if (fs__path_exists(fv.path)) {
    fv.text = ben::or_else(fs__read_text(fv.path), ben::String(""));
    fv.loaded = true;
    return true;
  }
  BEN_TRACE_LINE(292);
  return false;
}

QsAudioState quickshell__pipewire_audio_state() {
  BEN_TRACE_FN("quickshell__pipewire_audio_state", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 295);
  BEN_TRACE_LINE(296);
  auto pw_ok = (quickshell___dlopen_any(ben::make_arr_or_tup(ben::String("libpipewire-0.3.so.0"), ben::String("libpipewire-0.3.so"))) != static_cast<int64_t>(0LL));
  BEN_TRACE_LINE(297);
  int64_t vol = static_cast<int64_t>(50LL);
  BEN_TRACE_LINE(298);
  auto muted = false;
  BEN_TRACE_LINE(299);
  auto r = process__run_sh(ben::String("wpctl get-volume @DEFAULT_AUDIO_SINK@ 2>/dev/null || true"));
  BEN_TRACE_LINE(300);
  if (static_cast<bool>(r)) {
    auto out = r.value_or(ben::String("")).trim();
    if (ben::contains_any(out, ben::String("MUTED"))) {
      muted = true;
    }
    auto idx = string__index_of(out, ben::String("."));
    if (((idx > static_cast<int64_t>(0LL)) && ((idx + static_cast<int64_t>(2LL)) < __ben_field_or_len(out)))) {
      auto whole = quickshell___parse_int_or(ben::ben_slice(out, (idx - static_cast<int64_t>(1LL)), idx), static_cast<int64_t>(0LL));
      auto frac = quickshell___parse_int_or(ben::ben_slice(out, (idx + static_cast<int64_t>(1LL)), (idx + static_cast<int64_t>(3LL))), static_cast<int64_t>(0LL));
      vol = ((whole * static_cast<int64_t>(100LL)) + frac);
    }
  }
  BEN_TRACE_LINE(310);
  return QsAudioState{ben::move(pw_ok), vol, muted, ben::String("@DEFAULT_AUDIO_SINK@")};
}

bool quickshell__pipewire_set_volume(int64_t pct) {
  BEN_TRACE_FN("quickshell__pipewire_set_volume", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 312);
  BEN_TRACE_LINE(313);
  auto p = pct;
  BEN_TRACE_LINE(314);
  if ((p < static_cast<int64_t>(0LL))) {
    p = static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(316);
  if ((p > static_cast<int64_t>(150LL))) {
    p = static_cast<int64_t>(150LL);
  }
  BEN_TRACE_LINE(318);
  auto r = process__run_sh((ben::String("wpctl set-volume @DEFAULT_AUDIO_SINK@ ") + ben::to_str(p) + ben::String("% >/dev/null 2>&1")));
  BEN_TRACE_LINE(319);
  return static_cast<bool>(r);
}

bool quickshell__pipewire_toggle_mute() {
  BEN_TRACE_FN("quickshell__pipewire_toggle_mute", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 321);
  BEN_TRACE_LINE(322);
  auto r = process__run_sh(ben::String("wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle >/dev/null 2>&1"));
  BEN_TRACE_LINE(323);
  return static_cast<bool>(r);
}

ben::Array<QsMprisPlayer> quickshell__mpris_players() {
  BEN_TRACE_FN("quickshell__mpris_players", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 326);
  BEN_TRACE_LINE(327);
  ben::Array<QsMprisPlayer> out;
  BEN_TRACE_LINE(328);
  auto r = process__run_sh(ben::String("playerctl -a metadata --format '{{playerName}}|{{status}}|{{title}}|{{artist}}' 2>/dev/null || true"));
  BEN_TRACE_LINE(329);
  if ((!static_cast<bool>(r))) {
    return out;
  }
  BEN_TRACE_LINE(331);
  { auto __ben_iter = string__split(r.value_or(ben::String("")), ben::String("\n"));
  for (const auto& ln : __ben_iter) {
    auto t = ln.trim();
    if (t.empty()) {
      continue;
    }
    auto parts = string__split(t, ben::String("|"));
    if ((__ben_field_or_len(parts) >= static_cast<int64_t>(4LL))) {
      out.push_back(QsMprisPlayer{(ben::String("org.mpris.MediaPlayer2.") + ben::to_str(ben::get_idx<0>(parts))), ben::get_idx<0>(parts), ben::get_idx<1>(parts), ben::get_idx<2>(parts), ben::get_idx<3>(parts)});
    }
  } }
  BEN_TRACE_LINE(338);
  return out;
}

bool quickshell__mpris_play_pause() {
  BEN_TRACE_FN("quickshell__mpris_play_pause", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 340);
  BEN_TRACE_LINE(341);
  return static_cast<bool>(process__run_sh(ben::String("playerctl play-pause >/dev/null 2>&1")));
}

bool quickshell__mpris_next() {
  BEN_TRACE_FN("quickshell__mpris_next", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 343);
  BEN_TRACE_LINE(344);
  return static_cast<bool>(process__run_sh(ben::String("playerctl next >/dev/null 2>&1")));
}

bool quickshell__mpris_previous() {
  BEN_TRACE_FN("quickshell__mpris_previous", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 346);
  BEN_TRACE_LINE(347);
  return static_cast<bool>(process__run_sh(ben::String("playerctl previous >/dev/null 2>&1")));
}

QsBatteryState quickshell__upower_battery() {
  BEN_TRACE_FN("quickshell__upower_battery", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 350);
  BEN_TRACE_LINE(351);
  { auto __ben_iter = ben::make_arr_or_tup(ben::String("BAT0"), ben::String("BAT1"), ben::String("BATT"));
  for (const auto& bat : __ben_iter) {
    auto cap_p = (ben::String("/sys/class/power_supply/") + ben::to_str(bat) + ben::String("/capacity"));
    auto st_p = (ben::String("/sys/class/power_supply/") + ben::to_str(bat) + ben::String("/status"));
    if (fs__path_exists(cap_p)) {
      auto pct = quickshell___parse_int_or(ben::or_else(fs__read_text(cap_p), ben::String("100")), static_cast<int64_t>(100LL));
      auto st = ben::or_else(fs__read_text(st_p), ben::String("Unknown")).trim();
      return QsBatteryState{true, pct, ((st == ben::String("Charging")) || (st == ben::String("Full"))), st};
    }
  } }
  BEN_TRACE_LINE(358);
  return QsBatteryState{false, static_cast<int64_t>(100LL), true, ben::String("AC")};
}

QsBluetoothState quickshell__bluetooth_state() {
  BEN_TRACE_FN("quickshell__bluetooth_state", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 361);
  BEN_TRACE_LINE(362);
  auto r = process__run_sh(ben::String("bluetoothctl show 2>/dev/null || true"));
  BEN_TRACE_LINE(363);
  if ((!static_cast<bool>(r))) {
    return QsBluetoothState{false, false, static_cast<int64_t>(0LL), ben::String("Unavailable")};
  }
  BEN_TRACE_LINE(365);
  auto txt = r.value_or(ben::String(""));
  BEN_TRACE_LINE(366);
  if (txt.empty()) {
    return QsBluetoothState{false, false, static_cast<int64_t>(0LL), ben::String("No controller")};
  }
  BEN_TRACE_LINE(368);
  auto pwr = ben::contains_any(txt, ben::String("Powered: yes"));
  BEN_TRACE_LINE(369);
  int64_t conn = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(370);
  auto rc = process__run_sh(ben::String("bluetoothctl devices Connected 2>/dev/null | wc -l"));
  BEN_TRACE_LINE(371);
  if (static_cast<bool>(rc)) {
    conn = quickshell___parse_int_or(rc.value_or(ben::String("0")), static_cast<int64_t>(0LL));
  }
  BEN_TRACE_LINE(373);
  auto sum = ben::String("Off");
  BEN_TRACE_LINE(374);
  if (pwr) {
    if ((conn > static_cast<int64_t>(0LL))) {
      sum = (ben::to_str(conn) + ben::String(" connected"));
    } else {
      sum = ben::String("On");
    }
  }
  BEN_TRACE_LINE(379);
  return QsBluetoothState{true, ben::move(pwr), conn, ben::move(sum)};
}

bool quickshell__bluetooth_set_power(bool on) {
  BEN_TRACE_FN("quickshell__bluetooth_set_power", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 381);
  BEN_TRACE_LINE(382);
  auto arg = ben::String("off");
  BEN_TRACE_LINE(383);
  if (on) {
    arg = ben::String("on");
  }
  BEN_TRACE_LINE(385);
  return static_cast<bool>(process__run_sh((ben::String("bluetoothctl power ") + ben::to_str(arg) + ben::String(" >/dev/null 2>&1"))));
}

QsNetworkState quickshell__network_state() {
  BEN_TRACE_FN("quickshell__network_state", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 388);
  BEN_TRACE_LINE(389);
  auto r = process__run_sh(ben::String("nmcli -t -f TYPE,STATE,CONNECTION dev 2>/dev/null || true"));
  BEN_TRACE_LINE(390);
  if (static_cast<bool>(r)) {
    { auto __ben_iter = string__split(r.value_or(ben::String("")), ben::String("\n"));
    for (const auto& ln : __ben_iter) {
      auto parts = string__split(ln, ben::String(":"));
      if (((__ben_field_or_len(parts) >= static_cast<int64_t>(3LL)) && (ben::get_idx<1>(parts) == ben::String("connected")))) {
        auto kind = ben::get_idx<0>(parts);
        if (((kind == ben::String("wifi")) || (kind == ben::String("ethernet")))) {
          return QsNetworkState{true, kind, ben::get_idx<2>(parts), static_cast<int64_t>(100LL), false};
        }
      }
    } }
  }
  BEN_TRACE_LINE(397);
  return QsNetworkState{false, ben::String("none"), ben::String("Offline"), static_cast<int64_t>(0LL), false};
}

bool quickshell__network_set_wifi_enabled(bool on) {
  BEN_TRACE_FN("quickshell__network_set_wifi_enabled", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 399);
  BEN_TRACE_LINE(400);
  auto arg = ben::String("off");
  BEN_TRACE_LINE(401);
  if (on) {
    arg = ben::String("on");
  }
  BEN_TRACE_LINE(403);
  return static_cast<bool>(process__run_sh((ben::String("nmcli radio wifi ") + ben::to_str(arg) + ben::String(" >/dev/null 2>&1"))));
}

bool quickshell__notif_send(const ben::String& app_name, const ben::String& summary, const ben::String& body) {
  BEN_TRACE_FN("quickshell__notif_send", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 406);
  BEN_TRACE_LINE(407);
  return dbus__dbus_notify(app_name, summary, body);
}

ben::Array<QsTrayItem> quickshell__system_tray_items() {
  BEN_TRACE_FN("quickshell__system_tray_items", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 409);
  BEN_TRACE_LINE(410);
  ben::Array<QsTrayItem> items;
  BEN_TRACE_LINE(411);
  auto r = process__run_sh(ben::String("gdbus call --session --dest org.kde.StatusNotifierWatcher --object-path /StatusNotifierWatcher --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierWatcher RegisteredStatusNotifierItems 2>/dev/null || true"));
  BEN_TRACE_LINE(412);
  if (static_cast<bool>(r)) {
    auto txt = r.value_or(ben::String(""));
    if (ben::contains_any(txt, ben::String("/"))) {
      items.push_back(QsTrayItem{ben::String("sni-0"), ben::String("StatusNotifier"), ben::String("application-x-executable"), txt.trim()});
    }
  }
  BEN_TRACE_LINE(416);
  return items;
}

bool quickshell__pam_available() {
  BEN_TRACE_FN("quickshell__pam_available", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 419);
  BEN_TRACE_LINE(420);
  return (quickshell___dlopen_any(ben::make_arr_or_tup(ben::String("libpam.so.0"), ben::String("libpam.so"))) != static_cast<int64_t>(0LL));
}

bool quickshell__greetd_available() {
  BEN_TRACE_FN("quickshell__greetd_available", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 422);
  BEN_TRACE_LINE(423);
  return (!env__get_env_or(ben::String("GREETD_SOCK"), ben::String("")).empty());
}

bool quickshell__polkit_available() {
  BEN_TRACE_FN("quickshell__polkit_available", "/home/ben/src/benos/benlang/stdlib/quickshell.ben", 425);
  BEN_TRACE_LINE(426);
  return dbus__dbus_probe().available;
}

