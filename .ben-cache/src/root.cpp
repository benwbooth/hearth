#include "ben_common.hpp"

ben::Array<ben::String> registered_subsystems() {
  BEN_TRACE_FN("registered_subsystems", "src/main.ben", 21);
  BEN_TRACE_LINE(22);
  return ben::make_arr_or_tup(ben::String("GlobalMenu:BarItems:hearth-appmenu"), ben::String("TaskButton:DockMinimize:magLevel"), ben::String("ControlCenter:SystemMenu:TrayWindows"), ben::String("SearchWindow:LaunchpadWindow"), ben::String("LockScreen:GreeterSurface:ext-session-lock"), ben::String("SettingsWindow:settings.json"), ben::String("NotificationCenter:NotificationBanners:Overview:Switcher"), ben::String("ScreenshotEditor:hearth-screenshot:hearth-record"), ben::String("ARBOR_SOCKET:ArborBackend:ArborConfig"), ben::String("Wallpaper:Background:hearth-wallpaper"), ben::String("hearth-ai:Arbiter:ai-api.json"), ben::String("hearth-voice:hearth-kokoro:siri.frag"), ben::String("hearth-portal:KeyringPrompter:PolkitDialog"), ben::String("hearth-sys:hearth-clipboard:hearth-search:hearth-calendar"));
}

