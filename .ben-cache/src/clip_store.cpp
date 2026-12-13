#include "ben_common.hpp"

ben::String clip_store___sh_q(const ben::String& s) {
  BEN_TRACE_FN("clip_store___sh_q", "src/clip_store.ben", 15);
  BEN_TRACE_LINE(16);
  return (ben::String("'") + ben::to_str(s.replacen(ben::String("'"), ben::String("'\\''"), static_cast<int64_t>(256LL))) + ben::String("'"));
}

ben::String clip_store__default_store_dir() {
  BEN_TRACE_FN("clip_store__default_store_dir", "src/clip_store.ben", 18);
  BEN_TRACE_LINE(19);
  auto env_db = ben::or_else(ben::env_get(ben::String("HEARTH_CLIP_DB")), ben::String(""));
  BEN_TRACE_LINE(20);
  if ((!env_db.empty())) {
    return (ben::to_str(env_db) + ben::String(".d"));
  }
  BEN_TRACE_LINE(22);
  auto home = ben::or_else(ben::env_get(ben::String("HOME")), ben::String("/tmp"));
  BEN_TRACE_LINE(23);
  return (ben::to_str(home) + ben::String("/.local/share/hearth/clipboard.db.d"));
}

ben::String clip_store__ibytes(int64_t n) {
  BEN_TRACE_FN("clip_store__ibytes", "src/clip_store.ben", 26);
  BEN_TRACE_LINE(27);
  if ((n < static_cast<int64_t>(1024LL))) {
    return (ben::to_str(n) + ben::String(" B"));
  }
  BEN_TRACE_LINE(29);
  if ((n < static_cast<int64_t>(1048576LL))) {
    return (ben::to_str((n / static_cast<int64_t>(1024LL))) + ben::String(" KiB"));
  }
  BEN_TRACE_LINE(31);
  if ((n < static_cast<int64_t>(1073741824LL))) {
    return (ben::to_str((n / static_cast<int64_t>(1048576LL))) + ben::String(" MiB"));
  }
  BEN_TRACE_LINE(33);
  return (ben::to_str((n / static_cast<int64_t>(1073741824LL))) + ben::String(" GiB"));
}

ben::String clip_store__sniff_mime(const ben::String& d) {
  BEN_TRACE_FN("clip_store__sniff_mime", "src/clip_store.ben", 36);
  BEN_TRACE_LINE(37);
  if ((((((__ben_field_or_len(d) >= static_cast<int64_t>(4LL)) && (ben::str_byte_at(d, static_cast<int64_t>(0LL)) == static_cast<int64_t>(137LL))) && (ben::str_byte_at(d, static_cast<int64_t>(1LL)) == static_cast<int64_t>(80LL))) && (ben::str_byte_at(d, static_cast<int64_t>(2LL)) == static_cast<int64_t>(78LL))) && (ben::str_byte_at(d, static_cast<int64_t>(3LL)) == static_cast<int64_t>(71LL)))) {
    return ben::String("image/png");
  }
  BEN_TRACE_LINE(39);
  if (((((__ben_field_or_len(d) >= static_cast<int64_t>(3LL)) && (ben::str_byte_at(d, static_cast<int64_t>(0LL)) == static_cast<int64_t>(255LL))) && (ben::str_byte_at(d, static_cast<int64_t>(1LL)) == static_cast<int64_t>(216LL))) && (ben::str_byte_at(d, static_cast<int64_t>(2LL)) == static_cast<int64_t>(255LL)))) {
    return ben::String("image/jpeg");
  }
  BEN_TRACE_LINE(41);
  if (ben::str_starts_with(d, ben::String("GIF8"))) {
    return ben::String("image/gif");
  }
  BEN_TRACE_LINE(43);
  return ben::String("text/plain");
}

ben::String clip_store__make_preview(const ben::String& text, const ben::String& mime) {
  BEN_TRACE_FN("clip_store__make_preview", "src/clip_store.ben", 46);
  BEN_TRACE_LINE(47);
  auto eff_mime = mime;
  BEN_TRACE_LINE(48);
  if ((eff_mime == ben::String("text/plain"))) {
    eff_mime = clip_store__sniff_mime(text);
  }
  BEN_TRACE_LINE(50);
  if (ben::str_starts_with(eff_mime, ben::String("image/"))) {
    return (ben::String("[[ binary data ") + ben::to_str(clip_store__ibytes(__ben_field_or_len(text))) + ben::String(" ") + ben::to_str(ben::ben_slice(eff_mime, static_cast<int64_t>(6LL), static_cast<int64_t>(eff_mime.size()))) + ben::String(" ]]"));
  }
  BEN_TRACE_LINE(52);
  auto cleaned = text.replacen(ben::String("\n"), ben::String(" "), static_cast<int64_t>(512LL)).replacen(ben::String("\t"), ben::String(" "), static_cast<int64_t>(512LL));
  BEN_TRACE_LINE(53);
  auto t = cleaned.trim();
  BEN_TRACE_LINE(54);
  if ((__ben_field_or_len(t) > static_cast<int64_t>(120LL))) {
    return (ben::to_str(ben::ben_slice(t, static_cast<int64_t>(0LL), static_cast<int64_t>(117LL))) + ben::String("..."));
  }
  BEN_TRACE_LINE(56);
  return t;
}

