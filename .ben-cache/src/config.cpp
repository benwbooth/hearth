#include "ben_common.hpp"

ben::String config__config_dir() {
  BEN_TRACE_FN("config__config_dir", "src/config.ben", 86);
  BEN_TRACE_LINE(87);
  auto xdg = ben::or_else(ben::env_get(ben::String("XDG_CONFIG_HOME")), ben::String(""));
  BEN_TRACE_LINE(88);
  if ((!xdg.empty())) {
    return (ben::to_str(xdg) + ben::String("/hearth"));
  }
  BEN_TRACE_LINE(90);
  auto home = ben::or_else(ben::env_get(ben::String("HOME")), ben::String("/tmp"));
  BEN_TRACE_LINE(91);
  return (ben::to_str(home) + ben::String("/.config/hearth"));
}

ben::String config__runtime_hearth_dir() {
  BEN_TRACE_FN("config__runtime_hearth_dir", "src/config.ben", 93);
  BEN_TRACE_LINE(94);
  auto rt = ben::or_else(ben::env_get(ben::String("XDG_RUNTIME_DIR")), ben::String("/tmp"));
  BEN_TRACE_LINE(95);
  return (ben::to_str(rt) + ben::String("/hearth"));
}

ben::String config__settings_file_path() {
  BEN_TRACE_FN("config__settings_file_path", "src/config.ben", 97);
  BEN_TRACE_LINE(98);
  return (ben::to_str(config__config_dir()) + ben::String("/settings.json"));
}

HearthSettings config__default_hearth_settings() {
  BEN_TRACE_FN("config__default_hearth_settings", "src/config.ben", 100);
  BEN_TRACE_LINE(101);
  return HearthSettings{ben::String("mac"), ben::String("dark"), ben::String("#0a84ff"), static_cast<int64_t>(55LL), false, true, ben::String("glass"), false, true, true, true, false, true, ben::String("benos"), static_cast<int64_t>(54LL), true, ben::String("bottom"), false, true, true, ben::String("genie"), false, static_cast<int64_t>(0LL), false, static_cast<int64_t>(4500LL), false, static_cast<int64_t>(72LL), false, static_cast<int64_t>(85LL), true, true, false, ben::String("qwen3.5:4b"), static_cast<int64_t>(1024LL), ben::String("kokoro"), ben::String("whisperlive"), static_cast<int64_t>(200LL), ben::String("png"), ben::String("aurora"), ben::String(""), ben::String("none"), ben::String("none"), ben::String("none"), ben::String("none"), static_cast<int64_t>(600LL), static_cast<int64_t>(900LL), static_cast<int64_t>(6LL)};
}

HearthSettings config__load_settings() {
  BEN_TRACE_FN("config__load_settings", "src/config.ben", 151);
  BEN_TRACE_LINE(152);
  auto s = config__default_hearth_settings();
  BEN_TRACE_LINE(153);
  auto p = config__settings_file_path();
  BEN_TRACE_LINE(154);
  if ((!fs__path_exists(p))) {
    return s;
  }
  BEN_TRACE_LINE(156);
  auto raw = ben::or_else(fs__read_text(p), ben::String(""));
  BEN_TRACE_LINE(157);
  if (raw.trim().empty()) {
    return s;
  }
  BEN_TRACE_LINE(159);
  auto root = json__parse(raw);
  BEN_TRACE_LINE(160);
  auto lay = ben::or_else(Json__as_str(Json__get(root, ben::String("layout"))), ben::String(""));
  BEN_TRACE_LINE(161);
  if (((lay == ben::String("panel")) || (lay == ben::String("mac")))) {
    s.layout = ben::move(lay);
  }
  BEN_TRACE_LINE(163);
  auto env_lay = ben::or_else(ben::env_get(ben::String("HEARTH_LAYOUT")), ben::String(""));
  BEN_TRACE_LINE(164);
  if (((env_lay == ben::String("panel")) || (env_lay == ben::String("mac")))) {
    s.layout = ben::move(env_lay);
  }
  BEN_TRACE_LINE(167);
  if (ben::contains_any(raw, ben::String("\"light\""))) {
    if ((ben::or_else(Json__as_str(Json__get(root, ben::String("mode"))), ben::String("")) == ben::String("light"))) {
      s.appearance_mode = ben::String("light");
    }
  }
  BEN_TRACE_LINE(170);
  if ((ben::contains_any(raw, ben::String("\"reduceTransparency\": true")) || ben::contains_any(raw, ben::String("\"reduceTransparency\":true")))) {
    s.reduce_transparency = true;
  }
  BEN_TRACE_LINE(172);
  if ((ben::contains_any(raw, ben::String("\"realGlass\": false")) || ben::contains_any(raw, ben::String("\"realGlass\":false")))) {
    s.real_glass = false;
  }
  BEN_TRACE_LINE(174);
  if ((ben::contains_any(raw, ben::String("\"autohide\": true")) || ben::contains_any(raw, ben::String("\"autohide\":true")))) {
    s.dock_autohide = true;
  }
  BEN_TRACE_LINE(176);
  if ((ben::contains_any(raw, ben::String("\"dnd\": true")) || ben::contains_any(raw, ben::String("\"dnd\":true")))) {
    s.dnd = true;
  }
  BEN_TRACE_LINE(178);
  if ((ben::contains_any(raw, ben::String("\"style\": \"transparent\"")) || ben::contains_any(raw, ben::String("\"style\":\"transparent\"")))) {
    s.menubar_style = ben::String("transparent");
  } else {
    if ((ben::contains_any(raw, ben::String("\"style\": \"solid\"")) || ben::contains_any(raw, ben::String("\"style\":\"solid\"")))) {
      s.menubar_style = ben::String("solid");
    }
  }
  BEN_TRACE_LINE(182);
  if (ben::contains_any(raw, ben::String("\"position\": \"left\""))) {
    s.dock_position = ben::String("left");
  } else {
    if (ben::contains_any(raw, ben::String("\"position\": \"right\""))) {
      s.dock_position = ben::String("right");
    }
  }
  BEN_TRACE_LINE(186);
  if (ben::contains_any(raw, ben::String("\"allowCloud\": true"))) {
    s.ai_allow_cloud = true;
  }
  BEN_TRACE_LINE(188);
  auto m = ben::or_else(Json__as_str(Json__get(root, ben::String("model"))), ben::String(""));
  BEN_TRACE_LINE(189);
  if ((!m.empty())) {
    s.ai_model = ben::move(m);
  }
  BEN_TRACE_LINE(191);
  return s;
}