int64_t main_run() {
  BEN_TRACE_FN("main_run", "src/main.ben", 39);
  BEN_TRACE_LINE(40);
  auto args = ben::cli_args();
  BEN_TRACE_LINE(41);
  auto cli_rc = cli__try_handle_cli(args);
  BEN_TRACE_LINE(42);
  if ((cli_rc >= static_cast<int64_t>(0LL))) {
    return cli_rc;
  }
  BEN_TRACE_LINE(45);
  auto settings = config__load_settings();
  BEN_TRACE_LINE(46);
  auto initial_popup = ben::String("");
  BEN_TRACE_LINE(47);
  auto initial_menu = ben::String("");
  BEN_TRACE_LINE(48);
  auto greeter = false;
  BEN_TRACE_LINE(49);
  auto surface_mode = ben::String("shell");
  BEN_TRACE_LINE(51);
  int64_t i = static_cast<int64_t>(1LL);
  BEN_TRACE_LINE(52);
  while ((i < __ben_field_or_len(args))) {
    auto a = args[i];
    if ((a == ben::String("--greeter"))) {
      greeter = true;
      initial_popup = ben::String("greeter");
    } else {
      if ((a == ben::String("--bar"))) {
        surface_mode = ben::String("bar");
      } else {
        if ((a == ben::String("--dock"))) {
          surface_mode = ben::String("dock");
        } else {
          if ((a == ben::String("--lock"))) {
            initial_popup = ben::String("lock");
          } else {
            if ((a == ben::String("--settings"))) {
              initial_popup = ben::String("settings");
            } else {
              if ((a == ben::String("--search"))) {
                initial_popup = ben::String("search");
              } else {
                if ((a == ben::String("--launchpad"))) {
                  initial_popup = ben::String("launchpad");
                } else {
                  if ((a == ben::String("--overview"))) {
                    initial_popup = ben::String("overview");
                  } else {
                    if ((a == ben::String("--screenshot"))) {
                      initial_popup = ben::String("screenshot");
                    } else {
                      if ((a == ben::String("--controlcenter"))) {
                        initial_popup = ben::String("controlcenter");
                      } else {
                        if ((a == ben::String("--notifications"))) {
                          initial_popup = ben::String("notifications");
                        } else {
                          if ((a == ben::String("--panel"))) {
                            settings.layout = ben::String("panel");
                          } else {
                            if (((a == ben::String("--menu")) && ((i + static_cast<int64_t>(1LL)) < __ben_field_or_len(args)))) {
                              initial_menu = args[(i + static_cast<int64_t>(1LL))];
                              i += static_cast<int64_t>(1LL);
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
      }
    }
    i += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(85);
  auto env_pop = ben::or_else(ben::env_get(ben::String("HEARTH_OPEN_POPUP")), ben::String(""));
  BEN_TRACE_LINE(86);
  if ((!env_pop.empty())) {
    initial_popup = ben::move(env_pop);
  }
  BEN_TRACE_LINE(88);
  auto env_menu = ben::or_else(ben::env_get(ben::String("HEARTH_OPEN_MENU")), ben::String(""));
  BEN_TRACE_LINE(89);
  if ((!env_menu.empty())) {
    initial_menu = ben::move(env_menu);
  }
  BEN_TRACE_LINE(92);
  auto tel = config__read_telemetry(settings);
  BEN_TRACE_LINE(93);
  auto arb = services__arbor_query_state();
  BEN_TRACE_LINE(94);
  auto sys = services__query_live_system_state();
  BEN_TRACE_LINE(95);
  services__sync_live_system_into_settings(settings, sys);
  BEN_TRACE_LINE(96);
  auto apps = config__scan_installed_apps(static_cast<int64_t>(32LL));
  BEN_TRACE_LINE(97);
  auto notifs = services__live_notifications();
  BEN_TRACE_LINE(98);
  auto clip = services__live_clipboard_history();
  BEN_TRACE_LINE(99);
  (void)(registered_subsystems());
  BEN_TRACE_LINE(101);
  int64_t init_ws = static_cast<int64_t>(1LL);
  BEN_TRACE_LINE(102);
  { auto __ben_iter = arb.workspaces;
  for (const auto& w : __ben_iter) {
    if (w.focused) {
      init_ws = w.idx;
      break;
    }
  } }
  BEN_TRACE_LINE(107);
  auto st = ShellUiState{ben::move(settings), ben::move(tel), arb, ben::move(sys), ben::move(apps), ben::move(notifs), ben::move(clip), ben::move(initial_menu), ben::move(initial_popup), ben::String("appearance"), ben::String(""), ben::String(""), ben::String(""), ben::String(""), greeter, ben::String("region"), static_cast<int64_t>(0LL), init_ws, arb.focused_app, ben::String(""), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), ben::String(""), static_cast<int64_t>(0LL), false};
  BEN_TRACE_LINE(135);
  int64_t win_w = static_cast<int64_t>(1280LL);
  BEN_TRACE_LINE(136);
  int64_t win_h = static_cast<int64_t>(720LL);
  BEN_TRACE_LINE(137);
  auto opened = false;
  BEN_TRACE_LINE(138);
  auto is_shot = (!ben::or_else(ben::env_get(ben::String("BENUI_SCREENSHOT")), ben::String("")).empty());
  BEN_TRACE_LINE(140);
  if ((surface_mode == ben::String("bar"))) {
    win_w = static_cast<int64_t>(1280LL);
    win_h = static_cast<int64_t>(28LL);
    opened = ui__layer_window_open(ben::String("hearth-menubar"), static_cast<int64_t>(0LL), static_cast<int64_t>(28LL), static_cast<int64_t>(2LL), static_cast<int64_t>(13LL), static_cast<int64_t>(28LL));
  } else {
    if ((surface_mode == ben::String("dock"))) {
      win_w = static_cast<int64_t>(800LL);
      win_h = static_cast<int64_t>(112LL);
      opened = ui__layer_window_open(ben::String("hearth-dock"), static_cast<int64_t>(800LL), static_cast<int64_t>(112LL), static_cast<int64_t>(2LL), static_cast<int64_t>(2LL), static_cast<int64_t>(74LL));
    } else {
      opened = ui__window_open(ben::String("Hearth Desktop Shell"));
    }
  }
  BEN_TRACE_LINE(153);
  if (opened) {
    auto init_w = ui__window_width();
    auto init_h = ui__window_height();
    if (((surface_mode == ben::String("bar")) || (surface_mode == ben::String("dock")))) {
      if (((init_w >= static_cast<int64_t>(200LL)) && (init_h >= static_cast<int64_t>(20LL)))) {
        win_w = ben::move(init_w);
        win_h = ben::move(init_h);
      }
    } else {
      if (((init_w >= static_cast<int64_t>(640LL)) && (init_h >= static_cast<int64_t>(400LL)))) {
        win_w = ben::move(init_w);
        win_h = ben::move(init_h);
      }
    }
    auto canvas = ui__canvas_new(win_w, win_h);
    auto dirty = true;
    auto hovered = ben::or_else(ben::env_get(ben::String("HEARTH_HOVER_ACTION")), ben::String(""));
    int64_t tick_count = static_cast<int64_t>(0LL);
    auto tree = ui_shell__render_shell_frame(canvas, st, win_w, win_h, hovered);
    if ((surface_mode == ben::String("bar"))) {
      tree = ui_shell__render_bar_only_frame(canvas, st, win_w, win_h, hovered);
    } else {
      if ((surface_mode == ben::String("dock"))) {
        tree = ui_shell__render_dock_only_frame(canvas, st, win_w, win_h, hovered);
      }
    }
    while ((!st.should_quit)) {
      if (dirty) {
        ui_anim__repaint_begin_frame();
        if ((surface_mode == ben::String("bar"))) {
          tree = ui_shell__render_bar_only_frame(canvas, st, win_w, win_h, hovered);
        } else {
          if ((surface_mode == ben::String("dock"))) {
            tree = ui_shell__render_dock_only_frame(canvas, st, win_w, win_h, hovered);
          } else {
            tree = ui_shell__render_shell_frame(canvas, st, win_w, win_h, hovered);
          }
        }
        (void)(ui__window_present(canvas));
        dirty = false;
      }
      int64_t ev = (-static_cast<int64_t>(1LL));
      int64_t wait_ms = static_cast<int64_t>(1000LL);
      auto anim_ms = ui_anim__next_repaint_timeout_ms();
      if (((anim_ms >= static_cast<int64_t>(0LL)) && (anim_ms < wait_ms))) {
        wait_ms = anim_ms;
      }
      if (is_shot) {
        ev = ui__window_wait_event();
      } else {
        ev = ui__window_wait_event_timeout(wait_ms);
      }
      if ((ev < static_cast<int64_t>(0LL))) {
        if ((ev == (-static_cast<int64_t>(1LL)))) {
          st.should_quit = true;
        } else {
          if ((anim_ms >= static_cast<int64_t>(0LL))) {
            dirty = true;
          } else {
            tick_count += static_cast<int64_t>(1LL);
            if ((st.osd_ticks > static_cast<int64_t>(0LL))) {
              st.osd_ticks -= static_cast<int64_t>(1LL);
              if ((st.osd_ticks == static_cast<int64_t>(0LL))) {
                st.osd_text = ben::String("");
                dirty = true;
              }
            }
            if (((tick_count % static_cast<int64_t>(2LL)) == static_cast<int64_t>(0LL))) {
              st.telemetry = config__read_telemetry(st.settings);
              dirty = true;
            }
            if (((tick_count % static_cast<int64_t>(4LL)) == static_cast<int64_t>(0LL))) {
              st.arbor = services__arbor_query_state();
              st.sys = services__query_live_system_state();
              services__sync_live_system_into_settings(st.settings, st.sys);
              st.focused_app = st.arbor.focused_app;
              { auto __ben_iter = st.arbor.workspaces;
              for (const auto& w : __ben_iter) {
                if (w.focused) {
                  st.active_ws = w.idx;
                  break;
                }
              } }
              dirty = true;
            }
          }
        }
      } else {
        if ((ev == static_cast<int64_t>(1LL))) {
          auto act = ui__hit_test(tree, ui__mouse_x(), ui__mouse_y());
          if ((!act.empty())) {
            ui_anim__press_trigger(act);
            if ((!ui_shell__handle_slider_click(st, tree, act, ui__mouse_x()))) {
              ui_shell__dispatch_action(st, act);
            }
            dirty = true;
          } else {
            if (((!st.active_menu.empty()) || (((!st.active_popup.empty()) && (st.active_popup != ben::String("lock"))) && (st.active_popup != ben::String("greeter"))))) {
              st.active_menu = ben::String("");
              if ((((st.active_popup == ben::String("controlcenter")) || (st.active_popup == ben::String("notifications"))) || (st.active_popup == ben::String("clipboard")))) {
                st.active_popup = ben::String("");
              }
              dirty = true;
            }
          }
        } else {
          if ((ev == static_cast<int64_t>(2LL))) {
            auto nw = ui__window_width();
            auto nh = ui__window_height();
            auto ok_sz = ((nw >= static_cast<int64_t>(640LL)) && (nh >= static_cast<int64_t>(400LL)));
            if (((surface_mode == ben::String("bar")) || (surface_mode == ben::String("dock")))) {
              ok_sz = ((nw >= static_cast<int64_t>(200LL)) && (nh >= static_cast<int64_t>(20LL)));
            }
            if (ok_sz) {
              win_w = nw;
              win_h = nh;
              ui__canvas_resize(canvas, win_w, win_h);
              dirty = true;
            }
          } else {
            if ((ev == static_cast<int64_t>(3LL))) {
              st.scroll_y += ui__ui_scroll_dy();
              if ((st.scroll_y < static_cast<int64_t>(0LL))) {
                st.scroll_y = static_cast<int64_t>(0LL);
              }
              dirty = true;
            } else {
              if ((ev == static_cast<int64_t>(4LL))) {
                ui_shell__handle_key_event(st, ui__key_code(), ui__key_char());
                dirty = true;
              } else {
                if ((ev == static_cast<int64_t>(5LL))) {
                  auto nhov = ui__hit_test(tree, ui__mouse_x(), ui__mouse_y());
                  if ((ui__mouse_down() && ((nhov == ben::String("slider:brightness")) || (nhov == ben::String("slider:volume"))))) {
                    if (ui_shell__handle_slider_click(st, tree, nhov, ui__mouse_x())) {
                      dirty = true;
                    }
                  }
                  if ((nhov != hovered)) {
                    hovered = nhov;
                    dirty = true;
                  }
                }
              }
            }
          }
        }
      }
    }
  } else {
    ben::print(ben::String("hearth-ben: headless mode (no Wayland display). Run with --help for CLI options."));
  }
  BEN_TRACE_LINE(264);
  return static_cast<int64_t>(0LL);
}

