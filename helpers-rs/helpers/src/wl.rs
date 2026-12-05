//! Wayland clients in process (CLAUDE.md: no grim, wf-recorder, gammastep,
//! swayidle):
//!
//!   hearth-screenshot [-c] [-o OUTPUT | -g "X,Y WxH"] FILE.png
//!       wlr-screencopy: one output, a region in global logical coordinates,
//!       or every output (the layout's bounding box), at the largest scale.
//!   hearth-record [-o OUTPUT | -g "X,Y WxH"] [--audio[=SOURCE]] FILE.mp4|.webm
//!       wlr-screencopy at 30 fps into libav (x264/AAC or VP9/Opus), audio
//!       from PipeWire; SIGINT finishes the file.
//!   hearth-gamma TEMP
//!       wlr-gamma-control: every output's ramps for a colour temperature in
//!       kelvin, held until killed (the compositor resets them when we go).
//!   hearth-idle JSON
//!       ext-idle-notify + logind: {"lock": s, "displayOff": s, "sleep": s,
//!       "lockOnSleep": bool} (0 = never); locks, turns screens off/on,
//!       suspends, and holds sleep until the lock screen is up.

use std::collections::HashMap;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};

use anyhow::{Context, Result, bail};
use wayland_client::protocol::{wl_buffer, wl_output, wl_registry, wl_seat, wl_shm, wl_shm_pool};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1 as idle_n, ext_idle_notifier_v1 as idle_m};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1 as xom, zxdg_output_v1 as xo};
use wayland_protocols_wlr::gamma_control::v1::client::{zwlr_gamma_control_manager_v1 as gm, zwlr_gamma_control_v1 as gc};
use wayland_protocols_wlr::screencopy::v1::client::{zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as scm};

// ------------------------------------------------------------------ state

#[derive(Default, Clone)]
struct Out {
    name: String,
    /// Logical position and size (xdg-output).
    x: i32, y: i32, w: i32, h: i32,
    /// Gamma ramp size (0 until told).
    gamma_size: u32,
    gamma_failed: bool,
}

#[derive(Default)]
struct St {
    outputs: HashMap<u32, Out>,
    // screencopy frame in flight
    buf_info: Option<(u32, u32, u32, u32)>, // format, w, h, stride
    buf_done: bool,
    ready: bool,
    failed: bool,
    y_invert: bool,
    // idle
    idled: Vec<(usize, bool)>,
}

