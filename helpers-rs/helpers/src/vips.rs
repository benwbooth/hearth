//! libvips in process (CLAUDE.md: no `vips`/`vipsheader` CLI): the same
//! library the CLI runs, so the same formats (JPEG XL, HEIC, AVIF...) and
//! the same "attention" crop. A few calls through its C API.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::Once;

#[repr(C)]
struct VipsImage { _private: [u8; 0] }

#[link(name = "vips")]
unsafe extern "C" {
    fn vips_init(argv0: *const c_char) -> c_int;
    fn vips_thumbnail(filename: *const c_char, out: *mut *mut VipsImage, width: c_int, ...) -> c_int;
    fn vips_image_new_from_file(name: *const c_char, ...) -> *mut VipsImage;
    fn vips_image_write_to_file(image: *mut VipsImage, name: *const c_char, ...) -> c_int;
    fn vips_image_get_width(image: *const VipsImage) -> c_int;
    fn vips_image_get_height(image: *const VipsImage) -> c_int;
    fn vips_image_get_n_pages(image: *mut VipsImage) -> c_int;
    fn vips_error_buffer() -> *const c_char;
    fn vips_error_clear();
}

#[link(name = "gobject-2.0")]
unsafe extern "C" {
    fn g_object_unref(object: *mut c_void);
}

// VipsInteresting / VipsSize (vips/enumtypes.h).
const INTERESTING_ATTENTION: c_int = 3;
const SIZE_BOTH: c_int = 0;

static INIT: Once = Once::new();
fn init() {
    INIT.call_once(|| unsafe {
        let name = CString::new("hearth").unwrap();
        vips_init(name.as_ptr());
    });
}

fn error() -> String {
    unsafe {
        let p = vips_error_buffer();
        let s = if p.is_null() { String::new() } else { CStr::from_ptr(p).to_string_lossy().trim().to_string() };
        vips_error_clear();
        if s.is_empty() { "libvips failed".into() } else { s }
    }
}

fn cstr(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| format!("{s:?} has a NUL byte"))
}

struct Image(*mut VipsImage);
impl Drop for Image {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { g_object_unref(self.0.cast()) } } }
}

impl Image {
    fn write(&self, dest: &str) -> Result<(), String> {
        let d = cstr(dest)?;
        let r = unsafe { vips_image_write_to_file(self.0, d.as_ptr(), std::ptr::null::<c_char>()) };
        if r == 0 { Ok(()) } else { Err(error()) }
    }
}

/// Width and height from the file's header (`vipsheader`); None if libvips
/// can't read it as a picture.
pub fn size(path: &str) -> Option<(i64, i64)> {
    init();
    let p = cstr(path).ok()?;
    let img = Image(unsafe { vips_image_new_from_file(p.as_ptr(), std::ptr::null::<c_char>()) });
    if img.0.is_null() { let _ = error(); return None; }
    let (w, h) = unsafe { (vips_image_get_width(img.0), vips_image_get_height(img.0)) };
    (w > 0 && h > 0).then_some((w as i64, h as i64))
}

/// `vips thumbnail SRC DEST WIDTH [--height H --crop attention --size both]`:
/// shrinks to fit width x height (height = width when None); with `crop`,
/// fills exactly width x height around the most interesting part. `dest`
/// may carry save options ("out.jpg[Q=92,optimize_coding]").
pub fn thumbnail(src: &str, dest: &str, width: i32, height: Option<i32>, crop: bool) -> Result<(), String> {
    init();
    let s = cstr(src)?;
    let (k_height, k_crop, k_size) = (cstr("height")?, cstr("crop")?, cstr("size")?);
    let h = height.unwrap_or(width) as c_int;
    let mut out: *mut VipsImage = std::ptr::null_mut();
    let r = unsafe {
        if crop {
            vips_thumbnail(s.as_ptr(), &mut out, width as c_int, k_height.as_ptr(), h,
                           k_crop.as_ptr(), INTERESTING_ATTENTION, k_size.as_ptr(), SIZE_BOTH, std::ptr::null::<c_char>())
        } else {
            vips_thumbnail(s.as_ptr(), &mut out, width as c_int, k_height.as_ptr(), h, std::ptr::null::<c_char>())
        }
    };
    if r != 0 || out.is_null() { return Err(error()); }
    Image(out).write(dest)
}

/// `vips copy SRC DEST`: converts (DEST's suffix picks the format).
pub fn convert(src: &str, dest: &str) -> Result<(), String> {
    init();
    let s = cstr(src)?;
    let img = Image(unsafe { vips_image_new_from_file(s.as_ptr(), std::ptr::null::<c_char>()) });
    if img.0.is_null() { return Err(error()); }
    img.write(dest)
}

/// How many pages (top-level images: a HEIC's frames) the file holds.
pub fn pages(path: &str) -> Result<usize, String> {
    init();
    let p = cstr(path)?;
    let img = Image(unsafe { vips_image_new_from_file(p.as_ptr(), std::ptr::null::<c_char>()) });
    if img.0.is_null() { return Err(error()); }
    Ok(unsafe { vips_image_get_n_pages(img.0) }.max(1) as usize)
}