bool config__save_settings(const HearthSettings& s) {
  BEN_TRACE_FN("config__save_settings", "src/config.ben", 193);
  BEN_TRACE_LINE(194);
  auto dir = config__config_dir();
  BEN_TRACE_LINE(195);
  (void)(fs__mkdir_p(dir));
  BEN_TRACE_LINE(196);
  auto p = config__settings_file_path();
  BEN_TRACE_LINE(197);
  auto rt_str = ben::String("false");
  BEN_TRACE_LINE(198);
  if (s.reduce_transparency) {
    rt_str = ben::String("true");
  }
  BEN_TRACE_LINE(200);
  auto rg_str = ben::String("true");
  BEN_TRACE_LINE(201);
  if ((!s.real_glass)) {
    rg_str = ben::String("false");
  }
  BEN_TRACE_LINE(203);
  auto dnd_str = ben::String("false");
  BEN_TRACE_LINE(204);
  if (s.dnd) {
    dnd_str = ben::String("true");
  }
  BEN_TRACE_LINE(206);
  auto mag_str = ben::String("true");
  BEN_TRACE_LINE(207);
  if ((!s.dock_magnify)) {
    mag_str = ben::String("false");
  }
  BEN_TRACE_LINE(209);
  auto ah_str = ben::String("false");
  BEN_TRACE_LINE(210);
  if (s.dock_autohide) {
    ah_str = ben::String("true");
  }
  BEN_TRACE_LINE(212);
  auto dk_str = ben::String("false");
  BEN_TRACE_LINE(213);
  if (s.docking_enabled) {
    dk_str = ben::String("true");
  }
  BEN_TRACE_LINE(215);
  auto cl_str = ben::String("false");
  BEN_TRACE_LINE(216);
  if (s.ai_allow_cloud) {
    cl_str = ben::String("true");
  }
  BEN_TRACE_LINE(218);
  auto body = ben::String("{\n");
  BEN_TRACE_LINE(219);
  body += (ben::String("  \"layout\": \"") + ben::to_str(s.layout) + ben::String("\",\n"));
  BEN_TRACE_LINE(220);
  body += ben::String("  \"appearance\": {\n");
  BEN_TRACE_LINE(221);
  body += (ben::String("    \"mode\": \"") + ben::to_str(s.appearance_mode) + ben::String("\",\n"));
  BEN_TRACE_LINE(222);
  body += (ben::String("    \"accent\": \"") + ben::to_str(s.accent) + ben::String("\",\n"));
  BEN_TRACE_LINE(223);
  body += (ben::String("    \"glass\": 0.") + ben::to_str(s.glass_pct) + ben::String(",\n"));
  BEN_TRACE_LINE(224);
  body += (ben::String("    \"reduceTransparency\": ") + ben::to_str(rt_str) + ben::String(",\n"));
  BEN_TRACE_LINE(225);
  body += (ben::String("    \"realGlass\": ") + ben::to_str(rg_str) + ben::String("\n"));
  BEN_TRACE_LINE(226);
  body += ben::String("  },\n");
  BEN_TRACE_LINE(227);
  body += ben::String("  \"menubar\": {\n");
  BEN_TRACE_LINE(228);
  body += (ben::String("    \"style\": \"") + ben::to_str(s.menubar_style) + ben::String("\",\n"));
  BEN_TRACE_LINE(229);
  body += (ben::String("    \"logo\": \"") + ben::to_str(s.menubar_logo) + ben::String("\"\n"));
  BEN_TRACE_LINE(230);
  body += ben::String("  },\n");
  BEN_TRACE_LINE(231);
  body += ben::String("  \"dock\": {\n");
  BEN_TRACE_LINE(232);
  body += (ben::String("    \"size\": ") + ben::to_str(s.dock_size) + ben::String(",\n"));
  BEN_TRACE_LINE(233);
  body += (ben::String("    \"magnify\": ") + ben::to_str(mag_str) + ben::String(",\n"));
  BEN_TRACE_LINE(234);
  body += (ben::String("    \"position\": \"") + ben::to_str(s.dock_position) + ben::String("\",\n"));
  BEN_TRACE_LINE(235);
  body += (ben::String("    \"autohide\": ") + ben::to_str(ah_str) + ben::String("\n"));
  BEN_TRACE_LINE(236);
  body += ben::String("  },\n");
  BEN_TRACE_LINE(237);
  body += ben::String("  \"docking\": {\n");
  BEN_TRACE_LINE(238);
  body += (ben::String("    \"enabled\": ") + ben::to_str(dk_str) + ben::String(",\n"));
  BEN_TRACE_LINE(239);
  body += (ben::String("    \"gaps\": ") + ben::to_str(s.docking_gaps) + ben::String("\n"));
  BEN_TRACE_LINE(240);
  body += ben::String("  },\n");
  BEN_TRACE_LINE(241);
  body += ben::String("  \"notifications\": {\n");
  BEN_TRACE_LINE(242);
  body += (ben::String("    \"dnd\": ") + ben::to_str(dnd_str) + ben::String(",\n"));
  BEN_TRACE_LINE(243);
  body += (ben::String("    \"timeout\": ") + ben::to_str(s.notif_timeout_sec) + ben::String("\n"));
  BEN_TRACE_LINE(244);
  body += ben::String("  },\n");
  BEN_TRACE_LINE(245);
  body += ben::String("  \"ai\": {\n");
  BEN_TRACE_LINE(246);
  body += (ben::String("    \"allowCloud\": ") + ben::to_str(cl_str) + ben::String(",\n"));
  BEN_TRACE_LINE(247);
  body += (ben::String("    \"model\": \"") + ben::to_str(s.ai_model) + ben::String("\"\n"));
  BEN_TRACE_LINE(248);
  body += ben::String("  }\n");
  BEN_TRACE_LINE(249);
  body += ben::String("}\n");
  BEN_TRACE_LINE(250);
  auto r = fs__write_text(p, body);
  BEN_TRACE_LINE(251);
  return static_cast<bool>(r);
}

