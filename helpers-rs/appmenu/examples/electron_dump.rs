//! `cargo run --example electron_dump PATH...`: the menus read from each
//! Electron app (asar or app folder), as JSON (compare with
//! `python3 helpers/hearth_electron_menu.py PATH` from before the port).
fn main() {
    for p in std::env::args().skip(1) {
        println!("{}", hearth_appmenu::electron::to_json(&hearth_appmenu::electron::menus_for(&p)));
    }
}
