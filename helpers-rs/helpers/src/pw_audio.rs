//! Audio in and out through libpipewire, in process (no pw-record /
//! pw-play): mono streams at a fixed rate, which PipeWire converts to
//! and from the device's own format.
//!
//! Each stream runs its own PipeWire main loop on a thread; samples cross
//! over std channels. Dropping a [`Capture`] or [`Playback`] stops it.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;

use pipewire as pw;
use pw::{properties::properties, spa};
use spa::pod::Pod;

/// Ask the loop to stop.
struct Quit;

fn format_pod(format: spa::param::audio::AudioFormat, rate: u32) -> Vec<u8> {
    format_pod_ch(format, rate, 1)
}

/// Mono, or stereo (FL, FR) when `channels` is 2.
fn format_pod_ch(format: spa::param::audio::AudioFormat, rate: u32, channels: u32) -> Vec<u8> {
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(format);
    info.set_rate(rate);
    info.set_channels(channels);
    let mut position = [0; spa::param::audio::MAX_CHANNELS];
    if channels == 2 {
        position[0] = pw::spa::sys::SPA_AUDIO_CHANNEL_FL;
        position[1] = pw::spa::sys::SPA_AUDIO_CHANNEL_FR;
    } else {
        position[0] = pw::spa::sys::SPA_AUDIO_CHANNEL_MONO;
    }
    info.set_position(position);
    spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(spa::pod::Object {
            type_: pw::spa::sys::SPA_TYPE_OBJECT_Format,
            id: pw::spa::sys::SPA_PARAM_EnumFormat,
            properties: info.into(),
        }),
    )
    .expect("audio format pod")
    .0
    .into_inner()
}

/// Run `body` on a thread with a fresh main loop; it sets up the stream and
/// returns what must stay alive while the loop runs. Errors before the
/// loop starts come back through `ready`.
fn spawn_loop<F>(body: F) -> anyhow::Result<(pw::channel::Sender<Quit>, JoinHandle<()>)>
where
    F: FnOnce(&pw::main_loop::MainLoopRc, &pw::core::CoreRc) -> anyhow::Result<Box<dyn std::any::Any>> + Send + 'static,
{
    let (quit_tx, quit_rx) = pw::channel::channel::<Quit>();
    let (ready_tx, ready_rx) = mpsc::channel::<anyhow::Result<()>>();
    let thread = std::thread::spawn(move || {
        pw::init();
        let setup = (|| -> anyhow::Result<_> {
            let mainloop = pw::main_loop::MainLoopRc::new(None)?;
            let context = pw::context::ContextRc::new(&mainloop, None)?;
            let core = context.connect_rc(None)?;
            let keep = body(&mainloop, &core)?;
            Ok((mainloop, context, core, keep))
        })();
        let (mainloop, _context, _core, _keep) = match setup {
            Ok(s) => s,
            Err(e) => { let _ = ready_tx.send(Err(e)); return; }
        };
        let ml = mainloop.clone();
        let quit = quit_rx.attach(mainloop.loop_(), move |_| ml.quit());
        let _ = ready_tx.send(Ok(()));
        mainloop.run();
        // The stream before the connection it uses.
        drop(_keep);
        drop(quit);
    });
    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(Ok(())) => Ok((quit_tx, thread)),
        Ok(Err(e)) => { let _ = thread.join(); Err(e) }
        Err(_) => {
            let _ = quit_tx.send(Quit);
            Err(anyhow::anyhow!("PipeWire didn't answer"))
        }
    }
}

// --- capture -------------------------------------------------------------------

/// The default microphone as mono f32 samples at `rate`.
pub struct Capture {
    rx: mpsc::Receiver<Vec<f32>>,
    quit: Option<pw::channel::Sender<Quit>>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    pub fn open(rate: u32, role: &str) -> anyhow::Result<Self> {
        Self::open_with(rate, 1, role, None)
    }

    /// `channels` (1 or 2, interleaved) from `source`: a node name, a sink's
    /// "NAME.monitor" (what it plays), or None for the default input.
    pub fn open_with(rate: u32, channels: u32, role: &str, source: Option<&str>) -> anyhow::Result<Self> {
        let (tx, rx) = mpsc::channel::<Vec<f32>>();
        let role = role.to_string();
        let source = source.map(str::to_string);
        let (quit, thread) = spawn_loop(move |_mainloop, core| {
            let mut props = properties! {
                *pw::keys::MEDIA_TYPE => "Audio",
                *pw::keys::MEDIA_CATEGORY => "Capture",
                *pw::keys::MEDIA_ROLE => role.as_str(),
                *pw::keys::APP_NAME => "Hearth",
            };
            if let Some(s) = &source {
                match s.strip_suffix(".monitor") {
                    Some(sink) => { props.insert("target.object", sink); props.insert("stream.capture.sink", "true"); }
                    None => props.insert("target.object", s.as_str()),
                }
            }
            let stream = pw::stream::StreamRc::new(core.clone(), "hearth-voice", props)?;
            let listener = stream
                .add_local_listener_with_user_data(tx)
                .process(|stream, tx| {
                    let Some(mut buffer) = stream.dequeue_buffer() else { return };
                    let Some(data) = buffer.datas_mut().first_mut() else { return };
                    let (offset, size) = (data.chunk().offset() as usize, data.chunk().size() as usize);
                    let Some(bytes) = data.data() else { return };
                    let end = (offset + size).min(bytes.len());
                    let samples: Vec<f32> = bytes[offset.min(end)..end].chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                    if !samples.is_empty() { let _ = tx.send(samples); }
                })
                .register()?;
            let pod = format_pod_ch(spa::param::audio::AudioFormat::F32LE, rate, channels);
            let mut params = [Pod::from_bytes(&pod).unwrap()];
            stream.connect(spa::utils::Direction::Input, None,
                pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS, &mut params)?;
            Ok(Box::new((stream, listener)))
        })?;
        Ok(Capture { rx, quit: Some(quit), thread: Some(thread) })
    }