ben::String config___pad2(int64_t n) {
  BEN_TRACE_FN("config___pad2", "src/config.ben", 253);
  BEN_TRACE_LINE(254);
  if ((n < static_cast<int64_t>(10LL))) {
    return (ben::String("0") + ben::to_str(n));
  }
  BEN_TRACE_LINE(256);
  return ben::to_str(n);
}

ben::String config___weekday_short(int64_t w) {
  BEN_TRACE_FN("config___weekday_short", "src/config.ben", 258);
  BEN_TRACE_LINE(259);
  return [&]() -> ben::String { auto __m = (w); if (__m == 0LL) { return ben::String("Sun");
} else if (__m == 1LL) { return ben::String("Mon");
} else if (__m == 2LL) { return ben::String("Tue");
} else if (__m == 3LL) { return ben::String("Wed");
} else if (__m == 4LL) { return ben::String("Thu");
} else if (__m == 5LL) { return ben::String("Fri");
} else if (__m == 6LL) { return ben::String("Sat");
} else { return ben::String("Day");
} }();
}

ben::String config___weekday_full(int64_t w) {
  BEN_TRACE_FN("config___weekday_full", "src/config.ben", 269);
  BEN_TRACE_LINE(270);
  return [&]() -> ben::String { auto __m = (w); if (__m == 0LL) { return ben::String("Sunday");
} else if (__m == 1LL) { return ben::String("Monday");
} else if (__m == 2LL) { return ben::String("Tuesday");
} else if (__m == 3LL) { return ben::String("Wednesday");
} else if (__m == 4LL) { return ben::String("Thursday");
} else if (__m == 5LL) { return ben::String("Friday");
} else if (__m == 6LL) { return ben::String("Saturday");
} else { return ben::String("Day");
} }();
}

