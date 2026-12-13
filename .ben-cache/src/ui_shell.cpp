#include "ben_common.hpp"

void ui_shell___draw_wallpaper(int64_t canvas, int64_t win_w, int64_t win_h, const HearthSettings& s) {
  BEN_TRACE_FN("ui_shell___draw_wallpaper", "src/ui_shell.ben", 13);
  BEN_TRACE_LINE(15);
  int64_t r0 = static_cast<int64_t>(12LL);
  BEN_TRACE_LINE(16);
  int64_t g0 = static_cast<int64_t>(18LL);
  BEN_TRACE_LINE(17);
  int64_t b0 = static_cast<int64_t>(34LL);
  BEN_TRACE_LINE(18);
  int64_t r1 = static_cast<int64_t>(24LL);
  BEN_TRACE_LINE(19);
  int64_t g1 = static_cast<int64_t>(42LL);
  BEN_TRACE_LINE(20);
  int64_t b1 = static_cast<int64_t>(72LL);
  BEN_TRACE_LINE(21);
  if ((s.appearance_mode == ben::String("light"))) {
    r0 = static_cast<int64_t>(206LL);
    g0 = static_cast<int64_t>(222LL);
    b0 = static_cast<int64_t>(242LL);
    r1 = static_cast<int64_t>(172LL);
    g1 = static_cast<int64_t>(198LL);
    b1 = static_cast<int64_t>(232LL);
  } else {
    if ((s.wallpaper_source == ben::String("nasa"))) {
      r0 = static_cast<int64_t>(10LL);
      g0 = static_cast<int64_t>(14LL);
      b0 = static_cast<int64_t>(28LL);
      r1 = static_cast<int64_t>(36LL);
      g1 = static_cast<int64_t>(28LL);
      b1 = static_cast<int64_t>(64LL);
    } else {
      if ((s.wallpaper_source == ben::String("shader"))) {
        r0 = static_cast<int64_t>(14LL);
        g0 = static_cast<int64_t>(26LL);
        b0 = static_cast<int64_t>(38LL);
        r1 = static_cast<int64_t>(20LL);
        g1 = static_cast<int64_t>(58LL);
        b1 = static_cast<int64_t>(76LL);
      }
    }
  }
  BEN_TRACE_LINE(44);
  int64_t bands = static_cast<int64_t>(120LL);
  BEN_TRACE_LINE(45);
  int64_t i = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(46);
  while ((i < bands)) {
    auto y0 = ((i * win_h) / bands);
    auto y1 = (((i + static_cast<int64_t>(1LL)) * win_h) / bands);
    auto bh = (y1 - y0);
    if ((bh > static_cast<int64_t>(0LL))) {
      auto t = ((i * static_cast<int64_t>(100LL)) / bands);
      if ((t > static_cast<int64_t>(50LL))) {
        t = (static_cast<int64_t>(100LL) - t);
      }
      auto w = (t * static_cast<int64_t>(2LL));
      auto cr = (r0 + (((r1 - r0) * w) / static_cast<int64_t>(100LL)));
      auto cg = (g0 + (((g1 - g0) * w) / static_cast<int64_t>(100LL)));
      auto cb = (b0 + (((b1 - b0) * w) / static_cast<int64_t>(100LL)));
      ui__ui_fill_rect(canvas, static_cast<int64_t>(0LL), y0, win_w, bh, static_cast<int64_t>(0LL), cr, cg, cb, static_cast<int64_t>(255LL));
    }
    i += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(61);
  if (s.night_shift) {
    ui__ui_fill_rect(canvas, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), win_w, win_h, static_cast<int64_t>(0LL), static_cast<int64_t>(255LL), static_cast<int64_t>(140LL), static_cast<int64_t>(40LL), static_cast<int64_t>(24LL));
  }
}

Rect ui_shell___rect_for(const UiTree& tree, const ben::String& act) {
  BEN_TRACE_FN("ui_shell___rect_for", "src/ui_shell.ben", 64);
  BEN_TRACE_LINE(65);
  { auto __ben_iter = tree.nodes;
  for (const auto& n : __ben_iter) {
    if ((((n.action == act) && (n.rect.w > static_cast<int64_t>(0LL))) && (n.rect.h > static_cast<int64_t>(0LL)))) {
      return n.rect;
    }
  } }
  BEN_TRACE_LINE(68);
  return Rect{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)};
}

