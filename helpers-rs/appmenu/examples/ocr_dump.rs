//! `cargo run --example ocr_dump BEFORE.png AFTER.png BURGER.png`: the OCR
//! reader's steps as JSON (compare with hearth_ocr_menu.py from before the
//! port): the drawn menu bar, a popup's items, a drawn ☰.
use hearth_appmenu::ocr;
use std::path::Path;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (b, f, bu) = (Path::new(&a[0]), Path::new(&a[1]), Path::new(&a[2]));
    let gb = ocr::read_png(b).unwrap();
    let rows = ocr::ocr_rows(b, Some((0, 0, gb.w, gb.h.min(80)))).unwrap();
    let bar = ocr::menu_bar(&rows, 1.0, 70.0);
    let ga = ocr::read_png(f).unwrap();
    let bx = ocr::changed_box(Some(&gb), &ga);
    let before = ocr::ocr_rows(b, None).unwrap();
    let mrows = ocr::menu_rows(&before, ocr::ocr_rows(f, bx).unwrap());
    let items = ocr::items_of(&mrows);
    let border = ocr::border_box(Some(&gb), &ga);
    let border_items = border.map(|b| ocr::items_of(&ocr::menu_rows(&before, ocr::ocr_rows(f, Some(b)).unwrap())));
    let burger = ocr::find_burger(&ocr::read_png(bu).unwrap(), 1.0, 80.0);
    println!("{}", serde_json::json!({"bar": bar, "box": bx, "items": items, "burger": burger, "border": border, "border_items": border_items,
        "rows": before.iter().map(|r| r.text.clone()).collect::<Vec<_>>()}));
}
