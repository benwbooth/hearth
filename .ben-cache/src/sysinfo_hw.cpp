#include "ben_common.hpp"

ben::String sysinfo_hw___read_trim(const ben::String& path) {
  BEN_TRACE_FN("sysinfo_hw___read_trim", "src/sysinfo_hw.ben", 8);
  BEN_TRACE_LINE(9);
  return ben::or_else(fs__read_text(path), ben::String("")).trim();
}

ben::String sysinfo_hw__hostname() {
  BEN_TRACE_FN("sysinfo_hw__hostname", "src/sysinfo_hw.ben", 11);
  BEN_TRACE_LINE(12);
  auto h = sysinfo_hw___read_trim(ben::String("/proc/sys/kernel/hostname"));
  BEN_TRACE_LINE(13);
  if (h.empty()) {
    return ben::String("benos");
  }
  BEN_TRACE_LINE(15);
  return h;
}

ben::String sysinfo_hw__kernel_release() {
  BEN_TRACE_FN("sysinfo_hw__kernel_release", "src/sysinfo_hw.ben", 17);
  BEN_TRACE_LINE(18);
  return sysinfo_hw___read_trim(ben::String("/proc/sys/kernel/osrelease"));
}

ben::String sysinfo_hw__machine_name() {
  BEN_TRACE_FN("sysinfo_hw__machine_name", "src/sysinfo_hw.ben", 21);
  BEN_TRACE_LINE(22);
  auto dmi = ben::String("/sys/class/dmi/id/");
  BEN_TRACE_LINE(23);
  auto vendor = sysinfo_hw___read_trim((ben::to_str(dmi) + ben::String("sys_vendor")));
  BEN_TRACE_LINE(24);
  auto product = sysinfo_hw___read_trim((ben::to_str(dmi) + ben::String("product_name")));
  BEN_TRACE_LINE(25);
  auto board_v = sysinfo_hw___read_trim((ben::to_str(dmi) + ben::String("board_vendor")));
  BEN_TRACE_LINE(26);
  auto board_n = sysinfo_hw___read_trim((ben::to_str(dmi) + ben::String("board_name")));
  BEN_TRACE_LINE(27);
  ben::Array<ben::String> parts;
  BEN_TRACE_LINE(28);
  { auto __ben_iter = ben::make_arr_or_tup(vendor, product);
  for (const auto& x : __ben_iter) {
    auto lo = string__to_ascii_lower(x);
    if (((((!x.empty()) && (!ben::contains_any(lo, ben::String("to be filled")))) && (!ben::contains_any(lo, ben::String("default string")))) && (!ben::contains_any(lo, ben::String("system product"))))) {
      parts.push_back(x);
    }
  } }
  BEN_TRACE_LINE(32);
  if ((__ben_field_or_len(parts) > static_cast<int64_t>(0LL))) {
    return string__join(parts, ben::String(" "));
  }
  BEN_TRACE_LINE(34);
  auto b = (ben::to_str(board_v) + ben::String(" ") + ben::to_str(board_n)).trim();
  BEN_TRACE_LINE(35);
  if ((!b.empty())) {
    return b;
  }
  BEN_TRACE_LINE(37);
  return ben::String("Linux Workstation");
}

ben::String sysinfo_hw__cpu_model() {
  BEN_TRACE_FN("sysinfo_hw__cpu_model", "src/sysinfo_hw.ben", 40);
  BEN_TRACE_LINE(41);
  auto info = ben::or_else(fs__read_text(ben::String("/proc/cpuinfo")), ben::String(""));
  BEN_TRACE_LINE(42);
  { auto __ben_iter = string__split(info, ben::String("\n"));
  for (const auto& ln : __ben_iter) {
    if (ben::str_starts_with(ln, ben::String("model name"))) {
      auto idx = string__index_of(ln, ben::String(":"));
      if ((idx >= static_cast<int64_t>(0LL))) {
        return ben::ben_slice(ln, (idx + static_cast<int64_t>(1LL)), static_cast<int64_t>(ln.size())).trim();
      }
    }
  } }
  BEN_TRACE_LINE(47);
  return ben::String("Unknown CPU");
}

