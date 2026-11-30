//! hearth's global menu helpers: `hearth-appmenu` (the relay between the
//! shell's menu bar and apps' exported menus, and the AppMenu registrar)
//! and `hearth-atspi-menu` (menus read over AT-SPI, in a process of its
//! own), with the readers they share (Electron templates, OCR).

pub mod electron;
pub mod util;
pub mod appmenu;
pub mod atspi;
pub mod atspi_menu;
pub mod ocr;
