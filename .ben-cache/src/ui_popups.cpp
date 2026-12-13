#include "ben_common.hpp"

Color ui_popups__glass_menu_bg(const HearthSettings& s) {
  BEN_TRACE_FN("ui_popups__glass_menu_bg", "src/ui_popups.ben", 37);
  BEN_TRACE_LINE(38);
  if ((s.appearance_mode == ben::String("light"))) {
    if (s.reduce_transparency) {
      return ui__rgba(static_cast<int64_t>(248LL), static_cast<int64_t>(248LL), static_cast<int64_t>(250LL), static_cast<int64_t>(255LL));
    }
    return ui__rgba(static_cast<int64_t>(248LL), static_cast<int64_t>(248LL), static_cast<int64_t>(250LL), static_cast<int64_t>(205LL));
  }
  BEN_TRACE_LINE(42);
  if (s.reduce_transparency) {
    return ui__rgba(static_cast<int64_t>(34LL), static_cast<int64_t>(36LL), static_cast<int64_t>(42LL), static_cast<int64_t>(255LL));
  }
  BEN_TRACE_LINE(44);
  return ui__rgba(static_cast<int64_t>(38LL), static_cast<int64_t>(40LL), static_cast<int64_t>(46LL), static_cast<int64_t>(188LL));
}

Color ui_popups__glass_card_bg(const HearthSettings& s) {
  BEN_TRACE_FN("ui_popups__glass_card_bg", "src/ui_popups.ben", 46);
  BEN_TRACE_LINE(47);
  if ((s.appearance_mode == ben::String("light"))) {
    if (s.reduce_transparency) {
      return ui__rgba(static_cast<int64_t>(245LL), static_cast<int64_t>(246LL), static_cast<int64_t>(248LL), static_cast<int64_t>(255LL));
    }
    return ui__rgba(static_cast<int64_t>(246LL), static_cast<int64_t>(247LL), static_cast<int64_t>(250LL), static_cast<int64_t>(212LL));
  }
  BEN_TRACE_LINE(51);
  if (s.reduce_transparency) {
    return ui__rgba(static_cast<int64_t>(32LL), static_cast<int64_t>(35LL), static_cast<int64_t>(40LL), static_cast<int64_t>(255LL));
  }
  BEN_TRACE_LINE(53);
  return ui__rgba(static_cast<int64_t>(34LL), static_cast<int64_t>(37LL), static_cast<int64_t>(44LL), static_cast<int64_t>(196LL));
}

Color ui_popups__glass_rim_col(const HearthSettings& s) {
  BEN_TRACE_FN("ui_popups__glass_rim_col", "src/ui_popups.ben", 55);
  BEN_TRACE_LINE(56);
  if ((s.appearance_mode == ben::String("light"))) {
    return ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(32LL));
  }
  BEN_TRACE_LINE(58);
  return ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(42LL));
}

Color ui_popups__glass_inner_bg(const HearthSettings& s) {
  BEN_TRACE_FN("ui_popups__glass_inner_bg", "src/ui_popups.ben", 60);
  BEN_TRACE_LINE(61);
  if ((s.appearance_mode == ben::String("light"))) {
    return ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(150LL));
  }
  BEN_TRACE_LINE(63);
  return ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(18LL));
}

Color ui_popups__fg_main(const HearthSettings& s) {
  BEN_TRACE_FN("ui_popups__fg_main", "src/ui_popups.ben", 65);
  BEN_TRACE_LINE(66);
  if ((s.appearance_mode == ben::String("light"))) {
    return ui__rgb(static_cast<int64_t>(28LL), static_cast<int64_t>(30LL), static_cast<int64_t>(34LL));
  }
  BEN_TRACE_LINE(68);
  return ui__rgb(static_cast<int64_t>(244LL), static_cast<int64_t>(246LL), static_cast<int64_t>(250LL));
}

Color ui_popups__fg_dim(const HearthSettings& s) {
  BEN_TRACE_FN("ui_popups__fg_dim", "src/ui_popups.ben", 70);
  BEN_TRACE_LINE(71);
  if ((s.appearance_mode == ben::String("light"))) {
    return ui__rgb(static_cast<int64_t>(100LL), static_cast<int64_t>(108LL), static_cast<int64_t>(118LL));
  }
  BEN_TRACE_LINE(73);
  return ui__rgb(static_cast<int64_t>(158LL), static_cast<int64_t>(166LL), static_cast<int64_t>(178LL));
}

Color ui_popups__accent_col() {
  BEN_TRACE_FN("ui_popups__accent_col", "src/ui_popups.ben", 75);
  BEN_TRACE_LINE(76);
  return ui__rgb(static_cast<int64_t>(10LL), static_cast<int64_t>(132LL), static_cast<int64_t>(255LL));
}

El ui_popups___glass_menu_separator(const HearthSettings& s) {
  BEN_TRACE_FN("ui_popups___glass_menu_separator", "src/ui_popups.ben", 78);
  BEN_TRACE_LINE(80);
  auto sep_c = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(33LL));
  BEN_TRACE_LINE(81);
  if ((s.appearance_mode == ben::String("light"))) {
    sep_c = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(28LL));
  }
  BEN_TRACE_LINE(83);
  return ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String(""), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(10LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("")), ui__Column(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::make_arr_or_tup(ui__Label(ben::String(""), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(4LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("")), ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), true, sep_c, ben::String(""), {}), ui__Label(ben::String(""), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(5LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("")))), ui__Label(ben::String(""), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(10LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String(""))));
}