int64_t sysinfo_hw__cpu_threads() {
  BEN_TRACE_FN("sysinfo_hw__cpu_threads", "src/sysinfo_hw.ben", 49);
  BEN_TRACE_LINE(50);
  auto info = ben::or_else(fs__read_text(ben::String("/proc/cpuinfo")), ben::String(""));
  BEN_TRACE_LINE(51);
  int64_t count = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(52);
  { auto __ben_iter = string__split(info, ben::String("\n"));
  for (const auto& ln : __ben_iter) {
    if (ben::str_starts_with(ln, ben::String("processor"))) {
      count += static_cast<int64_t>(1LL);
    }
  } }
  BEN_TRACE_LINE(55);
  if ((count <= static_cast<int64_t>(0LL))) {
    return static_cast<int64_t>(1LL);
  }
  BEN_TRACE_LINE(57);
  return count;
}

int64_t sysinfo_hw__installed_ram_gib(int64_t total_kb) {
  BEN_TRACE_FN("sysinfo_hw__installed_ram_gib", "src/sysinfo_hw.ben", 60);
  BEN_TRACE_LINE(61);
  auto gib = (total_kb / static_cast<int64_t>(1048576LL));
  BEN_TRACE_LINE(62);
  auto sizes = ben::make_arr_or_tup(static_cast<int64_t>(2LL), static_cast<int64_t>(4LL), static_cast<int64_t>(6LL), static_cast<int64_t>(8LL), static_cast<int64_t>(12LL), static_cast<int64_t>(16LL), static_cast<int64_t>(24LL), static_cast<int64_t>(32LL), static_cast<int64_t>(48LL), static_cast<int64_t>(64LL), static_cast<int64_t>(96LL), static_cast<int64_t>(128LL), static_cast<int64_t>(192LL), static_cast<int64_t>(256LL), static_cast<int64_t>(384LL), static_cast<int64_t>(512LL), static_cast<int64_t>(1024LL));
  BEN_TRACE_LINE(63);
  { auto __ben_iter = sizes;
  for (const auto& s : __ben_iter) {
    if (((s * static_cast<int64_t>(1000LL)) >= (gib * static_cast<int64_t>(999LL)))) {
      return s;
    }
  } }
  BEN_TRACE_LINE(66);
  return (gib + static_cast<int64_t>(1LL));
}

int64_t sysinfo_hw__mem_total_kb() {
  BEN_TRACE_FN("sysinfo_hw__mem_total_kb", "src/sysinfo_hw.ben", 68);
  BEN_TRACE_LINE(69);
  auto info = ben::or_else(fs__read_text(ben::String("/proc/meminfo")), ben::String(""));
  BEN_TRACE_LINE(70);
  { auto __ben_iter = string__split(info, ben::String("\n"));
  for (const auto& ln : __ben_iter) {
    if (ben::str_starts_with(ln, ben::String("MemTotal:"))) {
      auto rest = ben::ben_slice(ln, static_cast<int64_t>(9LL), static_cast<int64_t>(ln.size())).trim();
      auto parts = string__split(rest, ben::String(" "));
      if ((__ben_field_or_len(parts) > static_cast<int64_t>(0LL))) {
        return string__parse_i64(ben::get_idx<0>(parts), static_cast<int64_t>(0LL));
      }
    }
  } }
  BEN_TRACE_LINE(76);
  return static_cast<int64_t>(0LL);
}

ben::String sysinfo_hw__hardware_summary_json() {
  BEN_TRACE_FN("sysinfo_hw__hardware_summary_json", "src/sysinfo_hw.ben", 78);
  BEN_TRACE_LINE(79);
  auto tkb = sysinfo_hw__mem_total_kb();
  BEN_TRACE_LINE(80);
  auto igib = sysinfo_hw__installed_ram_gib(tkb);
  BEN_TRACE_LINE(81);
  return json__obj(ben::make_arr_or_tup(json__kv(ben::String("hostname"), sysinfo_hw__hostname()), json__kv(ben::String("kernel"), sysinfo_hw__kernel_release()), json__kv(ben::String("machine"), sysinfo_hw__machine_name()), json__kv(ben::String("cpu_model"), sysinfo_hw__cpu_model()), json__kv_int(ben::String("cpu_threads"), sysinfo_hw__cpu_threads()), json__kv_int(ben::String("ram_installed_gib"), igib)));
}