ben::String config___month_short(int64_t m) {
  BEN_TRACE_FN("config___month_short", "src/config.ben", 280);
  BEN_TRACE_LINE(281);
  return [&]() -> ben::String { auto __m = (m); if (__m == 0LL) { return ben::String("Jan");
} else if (__m == 1LL) { return ben::String("Feb");
} else if (__m == 2LL) { return ben::String("Mar");
} else if (__m == 3LL) { return ben::String("Apr");
} else if (__m == 4LL) { return ben::String("May");
} else if (__m == 5LL) { return ben::String("Jun");
} else if (__m == 6LL) { return ben::String("Jul");
} else if (__m == 7LL) { return ben::String("Aug");
} else if (__m == 8LL) { return ben::String("Sep");
} else if (__m == 9LL) { return ben::String("Oct");
} else if (__m == 10LL) { return ben::String("Nov");
} else if (__m == 11LL) { return ben::String("Dec");
} else { return ben::String("Mon");
} }();
}

ben::String config___month_full(int64_t m) {
  BEN_TRACE_FN("config___month_full", "src/config.ben", 296);
  BEN_TRACE_LINE(297);
  return [&]() -> ben::String { auto __m = (m); if (__m == 0LL) { return ben::String("January");
} else if (__m == 1LL) { return ben::String("February");
} else if (__m == 2LL) { return ben::String("March");
} else if (__m == 3LL) { return ben::String("April");
} else if (__m == 4LL) { return ben::String("May");
} else if (__m == 5LL) { return ben::String("June");
} else if (__m == 6LL) { return ben::String("July");
} else if (__m == 7LL) { return ben::String("August");
} else if (__m == 8LL) { return ben::String("September");
} else if (__m == 9LL) { return ben::String("October");
} else if (__m == 10LL) { return ben::String("November");
} else if (__m == 11LL) { return ben::String("December");
} else { return ben::String("Month");
} }();
}

ben::Array<ben::String> config__read_clock_strings(bool show_weekday, bool show_date, bool show_seconds, bool clock24h) {
  BEN_TRACE_FN("config__read_clock_strings", "src/config.ben", 312);
  BEN_TRACE_LINE(313);
  auto bar_s = ben::String("15:25");
  BEN_TRACE_LINE(314);
  auto big_s = ben::String("15:25");
  BEN_TRACE_LINE(315);
  auto date_s = ben::String("Friday, December 12");
  BEN_TRACE_LINE(316);
  {
    auto h = ben::ffi_dlopen(ben::String(""));
    auto fn_time = ben::ffi_dlsym(h, ben::String("time"));
    auto fn_loc = ben::ffi_dlsym(h, ben::String("localtime_r"));
    if (((fn_time != static_cast<int64_t>(0LL)) && (fn_loc != static_cast<int64_t>(0LL)))) {
      auto tbuf = ben::ffi_alloc(static_cast<int64_t>(16LL));
      auto tmbuf = ben::ffi_alloc(static_cast<int64_t>(64LL));
      if (((tbuf != static_cast<int64_t>(0LL)) && (tmbuf != static_cast<int64_t>(0LL)))) {
        ben::ffi_memset(tmbuf, static_cast<int64_t>(0LL), static_cast<int64_t>(64LL));
        (void)(ben::ffi_call1(fn_time, tbuf));
        (void)(ben::ffi_call2(fn_loc, tbuf, tmbuf));
        auto sec = ben::ffi_read_i32(tmbuf, static_cast<int64_t>(0LL));
        auto min = ben::ffi_read_i32(tmbuf, static_cast<int64_t>(4LL));
        auto hr = ben::ffi_read_i32(tmbuf, static_cast<int64_t>(8LL));
        auto mday = ben::ffi_read_i32(tmbuf, static_cast<int64_t>(12LL));
        auto mon = ben::ffi_read_i32(tmbuf, static_cast<int64_t>(16LL));
        auto wday = ben::ffi_read_i32(tmbuf, static_cast<int64_t>(24LL));
        auto hr_shown = hr;
        auto ampm = ben::String("");
        if ((!clock24h)) {
          ampm = ben::String(" AM");
          if ((hr >= static_cast<int64_t>(12LL))) {
            ampm = ben::String(" PM");
          }
          hr_shown = (hr % static_cast<int64_t>(12LL));
          if ((hr_shown == static_cast<int64_t>(0LL))) {
            hr_shown = static_cast<int64_t>(12LL);
          }
        }
        auto time_part = (ben::to_str(config___pad2(hr_shown)) + ben::String(":") + ben::to_str(config___pad2(min)));
        if (show_seconds) {
          time_part = (ben::to_str(time_part) + ben::String(":") + ben::to_str(config___pad2(sec)));
        }
        time_part = (ben::to_str(time_part) + ben::to_str(ampm));
        big_s = (ben::to_str(config___pad2(hr_shown)) + ben::String(":") + ben::to_str(config___pad2(min)));
        date_s = (ben::to_str(config___weekday_full(wday)) + ben::String(", ") + ben::to_str(config___month_full(mon)) + ben::String(" ") + ben::to_str(mday));
        auto prefix = ben::String("");
        if (show_weekday) {
          prefix = (ben::to_str(config___weekday_short(wday)) + ben::String(" "));
        }
        if (show_date) {
          prefix = (ben::to_str(prefix) + ben::to_str(config___month_short(mon)) + ben::String(" ") + ben::to_str(mday) + ben::String("  "));
        }
        bar_s = (ben::to_str(prefix) + ben::to_str(time_part));
      }
      if ((tbuf != static_cast<int64_t>(0LL))) {
        ben::ffi_free(tbuf);
      }
      if ((tmbuf != static_cast<int64_t>(0LL))) {
        ben::ffi_free(tmbuf);
      }
    }
  }
  BEN_TRACE_LINE(358);
  return ben::make_arr_or_tup(ben::move(bar_s), ben::move(big_s), ben::move(date_s));
}