fn out_id<P: Proxy>(p: &P) -> u32 { p.id().protocol_id() }

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for St {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_output::WlOutput, ()> for St {
    fn event(st: &mut Self, o: &wl_output::WlOutput, e: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Name { name } = e { st.outputs.entry(out_id(o)).or_default().name = name; }
    }
}
impl Dispatch<xom::ZxdgOutputManagerV1, ()> for St {
    fn event(_: &mut Self, _: &xom::ZxdgOutputManagerV1, _: xom::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<xo::ZxdgOutputV1, u32> for St {
    fn event(st: &mut Self, _: &xo::ZxdgOutputV1, e: xo::Event, id: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let o = st.outputs.entry(*id).or_default();
        match e {
            xo::Event::LogicalPosition { x, y } => { o.x = x; o.y = y; }
            xo::Event::LogicalSize { width, height } => { o.w = width; o.h = height; }
            xo::Event::Name { name } => if o.name.is_empty() { o.name = name },
            _ => {}
        }
    }
}
impl Dispatch<wl_shm::WlShm, ()> for St {
    fn event(_: &mut Self, _: &wl_shm::WlShm, _: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_shm_pool::WlShmPool, ()> for St {
    fn event(_: &mut Self, _: &wl_shm_pool::WlShmPool, _: wl_shm_pool::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_buffer::WlBuffer, ()> for St {
    fn event(_: &mut Self, _: &wl_buffer::WlBuffer, _: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<scm::ZwlrScreencopyManagerV1, ()> for St {
    fn event(_: &mut Self, _: &scm::ZwlrScreencopyManagerV1, _: scm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<frame::ZwlrScreencopyFrameV1, ()> for St {
    fn event(st: &mut Self, _: &frame::ZwlrScreencopyFrameV1, e: frame::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            frame::Event::Buffer { format: WEnum::Value(f), width, height, stride } => {
                if st.buf_info.is_none() { st.buf_info = Some((f as u32, width, height, stride)); }
            }
            frame::Event::Flags { flags: WEnum::Value(f) } => st.y_invert = f.contains(frame::Flags::YInvert),
            frame::Event::BufferDone => st.buf_done = true,
            frame::Event::Ready { .. } => st.ready = true,
            frame::Event::Failed => st.failed = true,
            _ => {}
        }
    }
}
impl Dispatch<gm::ZwlrGammaControlManagerV1, ()> for St {
    fn event(_: &mut Self, _: &gm::ZwlrGammaControlManagerV1, _: gm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<gc::ZwlrGammaControlV1, u32> for St {
    fn event(st: &mut Self, _: &gc::ZwlrGammaControlV1, e: gc::Event, id: &u32, _: &Connection, _: &QueueHandle<Self>) {
        let o = st.outputs.entry(*id).or_default();
        match e {
            gc::Event::GammaSize { size } => o.gamma_size = size,
            gc::Event::Failed => o.gamma_failed = true,
            _ => {}
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for St {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<idle_m::ExtIdleNotifierV1, ()> for St {
    fn event(_: &mut Self, _: &idle_m::ExtIdleNotifierV1, _: idle_m::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<idle_n::ExtIdleNotificationV1, usize> for St {
    fn event(st: &mut Self, _: &idle_n::ExtIdleNotificationV1, e: idle_n::Event, i: &usize, _: &Connection, _: &QueueHandle<Self>) {
        match e {
            idle_n::Event::Idled => st.idled.push((*i, true)),
            idle_n::Event::Resumed => st.idled.push((*i, false)),
            _ => {}
        }
    }
}

/// Connects, binds every output with its xdg-output geometry and name.
fn outputs() -> Result<(Connection, wayland_client::EventQueue<St>, wayland_client::globals::GlobalList, St, Vec<wl_output::WlOutput>)> {
    let conn = Connection::connect_to_env().context("no Wayland display")?;
    let (globals, mut q) = registry_queue_init::<St>(&conn)?;
    let qh = q.handle();
    let mut st = St::default();
    let xm: Option<xom::ZxdgOutputManagerV1> = globals.bind(&qh, 1..=3, ()).ok();
    let mut outs = Vec::new();
    for g in globals.contents().clone_list() {
        if g.interface == "wl_output" {
            let o: wl_output::WlOutput = globals.registry().bind(g.name, g.version.min(4), &qh, ());
            st.outputs.insert(out_id(&o), Out::default());
            if let Some(xm) = &xm { xm.get_xdg_output(&o, &qh, out_id(&o)); }
            outs.push(o);
        }
    }
    q.roundtrip(&mut st)?;
    q.roundtrip(&mut st)?;
    Ok((conn, q, globals, st, outs))
}

// ------------------------------------------------------------------ screenshot

fn memfd(size: usize) -> Result<OwnedFd> {
    let fd = unsafe { libc::memfd_create(c"hearth-shot".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 { bail!("memfd: {}", std::io::Error::last_os_error()); }
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    if unsafe { libc::ftruncate(std::os::fd::AsRawFd::as_raw_fd(&fd), size as i64) } != 0 { bail!("ftruncate failed"); }
    Ok(fd)
}

/// One capture: RGBA pixels (w, h). `region` is in the output's logical
/// coordinates.
fn capture(conn: &Connection, q: &mut wayland_client::EventQueue<St>, st: &mut St, mgr: &scm::ZwlrScreencopyManagerV1,
           shm: &wl_shm::WlShm, out: &wl_output::WlOutput, cursor: bool, region: Option<(i32, i32, i32, i32)>) -> Result<(u32, u32, Vec<u8>)> {
    let qh = q.handle();
    st.buf_info = None; st.buf_done = false; st.ready = false; st.failed = false; st.y_invert = false;
    let f = match region {
        Some((x, y, w, h)) => mgr.capture_output_region(cursor as i32, out, x, y, w, h, &qh, ()),
        None => mgr.capture_output(cursor as i32, out, &qh, ()),
    };
    // The buffer it wants (shm), all of them told by buffer_done (v3) or the first roundtrip.
    while !st.buf_done && !st.failed {
        q.blocking_dispatch(st)?;
        if st.buf_info.is_some() && mgr.version() < 3 { break; }
    }
    if st.failed { bail!("the compositor refused the capture"); }
    let (format, w, h, stride) = st.buf_info.context("no shm buffer offered")?;
    let size = (stride * h) as usize;
    let fd = memfd(size)?;
    let pool = shm.create_pool(fd.as_fd(), size as i32, &qh, ());
    let buf = pool.create_buffer(0, w as i32, h as i32, stride as i32, wl_shm::Format::try_from(format).unwrap_or(wl_shm::Format::Xrgb8888), &qh, ());
    f.copy(&buf);
    while !st.ready && !st.failed { q.blocking_dispatch(st)?; }
    if st.failed { bail!("the capture failed"); }
    let _ = conn.flush();
    let map = unsafe { libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ, libc::MAP_SHARED, std::os::fd::AsRawFd::as_raw_fd(&fd), 0) };
    if map == libc::MAP_FAILED { bail!("mmap failed"); }
    let src = unsafe { std::slice::from_raw_parts(map as *const u8, size) };
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let fmt = wl_shm::Format::try_from(format).unwrap_or(wl_shm::Format::Xrgb8888);
    for row in 0..h {
        let sr = if st.y_invert { h - 1 - row } else { row };
        for col in 0..w {
            let s = (sr * stride + col * 4) as usize;
            let d = ((row * w + col) * 4) as usize;
            let (b0, b1, b2, b3) = (src[s], src[s + 1], src[s + 2], src[s + 3]);
            // Little-endian (A|X)RGB8888 = B,G,R,A bytes; (A|X)BGR8888 = R,G,B,A.
            let (r, g, b, a) = match fmt {
                wl_shm::Format::Abgr8888 => (b0, b1, b2, b3),
                wl_shm::Format::Xbgr8888 => (b0, b1, b2, 255),
                wl_shm::Format::Argb8888 => (b2, b1, b0, b3),
                _ => (b2, b1, b0, 255),
            };
            rgba[d..d + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    unsafe { libc::munmap(map, size) };
    buf.destroy(); pool.destroy(); f.destroy();
    Ok((w, h, rgba))
}

fn write_png(path: &str, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let f = std::fs::File::create(path).with_context(|| path.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(())
}

pub fn screenshot_main(args: Vec<String>) -> Result<i32> {
    let (mut cursor, mut output, mut geom, mut file) = (false, None::<String>, None::<(i32, i32, i32, i32)>, None::<String>);
    let mut it = args.into_iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "-c" => cursor = true,
            "-o" => output = it.next(),
            "-g" => {
                let g = it.next().unwrap_or_default();
                let (pos, size) = g.split_once(' ').context("-g \"X,Y WxH\"")?;
                let (x, y) = pos.split_once(',').context("-g \"X,Y WxH\"")?;
                let (w, h) = size.split_once('x').context("-g \"X,Y WxH\"")?;
                geom = Some((x.parse()?, y.parse()?, w.parse()?, h.parse()?));
            }
            _ => file = Some(a),
        }
    }
    let file = file.context("usage: hearth-screenshot [-c] [-o OUTPUT | -g \"X,Y WxH\"] FILE.png")?;
    let (conn, mut q, globals, mut st, outs) = outputs()?;
    let qh = q.handle();
    let mgr: scm::ZwlrScreencopyManagerV1 = globals.bind(&qh, 1..=3, ()).context("the compositor has no wlr-screencopy")?;
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ())?;
    if let Some(name) = output {
        let o = outs.iter().find(|o| st.outputs.get(&out_id(*o)).is_some_and(|i| i.name == name)).with_context(|| format!("no output {name}"))?;
        let (w, h, px) = capture(&conn, &mut q, &mut st, &mgr, &shm, o, cursor, None)?;
        write_png(&file, w, h, &px)?;
        return Ok(0);
    }
    // A region (or the whole layout): each output it covers, composited at
    // the largest scale among them.
    let all = outs.iter().map(|o| { let i = &st.outputs[&out_id(o)]; (i.x, i.y, i.x + i.w, i.y + i.h) })
        .fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)));
    let (gx, gy, gw, gh) = geom.unwrap_or((all.0, all.1, all.2 - all.0, all.3 - all.1));
    if gw <= 0 || gh <= 0 { bail!("empty region"); }
    let mut pieces = Vec::new();
    for o in &outs {
        let i = st.outputs[&out_id(o)].clone();
        let (ix0, iy0) = (gx.max(i.x), gy.max(i.y));
        let (ix1, iy1) = ((gx + gw).min(i.x + i.w), (gy + gh).min(i.y + i.h));
        if ix1 <= ix0 || iy1 <= iy0 { continue; }
        let (w, h, px) = capture(&conn, &mut q, &mut st, &mgr, &shm, o, cursor, Some((ix0 - i.x, iy0 - i.y, ix1 - ix0, iy1 - iy0)))?;
        pieces.push((ix0 - gx, iy0 - gy, ix1 - ix0, iy1 - iy0, w, h, px));
    }
    if pieces.is_empty() { bail!("the region is on no output"); }
    let scale = pieces.iter().map(|p| p.4 as f64 / p.2 as f64).fold(1.0, f64::max);
    let (cw, ch) = ((gw as f64 * scale).round() as u32, (gh as f64 * scale).round() as u32);
    let mut canvas = vec![0u8; (cw * ch * 4) as usize];
    for (lx, ly, lw, lh, w, h, px) in pieces {
        let (dx0, dy0) = ((lx as f64 * scale).round() as u32, (ly as f64 * scale).round() as u32);
        let (dw, dh) = ((lw as f64 * scale).round() as u32, (lh as f64 * scale).round() as u32);
        for y in 0..dh.min(ch.saturating_sub(dy0)) {
            let sy = ((y as f64 * h as f64 / dh as f64) as u32).min(h - 1);
            for x in 0..dw.min(cw.saturating_sub(dx0)) {
                let sx = ((x as f64 * w as f64 / dw as f64) as u32).min(w - 1);
                let s = ((sy * w + sx) * 4) as usize;
                let d = (((dy0 + y) * cw + dx0 + x) * 4) as usize;
                canvas[d..d + 4].copy_from_slice(&px[s..s + 4]);
            }
        }
    }
    write_png(&file, cw, ch, &canvas)?;
    Ok(0)
}

// ------------------------------------------------------------------ gamma

/// The white point of a black body at `k` kelvin, as fractions of white
/// (Tanner Helland's fit; 6500 K = neutral).
fn whitepoint(k: f64) -> (f64, f64, f64) {
    let t = (k / 100.0).clamp(10.0, 400.0);
    let c = |v: f64| (v / 255.0).clamp(0.0, 1.0);
    let r = if t <= 66.0 { 1.0 } else { c(329.698727446 * (t - 60.0).powf(-0.1332047592)) };
    let g = if t <= 66.0 { c(99.4708025861 * t.ln() - 161.1195681661) } else { c(288.1221695283 * (t - 60.0).powf(-0.0755148492)) };
    let b = if t >= 66.0 { 1.0 } else if t <= 19.0 { 0.0 } else { c(138.5177312231 * (t - 10.0).ln() - 305.0447927307) };
    (r, g, b)
}

pub fn gamma_main(args: Vec<String>) -> Result<i32> {
    let temp: f64 = args.get(1).and_then(|t| t.parse().ok()).context("usage: hearth-gamma TEMP")?;
    let (conn, mut q, globals, mut st, outs) = outputs()?;
    let qh = q.handle();
    let mgr: gm::ZwlrGammaControlManagerV1 = globals.bind(&qh, 1..=1, ()).context("the compositor has no wlr-gamma-control")?;
    let controls: Vec<(u32, gc::ZwlrGammaControlV1)> = outs.iter().map(|o| (out_id(o), mgr.get_gamma_control(o, &qh, out_id(o)))).collect();
    q.roundtrip(&mut st)?;
    // Relative to 6500 K (neutral), so day light leaves the screen as it is.
    let ((r, g, b), (r6, g6, b6)) = (whitepoint(temp), whitepoint(6500.0));
    let (wr, wg, wb) = (r / r6, g / g6, b / b6);
    let mut held = Vec::new();
    for (id, c) in &controls {
        let o = &st.outputs[id];
        if o.gamma_failed || o.gamma_size == 0 { eprintln!("hearth-gamma: no gamma control for {}", o.name); continue; }
        let n = o.gamma_size as usize;
        let mut ramp: Vec<u8> = Vec::with_capacity(n * 6);
        for f in [wr, wg, wb] {
            for i in 0..n {
                let v = ((i as f64 / (n - 1).max(1) as f64) * f.min(1.0) * 65535.0).round() as u16;
                ramp.extend(v.to_ne_bytes());
            }
        }
        let fd = memfd(ramp.len())?;
        let mut file = std::fs::File::from(fd.try_clone()?);
        use std::io::Write;
        file.write_all(&ramp)?;
        c.set_gamma(fd.as_fd());
        held.push(fd);
    }
    conn.flush()?;
    // Held while we run: the compositor puts the ramps back when we go.
    loop { q.blocking_dispatch(&mut st)?; }
}

// ------------------------------------------------------------------ idle

#[derive(serde::Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct IdleCfg { lock: u32, display_off: u32, sleep: u32, lock_on_sleep: bool }

/// Our own binary as another helper (hearth-session ...).
fn helper(args: &[&str], wait: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    match c.spawn() {
        Ok(mut ch) => if wait { let _ = ch.wait(); } else { std::thread::spawn(move || { let _ = ch.wait(); }); },
        Err(e) => eprintln!("hearth-idle: {e}"),
    }
}

fn monitors(on: bool) {
    let _ = hearth_common::arbor::action(if on { "PowerOnMonitors" } else { "PowerOffMonitors" }, serde_json::json!({}));
}

pub fn idle_main(args: Vec<String>) -> Result<i32> {
    let cfg: IdleCfg = serde_json::from_str(args.get(1).map(String::as_str).unwrap_or("{}"))?;
    // One per display: an older one (a restarted shell) goes.
    let me = std::process::id() as i32;
    let want = std::env::var("WAYLAND_DISPLAY").unwrap_or_default();
    for (pid, cmd) in hearth_common::procs::list() {
        // Only another hearth-idle itself (argv[0]'s name exactly), never a
        // shell or tool whose command line merely mentions it.
        let argv0 = cmd.split(' ').next().unwrap_or("");
        // (The swayidle hearth used to run was named hearth-idle-<display>.)
        let name = argv0.rsplit('/').next().unwrap_or("");
        if pid == me || (name != "hearth-idle" && name != format!("hearth-idle-{want}")) { continue; }
        let env = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
        if env.split(|&b| b == 0).any(|e| e == format!("WAYLAND_DISPLAY={want}").as_bytes()) {
            unsafe { libc::kill(pid, libc::SIGTERM); }
        }
    }
    // logind: lock requests, and sleep held until the lock screen is up
    // (not from a test session).
    if !hearth_common::env_flag("HEARTH_SESSION_DRYRUN") {
        let lock_on_sleep = cfg.lock_on_sleep;
        std::thread::spawn(move || { let _ = logind_loop(lock_on_sleep); });
    }
    let conn = Connection::connect_to_env().context("no Wayland display")?;
    let (globals, mut q) = registry_queue_init::<St>(&conn)?;
    let qh = q.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=8, ())?;
    let notifier: idle_m::ExtIdleNotifierV1 = globals.bind(&qh, 1..=2, ()).context("the compositor has no ext-idle-notify")?;
    // 0 lock, 1 display off, 2 sleep
    let timeouts = [cfg.lock, cfg.display_off, cfg.sleep];
    let _notes: Vec<_> = timeouts.iter().enumerate().filter(|(_, s)| **s > 0)
        .map(|(i, s)| notifier.get_idle_notification(s * 1000, &seat, &qh, i)).collect();
    let mut st = St::default();
    loop {
        q.blocking_dispatch(&mut st)?;
        for (i, idle) in std::mem::take(&mut st.idled) {
            if hearth_common::env_flag("HEARTH_IDLE_DEBUG") { eprintln!("hearth-idle: timeout {i} {}", if idle { "idle" } else { "resumed" }); }
            // A test session (HEARTH_SESSION_DRYRUN=1) only says what it would do.
            if hearth_common::env_flag("HEARTH_SESSION_DRYRUN") { continue; }
            match (i, idle) {
                (0, true) => helper(&["hearth-session", "lock", "idle"], false),
                (1, true) => monitors(false),
                (1, false) => monitors(true),
                (2, true) => helper(&["hearth-session", "suspend"], false),
                _ => {}
            }
        }
    }
}

fn logind_loop(lock_on_sleep: bool) -> Result<()> {
    let conn = hearth_common::bus::system()?;
    let mgr = hearth_common::proxy(&conn, "org.freedesktop.login1", "/org/freedesktop/login1", "org.freedesktop.login1.Manager")?;
    // Our session's object, for its Lock signal.
    let session: zbus::zvariant::OwnedObjectPath = mgr.call("GetSessionByPID", &(std::process::id(),))
        .or_else(|_| mgr.call("GetSession", &("auto",)))?;
    let take = |m: &zbus::blocking::Proxy| -> Option<zbus::zvariant::OwnedFd> {
        if !lock_on_sleep { return None; }
        m.call("Inhibit", &("sleep", "hearth", "Lock the screen before sleeping", "delay")).ok()
    };
    // Held (an open fd) while set; dropped to let sleep go ahead.
    #[allow(unused_assignments)]
    let mut inhibit = take(&mgr);
    let sleeps = mgr.receive_signal("PrepareForSleep")?;
    let sp = hearth_common::proxy(&conn, "org.freedesktop.login1", session.as_str(), "org.freedesktop.login1.Session")?;
    let locks = sp.receive_signal("Lock")?;
    std::thread::spawn(move || { for _ in locks { helper(&["hearth-session", "lock"], false); } });
    for m in sleeps {
        let Ok(going) = m.body().deserialize::<bool>() else { continue };
        if going {
            if lock_on_sleep { helper(&["hearth-session", "lock", "sleep", "--wait"], true); }
            inhibit = None;
        } else {
            monitors(true);
            inhibit = take(&mgr);
        }
        let _ = &inhibit;
    }
    Ok(())
}

// ------------------------------------------------------------------ record

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
extern "C" fn on_stop(_: libc::c_int) { STOP.store(true, std::sync::atomic::Ordering::Relaxed); }

/// Writes every packet `enc` has ready into stream `idx`.
fn drain(enc: &mut ff::encoder::Encoder, octx: &mut ff::format::context::Output, idx: usize, tb: ff::Rational) -> Result<()> {
    let mut p = ff::Packet::empty();
    while enc.receive_packet(&mut p).is_ok() {
        p.set_stream(idx);
        p.rescale_ts(tb, octx.stream(idx).context("stream")?.time_base());
        p.write_interleaved(octx)?;
    }
    Ok(())
}

use ffmpeg_next as ff;

/// hearth-record [-o OUTPUT | -g "X,Y WxH"] [--audio[=SOURCE]] FILE.mp4|FILE.webm
///
/// wlr-screencopy at a constant 30 fps (repeating frames while the screen
/// is still) into libx264 (mp4, AAC audio) or libvpx-vp9 (webm, Opus), with
/// PipeWire audio: the default input, a node, or "SINK.monitor" for what it
/// plays. SIGINT/SIGTERM finish the file.
pub fn record_main(args: Vec<String>) -> Result<i32> {
    const FPS: i32 = 30;
    const RATE: i32 = 48000;
    let (mut output, mut geom, mut file, mut audio) = (None::<String>, None::<(i32, i32, i32, i32)>, None::<String>, None::<Option<String>>);
    let mut it = args.into_iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" => output = it.next(),
            "-g" => {
                let g = it.next().unwrap_or_default();
                let (pos, size) = g.split_once(' ').context("-g \"X,Y WxH\"")?;
                let (x, y) = pos.split_once(',').context("-g \"X,Y WxH\"")?;
                let (w, h) = size.split_once('x').context("-g \"X,Y WxH\"")?;
                geom = Some((x.parse()?, y.parse()?, w.parse()?, h.parse()?));
            }
            "--audio" => audio = Some(None),
            _ if a.starts_with("--audio=") => audio = Some(Some(a["--audio=".len()..].to_string()).filter(|s| !s.is_empty())),
            _ => file = Some(a),
        }
    }
    let file = file.context("usage: hearth-record [-o OUTPUT | -g \"X,Y WxH\"] [--audio[=SOURCE]] FILE.mp4|FILE.webm")?;
    let webm = file.ends_with(".webm");
    unsafe {
        libc::signal(libc::SIGINT, on_stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_stop as *const () as libc::sighandler_t);
    }

    // What to capture: one output, or the part of a region on the output it starts on.
    let (conn, mut q, globals, mut st, outs) = outputs()?;
    let qh = q.handle();
    let mgr: scm::ZwlrScreencopyManagerV1 = globals.bind(&qh, 1..=3, ()).context("the compositor has no wlr-screencopy")?;
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ())?;
    let info = |o: &wl_output::WlOutput, st: &St| st.outputs[&out_id(o)].clone();
    let (out, region) = match (&output, geom) {
        (Some(name), _) => (outs.iter().find(|o| info(o, &st).name == *name).with_context(|| format!("no output {name}"))?, None),
        (None, Some((gx, gy, gw, gh))) => {
            let o = outs.iter().find(|o| { let i = info(o, &st); gx >= i.x && gx < i.x + i.w && gy >= i.y && gy < i.y + i.h })
                .or(outs.first()).context("no outputs")?;
            let i = info(o, &st);
            let (x0, y0) = (gx.max(i.x), gy.max(i.y));
            let (x1, y1) = ((gx + gw).min(i.x + i.w), (gy + gh).min(i.y + i.h));
            if x1 <= x0 || y1 <= y0 { bail!("the region is on no output"); }
            (o, Some((x0 - i.x, y0 - i.y, x1 - x0, y1 - y0)))
        }
        (None, None) => (outs.first().context("no outputs")?, None),
    };
    let request = |q: &wayland_client::EventQueue<St>| match region {
        Some((x, y, w, h)) => mgr.capture_output_region(1, out, x, y, w, h, &q.handle(), ()),
        None => mgr.capture_output(1, out, &q.handle(), ()),
    };

    // The shm buffer the compositor asks for, made once and reused.
    st.buf_info = None; st.buf_done = false; st.ready = false; st.failed = false;
    let first = request(&q);
    while !st.buf_done && !st.failed {
        q.blocking_dispatch(&mut st)?;
        if st.buf_info.is_some() && mgr.version() < 3 { break; }
    }
    if st.failed { bail!("the compositor refused the capture"); }
    let (format, w, h, stride) = st.buf_info.context("no shm buffer offered")?;
    let size = (stride * h) as usize;
    let fd = memfd(size)?;
    let pool = shm.create_pool(fd.as_fd(), size as i32, &qh, ());
    let fmt = wl_shm::Format::try_from(format).unwrap_or(wl_shm::Format::Xrgb8888);
    let buf = pool.create_buffer(0, w as i32, h as i32, stride as i32, fmt, &qh, ());
    let map = unsafe { libc::mmap(std::ptr::null_mut(), size, libc::PROT_READ, libc::MAP_SHARED, std::os::fd::AsRawFd::as_raw_fd(&fd), 0) };
    if map == libc::MAP_FAILED { bail!("mmap failed"); }
    let src = unsafe { std::slice::from_raw_parts(map as *const u8, size) };
    let src_fmt = match fmt {
        wl_shm::Format::Argb8888 => ff::format::Pixel::BGRA,
        wl_shm::Format::Abgr8888 => ff::format::Pixel::RGBA,
        wl_shm::Format::Xbgr8888 => ff::format::Pixel::RGBZ,
        _ => ff::format::Pixel::BGRZ,
    };
    // yuv420p wants even sizes.
    let (ew, eh) = (w & !1, h & !1);

    // The file and its encoders.
    ff::init()?;
    ff::log::set_level(ff::log::Level::Error);
    let mut octx = ff::format::output(&file).with_context(|| file.clone())?;
    let global = octx.format().flags().contains(ff::format::Flags::GLOBAL_HEADER);
    let vcodec = ff::encoder::find_by_name(if webm { "libvpx-vp9" } else { "libx264" }).context("no video encoder")?;
    let vtb = ff::Rational(1, FPS);
    let mut venc = {
        let mut ctx = ff::codec::context::Context::new_with_codec(vcodec);
        ctx.set_threading(ff::codec::threading::Config::kind(ff::codec::threading::Type::Frame));
        let mut e = ctx.encoder().video()?;
        e.set_width(ew); e.set_height(eh);
        e.set_format(ff::format::Pixel::YUV420P);
        e.set_time_base(vtb);
        e.set_frame_rate(Some(ff::Rational(FPS, 1)));
        if global { e.set_flags(ff::codec::Flags::GLOBAL_HEADER); }
        let mut o = ff::Dictionary::new();
        if webm {
            for (k, v) in [("deadline", "realtime"), ("cpu-used", "8"), ("row-mt", "1"), ("crf", "32"), ("b", "0")] { o.set(k, v); }
        } else {
            for (k, v) in [("preset", "veryfast"), ("crf", "23")] { o.set(k, v); }
        }
        e.open_with(o)?
    };
    let vidx = { let mut s = octx.add_stream(vcodec)?; s.set_parameters(&venc); s.set_time_base(vtb); s.index() };

    let mut aud = None;
    if let Some(source) = &audio {
        let acodec = ff::encoder::find_by_name(if webm { "libopus" } else { "aac" }).context("no audio encoder")?;
        let sfmt = if webm { ff::format::Sample::F32(ff::format::sample::Type::Packed) } else { ff::format::Sample::F32(ff::format::sample::Type::Planar) };
        let mut e = ff::codec::context::Context::new_with_codec(acodec).encoder().audio()?;
        e.set_rate(RATE);
        e.set_format(sfmt);
        e.set_channel_layout(ff::ChannelLayout::default(2));
        e.set_time_base(ff::Rational(1, RATE));
        e.set_bit_rate(if webm { 128_000 } else { 160_000 });
        if global { e.set_flags(ff::codec::Flags::GLOBAL_HEADER); }
        let e = e.open_as(acodec)?;
        let idx = { let mut s = octx.add_stream(acodec)?; s.set_parameters(&e); s.set_time_base(ff::Rational(1, RATE)); s.index() };
        let cap = crate::pw_audio::Capture::open_with(RATE as u32, 2, "Production", source.as_deref())?;
        let n = match e.frame_size() { 0 => 1024, n => n as usize };
        aud = Some((e, idx, cap, sfmt, n, Vec::<f32>::new(), 0i64));
    }
    octx.write_header()?;

    let mut scaler = ff::software::scaling::Context::get(src_fmt, ew, eh, ff::format::Pixel::YUV420P, ew, eh,
        ff::software::scaling::Flags::FAST_BILINEAR)?;
    let mut rgb = ff::frame::Video::new(src_fmt, ew, eh);
    let mut yuv = ff::frame::Video::empty();
    let start = std::time::Instant::now();
    let mut last_pts = -1i64;
    let mut frame_obj = Some(first);
    while !STOP.load(std::sync::atomic::Ordering::Relaxed) {
        // A frame: the first request's, then a new one each time.
        st.ready = false; st.failed = false; st.y_invert = false;
        let f = frame_obj.take().unwrap_or_else(|| request(&q));
        f.copy(&buf);
        while !st.ready && !st.failed && !STOP.load(std::sync::atomic::Ordering::Relaxed) { q.blocking_dispatch(&mut st)?; }
        f.destroy();
        if st.failed { bail!("the capture failed"); }
        if !st.ready { break; }
        let _ = conn.flush();
        let pts = (start.elapsed().as_secs_f64() * FPS as f64).round() as i64;
        if pts > last_pts {
            let line = rgb.stride(0);
            let data = rgb.data_mut(0);
            for row in 0..eh as usize {
                let sr = if st.y_invert { h as usize - 1 - row } else { row };
                let s = sr * stride as usize;
                data[row * line..row * line + ew as usize * 4].copy_from_slice(&src[s..s + ew as usize * 4]);
            }
            scaler.run(&rgb, &mut yuv)?;
            // A slow frame: repeat this one for the frames it missed (constant rate).
            for p in (last_pts + 1)..=pts {
                yuv.set_pts(Some(p));
                venc.send_frame(&yuv)?;
                drain(&mut venc, &mut octx, vidx, vtb)?;
            }
            last_pts = pts;
        }
        if let Some((e, idx, cap, sfmt, n, pending, apts)) = aud.as_mut() {
            while let Some(s) = cap.read(std::time::Duration::ZERO) { pending.extend(s); }
            while pending.len() >= *n * 2 {
                let mut fr = ff::frame::Audio::new(*sfmt, *n, ff::ChannelLayout::default(2));
                fr.set_rate(RATE as u32);
                let chunk: Vec<f32> = pending.drain(..*n * 2).collect();
                if sfmt.is_planar() {
                    for c in 0..2 {
                        let d = fr.data_mut(c);
                        for (i, v) in chunk.iter().skip(c).step_by(2).enumerate() { d[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes()); }
                    }
                } else {
                    let d = fr.data_mut(0);
                    for (i, v) in chunk.iter().enumerate() { d[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes()); }
                }
                fr.set_pts(Some(*apts));
                *apts += *n as i64;
                e.send_frame(&fr)?;
                drain(e, &mut octx, *idx, ff::Rational(1, RATE))?;
            }
        }
        // Wait for the next frame's time.
        let next = std::time::Duration::from_secs_f64((last_pts + 1) as f64 / FPS as f64);
        if let Some(d) = next.checked_sub(start.elapsed()) { std::thread::sleep(d); }
    }
    venc.send_eof()?;
    drain(&mut venc, &mut octx, vidx, vtb)?;
    if let Some((mut e, idx, cap, ..)) = aud {
        drop(cap);
        e.send_eof()?;
        drain(&mut e, &mut octx, idx, ff::Rational(1, RATE))?;
    }
    octx.write_trailer()?;
    unsafe { libc::munmap(map, size) };
    buf.destroy(); pool.destroy();
    Ok(0)
}
