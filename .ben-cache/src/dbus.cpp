#include "ben_common.hpp"

int64_t dbus___dbus_open_lib() {
  BEN_TRACE_FN("dbus___dbus_open_lib", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 16);
  BEN_TRACE_LINE(17);
  auto h1 = ben::ffi_dlopen(ben::String("libdbus-1.so.3"));
  if ((h1 != static_cast<int64_t>(0LL))) {
    return h1;
  }
  return ben::ffi_dlopen(ben::String("libdbus-1.so"));
}

DbusInfo dbus__dbus_probe() {
  BEN_TRACE_FN("dbus__dbus_probe", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 24);
  BEN_TRACE_LINE(25);
  int64_t h = static_cast<int64_t>(0LL);
  BEN_TRACE_LINE(26);
  auto ok = false;
  BEN_TRACE_LINE(27);
  auto connected = false;
  BEN_TRACE_LINE(28);
  {
    h = dbus___dbus_open_lib();
    if ((h != static_cast<int64_t>(0LL))) {
      auto fn_get = ben::ffi_dlsym(h, ben::String("dbus_bus_get"));
      auto fn_msg = ben::ffi_dlsym(h, ben::String("dbus_message_new_method_call"));
      auto fn_call = ben::ffi_dlsym(h, ben::String("dbus_connection_send_with_reply_and_block"));
      auto fn_req = ben::ffi_dlsym(h, ben::String("dbus_bus_request_name"));
      if (((((fn_get != static_cast<int64_t>(0LL)) && (fn_msg != static_cast<int64_t>(0LL))) && (fn_call != static_cast<int64_t>(0LL))) && (fn_req != static_cast<int64_t>(0LL)))) {
        ok = true;
        auto conn = ben::ffi_call2(fn_get, static_cast<int64_t>(0LL), static_cast<int64_t>(0LL));
        if ((conn != static_cast<int64_t>(0LL))) {
          connected = true;
        }
      }
    }
  }
  BEN_TRACE_LINE(41);
  auto lp = ben::String("");
  BEN_TRACE_LINE(42);
  if (ok) {
    lp = ben::String("libdbus-1.so.3");
  }
  BEN_TRACE_LINE(44);
  return DbusInfo{ok, ben::move(lp), h, connected};
}

ben::String dbus___sh_q(const ben::String& s) {
  BEN_TRACE_FN("dbus___sh_q", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 51);
  BEN_TRACE_LINE(52);
  return (ben::String("'") + ben::to_str(string__replace(s, ben::make_arr_or_tup(ben::String("'"), ben::String("'\\''")))) + ben::String("'"));
}

bool dbus__dbus_notify(const ben::String& app_name, const ben::String& summary, const ben::String& body) {
  BEN_TRACE_FN("dbus__dbus_notify", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 55);
  BEN_TRACE_LINE(56);
  auto cmd = (ben::String("gdbus call --session --dest org.freedesktop.Notifications --object-path /org/freedesktop/Notifications --method org.freedesktop.Notifications.Notify ") + ben::to_str(dbus___sh_q(app_name)) + ben::String(" 0 '' ") + ben::to_str(dbus___sh_q(summary)) + ben::String(" ") + ben::to_str(dbus___sh_q(body)) + ben::String(" '[]' '{}' 5000 >/dev/null 2>&1"));
  BEN_TRACE_LINE(57);
  auto r = process__run_sh(cmd);
  BEN_TRACE_LINE(58);
  return static_cast<bool>(r);
}

bool dbus__dbus_portal_open_uri(const ben::String& uri) {
  BEN_TRACE_FN("dbus__dbus_portal_open_uri", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 61);
  BEN_TRACE_LINE(62);
  auto cmd = (ben::String("gdbus call --session --dest org.freedesktop.portal.Desktop --object-path /org/freedesktop/portal/desktop --method org.freedesktop.portal.OpenURI.OpenURI '' ") + ben::to_str(dbus___sh_q(uri)) + ben::String(" '{}' >/dev/null 2>&1 || xdg-open ") + ben::to_str(dbus___sh_q(uri)) + ben::String(" >/dev/null 2>&1"));
  BEN_TRACE_LINE(63);
  auto r = process__run_sh(cmd);
  BEN_TRACE_LINE(64);
  return static_cast<bool>(r);
}

ben::String dbus__dbus_secret_get(const ben::String& service, const ben::String& account) {
  BEN_TRACE_FN("dbus__dbus_secret_get", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 67);
  BEN_TRACE_LINE(68);
  auto r = process__run_sh((ben::String("secret-tool lookup service ") + ben::to_str(dbus___sh_q(service)) + ben::String(" account ") + ben::to_str(dbus___sh_q(account)) + ben::String(" 2>/dev/null")));
  BEN_TRACE_LINE(69);
  if (static_cast<bool>(r)) {
    return r.value_or(ben::String("")).trim();
  }
  BEN_TRACE_LINE(71);
  return ben::String("");
}

bool dbus__dbus_secret_set(const ben::String& label, const ben::String& service, const ben::String& account, const ben::String& secret) {
  BEN_TRACE_FN("dbus__dbus_secret_set", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 74);
  BEN_TRACE_LINE(75);
  auto r = process__run_sh((ben::String("printf '%s' ") + ben::to_str(dbus___sh_q(secret)) + ben::String(" | secret-tool store --label=") + ben::to_str(dbus___sh_q(label)) + ben::String(" service ") + ben::to_str(dbus___sh_q(service)) + ben::String(" account ") + ben::to_str(dbus___sh_q(account)) + ben::String(" 2>/dev/null")));
  BEN_TRACE_LINE(76);
  return static_cast<bool>(r);
}

bool dbus__dbus_systemd_user(const ben::String& action, const ben::String& unit) {
  BEN_TRACE_FN("dbus__dbus_systemd_user", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 79);
  BEN_TRACE_LINE(80);
  auto r = process__run_sh((ben::String("systemctl --user ") + ben::to_str(dbus___sh_q(action)) + ben::String(" ") + ben::to_str(dbus___sh_q(unit)) + ben::String(" >/dev/null 2>&1")));
  BEN_TRACE_LINE(81);
  return static_cast<bool>(r);
}

bool dbus__dbus_udisks_eject(const ben::String& dev_path) {
  BEN_TRACE_FN("dbus__dbus_udisks_eject", "/home/ben/src/benos/benlang/stdlib/dbus.ben", 84);
  BEN_TRACE_LINE(85);
  auto r = process__run_sh((ben::String("udisksctl unmount -b ") + ben::to_str(dbus___sh_q(dev_path)) + ben::String(" >/dev/null 2>&1; udisksctl power-off -b ") + ben::to_str(dbus___sh_q(dev_path)) + ben::String(" >/dev/null 2>&1")));
  BEN_TRACE_LINE(86);
  return static_cast<bool>(r);
}