ben::String config___first_nonempty_token(const ben::String& s) {
  BEN_TRACE_FN("config___first_nonempty_token", "src/config.ben", 360);
  BEN_TRACE_LINE(361);
  { auto __ben_iter = ben::str_split(s, ben::String(" "));
  for (const auto& tok : __ben_iter) {
    auto t = tok.trim();
    if ((!t.empty())) {
      return t;
    }
  } }
  BEN_TRACE_LINE(365);
  return ben::String("");
}

int64_t config___extract_proc_kb(const ben::String& line) {
  BEN_TRACE_FN("config___extract_proc_kb", "src/config.ben", 367);
  BEN_TRACE_LINE(368);
  auto parts = ben::str_split(line, ben::String(":"));
  BEN_TRACE_LINE(369);
  if ((__ben_field_or_len(parts) < static_cast<int64_t>(2LL))) {
    return static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(371);
  auto tok = config___first_nonempty_token(ben::get_idx<1>(parts));
  BEN_TRACE_LINE(372);
  return string__parse_i64(tok, static_cast<int64_t>(0LL));
}

SysTelemetry config__read_telemetry(const HearthSettings& s) {
  BEN_TRACE_FN("config__read_telemetry", "src/config.ben", 374);
  BEN_TRACE_LINE(375);
  auto load_raw = ben::or_else(fs__read_text(ben::String("/proc/loadavg")), ben::String("0.42 0.38 0.35")).trim();
  BEN_TRACE_LINE(376);
  auto load_toks = ben::str_split(load_raw, ben::String(" "));
  BEN_TRACE_LINE(377);
  auto load1 = ben::String("0.00");
  BEN_TRACE_LINE(378);
  if (((__ben_field_or_len(load_toks) > static_cast<int64_t>(0LL)) && (!ben::get_idx<0>(load_toks).empty()))) {
    load1 = ben::get_idx<0>(load_toks);
  }
  BEN_TRACE_LINE(382);
  int64_t ncpu = static_cast<int64_t>(1LL);
  BEN_TRACE_LINE(383);
  auto cpu_raw = ben::or_else(fs__read_text(ben::String("/proc/cpuinfo")), ben::String(""));
  BEN_TRACE_LINE(384);
  if ((!cpu_raw.empty())) {
    int64_t cnt = static_cast<int64_t>(0LL);
    { auto __ben_iter = ben::RsValue::field_or_lines(cpu_raw);
    for (const auto& ln : __ben_iter) {
      if (ben::str_starts_with(ln, ben::String("processor"))) {
        cnt += static_cast<int64_t>(1LL);
      }
    } }
    if ((cnt > static_cast<int64_t>(0LL))) {
      ncpu = cnt;
    }
  }
  BEN_TRACE_LINE(391);
  auto dot_parts = ben::str_split(load1, ben::String("."));
  BEN_TRACE_LINE(392);
  int64_t l_tenths = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(393);
  if ((__ben_field_or_len(dot_parts) >= static_cast<int64_t>(2LL))) {
    auto whole = string__parse_i64(ben::get_idx<0>(dot_parts), static_cast<int64_t>(0LL));
    auto frac_str = ben::get_idx<1>(dot_parts);
    int64_t f2 = static_cast<int64_t>(0LL);
    if ((__ben_field_or_len(frac_str) >= static_cast<int64_t>(2LL))) {
      f2 = string__parse_i64(ben::ben_slice(frac_str, static_cast<int64_t>(0LL), static_cast<int64_t>(2LL)), static_cast<int64_t>(0LL));
    } else {
      if ((__ben_field_or_len(frac_str) == static_cast<int64_t>(1LL))) {
        f2 = (string__parse_i64(frac_str, static_cast<int64_t>(0LL)) * static_cast<int64_t>(10LL));
      }
    }
    l_tenths = ((whole * static_cast<int64_t>(100LL)) + f2);
  }
  BEN_TRACE_LINE(402);
  auto cpu_pct = (l_tenths / ncpu);
  BEN_TRACE_LINE(403);
  if ((cpu_pct > static_cast<int64_t>(100LL))) {
    cpu_pct = static_cast<int64_t>(100LL);
  }
  BEN_TRACE_LINE(405);
  if ((cpu_pct < static_cast<int64_t>(2LL))) {
    cpu_pct = static_cast<int64_t>(4LL);
  }
  BEN_TRACE_LINE(409);
  int64_t mem_tot_kb = static_cast<int64_t>(16777216LL);
  BEN_TRACE_LINE(410);
  int64_t mem_avail_kb = static_cast<int64_t>(8388608LL);
  BEN_TRACE_LINE(411);
  auto mem_raw = ben::or_else(fs__read_text(ben::String("/proc/meminfo")), ben::String(""));
  BEN_TRACE_LINE(412);
  { auto __ben_iter = ben::RsValue::field_or_lines(mem_raw);
  for (const auto& ln : __ben_iter) {
    if (ben::str_starts_with(ln, ben::String("MemTotal:"))) {
      auto v = config___extract_proc_kb(ln);
      if ((v > static_cast<int64_t>(0LL))) {
        mem_tot_kb = v;
      }
    } else {
      if (ben::str_starts_with(ln, ben::String("MemAvailable:"))) {
        auto v = config___extract_proc_kb(ln);
        if ((v > static_cast<int64_t>(0LL))) {
          mem_avail_kb = v;
        }
      }
    }
  } }
  BEN_TRACE_LINE(421);
  auto mem_used_kb = (mem_tot_kb - mem_avail_kb);
  BEN_TRACE_LINE(422);
  auto mem_pct = ((mem_used_kb * static_cast<int64_t>(100LL)) / mem_tot_kb);
  BEN_TRACE_LINE(423);
  if ((mem_pct < static_cast<int64_t>(0LL))) {
    mem_pct = static_cast<int64_t>(0LL);
  }
  BEN_TRACE_LINE(425);
  if ((mem_pct > static_cast<int64_t>(100LL))) {
    mem_pct = static_cast<int64_t>(100LL);
  }
  BEN_TRACE_LINE(427);
  auto used_tenths = ((mem_used_kb * static_cast<int64_t>(10LL)) / static_cast<int64_t>(1048576LL));
  BEN_TRACE_LINE(428);
  auto tot_tenths = ((mem_tot_kb * static_cast<int64_t>(10LL)) / static_cast<int64_t>(1048576LL));
  BEN_TRACE_LINE(429);
  auto used_str = (ben::to_str((used_tenths / static_cast<int64_t>(10LL))) + ben::String(".") + ben::to_str((used_tenths % static_cast<int64_t>(10LL))));
  BEN_TRACE_LINE(430);
  auto tot_str = (ben::to_str((tot_tenths / static_cast<int64_t>(10LL))) + ben::String(".") + ben::to_str((tot_tenths % static_cast<int64_t>(10LL))));
  BEN_TRACE_LINE(433);
  auto up_raw = ben::or_else(fs__read_text(ben::String("/proc/uptime")), ben::String("3600.0")).trim();
  BEN_TRACE_LINE(434);
  auto up_parts = ben::str_split(up_raw, ben::String("."));
  BEN_TRACE_LINE(435);
  auto up_sec = string__parse_i64(ben::get_idx<0>(up_parts), static_cast<int64_t>(3600LL));
  BEN_TRACE_LINE(436);
  auto up_h = (up_sec / static_cast<int64_t>(3600LL));
  BEN_TRACE_LINE(437);
  auto up_m = ((up_sec % static_cast<int64_t>(3600LL)) / static_cast<int64_t>(60LL));
  BEN_TRACE_LINE(438);
  auto uptime_str = (ben::to_str(up_h) + ben::String("h ") + ben::to_str(up_m) + ben::String("m"));
  BEN_TRACE_LINE(441);
  auto net_iface = ben::String("eth0");
  BEN_TRACE_LINE(442);
  auto net_up = false;
  BEN_TRACE_LINE(443);
  auto net_devs = fs__list_dir(ben::String("/sys/class/net"));
  BEN_TRACE_LINE(444);
  { auto __ben_iter = net_devs;
  for (const auto& iface : __ben_iter) {
    if (((((iface == ben::String("lo")) || ben::str_starts_with(iface, ben::String("docker"))) || ben::str_starts_with(iface, ben::String("veth"))) || ben::str_starts_with(iface, ben::String("br-")))) {
      continue;
    }
    auto op = ben::or_else(fs__read_text((ben::String("/sys/class/net/") + ben::to_str(iface) + ben::String("/operstate"))), ben::String("")).trim();
    if ((op == ben::String("up"))) {
      net_iface = iface;
      net_up = true;
      break;
    }
  } }
  BEN_TRACE_LINE(454);
  int64_t bat_pct = (-static_cast<int64_t>(1LL));
  BEN_TRACE_LINE(455);
  auto ps_list = fs__list_dir(ben::String("/sys/class/power_supply"));
  BEN_TRACE_LINE(456);
  { auto __ben_iter = ps_list;
  for (const auto& ps : __ben_iter) {
    if (ben::str_starts_with(ps, ben::String("BAT"))) {
      auto cap_s = ben::or_else(fs__read_text((ben::String("/sys/class/power_supply/") + ben::to_str(ps) + ben::String("/capacity"))), ben::String("")).trim();
      if ((!cap_s.empty())) {
        bat_pct = string__parse_i64(cap_s, (-static_cast<int64_t>(1LL)));
        break;
      }
    }
  } }
  BEN_TRACE_LINE(463);
  auto clk = config__read_clock_strings(s.menubar_show_weekday, s.menubar_show_date, s.menubar_show_seconds, s.menubar_clock24h);
  BEN_TRACE_LINE(464);
  return SysTelemetry{ben::move(load1), ben::move(used_str), ben::move(tot_str), ben::move(mem_pct), ben::move(cpu_pct), ben::String("AMD / Vulkan"), ben::move(net_iface), net_up, bat_pct, ben::get_idx<0>(clk), ben::get_idx<1>(clk), ben::get_idx<2>(clk), ben::move(uptime_str)};
}

ben::Array<DesktopApp> config__default_dock_apps() {
  BEN_TRACE_FN("config__default_dock_apps", "src/config.ben", 479);
  BEN_TRACE_LINE(480);
  return ben::make_arr_or_tup(DesktopApp{ben::String("grove"), ben::String("Grove"), ben::String("grove"), ben::String("system-file-manager"), ben::String("System"), true, true, static_cast<int64_t>(0LL), static_cast<int64_t>(48LL), static_cast<int64_t>(158LL), static_cast<int64_t>(244LL)}, DesktopApp{ben::String("tessera"), ben::String("Tessera"), ben::String("tessera"), ben::String("utilities-terminal"), ben::String("Development"), true, true, static_cast<int64_t>(2LL), static_cast<int64_t>(52LL), static_cast<int64_t>(62LL), static_cast<int64_t>(82LL)}, DesktopApp{ben::String("sheaf"), ben::String("Sheaf"), ben::String("sheaf"), ben::String("internet-web-browser"), ben::String("Internet"), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(56LL), static_cast<int64_t>(132LL), static_cast<int64_t>(255LL)}, DesktopApp{ben::String("graft"), ben::String("Graft"), ben::String("graft"), ben::String("graft_app"), ben::String("Utilities"), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(46LL), static_cast<int64_t>(160LL), static_cast<int64_t>(67LL)}, DesktopApp{ben::String("cairn"), ben::String("Cairn"), ben::String("cairn"), ben::String("drive-harddisk"), ben::String("System"), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(230LL), static_cast<int64_t>(126LL), static_cast<int64_t>(34LL)}, DesktopApp{ben::String("orchard"), ben::String("Orchard"), ben::String("orchard"), ben::String("applications-development"), ben::String("Development"), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(155LL), static_cast<int64_t>(89LL), static_cast<int64_t>(182LL)}, DesktopApp{ben::String("trellis"), ben::String("Trellis"), ben::String("trellis"), ben::String("view-list-tree"), ben::String("Office"), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(26LL), static_cast<int64_t>(188LL), static_cast<int64_t>(156LL)}, DesktopApp{ben::String("almanac"), ben::String("Almanac"), ben::String("almanac"), ben::String("office-calendar"), ben::String("Office"), true, false, static_cast<int64_t>(1LL), static_cast<int64_t>(231LL), static_cast<int64_t>(76LL), static_cast<int64_t>(60LL)}, DesktopApp{ben::String("treetop"), ben::String("Treetop"), ben::String("treetop"), ben::String("utilities-system-monitor"), ben::String("System"), false, true, static_cast<int64_t>(0LL), static_cast<int64_t>(39LL), static_cast<int64_t>(174LL), static_cast<int64_t>(96LL)}, DesktopApp{ben::String("settings"), ben::String("Settings"), ben::String("hearth-ipc call settings open"), ben::String("configure"), ben::String("System"), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(108LL), static_cast<int64_t>(117LL), static_cast<int64_t>(132LL)});
}

ben::Option<DesktopApp> config___parse_desktop_file(const ben::String& path) {
  BEN_TRACE_FN("config___parse_desktop_file", "src/config.ben", 493);
  BEN_TRACE_LINE(494);
  auto txt = ben::or_else(fs__read_text(path), ben::String(""));
  BEN_TRACE_LINE(495);
  if (txt.empty()) {
    return ben::None;
  }
  BEN_TRACE_LINE(497);
  auto in_entry = false;
  BEN_TRACE_LINE(498);
  auto name = ben::String("");
  BEN_TRACE_LINE(499);
  auto exec_cmd = ben::String("");
  BEN_TRACE_LINE(500);
  auto icon_name = ben::String("");
  BEN_TRACE_LINE(501);
  auto cat = ben::String("Utilities");
  BEN_TRACE_LINE(502);
  auto no_disp = false;
  BEN_TRACE_LINE(503);
  { auto __ben_iter = ben::RsValue::field_or_lines(txt);
  for (const auto& raw_ln : __ben_iter) {
    auto ln = raw_ln.trim();
    if ((ln == ben::String("[Desktop Entry]"))) {
      in_entry = true;
      continue;
    }
    if ((ben::str_starts_with(ln, ben::String("[")) && (ln != ben::String("[Desktop Entry]")))) {
      break;
    }
    if ((!in_entry)) {
      continue;
    }
    if ((ben::str_starts_with(ln, ben::String("NoDisplay=true")) || ben::str_starts_with(ln, ben::String("Hidden=true")))) {
      no_disp = true;
    } else {
      if ((ben::str_starts_with(ln, ben::String("Name=")) && name.empty())) {
        name = ben::ben_slice(ln, static_cast<int64_t>(5LL), static_cast<int64_t>(ln.size()));
      } else {
        if ((ben::str_starts_with(ln, ben::String("Exec=")) && exec_cmd.empty())) {
          exec_cmd = string__replace(ben::ben_slice(ln, static_cast<int64_t>(5LL), static_cast<int64_t>(ln.size())), ben::make_arr_or_tup(ben::String(" %U"), ben::String(""), ben::String(" %u"), ben::String(""), ben::String(" %F"), ben::String(""), ben::String(" %f"), ben::String("")));
        } else {
          if ((ben::str_starts_with(ln, ben::String("Icon=")) && icon_name.empty())) {
            icon_name = ben::ben_slice(ln, static_cast<int64_t>(5LL), static_cast<int64_t>(ln.size()));
          } else {
            if (ben::str_starts_with(ln, ben::String("Categories="))) {
              auto c = ben::ben_slice(ln, static_cast<int64_t>(11LL), static_cast<int64_t>(ln.size()));
              if ((ben::contains_any(c, ben::String("Network")) || ben::contains_any(c, ben::String("WebBrowser")))) {
                cat = ben::String("Internet & Chat");
              } else {
                if (ben::contains_any(c, ben::String("Development"))) {
                  cat = ben::String("Development");
                } else {
                  if (ben::contains_any(c, ben::String("Game"))) {
                    cat = ben::String("Games");
                  } else {
                    if (((ben::contains_any(c, ben::String("Audio")) || ben::contains_any(c, ben::String("Video"))) || ben::contains_any(c, ben::String("Graphics")))) {
                      cat = ben::String("Media & Graphics");
                    } else {
                      if (ben::contains_any(c, ben::String("Office"))) {
                        cat = ben::String("Office");
                      } else {
                        if ((ben::contains_any(c, ben::String("System")) || ben::contains_any(c, ben::String("Settings")))) {
                          cat = ben::String("System");
                        }
                      }
                    }
                  }
                }
              }
            }
          }
        }
      }
    }
  } }
  BEN_TRACE_LINE(534);
  if ((no_disp || name.empty())) {
    return ben::None;
  }
  BEN_TRACE_LINE(536);
  auto id = string__replace(fs__basename(path), ben::make_arr_or_tup(ben::String(".desktop"), ben::String("")));
  BEN_TRACE_LINE(537);
  return ben::some(DesktopApp{ben::move(id), ben::move(name), ben::move(exec_cmd), ben::move(icon_name), ben::move(cat), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(72LL), static_cast<int64_t>(118LL), static_cast<int64_t>(196LL)});
}

ben::Array<DesktopApp> config__scan_installed_apps(int64_t max_count) {
  BEN_TRACE_FN("config__scan_installed_apps", "src/config.ben", 551);
  BEN_TRACE_LINE(552);
  auto out = config__default_dock_apps();
  BEN_TRACE_LINE(553);
  auto home = ben::or_else(ben::env_get(ben::String("HOME")), ben::String("/tmp"));
  BEN_TRACE_LINE(554);
  auto dirs = ben::make_arr_or_tup((ben::to_str(home) + ben::String("/.local/share/applications")), ben::String("/run/current-system/sw/share/applications"), ben::String("/usr/share/applications"));
  BEN_TRACE_LINE(559);
  { auto __ben_iter = dirs;
  for (const auto& d : __ben_iter) {
    if ((!fs__path_exists(d))) {
      continue;
    }
    auto files = fs__list_dir(d);
    { auto __ben_iter = files;
    for (const auto& f : __ben_iter) {
      if ((__ben_field_or_len(out) >= max_count)) {
        return out;
      }
      if ((!ben::str_ends_with(f, ben::String(".desktop")))) {
        continue;
      }
      auto app_opt = config___parse_desktop_file((ben::to_str(d) + ben::String("/") + ben::to_str(f)));
      if (app_opt.is_some()) {
        auto app = app_opt.unwrap();
        auto dup = false;
        { auto __ben_iter = out;
        for (const auto& ex : __ben_iter) {
          if (((ex.name == app.name) || (ex.id == app.id))) {
            dup = true;
            break;
          }
        } }
        if ((!dup)) {
          out.push_back(app);
        }
      }
    } }
  } }
  BEN_TRACE_LINE(578);
  return out;
}