void ui_shell___draw_menubar_vectors(int64_t canvas, const UiTree& tree, const ShellUiState& st) {
  BEN_TRACE_FN("ui_shell___draw_menubar_vectors", "src/ui_shell.ben", 70);
  BEN_TRACE_LINE(71);
  int64_t fg_r = static_cast<int64_t>(242LL);
  BEN_TRACE_LINE(72);
  int64_t fg_g = static_cast<int64_t>(245LL);
  BEN_TRACE_LINE(73);
  int64_t fg_b = static_cast<int64_t>(252LL);
  BEN_TRACE_LINE(74);
  if (((st.settings.appearance_mode == ben::String("light")) && (st.settings.menubar_style != ben::String("transparent")))) {
    fg_r = static_cast<int64_t>(28LL);
    fg_g = static_cast<int64_t>(30LL);
    fg_b = static_cast<int64_t>(34LL);
  }
  BEN_TRACE_LINE(80);
  auto lr = ui_shell___rect_for(tree, ben::String("menu:system"));
  BEN_TRACE_LINE(81);
  if ((lr.w > static_cast<int64_t>(0LL))) {
    auto cx = (lr.x + (lr.w / static_cast<int64_t>(2LL)));
    auto cy = (lr.y + (lr.h / static_cast<int64_t>(2LL)));
    ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(6LL)), (cy - static_cast<int64_t>(6LL)), static_cast<int64_t>(5LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(10LL), static_cast<int64_t>(132LL), static_cast<int64_t>(255LL), static_cast<int64_t>(245LL));
    ui__ui_fill_rect(canvas, (cx + static_cast<int64_t>(1LL)), (cy - static_cast<int64_t>(6LL)), static_cast<int64_t>(5LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(94LL), static_cast<int64_t>(92LL), static_cast<int64_t>(230LL), static_cast<int64_t>(245LL));
    ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(6LL)), (cy + static_cast<int64_t>(1LL)), static_cast<int64_t>(5LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(48LL), static_cast<int64_t>(209LL), static_cast<int64_t>(88LL), static_cast<int64_t>(245LL));
    ui__ui_fill_rect(canvas, (cx + static_cast<int64_t>(1LL)), (cy + static_cast<int64_t>(1LL)), static_cast<int64_t>(5LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(100LL), static_cast<int64_t>(210LL), static_cast<int64_t>(255LL), static_cast<int64_t>(245LL));
  }
  BEN_TRACE_LINE(90);
  auto sr = ui_shell___rect_for(tree, ben::String("popup:search"));
  BEN_TRACE_LINE(91);
  if ((sr.w > static_cast<int64_t>(0LL))) {
    if ((!ui__ui_draw_icon(canvas, ben::String("edit-find-symbolic|search-symbolic|system-search-symbolic"), (sr.x + ((sr.w - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), (sr.y + ((sr.h - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(15LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL)))) {
      auto cx = ((sr.x + (sr.w / static_cast<int64_t>(2LL))) - static_cast<int64_t>(1LL));
      auto cy = ((sr.y + (sr.h / static_cast<int64_t>(2LL))) - static_cast<int64_t>(1LL));
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(9LL), static_cast<int64_t>(9LL), static_cast<int64_t>(4LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
      ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(2LL)), (cy + static_cast<int64_t>(2LL)), (cx + static_cast<int64_t>(6LL)), (cy + static_cast<int64_t>(6LL)), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
    }
  }
  BEN_TRACE_LINE(99);
  auto cr = ui_shell___rect_for(tree, ben::String("popup:clipboard"));
  BEN_TRACE_LINE(100);
  if ((cr.w > static_cast<int64_t>(0LL))) {
    if ((!ui__ui_draw_icon(canvas, ben::String("edit-paste-symbolic|klipper-symbolic"), (cr.x + ((cr.w - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), (cr.y + ((cr.h - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(15LL), fg_r, fg_g, fg_b, static_cast<int64_t>(225LL)))) {
      auto cx = (cr.x + (cr.w / static_cast<int64_t>(2LL)));
      auto cy = (cr.y + (cr.h / static_cast<int64_t>(2LL)));
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(10LL), static_cast<int64_t>(12LL), static_cast<int64_t>(2LL), fg_r, fg_g, fg_b, static_cast<int64_t>(220LL));
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(3LL)), (cy - static_cast<int64_t>(7LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(3LL), static_cast<int64_t>(1LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
    }
  }
  BEN_TRACE_LINE(108);
  auto wr = ui_shell___rect_for(tree, ben::String("ind:wifi"));
  BEN_TRACE_LINE(109);
  if ((wr.w > static_cast<int64_t>(0LL))) {
    int64_t wa = static_cast<int64_t>(235LL);
    auto wspec = ben::String("network-wireless-symbolic|network-wireless-signal-excellent-symbolic");
    if ((!st.settings.wifi_enabled)) {
      wa = static_cast<int64_t>(95LL);
      wspec = ben::String("network-wireless-offline-symbolic|network-wireless-disabled-symbolic");
    }
    if ((!ui__ui_draw_icon(canvas, wspec, (wr.x + ((wr.w - static_cast<int64_t>(16LL)) / static_cast<int64_t>(2LL))), (wr.y + ((wr.h - static_cast<int64_t>(16LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(16LL), fg_r, fg_g, fg_b, wa))) {
      auto cx = (wr.x + (wr.w / static_cast<int64_t>(2LL)));
      auto by = ((wr.y + (wr.h / static_cast<int64_t>(2LL))) + static_cast<int64_t>(4LL));
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(1LL)), (by - static_cast<int64_t>(2LL)), static_cast<int64_t>(3LL), static_cast<int64_t>(3LL), static_cast<int64_t>(1LL), fg_r, fg_g, fg_b, wa);
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(4LL)), (by - static_cast<int64_t>(5LL)), static_cast<int64_t>(8LL), static_cast<int64_t>(5LL), static_cast<int64_t>(3LL), fg_r, fg_g, fg_b, wa);
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(7LL)), (by - static_cast<int64_t>(8LL)), static_cast<int64_t>(14LL), static_cast<int64_t>(8LL), static_cast<int64_t>(5LL), fg_r, fg_g, fg_b, wa);
    }
  }
  BEN_TRACE_LINE(123);
  auto br = ui_shell___rect_for(tree, ben::String("ind:bt"));
  BEN_TRACE_LINE(124);
  if ((br.w > static_cast<int64_t>(0LL))) {
    int64_t ba = static_cast<int64_t>(230LL);
    if ((!st.settings.bt_enabled)) {
      ba = static_cast<int64_t>(95LL);
    }
    if ((!ui__ui_draw_icon(canvas, ben::String("network-bluetooth-symbolic|bluetooth-active-symbolic"), (br.x + ((br.w - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), (br.y + ((br.h - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(15LL), fg_r, fg_g, fg_b, ba))) {
      auto cx = (br.x + (br.w / static_cast<int64_t>(2LL)));
      auto cy = (br.y + (br.h / static_cast<int64_t>(2LL)));
      ui__ui_draw_line(canvas, cx, (cy - static_cast<int64_t>(6LL)), cx, (cy + static_cast<int64_t>(6LL)), fg_r, fg_g, fg_b, ba);
      ui__ui_draw_line(canvas, cx, (cy - static_cast<int64_t>(6LL)), (cx + static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(3LL)), fg_r, fg_g, fg_b, ba);
      ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(3LL)), (cx - static_cast<int64_t>(3LL)), (cy + static_cast<int64_t>(3LL)), fg_r, fg_g, fg_b, ba);
      ui__ui_draw_line(canvas, cx, (cy + static_cast<int64_t>(6LL)), (cx + static_cast<int64_t>(4LL)), (cy + static_cast<int64_t>(3LL)), fg_r, fg_g, fg_b, ba);
      ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(4LL)), (cy + static_cast<int64_t>(3LL)), (cx - static_cast<int64_t>(3LL)), (cy - static_cast<int64_t>(3LL)), fg_r, fg_g, fg_b, ba);
    }
  }
  BEN_TRACE_LINE(138);
  auto vr = ui_shell___rect_for(tree, ben::String("ind:vol"));
  BEN_TRACE_LINE(139);
  if ((vr.w > static_cast<int64_t>(0LL))) {
    int64_t va = static_cast<int64_t>(235LL);
    auto vspec = ben::String("audio-volume-high-symbolic|audio-volume-medium-symbolic");
    if ((st.settings.volume_muted || (st.settings.volume_pct <= static_cast<int64_t>(0LL)))) {
      va = static_cast<int64_t>(125LL);
      vspec = ben::String("audio-volume-muted-symbolic");
    } else {
      if ((st.settings.volume_pct < static_cast<int64_t>(35LL))) {
        vspec = ben::String("audio-volume-low-symbolic|audio-volume-medium-symbolic");
      }
    }
    if ((!ui__ui_draw_icon(canvas, vspec, (vr.x + ((vr.w - static_cast<int64_t>(16LL)) / static_cast<int64_t>(2LL))), (vr.y + ((vr.h - static_cast<int64_t>(16LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(16LL), fg_r, fg_g, fg_b, va))) {
      auto cx = (vr.x + (vr.w / static_cast<int64_t>(2LL)));
      auto cy = (vr.y + (vr.h / static_cast<int64_t>(2LL)));
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(6LL)), (cy - static_cast<int64_t>(3LL)), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(1LL), fg_r, fg_g, fg_b, va);
      ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(2LL)), (cy - static_cast<int64_t>(3LL)), (cx + static_cast<int64_t>(1LL)), (cy - static_cast<int64_t>(6LL)), fg_r, fg_g, fg_b, va);
      ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(1LL)), (cy - static_cast<int64_t>(6LL)), (cx + static_cast<int64_t>(1LL)), (cy + static_cast<int64_t>(6LL)), fg_r, fg_g, fg_b, va);
      ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(2LL)), (cy + static_cast<int64_t>(3LL)), (cx + static_cast<int64_t>(1LL)), (cy + static_cast<int64_t>(6LL)), fg_r, fg_g, fg_b, va);
      if ((!st.settings.volume_muted)) {
        ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(3LL)), (cx + static_cast<int64_t>(4LL)), (cy + static_cast<int64_t>(3LL)), fg_r, fg_g, fg_b, va);
        ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(6LL)), (cy - static_cast<int64_t>(5LL)), (cx + static_cast<int64_t>(6LL)), (cy + static_cast<int64_t>(5LL)), fg_r, fg_g, fg_b, va);
      }
    }
  }
  BEN_TRACE_LINE(159);
  auto ccr = ui_shell___rect_for(tree, ben::String("popup:controlcenter"));
  BEN_TRACE_LINE(160);
  if ((ccr.w > static_cast<int64_t>(0LL))) {
    auto sx = (ccr.x + ((ccr.w - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL)));
    auto sy = (ccr.y + ((ccr.h - static_cast<int64_t>(14LL)) / static_cast<int64_t>(2LL)));
    ui__ui_stroke_rect(canvas, sx, sy, static_cast<int64_t>(15LL), static_cast<int64_t>(6LL), static_cast<int64_t>(3LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
    ui__ui_fill_rect(canvas, (sx + static_cast<int64_t>(9LL)), sy, static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(3LL), fg_r, fg_g, fg_b, static_cast<int64_t>(245LL));
    ui__ui_stroke_rect(canvas, sx, (sy + static_cast<int64_t>(8LL)), static_cast<int64_t>(15LL), static_cast<int64_t>(6LL), static_cast<int64_t>(3LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
    ui__ui_fill_rect(canvas, sx, (sy + static_cast<int64_t>(8LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(3LL), fg_r, fg_g, fg_b, static_cast<int64_t>(245LL));
  }
  BEN_TRACE_LINE(169);
  auto nr = ui_shell___rect_for(tree, ben::String("popup:notifications"));
  BEN_TRACE_LINE(170);
  if ((nr.w > static_cast<int64_t>(0LL))) {
    auto bspec = ben::String("notifications-symbolic|preferences-desktop-notification-bell");
    if (st.settings.dnd) {
      bspec = ben::String("notifications-disabled-symbolic");
    }
    if ((!ui__ui_draw_icon(canvas, bspec, (nr.x + ((nr.w - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), (nr.y + ((nr.h - static_cast<int64_t>(15LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(15LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL)))) {
      auto cx = (nr.x + (nr.w / static_cast<int64_t>(2LL)));
      auto cy = (nr.y + (nr.h / static_cast<int64_t>(2LL)));
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(8LL), static_cast<int64_t>(8LL), static_cast<int64_t>(4LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
      ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(6LL)), (cy + static_cast<int64_t>(3LL)), (cx + static_cast<int64_t>(6LL)), (cy + static_cast<int64_t>(3LL)), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(1LL)), (cy + static_cast<int64_t>(4LL)), static_cast<int64_t>(3LL), static_cast<int64_t>(2LL), static_cast<int64_t>(1LL), fg_r, fg_g, fg_b, static_cast<int64_t>(235LL));
    }
    if (((__ben_field_or_len(st.notifs) > static_cast<int64_t>(0LL)) && (!st.settings.dnd))) {
      auto cx = (nr.x + (nr.w / static_cast<int64_t>(2LL)));
      auto cy = (nr.y + (nr.h / static_cast<int64_t>(2LL)));
      ui__ui_fill_rect(canvas, (cx + static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(6LL)), static_cast<int64_t>(5LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(10LL), static_cast<int64_t>(132LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
    }
  }
}

void ui_shell___draw_popup_vectors(int64_t canvas, const UiTree& tree, const ShellUiState& st) {
  BEN_TRACE_FN("ui_shell___draw_popup_vectors", "src/ui_shell.ben", 185);
  BEN_TRACE_LINE(187);
  auto is_dark = (st.settings.appearance_mode != ben::String("light"));
  BEN_TRACE_LINE(188);
  int64_t tr_r = static_cast<int64_t>(255LL);
  BEN_TRACE_LINE(189);
  int64_t tr_g = static_cast<int64_t>(255LL);
  BEN_TRACE_LINE(190);
  int64_t tr_b = static_cast<int64_t>(255LL);
  BEN_TRACE_LINE(191);
  int64_t tr_a = static_cast<int64_t>(36LL);
  BEN_TRACE_LINE(192);
  if ((!is_dark)) {
    tr_r = static_cast<int64_t>(0LL);
    tr_g = static_cast<int64_t>(0LL);
    tr_b = static_cast<int64_t>(0LL);
    tr_a = static_cast<int64_t>(24LL);
  }
  BEN_TRACE_LINE(198);
  auto br = ui_shell___rect_for(tree, ben::String("slider:brightness"));
  BEN_TRACE_LINE(199);
  if ((br.w > static_cast<int64_t>(0LL))) {
    auto bpct = ui_anim__animate_i64(ben::String("cc_bright_pct"), st.settings.brightness_pct, static_cast<int64_t>(110LL));
    ui__ui_fill_rect(canvas, br.x, br.y, br.w, br.h, (br.h / static_cast<int64_t>(2LL)), tr_r, tr_g, tr_b, tr_a);
    auto fw = ((br.w * bpct) / static_cast<int64_t>(100LL));
    if ((fw < br.h)) {
      fw = br.h;
    }
    if ((fw > br.w)) {
      fw = br.w;
    }
    ui__ui_fill_rect(canvas, br.x, br.y, fw, br.h, (br.h / static_cast<int64_t>(2LL)), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(236LL));
    (void)(ui__ui_draw_icon(canvas, ben::String("brightness-high-symbolic|display-brightness-symbolic"), (br.x + static_cast<int64_t>(5LL)), (br.y + ((br.h - static_cast<int64_t>(13LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(13LL), static_cast<int64_t>(38LL), static_cast<int64_t>(42LL), static_cast<int64_t>(50LL), static_cast<int64_t>(180LL)));
  }
  BEN_TRACE_LINE(210);
  auto vr = ui_shell___rect_for(tree, ben::String("slider:volume"));
  BEN_TRACE_LINE(211);
  if ((vr.w > static_cast<int64_t>(0LL))) {
    auto vtarget = st.settings.volume_pct;
    if (st.settings.volume_muted) {
      vtarget = static_cast<int64_t>(0LL);
    }
    auto vpct = ui_anim__animate_i64(ben::String("cc_vol_pct"), vtarget, static_cast<int64_t>(110LL));
    ui__ui_fill_rect(canvas, vr.x, vr.y, vr.w, vr.h, (vr.h / static_cast<int64_t>(2LL)), tr_r, tr_g, tr_b, tr_a);
    auto fw = ((vr.w * vpct) / static_cast<int64_t>(100LL));
    if ((fw < vr.h)) {
      fw = vr.h;
    }
    if ((fw > vr.w)) {
      fw = vr.w;
    }
    ui__ui_fill_rect(canvas, vr.x, vr.y, fw, vr.h, (vr.h / static_cast<int64_t>(2LL)), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(236LL));
    auto vicon = ben::String("audio-volume-high-symbolic");
    if ((st.settings.volume_muted || (vtarget <= static_cast<int64_t>(0LL)))) {
      vicon = ben::String("audio-volume-muted-symbolic");
    }
    (void)(ui__ui_draw_icon(canvas, vicon, (vr.x + static_cast<int64_t>(5LL)), (vr.y + ((vr.h - static_cast<int64_t>(13LL)) / static_cast<int64_t>(2LL))), static_cast<int64_t>(13LL), static_cast<int64_t>(38LL), static_cast<int64_t>(42LL), static_cast<int64_t>(50LL), static_cast<int64_t>(180LL)));
  }
}

ben::String ui_shell___dock_icon_spec(const DesktopApp& app) {
  BEN_TRACE_FN("ui_shell___dock_icon_spec", "src/ui_shell.ben", 228);
  BEN_TRACE_LINE(229);
  auto spec = app.icon_name;
  BEN_TRACE_LINE(230);
  if ((app.id == ben::String("grove"))) {
    spec = ben::String("system-file-manager|folder-blue|inode-directory");
  } else {
    if ((app.id == ben::String("tessera"))) {
      spec = ben::String("utilities-terminal|org.kde.konsole");
    } else {
      if ((app.id == ben::String("sheaf"))) {
        spec = ben::String("internet-web-browser|firefox|chromium");
      } else {
        if ((app.id == ben::String("almanac"))) {
          spec = ben::String("office-calendar|x-office-calendar");
        } else {
          if ((app.id == ben::String("treetop"))) {
            spec = ben::String("utilities-system-monitor|ksysguardd");
          } else {
            if ((app.id == ben::String("settings"))) {
              spec = ben::String("preferences-system|configure");
            } else {
              if ((app.id == ben::String("orchard"))) {
                spec = ben::String("system-software-install|plasmadiscover");
              } else {
                if ((!app.icon_name.empty())) {
                  spec = app.icon_name;
                }
              }
            }
          }
        }
      }
    }
  }
  BEN_TRACE_LINE(246);
  return spec;
}

void ui_shell___draw_dock_tooltip(int64_t canvas, int64_t cx, int64_t top_y, const ben::String& label, bool dark) {
  BEN_TRACE_FN("ui_shell___draw_dock_tooltip", "src/ui_shell.ben", 248);
  BEN_TRACE_LINE(249);
  auto tw = ui__ui_measure_text(label, static_cast<int64_t>(12LL));
  BEN_TRACE_LINE(250);
  auto pw = (tw + static_cast<int64_t>(20LL));
  BEN_TRACE_LINE(251);
  auto px = (cx - (pw / static_cast<int64_t>(2LL)));
  BEN_TRACE_LINE(252);
  auto py = (top_y - static_cast<int64_t>(32LL));
  BEN_TRACE_LINE(253);
  if ((py < static_cast<int64_t>(2LL))) {
    return;
  }
  BEN_TRACE_LINE(255);
  if (dark) {
    ui__ui_fill_glass(canvas, px, py, pw, static_cast<int64_t>(24LL), static_cast<int64_t>(12LL), static_cast<int64_t>(36LL), static_cast<int64_t>(40LL), static_cast<int64_t>(50LL), static_cast<int64_t>(210LL), true);
    ui__ui_draw_text(canvas, (px + static_cast<int64_t>(10LL)), (py + static_cast<int64_t>(5LL)), label, static_cast<int64_t>(12LL), true, static_cast<int64_t>(246LL), static_cast<int64_t>(248LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
  } else {
    ui__ui_fill_glass(canvas, px, py, pw, static_cast<int64_t>(24LL), static_cast<int64_t>(12LL), static_cast<int64_t>(248LL), static_cast<int64_t>(250LL), static_cast<int64_t>(252LL), static_cast<int64_t>(225LL), false);
    ui__ui_draw_text(canvas, (px + static_cast<int64_t>(10LL)), (py + static_cast<int64_t>(5LL)), label, static_cast<int64_t>(12LL), true, static_cast<int64_t>(28LL), static_cast<int64_t>(30LL), static_cast<int64_t>(34LL), static_cast<int64_t>(255LL));
  }
}

void ui_shell___draw_dock_app_art(int64_t canvas, const DesktopApp& app, const Rect& r, bool hovered, bool magnify, bool dark) {
  BEN_TRACE_FN("ui_shell___draw_dock_app_art", "src/ui_shell.ben", 262);
  BEN_TRACE_LINE(263);
  int64_t target_lift = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(264);
  int64_t target_grow = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(265);
  if (hovered) {
    target_lift = static_cast<int64_t>(8LL);
    if (magnify) {
      target_grow = static_cast<int64_t>(8LL);
    }
  }
  BEN_TRACE_LINE(269);
  auto lift = ui_anim__spring_i64((ben::String("dock_lift:") + ben::to_str(app.id)), target_lift, 340.0, 26.0);
  BEN_TRACE_LINE(270);
  auto grow = ui_anim__spring_i64((ben::String("dock_grow:") + ben::to_str(app.id)), target_grow, 340.0, 26.0);
  BEN_TRACE_LINE(271);
  auto dx = (r.x - (grow / static_cast<int64_t>(2LL)));
  BEN_TRACE_LINE(272);
  auto dy = ((r.y - lift) - (grow / static_cast<int64_t>(2LL)));
  BEN_TRACE_LINE(273);
  auto dw = (r.w + grow);
  BEN_TRACE_LINE(274);
  auto dh = (r.h + grow);
  BEN_TRACE_LINE(275);
  auto cx = (dx + (dw / static_cast<int64_t>(2LL)));
  BEN_TRACE_LINE(276);
  auto cy = (dy + (dh / static_cast<int64_t>(2LL)));
  BEN_TRACE_LINE(279);
  ui__ui_fill_shadow(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(6LL), static_cast<int64_t>(88LL));
  BEN_TRACE_LINE(282);
  auto spec = ui_shell___dock_icon_spec(app);
  BEN_TRACE_LINE(283);
  auto drew_svg = false;
  BEN_TRACE_LINE(284);
  if ((!spec.empty())) {
    drew_svg = ui__ui_draw_icon(canvas, spec, (dx + static_cast<int64_t>(2LL)), (dy + static_cast<int64_t>(2LL)), (dw - static_cast<int64_t>(4LL)), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
  }
  BEN_TRACE_LINE(287);
  if ((!drew_svg)) {
    ui__ui_fill_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), app.color_r, app.color_g, app.color_b, static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, (dx + static_cast<int64_t>(2LL)), (dy + static_cast<int64_t>(1LL)), (dw - static_cast<int64_t>(4LL)), ((dh / static_cast<int64_t>(2LL)) - static_cast<int64_t>(2LL)), static_cast<int64_t>(10LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(32LL));
    ui__ui_stroke_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(68LL));
    if ((app.id == ben::String("grove"))) {
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(8LL)), static_cast<int64_t>(9LL), static_cast<int64_t>(4LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(235LL));
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(14LL), static_cast<int64_t>(3LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(245LL));
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(9LL)), (cy - static_cast<int64_t>(1LL)), static_cast<int64_t>(18LL), static_cast<int64_t>(8LL), static_cast<int64_t>(2LL), app.color_r, app.color_g, app.color_b, static_cast<int64_t>(170LL));
    } else {
      if ((app.id == ben::String("tessera"))) {
        ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(12LL)), (cy - static_cast<int64_t>(9LL)), static_cast<int64_t>(24LL), static_cast<int64_t>(18LL), static_cast<int64_t>(4LL), static_cast<int64_t>(22LL), static_cast<int64_t>(26LL), static_cast<int64_t>(34LL), static_cast<int64_t>(235LL));
        ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(8LL)), (cy - static_cast<int64_t>(3LL)), (cx - static_cast<int64_t>(4LL)), cy, static_cast<int64_t>(100LL), static_cast<int64_t>(220LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
        ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(4LL)), cy, (cx - static_cast<int64_t>(8LL)), (cy + static_cast<int64_t>(3LL)), static_cast<int64_t>(100LL), static_cast<int64_t>(220LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
        ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(1LL)), (cy + static_cast<int64_t>(2LL)), static_cast<int64_t>(7LL), static_cast<int64_t>(2LL), static_cast<int64_t>(1LL), static_cast<int64_t>(245LL), static_cast<int64_t>(245LL), static_cast<int64_t>(250LL), static_cast<int64_t>(255LL));
      } else {
        if ((app.id == ben::String("sheaf"))) {
          ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(11LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(22LL), static_cast<int64_t>(11LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(245LL));
          ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(5LL)), (cy + static_cast<int64_t>(5LL)), (cx + static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(245LL));
          ui__ui_fill_rect(canvas, (cx + static_cast<int64_t>(1LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(4LL), static_cast<int64_t>(4LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(90LL), static_cast<int64_t>(90LL), static_cast<int64_t>(255LL));
        } else {
          if ((app.id == ben::String("graft"))) {
            ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(7LL)), (cy - static_cast<int64_t>(11LL)), static_cast<int64_t>(14LL), static_cast<int64_t>(22LL), static_cast<int64_t>(3LL), static_cast<int64_t>(248LL), static_cast<int64_t>(250LL), static_cast<int64_t>(248LL), static_cast<int64_t>(248LL));
            ui__ui_draw_line(canvas, cx, (cy - static_cast<int64_t>(2LL)), cx, (cy + static_cast<int64_t>(7LL)), static_cast<int64_t>(46LL), static_cast<int64_t>(160LL), static_cast<int64_t>(67LL), static_cast<int64_t>(255LL));
            ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(5LL), static_cast<int64_t>(4LL), static_cast<int64_t>(2LL), static_cast<int64_t>(46LL), static_cast<int64_t>(160LL), static_cast<int64_t>(67LL), static_cast<int64_t>(255LL));
            ui__ui_fill_rect(canvas, (cx + static_cast<int64_t>(1LL)), (cy - static_cast<int64_t>(7LL)), static_cast<int64_t>(5LL), static_cast<int64_t>(4LL), static_cast<int64_t>(2LL), static_cast<int64_t>(46LL), static_cast<int64_t>(160LL), static_cast<int64_t>(67LL), static_cast<int64_t>(255LL));
          } else {
            if ((app.id == ben::String("cairn"))) {
              ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(9LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(245LL));
              ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(2LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(220LL));
              ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy + static_cast<int64_t>(5LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(5LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(195LL));
            } else {
              if ((app.id == ben::String("almanac"))) {
                ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(10LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(20LL), static_cast<int64_t>(4LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(245LL));
                ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(10LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(6LL), static_cast<int64_t>(3LL), static_cast<int64_t>(200LL), static_cast<int64_t>(45LL), static_cast<int64_t>(45LL), static_cast<int64_t>(255LL));
                auto tw = ui__ui_measure_text(ben::String("13"), static_cast<int64_t>(12LL));
                ui__ui_draw_text(canvas, (cx - (tw / static_cast<int64_t>(2LL))), (cy - static_cast<int64_t>(2LL)), ben::String("13"), static_cast<int64_t>(12LL), true, static_cast<int64_t>(35LL), static_cast<int64_t>(38LL), static_cast<int64_t>(44LL), static_cast<int64_t>(255LL));
              } else {
                if ((app.id == ben::String("treetop"))) {
                  ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(11LL)), (cy - static_cast<int64_t>(9LL)), static_cast<int64_t>(22LL), static_cast<int64_t>(18LL), static_cast<int64_t>(4LL), static_cast<int64_t>(18LL), static_cast<int64_t>(28LL), static_cast<int64_t>(24LL), static_cast<int64_t>(210LL));
                  ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(9LL)), (cy + static_cast<int64_t>(2LL)), (cx - static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(72LL), static_cast<int64_t>(245LL), static_cast<int64_t>(140LL), static_cast<int64_t>(255LL));
                  ui__ui_draw_line(canvas, (cx - static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(5LL)), (cx + static_cast<int64_t>(1LL)), (cy + static_cast<int64_t>(4LL)), static_cast<int64_t>(72LL), static_cast<int64_t>(245LL), static_cast<int64_t>(140LL), static_cast<int64_t>(255LL));
                  ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(1LL)), (cy + static_cast<int64_t>(4LL)), (cx + static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(3LL)), static_cast<int64_t>(72LL), static_cast<int64_t>(245LL), static_cast<int64_t>(140LL), static_cast<int64_t>(255LL));
                  ui__ui_draw_line(canvas, (cx + static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(3LL)), (cx + static_cast<int64_t>(9LL)), (cy + static_cast<int64_t>(1LL)), static_cast<int64_t>(72LL), static_cast<int64_t>(245LL), static_cast<int64_t>(140LL), static_cast<int64_t>(255LL));
                } else {
                  if ((app.id == ben::String("settings"))) {
                    ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(10LL)), (cy - static_cast<int64_t>(10LL)), static_cast<int64_t>(20LL), static_cast<int64_t>(20LL), static_cast<int64_t>(10LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(235LL));
                    ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(5LL)), static_cast<int64_t>(10LL), static_cast<int64_t>(10LL), static_cast<int64_t>(5LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(235LL));
                  } else {
                    auto ch = ben::ben_slice(app.name, static_cast<int64_t>(0LL), static_cast<int64_t>(1LL));
                    auto tw = ui__ui_measure_text_bold(ch, static_cast<int64_t>(18LL));
                    ui__ui_draw_text(canvas, (cx - (tw / static_cast<int64_t>(2LL))), (cy - static_cast<int64_t>(9LL)), ch, static_cast<int64_t>(18LL), true, static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(250LL));
                  }
                }
              }
            }
          }
        }
      }
    }
  }
  BEN_TRACE_LINE(333);
  if (app.running) {
    int64_t dot_r = static_cast<int64_t>(235LL);
    int64_t dot_g = static_cast<int64_t>(242LL);
    int64_t dot_b = static_cast<int64_t>(255LL);
    if ((!dark)) {
      dot_r = static_cast<int64_t>(40LL);
      dot_g = static_cast<int64_t>(44LL);
      dot_b = static_cast<int64_t>(52LL);
    }
    ui__ui_fill_rect(canvas, ((r.x + (r.w / static_cast<int64_t>(2LL))) - static_cast<int64_t>(2LL)), ((r.y + r.h) + static_cast<int64_t>(4LL)), static_cast<int64_t>(4LL), static_cast<int64_t>(4LL), static_cast<int64_t>(2LL), dot_r, dot_g, dot_b, static_cast<int64_t>(235LL));
  }
  BEN_TRACE_LINE(344);
  if ((app.badge > static_cast<int64_t>(0LL))) {
    auto bx = ((dx + dw) - static_cast<int64_t>(11LL));
    auto by = (dy - static_cast<int64_t>(4LL));
    ui__ui_fill_rect(canvas, bx, by, static_cast<int64_t>(16LL), static_cast<int64_t>(16LL), static_cast<int64_t>(8LL), static_cast<int64_t>(255LL), static_cast<int64_t>(59LL), static_cast<int64_t>(48LL), static_cast<int64_t>(255LL));
    ui__ui_stroke_rect(canvas, bx, by, static_cast<int64_t>(16LL), static_cast<int64_t>(16LL), static_cast<int64_t>(8LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(180LL));
    auto bstr = ben::to_str(app.badge);
    auto btw = ui__ui_measure_text_bold(bstr, static_cast<int64_t>(10LL));
    ui__ui_draw_text(canvas, (bx + ((static_cast<int64_t>(16LL) - btw) / static_cast<int64_t>(2LL))), (by + static_cast<int64_t>(2LL)), bstr, static_cast<int64_t>(10LL), true, static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
  }
  BEN_TRACE_LINE(354);
  if (hovered) {
    ui_shell___draw_dock_tooltip(canvas, cx, dy, app.name, dark);
  }
}

void ui_shell___draw_dock_vectors(int64_t canvas, const UiTree& tree, const ShellUiState& st, const ben::String& hovered) {
  BEN_TRACE_FN("ui_shell___draw_dock_vectors", "src/ui_shell.ben", 357);
  BEN_TRACE_LINE(358);
  auto dark = (st.settings.appearance_mode != ben::String("light"));
  BEN_TRACE_LINE(359);
  auto mag = st.settings.dock_magnify;
  BEN_TRACE_LINE(362);
  auto lpr = ui_shell___rect_for(tree, ben::String("dock:launchpad"));
  BEN_TRACE_LINE(363);
  if ((lpr.w > static_cast<int64_t>(0LL))) {
    auto hov = (hovered == ben::String("dock:launchpad"));
    int64_t tl = static_cast<int64_t>(0LL);
    int64_t tg = static_cast<int64_t>(0LL);
    if (hov) {
      tl = static_cast<int64_t>(8LL);
      if (mag) {
        tg = static_cast<int64_t>(8LL);
      }
    }
    auto lift = ui_anim__spring_i64(ben::String("dock_lift:launchpad"), tl, 340.0, 26.0);
    auto grow = ui_anim__spring_i64(ben::String("dock_grow:launchpad"), tg, 340.0, 26.0);
    auto dx = (lpr.x - (grow / static_cast<int64_t>(2LL)));
    auto dy = ((lpr.y - lift) - (grow / static_cast<int64_t>(2LL)));
    auto dw = (lpr.w + grow);
    auto dh = (lpr.h + grow);
    ui__ui_fill_shadow(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(6LL), static_cast<int64_t>(88LL));
    ui__ui_fill_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(46LL), static_cast<int64_t>(52LL), static_cast<int64_t>(66LL), static_cast<int64_t>(245LL));
    ui__ui_stroke_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(68LL));
    auto gx0 = (dx + ((dw - static_cast<int64_t>(24LL)) / static_cast<int64_t>(2LL)));
    auto gy0 = (dy + ((dh - static_cast<int64_t>(24LL)) / static_cast<int64_t>(2LL)));
    ui__ui_fill_rect(canvas, gx0, gy0, static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(95LL), static_cast<int64_t>(86LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, (gx0 + static_cast<int64_t>(9LL)), gy0, static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(189LL), static_cast<int64_t>(46LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, (gx0 + static_cast<int64_t>(18LL)), gy0, static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(40LL), static_cast<int64_t>(205LL), static_cast<int64_t>(65LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, gx0, (gy0 + static_cast<int64_t>(9LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(10LL), static_cast<int64_t>(132LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, (gx0 + static_cast<int64_t>(9LL)), (gy0 + static_cast<int64_t>(9LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(94LL), static_cast<int64_t>(92LL), static_cast<int64_t>(230LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, (gx0 + static_cast<int64_t>(18LL)), (gy0 + static_cast<int64_t>(9LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(55LL), static_cast<int64_t>(95LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, gx0, (gy0 + static_cast<int64_t>(18LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(100LL), static_cast<int64_t>(210LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, (gx0 + static_cast<int64_t>(9LL)), (gy0 + static_cast<int64_t>(18LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(255LL), static_cast<int64_t>(159LL), static_cast<int64_t>(10LL), static_cast<int64_t>(255LL));
    ui__ui_fill_rect(canvas, (gx0 + static_cast<int64_t>(18LL)), (gy0 + static_cast<int64_t>(18LL)), static_cast<int64_t>(6LL), static_cast<int64_t>(6LL), static_cast<int64_t>(2LL), static_cast<int64_t>(175LL), static_cast<int64_t>(82LL), static_cast<int64_t>(222LL), static_cast<int64_t>(255LL));
    if (hov) {
      ui_shell___draw_dock_tooltip(canvas, (dx + (dw / static_cast<int64_t>(2LL))), dy, ben::String("Launchpad"), dark);
    }
  }
  BEN_TRACE_LINE(394);
  { auto __ben_iter = st.apps;
  for (const auto& app : __ben_iter) {
    auto act = (ben::String("dock:") + ben::to_str(app.id));
    auto ar = ui_shell___rect_for(tree, act);
    if ((ar.w > static_cast<int64_t>(0LL))) {
      ui_shell___draw_dock_app_art(canvas, app, ar, (hovered == act), mag, dark);
    }
  } }
  BEN_TRACE_LINE(401);
  auto sr = ui_shell___rect_for(tree, ben::String("dock:screenshot"));
  BEN_TRACE_LINE(402);
  if ((sr.w > static_cast<int64_t>(0LL))) {
    auto hov = (hovered == ben::String("dock:screenshot"));
    int64_t tl = static_cast<int64_t>(0LL);
    int64_t tg = static_cast<int64_t>(0LL);
    if (hov) {
      tl = static_cast<int64_t>(8LL);
      if (mag) {
        tg = static_cast<int64_t>(8LL);
      }
    }
    auto lift = ui_anim__spring_i64(ben::String("dock_lift:screenshot"), tl, 340.0, 26.0);
    auto grow = ui_anim__spring_i64(ben::String("dock_grow:screenshot"), tg, 340.0, 26.0);
    auto dx = (sr.x - (grow / static_cast<int64_t>(2LL)));
    auto dy = ((sr.y - lift) - (grow / static_cast<int64_t>(2LL)));
    auto dw = (sr.w + grow);
    auto dh = (sr.h + grow);
    ui__ui_fill_shadow(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(6LL), static_cast<int64_t>(88LL));
    if ((!ui__ui_draw_icon(canvas, ben::String("accessories-screenshot|camera-photo|spectacle"), (dx + static_cast<int64_t>(2LL)), (dy + static_cast<int64_t>(2LL)), (dw - static_cast<int64_t>(4LL)), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL)))) {
      ui__ui_fill_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(58LL), static_cast<int64_t>(64LL), static_cast<int64_t>(78LL), static_cast<int64_t>(240LL));
      ui__ui_stroke_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(64LL));
      auto cx = (dx + (dw / static_cast<int64_t>(2LL)));
      auto cy = (dy + (dh / static_cast<int64_t>(2LL)));
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(10LL)), (cy - static_cast<int64_t>(7LL)), static_cast<int64_t>(20LL), static_cast<int64_t>(14LL), static_cast<int64_t>(3LL), static_cast<int64_t>(240LL), static_cast<int64_t>(245LL), static_cast<int64_t>(252LL), static_cast<int64_t>(245LL));
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(4LL)), (cy - static_cast<int64_t>(3LL)), static_cast<int64_t>(8LL), static_cast<int64_t>(8LL), static_cast<int64_t>(4LL), static_cast<int64_t>(10LL), static_cast<int64_t>(132LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL));
    }
    if (hov) {
      ui_shell___draw_dock_tooltip(canvas, (dx + (dw / static_cast<int64_t>(2LL))), dy, ben::String("Screenshot"), dark);
    }
  }
  BEN_TRACE_LINE(428);
  auto kr = ui_shell___rect_for(tree, ben::String("dock:lock"));
  BEN_TRACE_LINE(429);
  if ((kr.w > static_cast<int64_t>(0LL))) {
    auto hov = (hovered == ben::String("dock:lock"));
    int64_t tl = static_cast<int64_t>(0LL);
    int64_t tg = static_cast<int64_t>(0LL);
    if (hov) {
      tl = static_cast<int64_t>(8LL);
      if (mag) {
        tg = static_cast<int64_t>(8LL);
      }
    }
    auto lift = ui_anim__spring_i64(ben::String("dock_lift:lock"), tl, 340.0, 26.0);
    auto grow = ui_anim__spring_i64(ben::String("dock_grow:lock"), tg, 340.0, 26.0);
    auto dx = (kr.x - (grow / static_cast<int64_t>(2LL)));
    auto dy = ((kr.y - lift) - (grow / static_cast<int64_t>(2LL)));
    auto dw = (kr.w + grow);
    auto dh = (kr.h + grow);
    ui__ui_fill_shadow(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(6LL), static_cast<int64_t>(88LL));
    if ((!ui__ui_draw_icon(canvas, ben::String("system-lock-screen|preferences-desktop-user-password"), (dx + static_cast<int64_t>(2LL)), (dy + static_cast<int64_t>(2LL)), (dw - static_cast<int64_t>(4LL)), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL)))) {
      ui__ui_fill_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(52LL), static_cast<int64_t>(56LL), static_cast<int64_t>(68LL), static_cast<int64_t>(240LL));
      ui__ui_stroke_rect(canvas, dx, dy, dw, dh, static_cast<int64_t>(12LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(64LL));
      auto cx = (dx + (dw / static_cast<int64_t>(2LL)));
      auto cy = (dy + (dh / static_cast<int64_t>(2LL)));
      ui__ui_stroke_rect(canvas, (cx - static_cast<int64_t>(5LL)), (cy - static_cast<int64_t>(9LL)), static_cast<int64_t>(10LL), static_cast<int64_t>(10LL), static_cast<int64_t>(5LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(248LL), static_cast<int64_t>(245LL));
      ui__ui_fill_rect(canvas, (cx - static_cast<int64_t>(8LL)), (cy - static_cast<int64_t>(1LL)), static_cast<int64_t>(16LL), static_cast<int64_t>(12LL), static_cast<int64_t>(3LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(248LL), static_cast<int64_t>(245LL));
    }
    if (hov) {
      ui_shell___draw_dock_tooltip(canvas, (dx + (dw / static_cast<int64_t>(2LL))), dy, ben::String("Lock Screen"), dark);
    }
  }
}

El ui_shell___menu_title_btn(const ben::String& label, const ben::String& menu_id, const ben::String& active_menu, bool bold, const Color& fg) {
  BEN_TRACE_FN("ui_shell___menu_title_btn", "src/ui_shell.ben", 454);
  BEN_TRACE_LINE(455);
  auto is_open = (active_menu == menu_id);
  BEN_TRACE_LINE(456);
  auto bg = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL));
  BEN_TRACE_LINE(457);
  if (is_open) {
    bg = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(46LL));
  }
  BEN_TRACE_LINE(459);
  return ui__Button(label, static_cast<int64_t>(0LL), static_cast<int64_t>(22LL), static_cast<int64_t>(8LL), static_cast<int64_t>(6LL), static_cast<int64_t>(13LL), bold, false, true, true, bg, true, fg, (ben::String("menu:") + ben::to_str(menu_id)));
}

El ui_shell___build_menubar(const ShellUiState& st) {
  BEN_TRACE_FN("ui_shell___build_menubar", "src/ui_shell.ben", 461);
  BEN_TRACE_LINE(462);
  auto s = st.settings;
  BEN_TRACE_LINE(463);
  auto bar_bg = ui__rgba(static_cast<int64_t>(22LL), static_cast<int64_t>(26LL), static_cast<int64_t>(35LL), static_cast<int64_t>(204LL));
  BEN_TRACE_LINE(464);
  auto fg = ui__rgb(static_cast<int64_t>(244LL), static_cast<int64_t>(246LL), static_cast<int64_t>(250LL));
  BEN_TRACE_LINE(465);
  auto dim = ui__rgb(static_cast<int64_t>(192LL), static_cast<int64_t>(200LL), static_cast<int64_t>(214LL));
  BEN_TRACE_LINE(466);
  if ((s.menubar_style == ben::String("transparent"))) {
    bar_bg = ui__rgba(static_cast<int64_t>(14LL), static_cast<int64_t>(18LL), static_cast<int64_t>(26LL), static_cast<int64_t>(120LL));
  } else {
    if ((s.menubar_style == ben::String("solid"))) {
      if ((s.appearance_mode == ben::String("light"))) {
        bar_bg = ui__rgb(static_cast<int64_t>(236LL), static_cast<int64_t>(238LL), static_cast<int64_t>(242LL));
        fg = ui__rgb(static_cast<int64_t>(28LL), static_cast<int64_t>(30LL), static_cast<int64_t>(34LL));
        dim = ui__rgb(static_cast<int64_t>(90LL), static_cast<int64_t>(98LL), static_cast<int64_t>(110LL));
      } else {
        bar_bg = ui__rgb(static_cast<int64_t>(30LL), static_cast<int64_t>(33LL), static_cast<int64_t>(38LL));
      }
    }
  }
  BEN_TRACE_LINE(476);
  ben::Array<El> ws_els;
  BEN_TRACE_LINE(477);
  { auto __ben_iter = st.arbor.workspaces;
  for (const auto& w : __ben_iter) {
    auto is_cur = (w.idx == st.active_ws);
    auto wa = ui_anim__animate_alpha((ben::String("ws_hl:") + ben::to_str(w.idx)), is_cur, static_cast<int64_t>(255LL), static_cast<int64_t>(22LL), static_cast<int64_t>(140LL));
    auto wbg = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), wa);
    if (is_cur) {
      wbg = ui__rgba(static_cast<int64_t>(10LL), static_cast<int64_t>(132LL), static_cast<int64_t>(255LL), wa);
    }
    ws_els.push_back(ui__Button(ben::to_str(w.name), static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(7LL), static_cast<int64_t>(6LL), static_cast<int64_t>(11LL), is_cur, false, true, true, wbg, true, ui__rgb(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL)), (ben::String("ws:") + ben::to_str(w.idx))));
  } }
  BEN_TRACE_LINE(485);
  auto app_title = st.focused_app;
  BEN_TRACE_LINE(486);
  if ((!s.menubar_show_app_name)) {
    app_title = ben::String("Hearth");
  }
  BEN_TRACE_LINE(489);
  auto sys_bg = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL));
  BEN_TRACE_LINE(490);
  if ((st.active_menu == ben::String("system"))) {
    sys_bg = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(52LL));
  }
  BEN_TRACE_LINE(492);
  auto cc_bg = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL));
  BEN_TRACE_LINE(493);
  if ((st.active_popup == ben::String("controlcenter"))) {
    cc_bg = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(52LL));
  }
  BEN_TRACE_LINE(495);
  auto notif_bg = ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL));
  BEN_TRACE_LINE(496);
  if ((st.active_popup == ben::String("notifications"))) {
    notif_bg = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(52LL));
  }
  BEN_TRACE_LINE(499);
  ben::Array<El> left_items = ben::make_arr_or_tup(ui__Button(ben::String(""), static_cast<int64_t>(28LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, sys_bg, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("menu:system")), ui_shell___menu_title_btn(app_title, ben::String("app"), st.active_menu, true, fg), ui_shell___menu_title_btn(ben::String("File"), ben::String("file"), st.active_menu, false, fg), ui_shell___menu_title_btn(ben::String("Edit"), ben::String("edit"), st.active_menu, false, fg), ui_shell___menu_title_btn(ben::String("View"), ben::String("view"), st.active_menu, false, fg), ui_shell___menu_title_btn(ben::String("Window"), ben::String("window"), st.active_menu, false, fg), ui_shell___menu_title_btn(ben::String("Help"), ben::String("help"), st.active_menu, false, fg));
  BEN_TRACE_LINE(509);
  ben::Array<El> right_items;
  BEN_TRACE_LINE(510);
  { auto __ben_iter = ws_els;
  for (const auto& wel : __ben_iter) {
    right_items.push_back(wel);
  } }
  BEN_TRACE_LINE(512);
  right_items.push_back(ui__Button((ben::String("CPU ") + ben::to_str(st.telemetry.cpu_pct) + ben::String("% · ") + ben::to_str(st.telemetry.mem_used_gb) + ben::String("G")), static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(8LL), static_cast<int64_t>(6LL), static_cast<int64_t>(11LL), true, false, true, true, ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(20LL)), true, dim, ben::String("popup:overview")));
  BEN_TRACE_LINE(513);
  if (st.sys.battery.present) {
    right_items.push_back(ui__Button((ben::to_str(st.sys.battery.percent) + ben::String("%")), static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(7LL), static_cast<int64_t>(6LL), static_cast<int64_t>(11LL), true, false, true, true, ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(20LL)), true, fg, ben::String("popup:controlcenter")));
  }
  BEN_TRACE_LINE(515);
  right_items.push_back(ui__Button(ben::String(""), static_cast<int64_t>(24LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("popup:search")));
  BEN_TRACE_LINE(516);
  right_items.push_back(ui__Button(ben::String(""), static_cast<int64_t>(24LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("popup:clipboard")));
  BEN_TRACE_LINE(517);
  right_items.push_back(ui__Button(ben::String(""), static_cast<int64_t>(24LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("ind:wifi")));
  BEN_TRACE_LINE(518);
  right_items.push_back(ui__Button(ben::String(""), static_cast<int64_t>(22LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("ind:bt")));
  BEN_TRACE_LINE(519);
  right_items.push_back(ui__Button(ben::String(""), static_cast<int64_t>(24LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("ind:vol")));
  BEN_TRACE_LINE(520);
  right_items.push_back(ui__Button(ben::String(""), static_cast<int64_t>(26LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, cc_bg, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("popup:controlcenter")));
  BEN_TRACE_LINE(521);
  right_items.push_back(ui__Button(ben::String(""), static_cast<int64_t>(24LL), static_cast<int64_t>(22LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(0LL), true, false, true, true, notif_bg, false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("popup:notifications")));
  BEN_TRACE_LINE(522);
  right_items.push_back(ui__Button(st.telemetry.clock_bar, static_cast<int64_t>(0LL), static_cast<int64_t>(22LL), static_cast<int64_t>(8LL), static_cast<int64_t>(6LL), static_cast<int64_t>(12LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), true, fg, ben::String("popup:notifications")));
  BEN_TRACE_LINE(524);
  ben::Array<El> bar_children;
  BEN_TRACE_LINE(525);
  { auto __ben_iter = left_items;
  for (const auto& li : __ben_iter) {
    bar_children.push_back(li);
  } }
  BEN_TRACE_LINE(527);
  bar_children.push_back(ui__Spacer(static_cast<int64_t>(1LL)));
  BEN_TRACE_LINE(528);
  { auto __ben_iter = right_items;
  for (const auto& ri : __ben_iter) {
    bar_children.push_back(ri);
  } }
  BEN_TRACE_LINE(531);
  return ui__Row(static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(28LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), true, bar_bg, ben::String(""), bar_children);
}

El ui_shell___build_dock(const ShellUiState& st) {
  BEN_TRACE_FN("ui_shell___build_dock", "src/ui_shell.ben", 533);
  BEN_TRACE_LINE(534);
  auto s = st.settings;
  BEN_TRACE_LINE(536);
  auto dock_bg = ui__rgba(static_cast<int64_t>(44LL), static_cast<int64_t>(48LL), static_cast<int64_t>(58LL), static_cast<int64_t>(156LL));
  BEN_TRACE_LINE(537);
  auto dock_rim = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(54LL));
  BEN_TRACE_LINE(538);
  if ((s.appearance_mode == ben::String("light"))) {
    dock_bg = ui__rgba(static_cast<int64_t>(248LL), static_cast<int64_t>(250LL), static_cast<int64_t>(252LL), static_cast<int64_t>(178LL));
    dock_rim = ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(190LL));
  }
  BEN_TRACE_LINE(542);
  ben::Array<El> dock_slots;
  BEN_TRACE_LINE(543);
  if (s.dock_show_launchpad) {
    dock_slots.push_back(ui__Button(ben::String(""), static_cast<int64_t>(44LL), static_cast<int64_t>(44LL), static_cast<int64_t>(0LL), static_cast<int64_t>(12LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("dock:launchpad")));
  }
  BEN_TRACE_LINE(546);
  { auto __ben_iter = st.apps;
  for (const auto& app : __ben_iter) {
    if ((app.pinned || app.running)) {
      dock_slots.push_back(ui__Button(ben::String(""), static_cast<int64_t>(44LL), static_cast<int64_t>(44LL), static_cast<int64_t>(0LL), static_cast<int64_t>(12LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, (ben::String("dock:") + ben::to_str(app.id))));
    }
  } }
  BEN_TRACE_LINE(550);
  dock_slots.push_back(ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(34LL), static_cast<int64_t>(1LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), true, ui__rgba(static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(48LL)), ben::String(""), {}));
  BEN_TRACE_LINE(551);
  dock_slots.push_back(ui__Button(ben::String(""), static_cast<int64_t>(44LL), static_cast<int64_t>(44LL), static_cast<int64_t>(0LL), static_cast<int64_t>(12LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("dock:screenshot")));
  BEN_TRACE_LINE(552);
  dock_slots.push_back(ui__Button(ben::String(""), static_cast<int64_t>(44LL), static_cast<int64_t>(44LL), static_cast<int64_t>(0LL), static_cast<int64_t>(12LL), static_cast<int64_t>(0LL), true, false, true, true, ui__rgba(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)), false, Color{static_cast<int64_t>(235LL), static_cast<int64_t>(235LL), static_cast<int64_t>(240LL), static_cast<int64_t>(255LL)}, ben::String("dock:lock")));
  BEN_TRACE_LINE(554);
  return ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(6LL), static_cast<int64_t>(78LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__Card(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(66LL), static_cast<int64_t>(0LL), static_cast<int64_t>(21LL), dock_bg, dock_rim, ben::String(""), [&]() { auto _v0 = ui__Row(static_cast<int64_t>(10LL), static_cast<int64_t>(0LL), static_cast<int64_t>(44LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), dock_slots); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }()), ui__Spacer(static_cast<int64_t>(1LL))));
}

El ui_shell___build_osd(const ShellUiState& st) {
  BEN_TRACE_FN("ui_shell___build_osd", "src/ui_shell.ben", 562);
  BEN_TRACE_LINE(563);
  auto apct = ui_anim__animate_i64(ben::String("osd_pct"), st.osd_pct, static_cast<int64_t>(110LL));
  BEN_TRACE_LINE(564);
  return ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(66LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__Card(static_cast<int64_t>(12LL), static_cast<int64_t>(8LL), static_cast<int64_t>(300LL), static_cast<int64_t>(62LL), static_cast<int64_t>(0LL), static_cast<int64_t>(18LL), ui_popups__glass_card_bg(st.settings), ui_popups__glass_rim_col(st.settings), ben::String(""), ben::make_arr_or_tup(ui__Row(static_cast<int64_t>(8LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Label(st.osd_text, static_cast<int64_t>(12LL), true, false, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), ui_popups__fg_main(st.settings), ben::String("")), ui__Spacer(static_cast<int64_t>(1LL)), ui__Label((ben::to_str(apct) + ben::String("%")), static_cast<int64_t>(12LL), false, true, static_cast<int64_t>(0LL), static_cast<int64_t>(20LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), ui_popups__fg_dim(st.settings), ben::String("")))), ui__Progress(apct, static_cast<int64_t>(8LL)))), ui__Spacer(static_cast<int64_t>(1LL))));
}

UiTree ui_shell__render_shell_frame(int64_t canvas, const ShellUiState& st, int64_t win_w, int64_t win_h, const ben::String& hovered) {
  BEN_TRACE_FN("ui_shell__render_shell_frame", "src/ui_shell.ben", 577);
  BEN_TRACE_LINE(578);
  ui_shell___draw_wallpaper(canvas, win_w, win_h, st.settings);
  BEN_TRACE_LINE(580);
  ben::Array<El> root_children;
  BEN_TRACE_LINE(581);
  auto is_panel = (st.settings.layout == ben::String("panel"));
  BEN_TRACE_LINE(583);
  if ((!is_panel)) {
    root_children.push_back(ui_shell___build_menubar(st));
    root_children.push_back(ui__Spacer(static_cast<int64_t>(1LL)));
    if (((st.osd_ticks > static_cast<int64_t>(0LL)) && (!st.osd_text.empty()))) {
      root_children.push_back(ui_shell___build_osd(st));
    }
    if ((!st.toast_msg.empty())) {
      root_children.push_back(ui__Row(static_cast<int64_t>(0LL), static_cast<int64_t>(6LL), static_cast<int64_t>(34LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::String(""), ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui__Button(st.toast_msg, static_cast<int64_t>(0LL), static_cast<int64_t>(28LL), static_cast<int64_t>(14LL), static_cast<int64_t>(14LL), static_cast<int64_t>(12LL), true, false, true, true, ui__rgba(static_cast<int64_t>(28LL), static_cast<int64_t>(32LL), static_cast<int64_t>(42LL), static_cast<int64_t>(220LL)), true, ui__rgb(static_cast<int64_t>(240LL), static_cast<int64_t>(245LL), static_cast<int64_t>(255LL)), ben::String("toast:dismiss")), ui__Spacer(static_cast<int64_t>(1LL)))));
    }
    root_children.push_back(ui_shell___build_dock(st));
  } else {
    root_children.push_back(ui__Spacer(static_cast<int64_t>(1LL)));
    root_children.push_back(ui_shell___build_menubar(st));
  }
  BEN_TRACE_LINE(601);
  auto has_modal = ((((((st.active_popup == ben::String("search")) || (st.active_popup == ben::String("launchpad"))) || (st.active_popup == ben::String("settings"))) || (st.active_popup == ben::String("lock"))) || (st.active_popup == ben::String("greeter"))) || (st.active_popup == ben::String("overview")));
  BEN_TRACE_LINE(602);
  if (has_modal) {
    ui__ui_fill_rect(canvas, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), win_w, win_h, static_cast<int64_t>(0LL), static_cast<int64_t>(6LL), static_cast<int64_t>(10LL), static_cast<int64_t>(18LL), static_cast<int64_t>(145LL));
  }
  BEN_TRACE_LINE(606);
  if ((!st.active_menu.empty())) {
    root_children.push_back(ui_popups__build_dropdown_menu(st));
  }
  BEN_TRACE_LINE(609);
  if ((st.active_popup == ben::String("controlcenter"))) {
    root_children.push_back(ui_popups__build_control_center(st, win_w));
  } else {
    if ((st.active_popup == ben::String("notifications"))) {
      root_children.push_back(ui_popups__build_notification_center(st, win_w));
    } else {
      if ((st.active_popup == ben::String("clipboard"))) {
        root_children.push_back(ui_popups__build_clipboard_popup(st, win_w));
      } else {
        if ((st.active_popup == ben::String("search"))) {
          root_children.push_back(ui_popups__build_search_window(st, win_w, win_h));
        } else {
          if ((st.active_popup == ben::String("launchpad"))) {
            root_children.push_back(ui_popups__build_launchpad_window(st, win_w, win_h));
          } else {
            if ((st.active_popup == ben::String("settings"))) {
              root_children.push_back(ui_popups__build_settings_window(st, win_w, win_h));
            } else {
              if (((st.active_popup == ben::String("lock")) || (st.active_popup == ben::String("greeter")))) {
                root_children.push_back(ui_popups__build_lock_or_greeter(st, win_w, win_h));
              } else {
                if ((st.active_popup == ben::String("screenshot"))) {
                  root_children.push_back(ui_popups__build_screenshot_overlay(st));
                } else {
                  if ((st.active_popup == ben::String("overview"))) {
                    root_children.push_back(ui_popups__build_overview_modal(st, win_w, win_h));
                  }
                }
              }
            }
          }
        }
      }
    }
  }
  BEN_TRACE_LINE(628);
  auto th = ui__hearth_dark();
  BEN_TRACE_LINE(629);
  auto wall_bg = ui__rgb(static_cast<int64_t>(16LL), static_cast<int64_t>(28LL), static_cast<int64_t>(52LL));
  BEN_TRACE_LINE(630);
  if ((st.settings.appearance_mode == ben::String("light"))) {
    th = ui__hearth_light();
    wall_bg = ui__rgb(static_cast<int64_t>(192LL), static_cast<int64_t>(214LL), static_cast<int64_t>(240LL));
  } else {
    if ((st.settings.wallpaper_source == ben::String("nasa"))) {
      wall_bg = ui__rgb(static_cast<int64_t>(20LL), static_cast<int64_t>(18LL), static_cast<int64_t>(44LL));
    } else {
      if ((st.settings.wallpaper_source == ben::String("shader"))) {
        wall_bg = ui__rgb(static_cast<int64_t>(16LL), static_cast<int64_t>(38LL), static_cast<int64_t>(52LL));
      }
    }
  }
  BEN_TRACE_LINE(638);
  auto root_el = ui__Column(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), true, wall_bg, root_children);
  BEN_TRACE_LINE(639);
  auto tree = ui__build_themed(root_el, th, win_w, win_h);
  BEN_TRACE_LINE(642);
  if ((!is_panel)) {
    ui__ui_fill_shadow(canvas, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), win_w, static_cast<int64_t>(28LL), static_cast<int64_t>(0LL), static_cast<int64_t>(6LL), static_cast<int64_t>(70LL));
    ui__ui_draw_line(canvas, static_cast<int64_t>(0LL), static_cast<int64_t>(28LL), win_w, static_cast<int64_t>(28LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(255LL), static_cast<int64_t>(34LL));
  }
  BEN_TRACE_LINE(646);
  ui__render_tree_hovered(canvas, tree, hovered);
  BEN_TRACE_LINE(647);
  ui_shell___draw_menubar_vectors(canvas, tree, st);
  BEN_TRACE_LINE(648);
  if ((!is_panel)) {
    ui_shell___draw_dock_vectors(canvas, tree, st, hovered);
  }
  BEN_TRACE_LINE(650);
  ui_shell___draw_popup_vectors(canvas, tree, st);
  BEN_TRACE_LINE(651);
  return tree;
}

UiTree ui_shell__render_bar_only_frame(int64_t canvas, const ShellUiState& st, int64_t win_w, int64_t win_h, const ben::String& hovered) {
  BEN_TRACE_FN("ui_shell__render_bar_only_frame", "src/ui_shell.ben", 653);
  BEN_TRACE_LINE(654);
  ui__canvas_clear_transparent(canvas);
  BEN_TRACE_LINE(655);
  auto th = ui__hearth_dark();
  BEN_TRACE_LINE(656);
  if ((st.settings.appearance_mode == ben::String("light"))) {
    th = ui__hearth_light();
  }
  BEN_TRACE_LINE(658);
  auto root_el = ui__Column(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, [&]() { auto _v0 = ui_shell___build_menubar(st); ben::Array<ben::decay_t<decltype(_v0)>> _a; _a.push_back(_v0); return _a; }());
  BEN_TRACE_LINE(659);
  auto tree = ui__build_themed(root_el, th, win_w, win_h);
  BEN_TRACE_LINE(660);
  ui__render_tree_hovered(canvas, tree, hovered);
  BEN_TRACE_LINE(661);
  ui_shell___draw_menubar_vectors(canvas, tree, st);
  BEN_TRACE_LINE(662);
  return tree;
}

UiTree ui_shell__render_dock_only_frame(int64_t canvas, const ShellUiState& st, int64_t win_w, int64_t win_h, const ben::String& hovered) {
  BEN_TRACE_FN("ui_shell__render_dock_only_frame", "src/ui_shell.ben", 664);
  BEN_TRACE_LINE(666);
  ui__canvas_clear_transparent(canvas);
  BEN_TRACE_LINE(667);
  auto th = ui__hearth_dark();
  BEN_TRACE_LINE(668);
  if ((st.settings.appearance_mode == ben::String("light"))) {
    th = ui__hearth_light();
  }
  BEN_TRACE_LINE(670);
  auto root_el = ui__Column(static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(1LL), false, Color{static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL), static_cast<int64_t>(0LL)}, ben::make_arr_or_tup(ui__Spacer(static_cast<int64_t>(1LL)), ui_shell___build_dock(st)));
  BEN_TRACE_LINE(674);
  auto tree = ui__build_themed(root_el, th, win_w, win_h);
  BEN_TRACE_LINE(675);
  ui__render_tree_hovered(canvas, tree, hovered);
  BEN_TRACE_LINE(676);
  ui_shell___draw_dock_vectors(canvas, tree, st, hovered);
  BEN_TRACE_LINE(677);
  return tree;
}

void ui_shell___set_osd(ShellUiState& st, const ben::String& msg, int64_t pct) {
  BEN_TRACE_FN("ui_shell___set_osd", "src/ui_shell.ben", 679);
  BEN_TRACE_LINE(680);
  st.osd_text = msg;
  BEN_TRACE_LINE(681);
  st.osd_pct = pct;
  BEN_TRACE_LINE(682);
  st.osd_ticks = static_cast<int64_t>(6LL);
}

void ui_shell___set_app_running(ShellUiState& st, const ben::String& app_id) {
  BEN_TRACE_FN("ui_shell___set_app_running", "src/ui_shell.ben", 684);
  BEN_TRACE_LINE(685);
  ben::Array<DesktopApp> updated;
  BEN_TRACE_LINE(686);
  auto title = st.focused_app;
  BEN_TRACE_LINE(687);
  { auto __ben_iter = st.apps;
  for (const auto& a : __ben_iter) {
    auto na = a;
    if ((a.id == app_id)) {
      na.running = true;
      na.badge = static_cast<int64_t>(0LL);
      title = a.name;
    }
    updated.push_back(na);
  } }
  BEN_TRACE_LINE(694);
  st.apps = ben::move(updated);
  BEN_TRACE_LINE(695);
  st.focused_app = ben::move(title);
}

void ui_shell__dispatch_action(ShellUiState& st, const ben::String& act) {
  BEN_TRACE_FN("ui_shell__dispatch_action", "src/ui_shell.ben", 697);
  BEN_TRACE_LINE(698);
  if (act.empty()) {
    return;
  }
  BEN_TRACE_LINE(700);
  if ((act == ben::String("window:close"))) {
    st.should_quit = true;
    return;
  }
  BEN_TRACE_LINE(703);
  if ((act == ben::String("window:minimize"))) {
    ui__window_minimize();
    return;
  }
  BEN_TRACE_LINE(706);
  if ((act == ben::String("window:maximize"))) {
    ui__window_toggle_maximize();
    return;
  }
  BEN_TRACE_LINE(709);
  if ((act == ben::String("menu:close"))) {
    st.active_menu = ben::String("");
    return;
  }
  BEN_TRACE_LINE(712);
  if ((act == ben::String("popup:close"))) {
    st.active_popup = ben::String("");
    st.active_menu = ben::String("");
    return;
  }
  BEN_TRACE_LINE(716);
  if ((act == ben::String("toast:dismiss"))) {
    st.toast_msg = ben::String("");
    return;
  }
  BEN_TRACE_LINE(720);
  if (ben::str_starts_with(act, ben::String("menu:"))) {
    auto m = ben::ben_slice(act, static_cast<int64_t>(5LL), static_cast<int64_t>(act.size()));
    st.active_popup = ben::String("");
    if ((st.active_menu == m)) {
      st.active_menu = ben::String("");
    } else {
      st.active_menu = ben::move(m);
    }
    return;
  }
  BEN_TRACE_LINE(729);
  if (ben::str_starts_with(act, ben::String("popup:"))) {
    auto p = ben::ben_slice(act, static_cast<int64_t>(6LL), static_cast<int64_t>(act.size()));
    st.active_menu = ben::String("");
    if ((p == ben::String("settings"))) {
      st.active_popup = ben::String("settings");
    } else {
      if ((st.active_popup == p)) {
        st.active_popup = ben::String("");
      } else {
        st.active_popup = ben::move(p);
      }
    }
    return;
  }
  BEN_TRACE_LINE(740);
  if ((((act == ben::String("ind:wifi")) || (act == ben::String("ind:bt"))) || (act == ben::String("ind:vol")))) {
    st.active_menu = ben::String("");
    if ((st.active_popup == ben::String("controlcenter"))) {
      st.active_popup = ben::String("");
    } else {
      st.active_popup = ben::String("controlcenter");
    }
    return;
  }
  BEN_TRACE_LINE(748);
  if (ben::str_starts_with(act, ben::String("ws:"))) {
    auto ws_id = string__parse_i64(ben::ben_slice(act, static_cast<int64_t>(3LL), static_cast<int64_t>(act.size())), static_cast<int64_t>(1LL));
    st.active_ws = ws_id;
    st.active_menu = ben::String("");
    if ((st.active_popup == ben::String("overview"))) {
      st.active_popup = ben::String("");
    }
    (void)(services__arbor_focus_workspace(ws_id));
    st.arbor = services__arbor_query_state();
    st.toast_msg = (ben::String("Switched to Workspace ") + ben::to_str(ws_id));
    return;
  }
  BEN_TRACE_LINE(759);
  if (ben::str_starts_with(act, ben::String("win:"))) {
    auto wid = string__parse_i64(ben::ben_slice(act, static_cast<int64_t>(4LL), static_cast<int64_t>(act.size())), static_cast<int64_t>(0LL));
    st.active_menu = ben::String("");
    st.active_popup = ben::String("");
    if ((wid > static_cast<int64_t>(0LL))) {
      (void)(services__arbor_focus_window(wid));
      st.arbor = services__arbor_query_state();
      st.focused_app = st.arbor.focused_app;
      st.toast_msg = (ben::String("Focused window #") + ben::to_str(wid));
    }
    return;
  }
  BEN_TRACE_LINE(770);
  if (ben::str_starts_with(act, ben::String("dock:"))) {
    auto aid = ben::ben_slice(act, static_cast<int64_t>(5LL), static_cast<int64_t>(act.size()));
    st.active_menu = ben::String("");
    if ((aid == ben::String("launchpad"))) {
      st.active_popup = ben::String("launchpad");
      return;
    }
    if ((aid == ben::String("screenshot"))) {
      st.active_popup = ben::String("screenshot");
      return;
    }
    if ((aid == ben::String("lock"))) {
      st.active_popup = ben::String("lock");
      return;
    }
    st.active_popup = ben::String("");
    if ((aid == ben::String("settings"))) {
      st.active_popup = ben::String("settings");
      return;
    }
    auto focused_existing = false;
    { auto __ben_iter = st.arbor.windows;
    for (const auto& w : __ben_iter) {
      if ((string__to_ascii_lower(w.app_id) == string__to_ascii_lower(aid))) {
        (void)(services__arbor_focus_window(w.id));
        focused_existing = true;
        break;
      }
    } }
    if ((!focused_existing)) {
      { auto __ben_iter = st.apps;
      for (const auto& a : __ben_iter) {
        if (((a.id == aid) && (!a.exec_cmd.empty()))) {
          (void)(quickshell__quickshell_exec_detached(a.exec_cmd));
          break;
        }
      } }
    }
    ui_shell___set_app_running(st, aid);
    st.toast_msg = (ben::String("Activated ") + ben::to_str(aid));
    return;
  }
  BEN_TRACE_LINE(802);
  if (ben::str_starts_with(act, ben::String("set:pane:"))) {
    st.settings_pane = ben::ben_slice(act, static_cast<int64_t>(9LL), static_cast<int64_t>(act.size()));
    st.active_menu = ben::String("");
    st.active_popup = ben::String("settings");
    return;
  }
  BEN_TRACE_LINE(807);
  if (ben::str_starts_with(act, ben::String("set:layout:"))) {
    st.settings.layout = ben::ben_slice(act, static_cast<int64_t>(11LL), static_cast<int64_t>(act.size()));
    st.active_menu = ben::String("");
    return;
  }
  BEN_TRACE_LINE(811);
  if (ben::str_starts_with(act, ben::String("set:mode:"))) {
    st.settings.appearance_mode = ben::ben_slice(act, static_cast<int64_t>(9LL), static_cast<int64_t>(act.size()));
    return;
  }
  BEN_TRACE_LINE(814);
  if (ben::str_starts_with(act, ben::String("set:ai_model:"))) {
    st.settings.ai_model = ben::ben_slice(act, static_cast<int64_t>(13LL), static_cast<int64_t>(act.size()));
    return;
  }
  BEN_TRACE_LINE(817);
  if (ben::str_starts_with(act, ben::String("set:wall:"))) {
    st.settings.wallpaper_source = ben::ben_slice(act, static_cast<int64_t>(9LL), static_cast<int64_t>(act.size()));
    return;
  }
  BEN_TRACE_LINE(821);
  if ((act == ben::String("toggle:wifi"))) {
    st.settings.wifi_enabled = (!st.settings.wifi_enabled);
    (void)(quickshell__network_set_wifi_enabled(st.settings.wifi_enabled));
    st.sys = services__query_live_system_state();
    return;
  }
  BEN_TRACE_LINE(826);
  if ((act == ben::String("toggle:bt"))) {
    st.settings.bt_enabled = (!st.settings.bt_enabled);
    (void)(quickshell__bluetooth_set_power(st.settings.bt_enabled));
    st.sys = services__query_live_system_state();
    return;
  }
  BEN_TRACE_LINE(831);
  if ((act == ben::String("toggle:night_shift"))) {
    st.settings.night_shift = (!st.settings.night_shift);
    return;
  }
  BEN_TRACE_LINE(834);
  if ((act == ben::String("toggle:dnd"))) {
    st.settings.dnd = (!st.settings.dnd);
    return;
  }
  BEN_TRACE_LINE(837);
  if ((act == ben::String("toggle:appearance"))) {
    if ((st.settings.appearance_mode == ben::String("dark"))) {
      st.settings.appearance_mode = ben::String("light");
    } else {
      st.settings.appearance_mode = ben::String("dark");
    }
    return;
  }
  BEN_TRACE_LINE(843);
  if ((act == ben::String("toggle:real_glass"))) {
    st.settings.real_glass = (!st.settings.real_glass);
    return;
  }
  BEN_TRACE_LINE(846);
  if ((act == ben::String("toggle:reduce_trans"))) {
    st.settings.reduce_transparency = (!st.settings.reduce_transparency);
    return;
  }
  BEN_TRACE_LINE(849);
  if ((act == ben::String("toggle:clock24h"))) {
    st.settings.menubar_clock24h = (!st.settings.menubar_clock24h);
    st.telemetry = config__read_telemetry(st.settings);
    return;
  }
  BEN_TRACE_LINE(853);
  if ((act == ben::String("toggle:show_date"))) {
    st.settings.menubar_show_date = (!st.settings.menubar_show_date);
    st.telemetry = config__read_telemetry(st.settings);
    return;
  }
  BEN_TRACE_LINE(857);
  if ((act == ben::String("toggle:show_app_name"))) {
    st.settings.menubar_show_app_name = (!st.settings.menubar_show_app_name);
    return;
  }
  BEN_TRACE_LINE(860);
  if ((act == ben::String("toggle:dock_magnify"))) {
    st.settings.dock_magnify = (!st.settings.dock_magnify);
    return;
  }
  BEN_TRACE_LINE(863);
  if ((act == ben::String("toggle:dock_autohide"))) {
    st.settings.dock_autohide = (!st.settings.dock_autohide);
    return;
  }
  BEN_TRACE_LINE(866);
  if ((act == ben::String("toggle:dock_launchpad"))) {
    st.settings.dock_show_launchpad = (!st.settings.dock_show_launchpad);
    return;
  }
  BEN_TRACE_LINE(869);
  if ((act == ben::String("toggle:docking"))) {
    st.settings.docking_enabled = (!st.settings.docking_enabled);
    (void)(services__arbor_sync_config(st.settings));
    return;
  }
  BEN_TRACE_LINE(873);
  if ((act == ben::String("toggle:ai_cloud"))) {
    st.settings.ai_allow_cloud = (!st.settings.ai_allow_cloud);
    return;
  }
  BEN_TRACE_LINE(876);
  if ((act == ben::String("toggle:mute"))) {
    st.settings.volume_muted = (!st.settings.volume_muted);
    (void)(quickshell__pipewire_toggle_mute());
    st.sys = services__query_live_system_state();
    return;
  }
  BEN_TRACE_LINE(882);
  if ((act == ben::String("vol:up"))) {
    st.settings.volume_muted = false;
    st.settings.volume_pct += static_cast<int64_t>(8LL);
    if ((st.settings.volume_pct > static_cast<int64_t>(100LL))) {
      st.settings.volume_pct = static_cast<int64_t>(100LL);
    }
    (void)(quickshell__pipewire_set_volume(st.settings.volume_pct));
    st.sys = services__query_live_system_state();
    ui_shell___set_osd(st, ben::String("Volume"), st.settings.volume_pct);
    return;
  }
  BEN_TRACE_LINE(891);
  if ((act == ben::String("vol:down"))) {
    st.settings.volume_pct -= static_cast<int64_t>(8LL);
    if ((st.settings.volume_pct < static_cast<int64_t>(0LL))) {
      st.settings.volume_pct = static_cast<int64_t>(0LL);
    }
    (void)(quickshell__pipewire_set_volume(st.settings.volume_pct));
    st.sys = services__query_live_system_state();
    ui_shell___set_osd(st, ben::String("Volume"), st.settings.volume_pct);
    return;
  }
  BEN_TRACE_LINE(899);
  if ((act == ben::String("media:play_pause"))) {
    (void)(quickshell__mpris_play_pause());
    st.sys = services__query_live_system_state();
    return;
  }
  BEN_TRACE_LINE(903);
  if ((act == ben::String("media:next"))) {
    (void)(quickshell__mpris_next());
    st.sys = services__query_live_system_state();
    return;
  }
  BEN_TRACE_LINE(907);
  if ((act == ben::String("media:prev"))) {
    (void)(quickshell__mpris_previous());
    st.sys = services__query_live_system_state();
    return;
  }
  BEN_TRACE_LINE(911);
  if ((act == ben::String("bright:up"))) {
    st.settings.brightness_pct += static_cast<int64_t>(10LL);
    if ((st.settings.brightness_pct > static_cast<int64_t>(100LL))) {
      st.settings.brightness_pct = static_cast<int64_t>(100LL);
    }
    (void)(quickshell__quickshell_exec_detached((ben::String("brightnessctl set ") + ben::to_str(st.settings.brightness_pct) + ben::String("%"))));
    ui_shell___set_osd(st, ben::String("Display"), st.settings.brightness_pct);
    return;
  }
  BEN_TRACE_LINE(918);
  if ((act == ben::String("bright:down"))) {
    st.settings.brightness_pct -= static_cast<int64_t>(10LL);
    if ((st.settings.brightness_pct < static_cast<int64_t>(5LL))) {
      st.settings.brightness_pct = static_cast<int64_t>(5LL);
    }
    (void)(quickshell__quickshell_exec_detached((ben::String("brightnessctl set ") + ben::to_str(st.settings.brightness_pct) + ben::String("%"))));
    ui_shell___set_osd(st, ben::String("Display"), st.settings.brightness_pct);
    return;
  }
  BEN_TRACE_LINE(926);
  if ((act == ben::String("notif:clear"))) {
    st.notifs = {};
    return;
  }
  BEN_TRACE_LINE(929);
  if (ben::str_starts_with(act, ben::String("search:mode:"))) {
    st.search_query = ben::ben_slice(act, static_cast<int64_t>(12LL), static_cast<int64_t>(act.size()));
    return;
  }
  BEN_TRACE_LINE(932);
  if ((act == ben::String("lock:unlock"))) {
    st.lock_password = ben::String("");
    st.greeter_mode = false;
    st.active_popup = ben::String("");
    st.toast_msg = ben::String("Session unlocked");
    return;
  }
  BEN_TRACE_LINE(938);
  if (ben::str_starts_with(act, ben::String("shot:mode:"))) {
    st.screenshot_mode = ben::ben_slice(act, static_cast<int64_t>(10LL), static_cast<int64_t>(act.size()));
    return;
  }
  BEN_TRACE_LINE(941);
  if ((act == ben::String("shot:capture"))) {
    st.active_popup = ben::String("");
    st.toast_msg = (ben::String("Captured (") + ben::to_str(st.screenshot_mode) + ben::String(") to ~/Pictures/Screenshots"));
    return;
  }
  BEN_TRACE_LINE(945);
  if ((act == ben::String("shot:record"))) {
    st.active_popup = ben::String("");
    st.toast_msg = ben::String("hearth-record ready (Wayland screencopy)");
    return;
  }
  BEN_TRACE_LINE(949);
  if ((act == ben::String("action:save_settings"))) {
    (void)(config__save_settings(st.settings));
    (void)(services__arbor_sync_config(st.settings));
    st.toast_msg = (ben::String("Saved ") + ben::to_str(config__settings_file_path()));
    return;
  }
  BEN_TRACE_LINE(954);
  if ((act == ben::String("action:about"))) {
    st.active_menu = ben::String("");
    st.toast_msg = ben::String("Hearth 0.1.0 · Pure BenLang + BenUI Liquid Glass");
    return;
  }
  BEN_TRACE_LINE(958);
  if ((act == ben::String("action:open_orchard"))) {
    st.active_menu = ben::String("");
    (void)(quickshell__quickshell_exec_detached(ben::String("orchard")));
    st.toast_msg = ben::String("Launched Orchard App Store");
    return;
  }
  BEN_TRACE_LINE(963);
  if ((act == ben::String("action:reboot"))) {
    st.active_menu = ben::String("");
    st.toast_msg = ben::String("Restart requested (use systemctl reboot to confirm)");
    return;
  }
  BEN_TRACE_LINE(967);
  if ((act == ben::String("action:poweroff"))) {
    st.active_menu = ben::String("");
    st.toast_msg = ben::String("Shut Down requested (use systemctl poweroff to confirm)");
    return;
  }
  BEN_TRACE_LINE(971);
  if ((act == ben::String("action:logout"))) {
    st.active_menu = ben::String("");
    st.active_popup = ben::String("greeter");
    return;
  }
  BEN_TRACE_LINE(975);
  if ((act == ben::String("action:voice"))) {
    st.active_menu = ben::String("");
    st.toast_msg = (ben::String("Voice Assistant (") + ben::to_str(st.settings.voice_stt_engine) + ben::String(" / ") + ben::to_str(st.settings.voice_tts_engine) + ben::String(")"));
    return;
  }
  BEN_TRACE_LINE(979);
  if ((act == ben::String("action:sleep"))) {
    st.active_menu = ben::String("");
    st.active_popup = ben::String("lock");
    return;
  }
  BEN_TRACE_LINE(983);
  if ((act == ben::String("action:new_window"))) {
    st.active_menu = ben::String("");
    (void)(quickshell__quickshell_exec_detached(ben::String("tessera")));
    st.toast_msg = ben::String("Opened new window");
    return;
  }
  BEN_TRACE_LINE(988);
  if (ben::str_starts_with(act, ben::String("clip:"))) {
    auto cid = string__parse_i64(ben::ben_slice(act, static_cast<int64_t>(5LL), static_cast<int64_t>(act.size())), (-static_cast<int64_t>(1LL)));
    { auto __ben_iter = st.clipboard;
    for (const auto& item : __ben_iter) {
      if ((item.id == cid)) {
        (void)(clip_store__copy_live(item.preview));
        break;
      }
    } }
    st.active_popup = ben::String("");
    st.toast_msg = (ben::String("Copied entry #") + ben::to_str(ben::ben_slice(act, static_cast<int64_t>(5LL), static_cast<int64_t>(act.size()))) + ben::String(" to clipboard"));
    return;
  }
}

bool ui_shell__handle_slider_click(ShellUiState& st, const UiTree& tree, const ben::String& act, int64_t mx) {
  BEN_TRACE_FN("ui_shell__handle_slider_click", "src/ui_shell.ben", 998);
  BEN_TRACE_LINE(999);
  if ((act == ben::String("slider:brightness"))) {
    auto r = ui_shell___rect_for(tree, ben::String("slider:brightness"));
    if ((r.w > static_cast<int64_t>(0LL))) {
      auto pct = (((mx - r.x) * static_cast<int64_t>(100LL)) / r.w);
      if ((pct < static_cast<int64_t>(5LL))) {
        pct = static_cast<int64_t>(5LL);
      }
      if ((pct > static_cast<int64_t>(100LL))) {
        pct = static_cast<int64_t>(100LL);
      }
      st.settings.brightness_pct = pct;
      (void)(quickshell__quickshell_exec_detached((ben::String("brightnessctl set ") + ben::to_str(pct) + ben::String("%"))));
      ui_shell___set_osd(st, ben::String("Display"), pct);
      return true;
    }
  } else {
    if ((act == ben::String("slider:volume"))) {
      auto r = ui_shell___rect_for(tree, ben::String("slider:volume"));
      if ((r.w > static_cast<int64_t>(0LL))) {
        auto pct = (((mx - r.x) * static_cast<int64_t>(100LL)) / r.w);
        if ((pct < static_cast<int64_t>(0LL))) {
          pct = static_cast<int64_t>(0LL);
        }
        if ((pct > static_cast<int64_t>(100LL))) {
          pct = static_cast<int64_t>(100LL);
        }
        st.settings.volume_muted = (pct == static_cast<int64_t>(0LL));
        st.settings.volume_pct = pct;
        (void)(quickshell__pipewire_set_volume(pct));
        st.sys = services__query_live_system_state();
        ui_shell___set_osd(st, ben::String("Sound"), pct);
        return true;
      }
    }
  }
  BEN_TRACE_LINE(1025);
  return false;
}

void ui_shell__handle_key_event(ShellUiState& st, int64_t kc, const ben::String& ch) {
  BEN_TRACE_FN("ui_shell__handle_key_event", "src/ui_shell.ben", 1027);
  BEN_TRACE_LINE(1028);
  if ((kc == static_cast<int64_t>(1LL))) {
    if ((!st.active_menu.empty())) {
      st.active_menu = ben::String("");
    } else {
      if ((((!st.active_popup.empty()) && (st.active_popup != ben::String("lock"))) && (st.active_popup != ben::String("greeter")))) {
        st.active_popup = ben::String("");
      }
    }
    return;
  }
  BEN_TRACE_LINE(1035);
  if (((st.active_popup == ben::String("search")) || (st.active_popup == ben::String("launchpad")))) {
    if ((kc == static_cast<int64_t>(28LL))) {
      auto top_act = ui_popups__top_search_action(st);
      if ((!top_act.empty())) {
        ui_shell__dispatch_action(st, top_act);
        st.active_popup = ben::String("");
        st.search_query = ben::String("");
      }
    } else {
      st.search_query = ui__key_edit(st.search_query, kc, ch);
    }
  } else {
    if ((st.active_popup == ben::String("settings"))) {
      st.settings_search = ui__key_edit(st.settings_search, kc, ch);
    } else {
      if (((st.active_popup == ben::String("lock")) || (st.active_popup == ben::String("greeter")))) {
        if ((kc == static_cast<int64_t>(28LL))) {
          ui_shell__dispatch_action(st, ben::String("lock:unlock"));
        } else {
          st.lock_password = ui__key_edit(st.lock_password, kc, ch);
        }
      }
    }
  }
}

