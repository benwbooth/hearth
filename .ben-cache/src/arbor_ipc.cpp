#include "ben_common.hpp"

ben::String arbor_ipc__socket_path() {
  BEN_TRACE_FN("arbor_ipc__socket_path", "src/arbor_ipc.ben", 10);
  BEN_TRACE_LINE(11);
  auto p = ben::or_else(ben::env_get(ben::String("ARBOR_SOCKET")), ben::String(""));
  BEN_TRACE_LINE(12);
  if ((!p.empty())) {
    return p;
  }
  BEN_TRACE_LINE(14);
  return ben::or_else(ben::env_get(ben::String("NIRI_SOCKET")), ben::String(""));
}

ben::String arbor_ipc__request_raw(const ben::String& req_json, int64_t timeout_ms) {
  BEN_TRACE_FN("arbor_ipc__request_raw", "src/arbor_ipc.ben", 18);
  BEN_TRACE_LINE(19);
  auto path = arbor_ipc__socket_path();
  BEN_TRACE_LINE(20);
  if ((path.empty() || (!fs__path_exists(path)))) {
    return ben::String("");
  }
  BEN_TRACE_LINE(22);
  auto fd = net__unix_connect(path, timeout_ms);
  BEN_TRACE_LINE(23);
  if ((fd < static_cast<int64_t>(0LL))) {
    return ben::String("");
  }
  BEN_TRACE_LINE(25);
  (void)(net__unix_write(fd, (ben::to_str(req_json) + ben::String("\n"))));
  BEN_TRACE_LINE(26);
  auto acc = ben::String("");
  BEN_TRACE_LINE(27);
  int64_t chunks = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(28);
  while ((chunks < static_cast<int64_t>(32LL))) {
    auto chunk = net__net_read(fd, static_cast<int64_t>(8192LL));
    if (chunk.empty()) {
      break;
    }
    acc = (ben::to_str(acc) + ben::to_str(chunk));
    if (ben::contains_any(chunk, ben::String("\n"))) {
      break;
    }
    chunks += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(36);
  net__unix_close(fd);
  BEN_TRACE_LINE(37);
  return acc.trim();
}

bool arbor_ipc__action(const ben::String& name, const ben::String& args_json) {
  BEN_TRACE_FN("arbor_ipc__action", "src/arbor_ipc.ben", 41);
  BEN_TRACE_LINE(42);
  auto req = (ben::String("{\"Action\":{\"") + ben::to_str(name) + ben::String("\":") + ben::to_str(args_json) + ben::String("}}"));
  BEN_TRACE_LINE(43);
  auto reply = arbor_ipc__request_raw(req, static_cast<int64_t>(500LL));
  BEN_TRACE_LINE(44);
  return ((!reply.empty()) && ben::contains_any(reply, ben::String("\"Ok\"")));
}

ben::String arbor_ipc___to_camel(const ben::String& kebab) {
  BEN_TRACE_FN("arbor_ipc___to_camel", "src/arbor_ipc.ben", 48);
  BEN_TRACE_LINE(49);
  auto out = ben::String("");
  BEN_TRACE_LINE(50);
  { auto __ben_iter = string__split(kebab, ben::String("-"));
  for (const auto& part : __ben_iter) {
    if (part.empty()) {
      continue;
    }
    auto b0 = ben::str_byte_at(part, static_cast<int64_t>(0LL));
    auto first = ben::ben_slice(part, static_cast<int64_t>(0LL), static_cast<int64_t>(1LL));
    if (((b0 >= static_cast<int64_t>(97LL)) && (b0 <= static_cast<int64_t>(122LL)))) {
      first = ben::str_from_byte((b0 - static_cast<int64_t>(32LL)));
    }
    auto rest = ben::ben_slice(part, static_cast<int64_t>(1LL), static_cast<int64_t>(part.size()));
    out = (ben::to_str(out) + ben::to_str(first) + ben::to_str(rest));
  } }
  BEN_TRACE_LINE(59);
  return out;
}

bool arbor_ipc___is_int_str(const ben::String& s) {
  BEN_TRACE_FN("arbor_ipc___is_int_str", "src/arbor_ipc.ben", 61);
  BEN_TRACE_LINE(62);
  if (s.empty()) {
    return false;
  }
  BEN_TRACE_LINE(64);
  int64_t i = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(65);
  if ((ben::str_byte_at(s, static_cast<int64_t>(0LL)) == static_cast<int64_t>(45LL))) {
    if ((__ben_field_or_len(s) == static_cast<int64_t>(1LL))) {
      return false;
    }
    i = static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(69);
  while ((i < __ben_field_or_len(s))) {
    auto b = ben::str_byte_at(s, i);
    if (((b < static_cast<int64_t>(48LL)) || (b > static_cast<int64_t>(57LL)))) {
      return false;
    }
    i += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(74);
  return true;
}

bool arbor_ipc__action_args(const ben::Array<ben::String>& args) {
  BEN_TRACE_FN("arbor_ipc__action_args", "src/arbor_ipc.ben", 76);
  BEN_TRACE_LINE(77);
  if ((__ben_field_or_len(args) == static_cast<int64_t>(0LL))) {
    return false;
  }
  BEN_TRACE_LINE(79);
  auto camel = arbor_ipc___to_camel(ben::get_idx<0>(args));
  BEN_TRACE_LINE(80);
  ben::Array<ben::String> fields;
  BEN_TRACE_LINE(81);
  int64_t i = static_cast<int64_t>(1LL);
  BEN_TRACE_LINE(82);
  while ((i < __ben_field_or_len(args))) {
    auto tok = args[i];
    if ((!ben::str_starts_with(tok, ben::String("--")))) {
      i += static_cast<int64_t>(1LL);
      continue;
    }
    auto key = ben::ben_slice(tok, static_cast<int64_t>(2LL), static_cast<int64_t>(tok.size())).replacen(ben::String("-"), ben::String("_"), static_cast<int64_t>(64LL));
    auto has_val = false;
    auto val_raw = ben::String("true");
    if ((((i + static_cast<int64_t>(1LL)) < __ben_field_or_len(args)) && (!ben::str_starts_with(args[(i + static_cast<int64_t>(1LL))], ben::String("--"))))) {
      auto v = args[(i + static_cast<int64_t>(1LL))];
      has_val = true;
      if ((((v == ben::String("true")) || (v == ben::String("false"))) || arbor_ipc___is_int_str(v))) {
        val_raw = v;
      } else {
        val_raw = json__quote(v);
      }
    }
    fields.push_back((ben::to_str(json__quote(key)) + ben::String(":") + ben::to_str(val_raw)));
    if (has_val) {
      i += static_cast<int64_t>(2LL);
    } else {
      i += static_cast<int64_t>(1LL);
    }
  }
  BEN_TRACE_LINE(102);
  return arbor_ipc__action(camel, json__obj(fields));
}

ben::String arbor_ipc__extract_json_array(const ben::String& raw, const ben::String& key) {
  BEN_TRACE_FN("arbor_ipc__extract_json_array", "src/arbor_ipc.ben", 105);
  BEN_TRACE_LINE(106);
  auto needle = (ben::String("\"") + ben::to_str(key) + ben::String("\":"));
  BEN_TRACE_LINE(107);
  auto idx = string__index_of(raw, needle);
  BEN_TRACE_LINE(108);
  if ((idx < static_cast<int64_t>(0LL))) {
    return ben::String("");
  }
  BEN_TRACE_LINE(110);
  auto n = __ben_field_or_len(raw);
  BEN_TRACE_LINE(111);
  auto pos = (idx + __ben_field_or_len(needle));
  BEN_TRACE_LINE(112);
  while (((pos < n) && (ben::str_byte_at(raw, pos) != static_cast<int64_t>(91LL)))) {
    pos += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(114);
  if ((pos >= n)) {
    return ben::String("");
  }
  BEN_TRACE_LINE(116);
  auto start = pos;
  BEN_TRACE_LINE(117);
  int64_t depth = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(118);
  auto in_str = false;
  BEN_TRACE_LINE(119);
  auto esc = false;
  BEN_TRACE_LINE(120);
  while ((pos < n)) {
    auto b = ben::str_byte_at(raw, pos);
    if (in_str) {
      if (esc) {
        esc = false;
      } else {
        if ((b == static_cast<int64_t>(92LL))) {
          esc = true;
        } else {
          if ((b == static_cast<int64_t>(34LL))) {
            in_str = false;
          }
        }
      }
    } else {
      if ((b == static_cast<int64_t>(34LL))) {
        in_str = true;
      } else {
        if ((b == static_cast<int64_t>(91LL))) {
          depth += static_cast<int64_t>(1LL);
        } else {
          if ((b == static_cast<int64_t>(93LL))) {
            depth -= static_cast<int64_t>(1LL);
            if ((depth == static_cast<int64_t>(0LL))) {
              return ben::ben_slice(raw, start, (pos + static_cast<int64_t>(1LL)));
            }
          }
        }
      }
    }
    pos += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(139);
  return ben::String("");
}

ben::Array<ben::String> arbor_ipc__split_json_objects(const ben::String& arr_raw) {
  BEN_TRACE_FN("arbor_ipc__split_json_objects", "src/arbor_ipc.ben", 142);
  BEN_TRACE_LINE(143);
  ben::Array<ben::String> out;
  BEN_TRACE_LINE(144);
  auto n = __ben_field_or_len(arr_raw);
  BEN_TRACE_LINE(145);
  int64_t pos = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(146);
  int64_t depth = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(147);
  int64_t start = (-static_cast<int64_t>(1LL));
  BEN_TRACE_LINE(148);
  auto in_str = false;
  BEN_TRACE_LINE(149);
  auto esc = false;
  BEN_TRACE_LINE(150);
  while ((pos < n)) {
    auto b = ben::str_byte_at(arr_raw, pos);
    if (in_str) {
      if (esc) {
        esc = false;
      } else {
        if ((b == static_cast<int64_t>(92LL))) {
          esc = true;
        } else {
          if ((b == static_cast<int64_t>(34LL))) {
            in_str = false;
          }
        }
      }
    } else {
      if ((b == static_cast<int64_t>(34LL))) {
        in_str = true;
      } else {
        if ((b == static_cast<int64_t>(123LL))) {
          if ((depth == static_cast<int64_t>(0LL))) {
            start = pos;
          }
          depth += static_cast<int64_t>(1LL);
        } else {
          if ((b == static_cast<int64_t>(125LL))) {
            depth -= static_cast<int64_t>(1LL);
            if (((depth == static_cast<int64_t>(0LL)) && (start >= static_cast<int64_t>(0LL)))) {
              out.push_back(ben::ben_slice(arr_raw, start, (pos + static_cast<int64_t>(1LL))));
              start = (-static_cast<int64_t>(1LL));
            }
          }
        }
      }
    }
    pos += static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(172);
  return out;
}