ben::Array<ClipMeta> clip_store__store_list(int64_t limit) {
  BEN_TRACE_FN("clip_store__store_list", "src/clip_store.ben", 59);
  BEN_TRACE_LINE(60);
  auto dir = clip_store__default_store_dir();
  BEN_TRACE_LINE(61);
  ben::Array<ClipMeta> out;
  BEN_TRACE_LINE(62);
  if ((!fs__path_exists(dir))) {
    return out;
  }
  BEN_TRACE_LINE(64);
  ben::Array<int64_t> ids;
  BEN_TRACE_LINE(65);
  { auto __ben_iter = fs__list_dir(dir);
  for (const auto& fname : __ben_iter) {
    if (ben::str_ends_with(fname, ben::String(".json"))) {
      auto stem = ben::ben_slice(fname, static_cast<int64_t>(0LL), (__ben_field_or_len(fname) - static_cast<int64_t>(5LL)));
      auto id = string__parse_i64(stem, (-static_cast<int64_t>(1LL)));
      if ((id >= static_cast<int64_t>(0LL))) {
        ids.push_back(id);
      }
    }
  } }
  BEN_TRACE_LINE(72);
  int64_t i = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(73);
  while ((i < __ben_field_or_len(ids))) {
    auto j = (i + static_cast<int64_t>(1LL));
    while ((j < __ben_field_or_len(ids))) {
      if ((ids[j] > ids[i])) {
        auto tmp = ids[i];
        ids.set(i, ids[j]);
        ids.set(j, tmp);
      }
      j += static_cast<int64_t>(1LL);
    }
    i += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(82);
  int64_t k = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(83);
  while (((k < __ben_field_or_len(ids)) && (__ben_field_or_len(out) < limit))) {
    auto id = ids[k];
    auto raw = ben::or_else(fs__read_text((ben::to_str(dir) + ben::String("/") + ben::to_str(id) + ben::String(".json"))), ben::String(""));
    if ((!raw.empty())) {
      auto j = json__parse(raw);
      auto mime = ben::or_else(Json__as_str(Json__get(j, ben::String("mime"))), ben::String("text/plain"));
      auto prev = ben::or_else(Json__as_str(Json__get(j, ben::String("preview"))), ben::String(""));
      if ((!prev.empty())) {
        out.push_back(ClipMeta{id, mime, prev});
      }
    }
    k += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(93);
  return out;
}

int64_t clip_store__store_add_text(const ben::String& text) {
  BEN_TRACE_FN("clip_store__store_add_text", "src/clip_store.ben", 95);
  BEN_TRACE_LINE(96);
  if (text.trim().empty()) {
    return (-static_cast<int64_t>(1LL));
  }
  BEN_TRACE_LINE(98);
  auto dir = clip_store__default_store_dir();
  BEN_TRACE_LINE(99);
  (void)(fs__mkdir_p(dir));
  BEN_TRACE_LINE(100);
  auto existing = clip_store__store_list(static_cast<int64_t>(200LL));
  BEN_TRACE_LINE(101);
  int64_t next_id = static_cast<int64_t>(1LL);
  BEN_TRACE_LINE(102);
  if ((__ben_field_or_len(existing) > static_cast<int64_t>(0LL))) {
    next_id = (ben::get_idx<0>(existing).id + static_cast<int64_t>(1LL));
  }
  BEN_TRACE_LINE(104);
  (void)(fs__write_text((ben::to_str(dir) + ben::String("/") + ben::to_str(next_id) + ben::String(".data")), text));
  BEN_TRACE_LINE(105);
  auto prev = clip_store__make_preview(text, ben::String("text/plain"));
  BEN_TRACE_LINE(106);
  auto meta_json = json__obj(ben::make_arr_or_tup(json__kv(ben::String("mime"), ben::String("text/plain")), json__kv(ben::String("preview"), prev), json__kv(ben::String("sha"), ben::to_str(__ben_field_or_len(text)))));
  BEN_TRACE_LINE(111);
  (void)(fs__write_text((ben::to_str(dir) + ben::String("/") + ben::to_str(next_id) + ben::String(".json")), meta_json));
  BEN_TRACE_LINE(112);
  return next_id;
}

ben::String clip_store__paste_live() {
  BEN_TRACE_FN("clip_store__paste_live", "src/clip_store.ben", 114);
  BEN_TRACE_LINE(115);
  auto r = process__run_sh(ben::String("wl-paste --no-newline 2>/dev/null || true"));
  BEN_TRACE_LINE(116);
  if (static_cast<bool>(r)) {
    return r.value_or(ben::String(""));
  }
  BEN_TRACE_LINE(118);
  return ben::String("");
}

bool clip_store__copy_live(const ben::String& text) {
  BEN_TRACE_FN("clip_store__copy_live", "src/clip_store.ben", 120);
  BEN_TRACE_LINE(121);
  auto r = process__run_sh((ben::String("printf '%s' ") + ben::to_str(clip_store___sh_q(text)) + ben::String(" | wl-copy 2>/dev/null")));
  BEN_TRACE_LINE(122);
  return static_cast<bool>(r);
}