    /// The next block of samples; None after `timeout` without any, or
    /// once the stream has gone.
    pub fn read(&self, timeout: Duration) -> Option<Vec<f32>> {
        self.rx.recv_timeout(timeout).ok()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(q) = self.quit.take() { let _ = q.send(Quit); }
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

// --- playback ------------------------------------------------------------------

enum Feed { Samples(Vec<i16>), End }

/// A mono s16 stream at `rate` to the default output.
pub struct Playback {
    tx: mpsc::Sender<Feed>,
    done: mpsc::Receiver<()>,
    quit: Option<pw::channel::Sender<Quit>>,
    thread: Option<JoinHandle<()>>,
}

struct PlayState {
    rx: mpsc::Receiver<Feed>,
    queue: VecDeque<i16>,
    ended: bool,
    done: Option<mpsc::Sender<()>>,
}

impl Playback {
    pub fn open(rate: u32, role: &str) -> anyhow::Result<Self> {
        let (tx, rx) = mpsc::channel::<Feed>();
        let (done_tx, done) = mpsc::channel::<()>();
        let role = role.to_string();
        let (quit, thread) = spawn_loop(move |_mainloop, core| {
            let stream = pw::stream::StreamRc::new(core.clone(), "hearth-speech", properties! {
                *pw::keys::MEDIA_TYPE => "Audio",
                *pw::keys::MEDIA_CATEGORY => "Playback",
                *pw::keys::MEDIA_ROLE => role.as_str(),
                *pw::keys::APP_NAME => "Hearth",
            })?;
            let state = PlayState { rx, queue: VecDeque::new(), ended: false, done: Some(done_tx) };
            let listener = stream
                .add_local_listener_with_user_data(state)
                .process(|stream, st| {
                    while let Ok(f) = st.rx.try_recv() {
                        match f { Feed::Samples(s) => st.queue.extend(s), Feed::End => st.ended = true }
                    }
                    let Some(mut buffer) = stream.dequeue_buffer() else { return };
                    let Some(data) = buffer.datas_mut().first_mut() else { return };
                    let mut frames = 0;
                    if let Some(out) = data.data() {
                        let room = out.len() / 2;
                        // Silence while waiting for the next sentence, so the
                        // stream keeps running instead of underrunning.
                        frames = room.min(if st.ended { st.queue.len() } else { room });
                        for i in 0..frames {
                            let v = st.queue.pop_front().unwrap_or(0);
                            out[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
                        }
                    }
                    let chunk = data.chunk_mut();
                    *chunk.offset_mut() = 0;
                    *chunk.stride_mut() = 2;
                    *chunk.size_mut() = (frames * 2) as _;
                    drop(buffer);
                    if st.ended && st.queue.is_empty() {
                        // Let what's queued in the graph play out.
                        let _ = stream.flush(true);
                    }
                })
                .drained(|_, st| { if let Some(d) = st.done.take() { let _ = d.send(()); } })
                .register()?;
            let pod = format_pod(spa::param::audio::AudioFormat::S16LE, rate);
            let mut params = [Pod::from_bytes(&pod).unwrap()];
            stream.connect(spa::utils::Direction::Output, None,
                pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS, &mut params)?;
            Ok(Box::new((stream, listener)))
        })?;
        Ok(Playback { tx, done, quit: Some(quit), thread: Some(thread) })
    }

    pub fn write(&self, samples: &[i16]) -> bool {
        self.tx.send(Feed::Samples(samples.to_vec())).is_ok()
    }

    /// No more samples: wait until what was written has played, or
    /// `stopped()` turns true (then return at once).
    pub fn finish(mut self, stopped: impl Fn() -> bool) {
        let _ = self.tx.send(Feed::End);
        loop {
            match self.done.recv_timeout(Duration::from_millis(20)) {
                Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => if stopped() { break },
            }
        }
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(q) = self.quit.take() { let _ = q.send(Quit); }
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}

impl Drop for Playback {
    fn drop(&mut self) { self.stop(); }
}

/// s16 samples from little-endian bytes.
pub fn s16_from_le(bytes: &[u8]) -> Vec<i16> {
    bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
}

/// One sink or source as `wpctl status` lists it.
#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub default: bool,
    /// The volume wpctl shows (cubic: the cube root of the linear channel
    /// volumes' average), 0..1.5; None when the node didn't say.
    pub volume: Option<f64>,
    pub muted: bool,
}

/// Audio outputs and inputs (sinks and sources): description, default,
/// volume and mute. PipeWire's registry, the "default" metadata and each
/// node's Props, a few round trips.
pub fn devices() -> anyhow::Result<(Vec<Device>, Vec<Device>)> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry_rc()?;
    // node id -> (media.class, node.name, description)
    let nodes: Rc<RefCell<Vec<(u32, String, String, String)>>> = Rc::default();
    // node id -> (volume, muted)
    let props: Rc<RefCell<HashMap<u32, (Option<f64>, bool)>>> = Rc::default();
    let defaults: Rc<RefCell<HashMap<String, String>>> = Rc::default();
    let metas: Rc<RefCell<Vec<(pw::metadata::Metadata, pw::metadata::MetadataListener)>>> = Rc::default();
    let bound: Rc<RefCell<Vec<(pw::node::Node, pw::node::NodeListener)>>> = Rc::default();
    let _reg = registry.add_listener_local().global({
        let (nodes, props, defaults, metas, bound, registry) =
            (nodes.clone(), props.clone(), defaults.clone(), metas.clone(), bound.clone(), registry.clone());
        move |g| {
            let Some(p) = g.props else { return };
            match g.type_ {
                pw::types::ObjectType::Node => {
                    let class = p.get("media.class").unwrap_or("");
                    if class != "Audio/Sink" && class != "Audio/Source" { return; }
                    let desc = p.get("node.description").or(p.get("node.nick")).or(p.get("node.name")).unwrap_or("");
                    nodes.borrow_mut().push((g.id, class.into(), p.get("node.name").unwrap_or("").into(), desc.into()));
                    let Ok(node) = registry.bind::<pw::node::Node, _>(g) else { return };
                    let (props, id) = (props.clone(), g.id);
                    let l = node.add_listener_local().param(move |_, _, _, _, pod| {
                        let Some(pod) = pod else { return };
                        let Ok((_, spa::pod::Value::Object(obj))) = spa::pod::deserialize::PodDeserializer::deserialize_any_from(pod.as_bytes()) else { return };
                        let mut e = props.borrow_mut();
                        let entry = e.entry(id).or_insert((None, false));
                        for prop in obj.properties {
                            match (prop.key, prop.value) {
                                (pw::spa::sys::SPA_PROP_channelVolumes, spa::pod::Value::ValueArray(spa::pod::ValueArray::Float(v))) if !v.is_empty() => {
                                    let avg = v.iter().map(|x| *x as f64).sum::<f64>() / v.len() as f64;
                                    entry.0 = Some(avg.cbrt());
                                }
                                (pw::spa::sys::SPA_PROP_mute, spa::pod::Value::Bool(m)) => entry.1 = m,
                                _ => {}
                            }
                        }
                    }).register();
                    node.enum_params(0, Some(spa::param::ParamType::Props), 0, u32::MAX);
                    bound.borrow_mut().push((node, l));
                }
                pw::types::ObjectType::Metadata if p.get("metadata.name") == Some("default") => {
                    let Ok(m) = registry.bind::<pw::metadata::Metadata, _>(g) else { return };
                    let defaults = defaults.clone();
                    let l = m.add_listener_local().property(move |_, key, _, value| {
                        if let (Some(k), Some(v)) = (key, value) { defaults.borrow_mut().insert(k.into(), v.into()); }
                        0
                    }).register();
                    metas.borrow_mut().push((m, l));
                }
                _ => {}
            }
        }
    }).register();
    // The globals, then the bound nodes' params and the metadata.
    for _ in 0..3 {
        let pending = core.sync(0)?;
        let ml = mainloop.clone();
        let _done = core.add_listener_local().done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending { ml.quit(); }
        }).register();
        mainloop.run();
    }
    let default_of = |key: &str| -> String {
        defaults.borrow().get(key).and_then(|v| serde_json::from_str::<serde_json::Value>(v).ok())
            .and_then(|v| v.get("name")?.as_str().map(String::from)).unwrap_or_default()
    };
    let (sink, source) = (default_of("default.audio.sink"), default_of("default.audio.source"));
    let mut outs = Vec::new();
    let mut ins = Vec::new();
    for (id, class, name, desc) in nodes.borrow().iter() {
        let (volume, muted) = props.borrow().get(id).copied().unwrap_or((None, false));
        if class == "Audio/Sink" {
            outs.push(Device { name: desc.clone(), default: *name == sink, volume, muted });
        } else {
            ins.push(Device { name: desc.clone(), default: *name == source, volume, muted });
        }
    }
    Ok((outs, ins))
}
