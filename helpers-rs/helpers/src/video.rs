//! A still from a video in process (CLAUDE.md: no ffmpeg CLI): libav through
//! ffmpeg-next, scaled with swscale, saved as PNG (or through libvips as
//! JPEG etc. when the name says so).

use anyhow::{Context, Result, bail};
use ffmpeg_next as ff;

/// Writes the frame at about `at_secs` (the first one if the video is
/// shorter), `width` pixels wide (None = as is), to `dest`.
pub fn frame(path: &str, at_secs: f64, width: Option<u32>, dest: &str) -> Result<()> {
    ff::init()?;
    let mut ictx = ff::format::input(&path).with_context(|| path.to_string())?;
    let stream = ictx.streams().best(ff::media::Type::Video).context("no video stream")?;
    let idx = stream.index();
    let mut dec = ff::codec::context::Context::from_parameters(stream.parameters())?.decoder().video()?;
    if at_secs > 0.0 {
        let ts = (at_secs * f64::from(ff::ffi::AV_TIME_BASE)) as i64;
        if ictx.seek(ts, ..ts).is_err() { let _ = ictx.seek(0, ..0); }
    }
    let (sw, sh) = (dec.width(), dec.height());
    if sw == 0 || sh == 0 { bail!("the video has no size"); }
    let tw = width.unwrap_or(sw).max(2) & !1;
    let th = (((sh as f64) * tw as f64 / sw as f64).round() as u32).max(2) & !1;
    let mut scaler = ff::software::scaling::Context::get(dec.format(), sw, sh, ff::format::Pixel::RGB24, tw, th,
        ff::software::scaling::Flags::BILINEAR)?;
    let mut got: Option<ff::frame::Video> = None;
    let mut decoded = ff::frame::Video::empty();
    for (s, packet) in ictx.packets() {
        if s.index() != idx { continue; }
        if dec.send_packet(&packet).is_err() { continue; }
        if dec.receive_frame(&mut decoded).is_ok() {
            let mut rgb = ff::frame::Video::empty();
            scaler.run(&decoded, &mut rgb)?;
            got = Some(rgb);
            break;
        }
    }
    if got.is_none() {
        let _ = dec.send_eof();
        if dec.receive_frame(&mut decoded).is_ok() {
            let mut rgb = ff::frame::Video::empty();
            scaler.run(&decoded, &mut rgb)?;
            got = Some(rgb);
        }
    }
    let rgb = got.context("no frame could be decoded")?;
    let (stride, data) = (rgb.stride(0), rgb.data(0));
    let mut px = Vec::with_capacity((tw * th * 3) as usize);
    for y in 0..th as usize { px.extend_from_slice(&data[y * stride..y * stride + tw as usize * 3]); }
    let png_path = if dest.to_lowercase().ends_with(".png") { dest.to_string() } else { format!("{dest}.frame.png") };
    {
        let f = std::fs::File::create(&png_path).with_context(|| png_path.clone())?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(f), tw, th);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()?.write_image_data(&px)?;
    }
    if png_path != dest {
        let r = crate::vips::convert(&png_path, dest);
        let _ = std::fs::remove_file(&png_path);
        r.map_err(anyhow::Error::msg)?;
    }
    Ok(())
}