El ui_popups___menu_item(const HearthSettings& s, const ben::String& txt, const ben::String& act, bool checked, const ben::String& shortcut) {
  BEN_TRACE_FN("ui_popups___menu_item", "src/ui_popups.ben", 93);
  BEN_TRACE_LINE(97);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(98);
  auto chk_text = ben::String("");
  BEN_TRACE_LINE(99);
  if (checked) {
    chk_text = ben::String("@icon:checkmark-symbolic");
  }
  BEN_TRACE_LINE(101);
  auto key_fg = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(140LL));
  BEN_TRACE_LINE(102);
  if ((s.appearance_mode == ben::String("light"))) {
    key_fg = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(128LL));
  }
  BEN_TRACE_LINE(104);
  ben::Array<El> ch = ben::make_arr_or_tup(ui__Label(ben::String(""), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(5LL), static_cast<int64_t>(27LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("")), ui__Label(chk_text, static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(16LL), static_cast<int64_t>(27LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Label(txt, static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(27LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")));
  BEN_TRACE_LINE(109);
  if ((!shortcut.empty())) {
    ch.push_back(ui__Label(shortcut, static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(27LL), static_cast<int64_t>(0LL), static_cast<int64_t>(2LL), key_fg, ben::String("")));
  }
  BEN_TRACE_LINE(111);
  ch.push_back(ui__Label(ben::String(""), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(10LL), static_cast<int64_t>(27LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("")));
  BEN_TRACE_LINE(112);
  return ui__Row(static_cast<int64_t>(2LL), static_cast<int64_t>(0LL), static_cast<int64_t>(27LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(9LL), false, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), act, ch);
}

El ui_popups__build_dropdown_menu(const ShellUiState& st) {
  BEN_TRACE_FN("ui_popups__build_dropdown_menu", "src/ui_popups.ben", 114);
  BEN_TRACE_LINE(115);
  auto s = st.settings;
  BEN_TRACE_LINE(116);
  ben::Array<El> items;
  BEN_TRACE_LINE(117);
  int64_t mx = static_cast<int64_t>(12LL);
  BEN_TRACE_LINE(118);
  int64_t mw = static_cast<int64_t>(250LL);
  BEN_TRACE_LINE(119);
  if ((st.active_menu == ben::String("system"))) {
    mx = static_cast<int64_t>(8LL);
    mw = static_cast<int64_t>(252LL);
    items = ben::make_arr_or_tup(ui_popups___menu_item(s, ben::String("About This Computer"), ben::String("action:about"), false, ben::String("")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("System Settings…"), ben::String("popup:settings"), false, ben::String("")), ui_popups___menu_item(s, ben::String("Orchard App Store…"), ben::String("action:open_orchard"), false, ben::String("")), ui_popups___menu_item(s, ben::String("Spotlight Search…"), ben::String("popup:search"), false, ben::String("Super+Space")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Sleep"), ben::String("action:sleep"), false, ben::String("")), ui_popups___menu_item(s, ben::String("Restart…"), ben::String("action:reboot"), false, ben::String("")), ui_popups___menu_item(s, ben::String("Shut Down…"), ben::String("action:poweroff"), false, ben::String("")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Lock Screen"), ben::String("popup:lock"), false, ben::String("Super+L")), ui_popups___menu_item(s, ben::String("Log Out…"), ben::String("action:logout"), false, ben::String("Shift+Super+Q")));
  } else {
    if ((st.active_menu == ben::String("app"))) {
      mx = static_cast<int64_t>(42LL);
      mw = static_cast<int64_t>(244LL);
      items = ben::make_arr_or_tup(ui_popups___menu_item(s, (ben::String("About ") + ben::to_str(st.focused_app)), ben::String("action:about"), false, ben::String("")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Settings…"), ben::String("popup:settings"), false, ben::String("Ctrl+,")), ui_popups___menu_item(s, ben::String("Overview & Windows"), ben::String("popup:overview"), false, ben::String("Super+Tab")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, (ben::String("Hide ") + ben::to_str(st.focused_app)), ben::String("menu:close"), false, ben::String("Ctrl+H")), ui_popups___menu_item(s, (ben::String("Quit ") + ben::to_str(st.focused_app)), ben::String("menu:close"), false, ben::String("Ctrl+Q")));
    } else {
      if ((st.active_menu == ben::String("file"))) {
        mx = static_cast<int64_t>(104LL);
        mw = static_cast<int64_t>(248LL);
        items = ben::make_arr_or_tup(ui_popups___menu_item(s, ben::String("New Window"), ben::String("action:new_window"), false, ben::String("Ctrl+N")), ui_popups___menu_item(s, ben::String("Spotlight Search…"), ben::String("popup:search"), false, ben::String("Super+Space")), ui_popups___menu_item(s, ben::String("Open Launchpad"), ben::String("popup:launchpad"), false, ben::String("")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Take Screenshot…"), ben::String("popup:screenshot"), false, ben::String("Print")), ui_popups___menu_item(s, ben::String("Close Menu"), ben::String("menu:close"), false, ben::String("Esc")));
      } else {
        if ((st.active_menu == ben::String("edit"))) {
          mx = static_cast<int64_t>(148LL);
          mw = static_cast<int64_t>(256LL);
          items = ben::make_arr_or_tup(ui_popups___menu_item(s, ben::String("Clipboard History…"), ben::String("popup:clipboard"), false, ben::String("Super+V")), ui_popups___menu_item(s, ben::String("Voice Assistant…"), ben::String("action:voice"), false, ben::String("Super+Alt+Space")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Dark Mode"), ben::String("toggle:appearance"), (s.appearance_mode == ben::String("dark")), ben::String("")), ui_popups___menu_item(s, ben::String("Do Not Disturb"), ben::String("toggle:dnd"), s.dnd, ben::String("")));
        } else {
          if ((st.active_menu == ben::String("view"))) {
            mx = static_cast<int64_t>(192LL);
            mw = static_cast<int64_t>(252LL);
            auto is_panel = (s.layout == ben::String("panel"));
            items = ben::make_arr_or_tup(ui_popups___menu_item(s, ben::String("macOS Menu Bar + Dock"), ben::String("set:layout:mac"), (!is_panel), ben::String("")), ui_popups___menu_item(s, ben::String("Classic Bottom Panel"), ben::String("set:layout:panel"), is_panel, ben::String("")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Dock Auto-Hide"), ben::String("toggle:dock_autohide"), s.dock_autohide, ben::String("")), ui_popups___menu_item(s, ben::String("Dock Magnification"), ben::String("toggle:dock_magnify"), s.dock_magnify, ben::String("")), ui_popups___menu_item(s, ben::String("Arbor Window Docking"), ben::String("toggle:docking"), s.docking_enabled, ben::String("")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Show Overview"), ben::String("popup:overview"), false, ben::String("Super+O")));
          } else {
            if ((st.active_menu == ben::String("window"))) {
              mx = static_cast<int64_t>(240LL);
              mw = static_cast<int64_t>(240LL);
              items = ben::make_arr_or_tup(ui_popups___menu_item(s, ben::String("Workspace 1"), ben::String("ws:1"), (st.active_ws == static_cast<int64_t>(1LL)), ben::String("Super+1")), ui_popups___menu_item(s, ben::String("Workspace 2"), ben::String("ws:2"), (st.active_ws == static_cast<int64_t>(2LL)), ben::String("Super+2")), ui_popups___menu_item(s, ben::String("Workspace 3"), ben::String("ws:3"), (st.active_ws == static_cast<int64_t>(3LL)), ben::String("Super+3")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("Window Switcher"), ben::String("popup:overview"), false, ben::String("Alt+Tab")));
            } else {
              mx = static_cast<int64_t>(304LL);
              mw = static_cast<int64_t>(244LL);
              items = ben::make_arr_or_tup(ui_popups___menu_item(s, ben::String("Hearth Help & Shortcuts"), ben::String("popup:overview"), false, ben::String("Super+/")), ui_popups___menu_item(s, ben::String("Getting Started"), ben::String("popup:settings"), false, ben::String("")), ui_popups___menu_item(s, ben::String("Keyboard Shortcuts"), ben::String("set:pane:shortcuts"), false, ben::String("")), ui_popups___glass_menu_separator(s), ui_popups___menu_item(s, ben::String("System Settings…"), ben::String("popup:settings"), false, ben::String("")));
            }
          }
        }
      }
    }
  }
  BEN_TRACE_LINE(204);
  auto my = ui_anim__animate_i64(ben::String("menu_y"), static_cast<int64_t>(32LL), static_cast<int64_t>(140LL));
  BEN_TRACE_LINE(205);
  return ui__Popup(mx, my, mw, ben::String("menu:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(5LL), static_cast<int64_t>(0LL), mw, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(14LL), ui_popups__glass_menu_bg(s), ui_popups__glass_rim_col(s), ben::String(""), items); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups___cc_toggle_row(const ben::String& icon, const ben::String& title, const ben::String& detail, bool on, const ben::String& act, const Color& fg, const Color& dim, const Color& acc, const Color& off_bg, bool show_more) {
  BEN_TRACE_FN("ui_popups___cc_toggle_row", "src/ui_popups.ben", 209);
  BEN_TRACE_LINE(210);
  auto circle_bg = off_bg;
  BEN_TRACE_LINE(211);
  auto icon_fg = fg;
  BEN_TRACE_LINE(212);
  if (on) {
    circle_bg = acc;
    icon_fg = ui__rgb(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
  }
  BEN_TRACE_LINE(215);
  ben::Array<El> ch = ben::make_arr_or_tup(ui__Button((ben::String("@icon:") + ben::to_str(icon)), static_cast<int64_t>(30LL), static_cast<int64_t>(30LL), static_cast<int64_t>(6LL), static_cast<int64_t>(15LL), static_cast<int64_t>(14LL), true, false, true, true, circle_bg, true, icon_fg, act), ui__Column(static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::make_arr_or_tup(ui__Label(title, static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, act), ui__Label(detail, static_cast<int64_t>(10LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, act))));
  BEN_TRACE_LINE(222);
  if (show_more) {
    ch.push_back(ui__Label(ben::String("›"), static_cast<int64_t>(15LL), false, false, static_cast<int64_t>(12LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(2LL), dim, act));
  }
  BEN_TRACE_LINE(224);
  return ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(36LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, act, ch);
}

El ui_popups__build_control_center(const ShellUiState& st, int64_t win_w) {
  BEN_TRACE_FN("ui_popups__build_control_center", "src/ui_popups.ben", 226);
  BEN_TRACE_LINE(227);
  auto s = st.settings;
  BEN_TRACE_LINE(228);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(229);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(230);
  auto card_bg = ui_popups__glass_card_bg(s);
  BEN_TRACE_LINE(231);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(232);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(233);
  auto acc = ui_popups__accent_col();
  BEN_TRACE_LINE(234);
  auto off_circle = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(34LL));
  BEN_TRACE_LINE(235);
  if ((s.appearance_mode == ben::String("light"))) {
    off_circle = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(22LL));
  }
  BEN_TRACE_LINE(238);
  auto wifi_txt = ben::String("Off");
  BEN_TRACE_LINE(239);
  if (st.sys.network.connected) {
    wifi_txt = st.sys.network.ssid;
  } else {
    if (s.wifi_enabled) {
      if (st.telemetry.net_up) {
        wifi_txt = st.telemetry.net_iface;
      } else {
        wifi_txt = ben::String("On");
      }
    }
  }
  BEN_TRACE_LINE(246);
  auto bt_txt = st.sys.bluetooth.summary;
  BEN_TRACE_LINE(247);
  if (bt_txt.empty()) {
    if (s.bt_enabled) {
      bt_txt = ben::String("On");
    } else {
      bt_txt = ben::String("Off");
    }
  }
  BEN_TRACE_LINE(252);
  auto ns_txt = ben::String("Off");
  BEN_TRACE_LINE(253);
  if (s.night_shift) {
    ns_txt = (ben::to_str(s.night_temp) + ben::String(" K"));
  }
  BEN_TRACE_LINE(255);
  auto dnd_txt = ben::String("Off");
  BEN_TRACE_LINE(256);
  if (s.dnd) {
    dnd_txt = ben::String("Do Not Disturb");
  }
  BEN_TRACE_LINE(258);
  auto dark_txt = ben::String("Off");
  BEN_TRACE_LINE(259);
  if ((s.appearance_mode == ben::String("dark"))) {
    dark_txt = ben::String("On");
  }
  BEN_TRACE_LINE(262);
  auto play_icon = ben::String("media-playback-start-symbolic");
  BEN_TRACE_LINE(263);
  if ((st.sys.mpris_status == ben::String("Playing"))) {
    play_icon = ben::String("media-playback-pause-symbolic");
  }
  BEN_TRACE_LINE(265);
  auto media_sub = st.sys.mpris_artist;
  BEN_TRACE_LINE(266);
  if (media_sub.empty()) {
    if ((!st.sys.mpris_player.empty())) {
      media_sub = (ben::to_str(st.sys.mpris_player) + ben::String(" · ") + ben::to_str(st.sys.mpris_status));
    } else {
      media_sub = ben::String("Not Playing");
    }
  }
  BEN_TRACE_LINE(272);
  auto vol_txt = (ben::to_str(s.volume_pct) + ben::String("%"));
  BEN_TRACE_LINE(273);
  if (s.volume_muted) {
    vol_txt = ben::String("Muted");
  }
  BEN_TRACE_LINE(276);
  auto wifi_icon = ben::String("network-wireless-symbolic|network-wireless-connected-100");
  BEN_TRACE_LINE(277);
  if ((!s.wifi_enabled)) {
    wifi_icon = ben::String("network-wireless-offline-symbolic|network-wireless-disconnected");
  }
  BEN_TRACE_LINE(280);
  int64_t pw = static_cast<int64_t>(348LL);
  BEN_TRACE_LINE(281);
  auto px = ((win_w - pw) - static_cast<int64_t>(10LL));
  BEN_TRACE_LINE(282);
  auto py = ui_anim__animate_i64(ben::String("cc_y"), static_cast<int64_t>(34LL), static_cast<int64_t>(140LL));
  BEN_TRACE_LINE(284);
  return ui__Popup(px, py, pw, ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(11LL), static_cast<int64_t>(10LL), pw, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), card_bg, rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(6LL), static_cast<int64_t>(160LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String(""), ben::make_arr_or_tup(ui_popups___cc_toggle_row(wifi_icon, ben::String("Wi-Fi"), wifi_txt, s.wifi_enabled, ben::String("toggle:wifi"), fg, dim, acc, off_circle, true), ui_popups___cc_toggle_row(ben::String("network-bluetooth-symbolic|bluetooth-active"), ben::String("Bluetooth"), bt_txt, s.bt_enabled, ben::String("toggle:bt"), fg, dim, acc, off_circle, true), ui_popups___cc_toggle_row(ben::String("redshift-status-on|weather-clear-night-symbolic"), ben::String("Night Shift"), ns_txt, s.night_shift, ben::String("toggle:night_shift"), fg, dim, ui__rgb(static_cast<int64_t>(246LL), static_cast<int64_t>(116LL), static_cast<int64_t>(0LL)), off_circle, true))), ui__Column(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::make_arr_or_tup(ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(64LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String("toggle:dnd"), [&]() { auto _v0 = ui_popups___cc_toggle_row(ben::String("notifications-disabled-symbolic|notifications-symbolic"), ben::String("Focus"), dnd_txt, s.dnd, ben::String("toggle:dnd"), fg, dim, ui__rgb(static_cast<int64_t>(94LL), static_cast<int64_t>(92LL), static_cast<int64_t>(230LL)), off_circle, false); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()), ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(64LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String("toggle:appearance"), [&]() { auto _v0 = ui_popups___cc_toggle_row(ben::String("contrast-symbolic|weather-clear-night-symbolic"), ben::String("Dark Mode"), dark_txt, (s.appearance_mode == ben::String("dark")), ben::String("toggle:appearance"), fg, dim, acc, off_circle, false); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()))))), ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Display"), static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label((ben::to_str(s.brightness_pct) + ben::String("%")), static_cast<int64_t>(11LL), false, true, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")), ui__Button(ben::String("−"), static_cast<int64_t>(22LL), static_cast<int64_t>(20LL), static_cast<int64_t>(2LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), true, false, true, true, off_circle, true, fg, ben::String("bright:down")), ui__Button(ben::String("+"), static_cast<int64_t>(22LL), static_cast<int64_t>(20LL), static_cast<int64_t>(2LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), true, false, true, true, off_circle, true, fg, ben::String("bright:up")))), ui__Button(ben::String(""), static_cast<int64_t>(0LL), static_cast<int64_t>(22LL), static_cast<int64_t>(0LL), static_cast<int64_t>(11LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("slider:brightness")))), ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Sound"), static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label(vol_txt, static_cast<int64_t>(11LL), false, true, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")), ui__Button(ben::String("@icon:audio-volume-muted-symbolic"), static_cast<int64_t>(22LL), static_cast<int64_t>(20LL), static_cast<int64_t>(3LL), static_cast<int64_t>(10LL), static_cast<int64_t>(11LL), true, false, true, true, off_circle, true, fg, ben::String("toggle:mute")), ui__Button(ben::String("−"), static_cast<int64_t>(22LL), static_cast<int64_t>(20LL), static_cast<int64_t>(2LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), true, false, true, true, off_circle, true, fg, ben::String("vol:down")), ui__Button(ben::String("+"), static_cast<int64_t>(22LL), static_cast<int64_t>(20LL), static_cast<int64_t>(2LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), true, false, true, true, off_circle, true, fg, ben::String("vol:up")))), ui__Button(ben::String(""), static_cast<int64_t>(0LL), static_cast<int64_t>(22LL), static_cast<int64_t>(0LL), static_cast<int64_t>(11LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("slider:volume")))), ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String(""), [&]() { auto _v0 = ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Button(ben::String("@icon:audio-x-generic|media-optical"), static_cast<int64_t>(40LL), static_cast<int64_t>(40LL), static_cast<int64_t>(8LL), static_cast<int64_t>(10LL), static_cast<int64_t>(18LL), true, false, true, true, off_circle, true, fg, ben::String("media:play_pause")), ui__Column(static_cast<int64_t>(2LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::make_arr_or_tup(ui__Label(st.sys.mpris_title, static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Label(media_sub, static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))), ui__Button(ben::String("@icon:media-skip-backward-symbolic"), static_cast<int64_t>(28LL), static_cast<int64_t>(28LL), static_cast<int64_t>(5LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, false, true, true, off_circle, true, fg, ben::String("media:prev")), ui__Button((ben::String("@icon:") + ben::to_str(play_icon)), static_cast<int64_t>(30LL), static_cast<int64_t>(30LL), static_cast<int64_t>(5LL), static_cast<int64_t>(15LL), static_cast<int64_t>(13LL), true, false, true, true, acc, true, ui__rgb(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL)), ben::String("media:play_pause")), ui__Button(ben::String("@icon:media-skip-forward-symbolic"), static_cast<int64_t>(28LL), static_cast<int64_t>(28LL), static_cast<int64_t>(5LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, false, true, true, off_circle, true, fg, ben::String("media:next")))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups___calendar_widget(const HearthSettings& s, const ben::String& date_big) {
  BEN_TRACE_FN("ui_popups___calendar_widget", "src/ui_popups.ben", 343);
  BEN_TRACE_LINE(344);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(345);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(346);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(347);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(348);
  auto acc = ui_popups__accent_col();
  BEN_TRACE_LINE(350);
  int64_t today_dom = static_cast<int64_t>(13LL);
  BEN_TRACE_LINE(351);
  auto parts = ben::str_split(date_big, ben::String(" "));
  BEN_TRACE_LINE(352);
  if ((__ben_field_or_len(parts) > static_cast<int64_t>(0LL))) {
    auto last_tok = parts[(__ben_field_or_len(parts) - static_cast<int64_t>(1LL))];
    auto parsed = string__parse_i64(last_tok, static_cast<int64_t>(0LL));
    if (((parsed >= static_cast<int64_t>(1LL)) && (parsed <= static_cast<int64_t>(31LL)))) {
      today_dom = ben::move(parsed);
    }
  }
  BEN_TRACE_LINE(358);
  auto hdr = ui__Row(static_cast<int64_t>(2LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Su"), static_cast<int64_t>(10LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Label(ben::String("Mo"), static_cast<int64_t>(10LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Label(ben::String("Tu"), static_cast<int64_t>(10LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Label(ben::String("We"), static_cast<int64_t>(10LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Label(ben::String("Th"), static_cast<int64_t>(10LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Label(ben::String("Fr"), static_cast<int64_t>(10LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Label(ben::String("Sa"), static_cast<int64_t>(10LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(1LL), dim, ben::String(""))));
  BEN_TRACE_LINE(369);
  ben::Array<El> rows = ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(date_big, static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label(ben::String("2026"), static_cast<int64_t>(11LL), false, true, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))), ben::move(hdr));
  BEN_TRACE_LINE(377);
  int64_t d = (-static_cast<int64_t>(1LL));
  BEN_TRACE_LINE(378);
  int64_t r = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(379);
  while ((r < static_cast<int64_t>(5LL))) {
    ben::Array<El> cells;
    int64_t c = static_cast<int64_t>(0LL);
    while ((c < static_cast<int64_t>(7LL))) {
      if (((d >= static_cast<int64_t>(1LL)) && (d <= static_cast<int64_t>(31LL)))) {
        auto is_today = (d == today_dom);
        auto cbg = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL));
        auto cfg = fg;
        if (is_today) {
          cbg = acc;
          cfg = ui__rgb(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
        }
        cells.push_back(ui__Button(ben::to_str(d), static_cast<int64_t>(36LL), static_cast<int64_t>(22LL), static_cast<int64_t>(2LL), static_cast<int64_t>(11LL), static_cast<int64_t>(11LL), is_today, false, true, true, cbg, true, cfg, ben::String("popup:notifications")));
      } else {
        cells.push_back(ui__Label(ben::String(""), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(36LL), static_cast<int64_t>(22LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("")));
      }
      d += static_cast<int64_t>(1LL);
      c += static_cast<int64_t>(1LL);
    }
    rows.push_back(ui__Row(static_cast<int64_t>(2LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), cells));
    r += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(398);
  return ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(4LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String(""), rows);
}

El ui_popups__build_notification_center(const ShellUiState& st, int64_t win_w) {
  BEN_TRACE_FN("ui_popups__build_notification_center", "src/ui_popups.ben", 400);
  BEN_TRACE_LINE(401);
  auto s = st.settings;
  BEN_TRACE_LINE(402);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(403);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(404);
  auto card_bg = ui_popups__glass_card_bg(s);
  BEN_TRACE_LINE(405);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(406);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(407);
  int64_t pw = static_cast<int64_t>(356LL);
  BEN_TRACE_LINE(408);
  auto px = ((win_w - pw) - static_cast<int64_t>(10LL));
  BEN_TRACE_LINE(409);
  auto py = ui_anim__animate_i64(ben::String("nc_y"), static_cast<int64_t>(34LL), static_cast<int64_t>(140LL));
  BEN_TRACE_LINE(411);
  ben::Array<El> cards;
  BEN_TRACE_LINE(412);
  { auto __ben_iter = st.notifs;
  for (const auto& n : __ben_iter) {
    cards.push_back(ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(4LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(n.app, static_cast<int64_t>(11LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), ui_popups__accent_col(), ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label(n.time_str, static_cast<int64_t>(11LL), false, true, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))), ui__Label(n.summary, static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__WrapLabel(n.body, static_cast<int64_t>(12LL), false, dim))));
  } }
  BEN_TRACE_LINE(422);
  if ((__ben_field_or_len(cards) == static_cast<int64_t>(0LL))) {
    cards.push_back(ui__Card(static_cast<int64_t>(16LL), static_cast<int64_t>(4LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("No Notifications"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), fg, ben::String("")), ui__Label(ben::String("You are all caught up."), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), dim, ben::String("")))));
  }
  BEN_TRACE_LINE(428);
  return ui__Popup(px, py, pw, ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(12LL), static_cast<int64_t>(10LL), pw, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), card_bg, rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Notifications"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Switch(ben::String("DND"), s.dnd, static_cast<int64_t>(76LL), ben::String("toggle:dnd")), ui__Button(ben::String("Clear All"), static_cast<int64_t>(0LL), static_cast<int64_t>(24LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), static_cast<int64_t>(11LL), true, false, true, true, sub_bg, true, fg, ben::String("notif:clear")))), ui_popups___calendar_widget(s, st.telemetry.date_big), ui__Column(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, cards))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups__build_clipboard_popup(const ShellUiState& st, int64_t win_w) {
  BEN_TRACE_FN("ui_popups__build_clipboard_popup", "src/ui_popups.ben", 440);
  BEN_TRACE_LINE(441);
  auto s = st.settings;
  BEN_TRACE_LINE(442);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(443);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(444);
  int64_t pw = static_cast<int64_t>(330LL);
  BEN_TRACE_LINE(445);
  auto px = ((win_w - pw) - static_cast<int64_t>(160LL));
  BEN_TRACE_LINE(446);
  ben::Array<El> rows;
  BEN_TRACE_LINE(447);
  { auto __ben_iter = st.clipboard;
  for (const auto& item : __ben_iter) {
    rows.push_back(ui__Button((ben::to_str(item.preview) + ben::String("  (") + ben::to_str(item.age) + ben::String(")")), static_cast<int64_t>(0LL), static_cast<int64_t>(30LL), static_cast<int64_t>(10LL), static_cast<int64_t>(8LL), static_cast<int64_t>(12LL), true, false, true, true, ui_popups__glass_inner_bg(s), true, fg, (ben::String("clip:") + ben::to_str(item.id))));
  } }
  BEN_TRACE_LINE(449);
  return ui__Popup(px, static_cast<int64_t>(34LL), pw, ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(12LL), static_cast<int64_t>(8LL), pw, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), ui_popups__glass_card_bg(s), ui_popups__glass_rim_col(s), ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Clipboard History (hearth-clipboard)"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Button(ben::String("Done"), static_cast<int64_t>(54LL), static_cast<int64_t>(24LL), static_cast<int64_t>(8LL), static_cast<int64_t>(12LL), static_cast<int64_t>(11LL), true, false, true, true, ui_popups__glass_inner_bg(s), true, fg, ben::String("popup:close")))), ui__Column(static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, rows))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups___search_row(const ben::String& left_txt, const ben::String& right_txt, const ben::String& act, const Color& bg, const Color& fg, const Color& dim) {
  BEN_TRACE_FN("ui_popups___search_row", "src/ui_popups.ben", 460);
  BEN_TRACE_LINE(461);
  return ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(10LL), static_cast<int64_t>(34LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(9LL), true, bg, act, ben::make_arr_or_tup(ui__Label(left_txt, static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, act), ui__Label(right_txt, static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, act)));
}

ben::String ui_popups__eval_calc_expr(const ben::String& raw_expr) {
  BEN_TRACE_FN("ui_popups__eval_calc_expr", "src/ui_popups.ben", 466);
  BEN_TRACE_LINE(468);
  auto e = raw_expr.trim();
  BEN_TRACE_LINE(469);
  if (e.empty()) {
    return ben::String("");
  }
  BEN_TRACE_LINE(471);
  int64_t op_idx = (-static_cast<int64_t>(1LL));
  BEN_TRACE_LINE(472);
  auto op_ch = ben::String("");
  BEN_TRACE_LINE(473);
  int64_t i = static_cast<int64_t>(1LL);
  BEN_TRACE_LINE(474);
  while ((i < __ben_field_or_len(e))) {
    auto c = ben::ben_slice(e, i, (i + static_cast<int64_t>(1LL)));
    if (((((c == ben::String("+")) || (c == ben::String("-"))) || (c == ben::String("*"))) || (c == ben::String("/")))) {
      op_idx = i;
      op_ch = c;
      break;
    }
    i += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(481);
  if (((op_idx <= static_cast<int64_t>(0LL)) || ((op_idx + static_cast<int64_t>(1LL)) >= __ben_field_or_len(e)))) {
    return ben::String("");
  }
  BEN_TRACE_LINE(483);
  auto lhs_s = ben::ben_slice(e, static_cast<int64_t>(0LL), op_idx).trim();
  BEN_TRACE_LINE(484);
  auto rhs_s = ben::ben_slice(e, (op_idx + static_cast<int64_t>(1LL)), static_cast<int64_t>(e.size())).trim();
  BEN_TRACE_LINE(485);
  auto lhs = string__parse_i64(lhs_s, (-static_cast<int64_t>(999999999LL)));
  BEN_TRACE_LINE(486);
  auto rhs = string__parse_i64(rhs_s, (-static_cast<int64_t>(999999999LL)));
  BEN_TRACE_LINE(487);
  if (((lhs == (-static_cast<int64_t>(999999999LL))) || (rhs == (-static_cast<int64_t>(999999999LL))))) {
    return ben::String("");
  }
  BEN_TRACE_LINE(489);
  if ((op_ch == ben::String("+"))) {
    return ben::to_str((lhs + rhs));
  }
  BEN_TRACE_LINE(491);
  if ((op_ch == ben::String("-"))) {
    return ben::to_str((lhs - rhs));
  }
  BEN_TRACE_LINE(493);
  if ((op_ch == ben::String("*"))) {
    return ben::to_str((lhs * rhs));
  }
  BEN_TRACE_LINE(495);
  if (((op_ch == ben::String("/")) && (rhs != static_cast<int64_t>(0LL)))) {
    auto q_int = (lhs / rhs);
    auto rem = (lhs % rhs);
    if ((rem == static_cast<int64_t>(0LL))) {
      return ben::to_str(q_int);
    }
    auto dec = ((rem * static_cast<int64_t>(100LL)) / rhs);
    auto adec = ben::move(dec);
    if ((adec < static_cast<int64_t>(0LL))) {
      adec = (-adec);
    }
    return (ben::to_str(q_int) + ben::String(".") + ben::to_str(adec));
  }
  BEN_TRACE_LINE(505);
  return ben::String("");
}

ben::String ui_popups__top_search_action(const ShellUiState& st) {
  BEN_TRACE_FN("ui_popups__top_search_action", "src/ui_popups.ben", 507);
  BEN_TRACE_LINE(508);
  auto q = string__to_ascii_lower(st.search_query).trim();
  BEN_TRACE_LINE(509);
  if (ben::str_starts_with(q, ben::String("="))) {
    return ben::String("popup:close");
  }
  BEN_TRACE_LINE(511);
  if ((q == ben::String("settings"))) {
    return ben::String("popup:settings");
  }
  BEN_TRACE_LINE(513);
  if ((q == ben::String("lock"))) {
    return ben::String("popup:lock");
  }
  BEN_TRACE_LINE(515);
  if ((q == ben::String("sleep"))) {
    return ben::String("action:sleep");
  }
  BEN_TRACE_LINE(517);
  if ((q == ben::String("screenshot"))) {
    return ben::String("popup:screenshot");
  }
  BEN_TRACE_LINE(519);
  if (((q == ben::String("dark")) || (q == ben::String("light")))) {
    return ben::String("toggle:appearance");
  }
  BEN_TRACE_LINE(521);
  { auto __ben_iter = st.apps;
  for (const auto& app : __ben_iter) {
    if (((q.empty() || ben::contains_any(string__to_ascii_lower(app.name), q)) || ben::contains_any(string__to_ascii_lower(app.category), q))) {
      return (ben::String("dock:") + ben::to_str(app.id));
    }
  } }
  BEN_TRACE_LINE(524);
  return ben::String("");
}

ben::Array<El> ui_popups___search_matches(const ShellUiState& st) {
  BEN_TRACE_FN("ui_popups___search_matches", "src/ui_popups.ben", 526);
  BEN_TRACE_LINE(527);
  auto s = st.settings;
  BEN_TRACE_LINE(528);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(529);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(530);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(531);
  auto q = string__to_ascii_lower(st.search_query).trim();
  BEN_TRACE_LINE(532);
  ben::Array<El> rows;
  BEN_TRACE_LINE(534);
  if ((ben::str_starts_with(q, ben::String("clip ")) || (q == ben::String("clip")))) {
    { auto __ben_iter = st.clipboard;
    for (const auto& item : __ben_iter) {
      rows.push_back(ui_popups___search_row(item.preview, item.mime, (ben::String("clip:") + ben::to_str(item.id)), sub_bg, fg, dim));
    } }
    return rows;
  }
  BEN_TRACE_LINE(539);
  if ((ben::str_starts_with(q, ben::String("win ")) || (q == ben::String("win")))) {
    { auto __ben_iter = st.arbor.windows;
    for (const auto& w : __ben_iter) {
      rows.push_back(ui_popups___search_row(w.title, (ben::String("Workspace ") + ben::to_str(w.workspace)), (ben::String("win:") + ben::to_str(w.id)), sub_bg, fg, dim));
    } }
    return rows;
  }
  BEN_TRACE_LINE(545);
  auto calc_in = q;
  BEN_TRACE_LINE(546);
  if (ben::str_starts_with(calc_in, ben::String("="))) {
    calc_in = ben::ben_slice(calc_in, static_cast<int64_t>(1LL), static_cast<int64_t>(calc_in.size())).trim();
  }
  BEN_TRACE_LINE(548);
  auto calc_res = ui_popups__eval_calc_expr(calc_in);
  BEN_TRACE_LINE(549);
  if ((!calc_res.empty())) {
    rows.push_back(ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(2LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(12LL), sub_bg, ui_popups__glass_rim_col(s), ben::String(""), ben::make_arr_or_tup(ui__Label((ben::String("= ") + ben::to_str(calc_res)), static_cast<int64_t>(18LL), true, true, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), ui_popups__accent_col(), ben::String("")), ui__Label((ben::String("Calculator · ") + ben::to_str(calc_in)), static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))));
  }
  BEN_TRACE_LINE(556);
  if (((!q.empty()) && ben::contains_any(ben::String("lock screen"), q))) {
    rows.push_back(ui_popups___search_row(ben::String("Lock Screen"), ben::String("Command · Super+L"), ben::String("popup:lock"), sub_bg, fg, dim));
  }
  BEN_TRACE_LINE(558);
  if (((!q.empty()) && ben::contains_any(ben::String("screenshot"), q))) {
    rows.push_back(ui_popups___search_row(ben::String("Take Screenshot"), ben::String("Command · Print"), ben::String("popup:screenshot"), sub_bg, fg, dim));
  }
  BEN_TRACE_LINE(560);
  if (((!q.empty()) && (ben::contains_any(ben::String("dark mode"), q) || ben::contains_any(ben::String("light mode"), q)))) {
    rows.push_back(ui_popups___search_row(ben::String("Toggle Dark / Light Mode"), ben::String("Command"), ben::String("toggle:appearance"), sub_bg, fg, dim));
  }
  BEN_TRACE_LINE(562);
  if (((!q.empty()) && ben::contains_any(ben::String("control center"), q))) {
    rows.push_back(ui_popups___search_row(ben::String("Open Control Center"), ben::String("Command"), ben::String("popup:controlcenter"), sub_bg, fg, dim));
  }
  BEN_TRACE_LINE(566);
  int64_t count = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(567);
  { auto __ben_iter = st.apps;
  for (const auto& app : __ben_iter) {
    if ((count >= static_cast<int64_t>(7LL))) {
      break;
    }
    auto nm_lo = string__to_ascii_lower(app.name);
    auto cat_lo = string__to_ascii_lower(app.category);
    if (((q.empty() || ben::contains_any(nm_lo, q)) || ben::contains_any(cat_lo, q))) {
      rows.push_back(ui_popups___search_row(app.name, app.category, (ben::String("dock:") + ben::to_str(app.id)), sub_bg, fg, dim));
      count += static_cast<int64_t>(1LL);
    }
  } }
  BEN_TRACE_LINE(577);
  int64_t pcount = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(578);
  { auto __ben_iter = services__settings_panes();
  for (const auto& pane_spec : __ben_iter) {
    if ((pcount >= static_cast<int64_t>(4LL))) {
      break;
    }
    auto parts = ben::str_split(pane_spec, ben::String(":"));
    if ((__ben_field_or_len(parts) >= static_cast<int64_t>(2LL))) {
      auto pid = ben::get_idx<0>(parts);
      auto plabel = ben::get_idx<1>(parts);
      if (((!q.empty()) && ben::contains_any(string__to_ascii_lower(plabel), q))) {
        rows.push_back(ui_popups___search_row(plabel, ben::String("System Settings"), (ben::String("set:pane:") + ben::to_str(pid)), sub_bg, fg, dim));
        pcount += static_cast<int64_t>(1LL);
      }
    }
  } }
  BEN_TRACE_LINE(589);
  if ((__ben_field_or_len(rows) == static_cast<int64_t>(0LL))) {
    rows.push_back(ui__Label((ben::String("No local matches — press Ask hearth-ai (") + ben::to_str(s.ai_model) + ben::String(")")), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")));
  }
  BEN_TRACE_LINE(591);
  return rows;
}

El ui_popups__build_search_window(const ShellUiState& st, int64_t win_w, int64_t win_h) {
  BEN_TRACE_FN("ui_popups__build_search_window", "src/ui_popups.ben", 593);
  BEN_TRACE_LINE(594);
  auto s = st.settings;
  BEN_TRACE_LINE(595);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(596);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(597);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(598);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(599);
  auto rows = ui_popups___search_matches(st);
  BEN_TRACE_LINE(600);
  int64_t pw = static_cast<int64_t>(680LL);
  BEN_TRACE_LINE(601);
  auto px = ((win_w - pw) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(602);
  auto py = (((win_h - static_cast<int64_t>(440LL)) / static_cast<int64_t>(2LL)) - static_cast<int64_t>(12LL));
  BEN_TRACE_LINE(604);
  return ui__Popup(px, py, pw, ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(16LL), static_cast<int64_t>(12LL), pw, static_cast<int64_t>(440LL), static_cast<int64_t>(0LL), static_cast<int64_t>(18LL), ui_popups__glass_card_bg(s), rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Icon(ben::String("edit-find-symbolic|search|edit-find"), static_cast<int64_t>(22LL), static_cast<int64_t>(22LL), ui_popups__accent_col(), ben::String("")), ui__TextField(st.search_query, ben::String("Search apps, settings, clip , win , =calc, or Ask hearth…"), true, static_cast<int64_t>(556LL), ben::String("focus:search"), ben::String(""), static_cast<int64_t>(0LL)), ui__Button(ben::String("Esc"), static_cast<int64_t>(48LL), static_cast<int64_t>(30LL), static_cast<int64_t>(8LL), static_cast<int64_t>(15LL), static_cast<int64_t>(12LL), true, false, true, true, sub_bg, true, fg, ben::String("popup:close")))), ui__Row(static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Button(ben::String("All"), static_cast<int64_t>(0LL), static_cast<int64_t>(24LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), static_cast<int64_t>(11LL), true, st.search_query.empty(), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("search:mode:")), ui__Button(ben::String("Clipboard (clip )"), static_cast<int64_t>(0LL), static_cast<int64_t>(24LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), static_cast<int64_t>(11LL), true, false, true, true, sub_bg, true, fg, ben::String("search:mode:clip ")), ui__Button(ben::String("Windows (win )"), static_cast<int64_t>(0LL), static_cast<int64_t>(24LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), static_cast<int64_t>(11LL), true, false, true, true, sub_bg, true, fg, ben::String("search:mode:win ")), ui__Button((ben::String("Ask AI (") + ben::to_str(s.ai_model) + ben::String(")")), static_cast<int64_t>(0LL), static_cast<int64_t>(24LL), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), static_cast<int64_t>(11LL), true, false, true, true, sub_bg, true, ui_popups__accent_col(), ben::String("set:pane:ai")))), ui__Divider(), ui__Scroll(static_cast<int64_t>(0LL), static_cast<int64_t>(2LL), static_cast<int64_t>(6LL), static_cast<int64_t>(1LL), rows), ui__Divider(), ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("SearchWindow · Super+Space"), static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label(ben::String("Enter Open · Esc Close"), static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups__build_launchpad_window(const ShellUiState& st, int64_t win_w, int64_t win_h) {
  BEN_TRACE_FN("ui_popups__build_launchpad_window", "src/ui_popups.ben", 628);
  BEN_TRACE_LINE(629);
  auto s = st.settings;
  BEN_TRACE_LINE(630);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(631);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(632);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(633);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(634);
  auto q = string__to_ascii_lower(st.search_query).trim();
  BEN_TRACE_LINE(636);
  ben::Array<El> grid_items;
  BEN_TRACE_LINE(637);
  { auto __ben_iter = st.apps;
  for (const auto& app : __ben_iter) {
    if (((!q.empty()) && (!ben::contains_any(string__to_ascii_lower(app.name), q)))) {
      continue;
    }
    auto tile_bg = ui__rgb(app.color_r, app.color_g, app.color_b);
    grid_items.push_back(ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(6LL), static_cast<int64_t>(124LL), static_cast<int64_t>(104LL), static_cast<int64_t>(0LL), static_cast<int64_t>(16LL), sub_bg, rim, (ben::String("dock:") + ben::to_str(app.id)), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__Button(ben::ben_slice(app.name, static_cast<int64_t>(0LL), static_cast<int64_t>(1LL)), static_cast<int64_t>(48LL), static_cast<int64_t>(48LL), static_cast<int64_t>(6LL), static_cast<int64_t>(13LL), static_cast<int64_t>(20LL), true, false, true, true, tile_bg, true, ui__rgb(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL)), (ben::String("dock:") + ben::to_str(app.id))), ui__Spacer(static_cast<int64_t>(1LL)))), ui__Label(app.name, static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), fg, (ben::String("dock:") + ben::to_str(app.id))))));
  } }
  BEN_TRACE_LINE(650);
  int64_t pw = static_cast<int64_t>(960LL);
  BEN_TRACE_LINE(651);
  auto px = ((win_w - pw) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(652);
  auto py = ((win_h - static_cast<int64_t>(560LL)) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(653);
  return ui__Popup(px, py, pw, ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(20LL), static_cast<int64_t>(14LL), pw, static_cast<int64_t>(560LL), static_cast<int64_t>(0LL), static_cast<int64_t>(22LL), ui_popups__glass_card_bg(s), rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Launchpad"), static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__TextField(st.search_query, ben::String("Filter installed applications…"), true, static_cast<int64_t>(300LL), ben::String("focus:search"), ben::String(""), static_cast<int64_t>(0LL)), ui__Button(ben::String("Close"), static_cast<int64_t>(68LL), static_cast<int64_t>(30LL), static_cast<int64_t>(12LL), static_cast<int64_t>(15LL), static_cast<int64_t>(12LL), true, false, true, true, sub_bg, true, fg, ben::String("popup:close")))), ui__Scroll(static_cast<int64_t>(0LL), static_cast<int64_t>(4LL), static_cast<int64_t>(12LL), static_cast<int64_t>(1LL), [&]() { auto _v0 = ui__Flow(static_cast<int64_t>(14LL), static_cast<int64_t>(4LL), grid_items); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()), ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label((ben::String("LaunchpadWindow · ") + ben::to_str(__ben_field_or_len(grid_items)) + ben::String(" applications discovered")), static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label(ben::String("Click an app to launch"), static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups___setting_row_switch(const ben::String& title, const ben::String& note, bool checked, const ben::String& act, const Color& fg, const Color& dim) {
  BEN_TRACE_FN("ui_popups___setting_row_switch", "src/ui_popups.ben", 672);
  BEN_TRACE_LINE(673);
  return ui__Row(static_cast<int64_t>(12LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Column(static_cast<int64_t>(2LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::make_arr_or_tup(ui__Label(title, static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Label(note, static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))), ui__Switch(ben::String(""), checked, static_cast<int64_t>(40LL), act)));
}

ben::Array<El> ui_popups___settings_pane_body(const ShellUiState& st) {
  BEN_TRACE_FN("ui_popups___settings_pane_body", "src/ui_popups.ben", 681);
  BEN_TRACE_LINE(682);
  auto s = st.settings;
  BEN_TRACE_LINE(683);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(684);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(685);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(686);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(687);
  auto p = st.settings_pane;
  BEN_TRACE_LINE(689);
  if ((p == ben::String("appearance"))) {
    return ben::make_arr_or_tup(ui__Label(ben::String("Appearance"), static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Group(static_cast<int64_t>(14LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), sub_bg, rim, ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Color Mode"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Button(ben::String("Dark"), static_cast<int64_t>(72LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (s.appearance_mode == ben::String("dark")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:mode:dark")), ui__Button(ben::String("Light"), static_cast<int64_t>(72LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (s.appearance_mode == ben::String("light")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:mode:light")))), ui_popups___setting_row_switch(ben::String("Real Liquid Glass"), ben::String("Compositor refraction, blur and specular edge highlights"), s.real_glass, ben::String("toggle:real_glass"), fg, dim), ui_popups___setting_row_switch(ben::String("Reduce Transparency"), ben::String("Replace translucent glass surfaces with solid Breeze fills"), s.reduce_transparency, ben::String("toggle:reduce_trans"), fg, dim))));
  }
  BEN_TRACE_LINE(703);
  if (((p == ben::String("menubar")) || (p == ben::String("layout")))) {
    return ben::make_arr_or_tup(ui__Label(ben::String("Menu Bar & Desktop Layout"), static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Group(static_cast<int64_t>(14LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), sub_bg, rim, ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Shell Layout"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Button(ben::String("macOS Bar + Dock"), static_cast<int64_t>(136LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (s.layout == ben::String("mac")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:layout:mac")), ui__Button(ben::String("Classic Panel"), static_cast<int64_t>(112LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (s.layout == ben::String("panel")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:layout:panel")))), ui_popups___setting_row_switch(ben::String("24-Hour Clock"), ben::String("Show 24-hour time in the menu bar"), s.menubar_clock24h, ben::String("toggle:clock24h"), fg, dim), ui_popups___setting_row_switch(ben::String("Show Date & Weekday"), ben::String("Display weekday and date beside the clock"), s.menubar_show_date, ben::String("toggle:show_date"), fg, dim), ui_popups___setting_row_switch(ben::String("Show Active App Name"), ben::String("Display focused application title beside Hearth logo"), s.menubar_show_app_name, ben::String("toggle:show_app_name"), fg, dim))));
  }
  BEN_TRACE_LINE(718);
  if (((p == ben::String("dock")) || (p == ben::String("docking")))) {
    return ben::make_arr_or_tup(ui__Label(ben::String("Desktop, Dock & Arbor Docking"), static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Group(static_cast<int64_t>(14LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), sub_bg, rim, ben::make_arr_or_tup(ui_popups___setting_row_switch(ben::String("Dock Magnification"), ben::String("Magnify app icons under the pointer"), s.dock_magnify, ben::String("toggle:dock_magnify"), fg, dim), ui_popups___setting_row_switch(ben::String("Automatically Hide Dock"), ben::String("Slide dock off-screen until pointer touches edge"), s.dock_autohide, ben::String("toggle:dock_autohide"), fg, dim), ui_popups___setting_row_switch(ben::String("Show Launchpad Icon"), ben::String("Pin Launchpad at the start of the Dock"), s.dock_show_launchpad, ben::String("toggle:dock_launchpad"), fg, dim), ui_popups___setting_row_switch(ben::String("Arbor Window Docking"), ben::String("Tile windows side by side under Arbor zoomable camera"), s.docking_enabled, ben::String("toggle:docking"), fg, dim))));
  }
  BEN_TRACE_LINE(729);
  if ((p == ben::String("ai"))) {
    auto vram = services__read_gpu_vram();
    return ben::make_arr_or_tup(ui__Label(ben::String("AI Hub & VRAM Arbiter (hearth-ai)"), static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Group(static_cast<int64_t>(14LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), sub_bg, rim, ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label((ben::String("GPU: ") + ben::to_str(vram.gpu_name)), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Label((ben::to_str(vram.used_mb) + ben::String(" / ") + ben::to_str(vram.total_mb) + ben::String(" MiB VRAM")), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))), ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Default Assistant Model"), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Button(ben::String("qwen3.5:4b"), static_cast<int64_t>(106LL), static_cast<int64_t>(26LL), static_cast<int64_t>(10LL), static_cast<int64_t>(13LL), static_cast<int64_t>(12LL), true, (s.ai_model == ben::String("qwen3.5:4b")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:ai_model:qwen3.5:4b")), ui__Button(ben::String("qwen4-35b-a3b"), static_cast<int64_t>(124LL), static_cast<int64_t>(26LL), static_cast<int64_t>(10LL), static_cast<int64_t>(13LL), static_cast<int64_t>(12LL), true, (s.ai_model == ben::String("qwen4-35b-a3b")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:ai_model:qwen4-35b-a3b")))), ui_popups___setting_row_switch(ben::String("Allow Cloud Coding CLIs"), ben::String("Allow Claude Code / Codex / Gemini fallback when local VRAM is busy"), s.ai_allow_cloud, ben::String("toggle:ai_cloud"), fg, dim))));
  }
  BEN_TRACE_LINE(747);
  if ((p == ben::String("wallpaper"))) {
    return ben::make_arr_or_tup(ui__Label(ben::String("Wallpaper Engine"), static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Group(static_cast<int64_t>(14LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), sub_bg, rim, ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Source"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Button(ben::String("Aurora"), static_cast<int64_t>(76LL), static_cast<int64_t>(28LL), static_cast<int64_t>(8LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (s.wallpaper_source == ben::String("aurora")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:wall:aurora")), ui__Button(ben::String("NASA POTD"), static_cast<int64_t>(94LL), static_cast<int64_t>(28LL), static_cast<int64_t>(8LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (s.wallpaper_source == ben::String("nasa")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:wall:nasa")), ui__Button(ben::String("GLSL Shader"), static_cast<int64_t>(100LL), static_cast<int64_t>(28LL), static_cast<int64_t>(8LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (s.wallpaper_source == ben::String("shader")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("set:wall:shader")))), ui__Label(ben::String("Supports Picture of the Day, dynamic sets, VA-API video, GLSL, and Wallpaper Engine."), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))));
  }
  BEN_TRACE_LINE(761);
  if ((((p == ben::String("notifications")) || (p == ben::String("sound"))) || (p == ben::String("night")))) {
    return ben::make_arr_or_tup(ui__Label(ben::String("Sound, Night Light & Notifications"), static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Group(static_cast<int64_t>(14LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), sub_bg, rim, ben::make_arr_or_tup(ui_popups___setting_row_switch(ben::String("Do Not Disturb"), ben::String("Silence notification banners (urgent alerts still appear)"), s.dnd, ben::String("toggle:dnd"), fg, dim), ui_popups___setting_row_switch((ben::String("Night Shift (") + ben::to_str(s.night_temp) + ben::String("K)")), ben::String("Shift display color temperature warmer in the evening"), s.night_shift, ben::String("toggle:night_shift"), fg, dim), ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label((ben::String("Output Volume: ") + ben::to_str(s.volume_pct) + ben::String("%")), static_cast<int64_t>(13LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Button(ben::String("Mute"), static_cast<int64_t>(68LL), static_cast<int64_t>(26LL), static_cast<int64_t>(10LL), static_cast<int64_t>(13LL), static_cast<int64_t>(12LL), true, s.volume_muted, true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("toggle:mute")))))));
  }
  BEN_TRACE_LINE(774);
  auto pane_title = p;
  BEN_TRACE_LINE(775);
  { auto __ben_iter = services__settings_panes();
  for (const auto& spec : __ben_iter) {
    auto parts = ben::str_split(spec, ben::String(":"));
    if (((__ben_field_or_len(parts) >= static_cast<int64_t>(2LL)) && (ben::get_idx<0>(parts) == p))) {
      pane_title = ben::get_idx<1>(parts);
      break;
    }
  } }
  BEN_TRACE_LINE(781);
  return ben::make_arr_or_tup(ui__Label(pane_title, static_cast<int64_t>(18LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Group(static_cast<int64_t>(14LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), sub_bg, rim, ben::make_arr_or_tup(ui__Label((ben::String("Configuration stored in ") + ben::to_str(config__settings_file_path())), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")), ui_popups___setting_row_switch(ben::String("Live Apply via Arbor & hearth-sys"), ben::String("Changes take effect immediately across desktop surfaces"), true, ben::String("popup:settings"), fg, dim), ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label((ben::String("Voice Engine: ") + ben::to_str(s.voice_stt_engine) + ben::String(" + ") + ben::to_str(s.voice_tts_engine)), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label((ben::String("Clipboard Max: ") + ben::to_str(s.clipboard_max_items)), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))))));
}

El ui_popups__build_settings_window(const ShellUiState& st, int64_t win_w, int64_t win_h) {
  BEN_TRACE_FN("ui_popups__build_settings_window", "src/ui_popups.ben", 794);
  BEN_TRACE_LINE(795);
  auto s = st.settings;
  BEN_TRACE_LINE(796);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(797);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(798);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(799);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(800);
  auto q = string__to_ascii_lower(st.settings_search).trim();
  BEN_TRACE_LINE(802);
  ben::Array<El> nav_items;
  BEN_TRACE_LINE(803);
  { auto __ben_iter = services__settings_panes();
  for (const auto& spec : __ben_iter) {
    auto parts = ben::str_split(spec, ben::String(":"));
    if ((__ben_field_or_len(parts) >= static_cast<int64_t>(2LL))) {
      auto pid = ben::get_idx<0>(parts);
      auto plabel = ben::get_idx<1>(parts);
      if (((!q.empty()) && (!ben::contains_any(string__to_ascii_lower(plabel), q)))) {
        continue;
      }
      auto active = (st.settings_pane == pid);
      auto bg = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL));
      auto bfg = fg;
      if (active) {
        bg = ui_popups__accent_col();
        bfg = ui__rgb(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
      }
      nav_items.push_back(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(10LL), static_cast<int64_t>(28LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(8LL), true, bg, (ben::String("set:pane:") + ben::to_str(pid)), [&]() { auto _v0 = ui__Label(plabel, static_cast<int64_t>(12LL), active, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), bfg, (ben::String("set:pane:") + ben::to_str(pid))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()));
    }
  } }
  BEN_TRACE_LINE(820);
  auto body_els = ui_popups___settings_pane_body(st);
  BEN_TRACE_LINE(821);
  int64_t pw = static_cast<int64_t>(880LL);
  BEN_TRACE_LINE(822);
  auto px = ((win_w - pw) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(823);
  int64_t py = static_cast<int64_t>(56LL);
  BEN_TRACE_LINE(825);
  return ui__Popup(px, py, pw, ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), pw, static_cast<int64_t>(540LL), static_cast<int64_t>(0LL), static_cast<int64_t>(18LL), ui_popups__glass_card_bg(s), rim, ben::String(""), [&]() { auto _v0 = ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Column(static_cast<int64_t>(8LL), static_cast<int64_t>(14LL), static_cast<int64_t>(236LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), true, ui__rgba(static_cast<int64_t>(20LL), static_cast<int64_t>(22LL), static_cast<int64_t>(28LL), static_cast<int64_t>(190LL)), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__ChromeButtons(), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label(ben::String("Settings"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")))), ui__TextField(st.settings_search, ben::String("Search settings…"), false, static_cast<int64_t>(208LL), ben::String("focus:settings_search"), ben::String(""), static_cast<int64_t>(0LL)), ui__Scroll(st.scroll_y, static_cast<int64_t>(0LL), static_cast<int64_t>(3LL), static_cast<int64_t>(1LL), nav_items))), ui__Divider(), ui__Column(static_cast<int64_t>(14LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__Button(ben::String("Save settings.json"), static_cast<int64_t>(134LL), static_cast<int64_t>(28LL), static_cast<int64_t>(12LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, true, true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("action:save_settings")), ui__Button(ben::String("Done"), static_cast<int64_t>(68LL), static_cast<int64_t>(28LL), static_cast<int64_t>(12LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, false, true, true, sub_bg, true, fg, ben::String("popup:close")))), ui__Scroll(static_cast<int64_t>(0LL), static_cast<int64_t>(2LL), static_cast<int64_t>(12LL), static_cast<int64_t>(1LL), body_els))))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups__build_lock_or_greeter(const ShellUiState& st, int64_t win_w, int64_t win_h) {
  BEN_TRACE_FN("ui_popups__build_lock_or_greeter", "src/ui_popups.ben", 852);
  BEN_TRACE_LINE(853);
  auto s = st.settings;
  BEN_TRACE_LINE(854);
  auto fg = ui__rgb(static_cast<int64_t>(250LL), static_cast<int64_t>(250LL), static_cast<int64_t>(255LL));
  BEN_TRACE_LINE(855);
  auto dim = ui__rgb(static_cast<int64_t>(185LL), static_cast<int64_t>(194LL), static_cast<int64_t>(210LL));
  BEN_TRACE_LINE(856);
  auto rim = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(56LL));
  BEN_TRACE_LINE(857);
  auto user = ben::or_else(ben::env_get(ben::String("USER")), ben::String("ben"));
  BEN_TRACE_LINE(858);
  auto title = ben::String("LockScreen · ext-session-lock");
  BEN_TRACE_LINE(859);
  if ((st.greeter_mode || (st.active_popup == ben::String("greeter")))) {
    title = ben::String("GreeterSurface · greetd login");
  }
  BEN_TRACE_LINE(862);
  auto dots = ben::String("");
  BEN_TRACE_LINE(863);
  int64_t i = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(864);
  while ((i < __ben_field_or_len(st.lock_password))) {
    dots = (ben::to_str(dots) + ben::String("•"));
    i += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(868);
  int64_t pw = static_cast<int64_t>(460LL);
  BEN_TRACE_LINE(869);
  auto px = ((win_w - pw) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(870);
  auto py = ((win_h - static_cast<int64_t>(440LL)) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(871);
  return ui__Popup(px, py, pw, ben::String(""), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(28LL), static_cast<int64_t>(18LL), pw, static_cast<int64_t>(440LL), static_cast<int64_t>(0LL), static_cast<int64_t>(24LL), ui__rgba(static_cast<int64_t>(20LL), static_cast<int64_t>(24LL), static_cast<int64_t>(34LL), static_cast<int64_t>(228LL)), rim, ben::String(""), ben::make_arr_or_tup(ui__Label(title, static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Label(st.telemetry.clock_big, static_cast<int64_t>(52LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(64LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), fg, ben::String("")), ui__Label(st.telemetry.date_big, static_cast<int64_t>(15LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__Button(string__to_ascii_lower(ben::ben_slice(user, static_cast<int64_t>(0LL), static_cast<int64_t>(1LL))), static_cast<int64_t>(64LL), static_cast<int64_t>(64LL), static_cast<int64_t>(6LL), static_cast<int64_t>(32LL), static_cast<int64_t>(24LL), true, true, true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("lock:unlock")), ui__Spacer(static_cast<int64_t>(1LL)))), ui__Label(user, static_cast<int64_t>(16LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), fg, ben::String("")), ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__TextField(dots, ben::String("Enter Password (or Unlock)"), true, static_cast<int64_t>(280LL), ben::String("focus:lock"), ben::String(""), static_cast<int64_t>(0LL)), ui__Spacer(static_cast<int64_t>(1LL)))), ui__Label(ben::String("Touch the fingerprint reader (PAM + fprintd)"), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), dim, ben::String("")), ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__Button(ben::String("Sleep"), static_cast<int64_t>(76LL), static_cast<int64_t>(30LL), static_cast<int64_t>(10LL), static_cast<int64_t>(15LL), static_cast<int64_t>(12LL), true, false, true, true, ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(26LL)), true, fg, ben::String("action:sleep")), ui__Button(ben::String("Unlock"), static_cast<int64_t>(96LL), static_cast<int64_t>(30LL), static_cast<int64_t>(12LL), static_cast<int64_t>(15LL), static_cast<int64_t>(12LL), true, true, true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("lock:unlock")), ui__Spacer(static_cast<int64_t>(1LL)))))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups__build_screenshot_overlay(const ShellUiState& st) {
  BEN_TRACE_FN("ui_popups__build_screenshot_overlay", "src/ui_popups.ben", 898);
  BEN_TRACE_LINE(899);
  auto s = st.settings;
  BEN_TRACE_LINE(900);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(901);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(902);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(903);
  return ui__Popup(static_cast<int64_t>(310LL), static_cast<int64_t>(46LL), static_cast<int64_t>(660LL), ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(12LL), static_cast<int64_t>(10LL), static_cast<int64_t>(660LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(18LL), ui_popups__glass_card_bg(s), rim, ben::String(""), [&]() { auto _v0 = ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("ScreenshotEditor"), static_cast<int64_t>(13LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Button(ben::String("Region"), static_cast<int64_t>(72LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (st.screenshot_mode == ben::String("region")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("shot:mode:region")), ui__Button(ben::String("Window"), static_cast<int64_t>(76LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (st.screenshot_mode == ben::String("window")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("shot:mode:window")), ui__Button(ben::String("Screen"), static_cast<int64_t>(72LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, (st.screenshot_mode == ben::String("screen")), true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("shot:mode:screen")), ui__Button(ben::String("Record"), static_cast<int64_t>(74LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, false, true, true, ui__rgb(static_cast<int64_t>(218LL), static_cast<int64_t>(68LL), static_cast<int64_t>(83LL)), true, ui__rgb(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL)), ben::String("shot:record")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Button(ben::String("Capture"), static_cast<int64_t>(82LL), static_cast<int64_t>(28LL), static_cast<int64_t>(12LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, true, true, false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("shot:capture")), ui__Button(ben::String("✕"), static_cast<int64_t>(28LL), static_cast<int64_t>(28LL), static_cast<int64_t>(6LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, false, true, true, sub_bg, true, fg, ben::String("popup:close")))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

El ui_popups__build_overview_modal(const ShellUiState& st, int64_t win_w, int64_t win_h) {
  BEN_TRACE_FN("ui_popups__build_overview_modal", "src/ui_popups.ben", 918);
  BEN_TRACE_LINE(919);
  auto s = st.settings;
  BEN_TRACE_LINE(920);
  auto fg = ui_popups__fg_main(s);
  BEN_TRACE_LINE(921);
  auto dim = ui_popups__fg_dim(s);
  BEN_TRACE_LINE(922);
  auto rim = ui_popups__glass_rim_col(s);
  BEN_TRACE_LINE(923);
  auto sub_bg = ui_popups__glass_inner_bg(s);
  BEN_TRACE_LINE(924);
  ben::Array<El> win_cards;
  BEN_TRACE_LINE(925);
  { auto __ben_iter = st.arbor.windows;
  for (const auto& w : __ben_iter) {
    auto wst = ben::String("Active");
    if (w.focused) {
      wst = ben::String("Focused");
    }
    win_cards.push_back(ui__Card(static_cast<int64_t>(12LL), static_cast<int64_t>(6LL), static_cast<int64_t>(216LL), static_cast<int64_t>(118LL), static_cast<int64_t>(0LL), static_cast<int64_t>(14LL), sub_bg, rim, (ben::String("win:") + ben::to_str(w.id)), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(w.app_id, static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), ui_popups__accent_col(), ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label((ben::String("WS ") + ben::to_str(w.workspace)), static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))), ui__WrapLabel(w.title, static_cast<int64_t>(13LL), true, fg), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label(wst, static_cast<int64_t>(11LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")))));
  } }
  BEN_TRACE_LINE(940);
  int64_t pw = static_cast<int64_t>(740LL);
  BEN_TRACE_LINE(941);
  auto px = ((win_w - pw) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(942);
  auto py = ((win_h - static_cast<int64_t>(380LL)) / static_cast<int64_t>(2LL));
  BEN_TRACE_LINE(943);
  return ui__Popup(px, py, pw, ben::String("popup:close"), [&]() { auto _v0 = ui__Card(static_cast<int64_t>(20LL), static_cast<int64_t>(14LL), pw, static_cast<int64_t>(380LL), static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), ui_popups__glass_card_bg(s), rim, ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(ben::String("Overview & Switcher (Arbor Workspaces)"), static_cast<int64_t>(16LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), fg, ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label((ben::String("Load ") + ben::to_str(st.telemetry.load1) + ben::String(" · Mem ") + ben::to_str(st.telemetry.mem_used_gb) + ben::String("/") + ben::to_str(st.telemetry.mem_total_gb) + ben::String("G")), static_cast<int64_t>(12LL), false, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), dim, ben::String("")), ui__Button(ben::String("Close"), static_cast<int64_t>(68LL), static_cast<int64_t>(28LL), static_cast<int64_t>(10LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, false, true, true, sub_bg, true, fg, ben::String("popup:close")))), ui__MeterBar((ben::to_str(st.telemetry.cpu_pct) + ben::String(":10,132,255;") + ben::to_str(st.telemetry.mem_pct) + ben::String(":48,209,88|CPU ") + ben::to_str(st.telemetry.cpu_pct) + ben::String("% · RAM ") + ben::to_str(st.telemetry.mem_pct) + ben::String("%")), static_cast<int64_t>(18LL), static_cast<int64_t>(1LL), static_cast<int64_t>(11LL), Color{static_cast<int64_t>(42LL), static_cast<int64_t>(45LL), static_cast<int64_t>(50LL), static_cast<int64_t>(255LL)}, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}), ui__Sparkline((ben::String("12,18,22,19,28,24,31,26,22,") + ben::to_str(st.telemetry.cpu_pct)), static_cast<int64_t>(40LL), static_cast<int64_t>(100LL), false, Color{static_cast<int64_t>(67LL), static_cast<int64_t>(201LL), static_cast<int64_t>(107LL), static_cast<int64_t>(255LL)}, Color{static_cast<int64_t>(224LL), static_cast<int64_t>(137LL), static_cast<int64_t>(79LL), static_cast<int64_t>(255LL)}), ui__Flow(static_cast<int64_t>(12LL), static_cast<int64_t>(2LL), win_cards))); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
}

