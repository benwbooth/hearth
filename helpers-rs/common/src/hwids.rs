//! PCI and USB device names from hwdata's pci.ids / usb.ids (what lspci and
//! lsusb print), read in process. The hwdata path is built in
//! (HEARTH_HWDATA at compile time), else looked for at run time.

use std::path::PathBuf;

fn hwdata_file(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = option_env!("HEARTH_HWDATA") { dirs.push(d.into()); }
    if let Some(d) = crate::env("HEARTH_HWDATA") { dirs.push(d.into()); }
    dirs.extend(["/run/current-system/sw/share/hwdata", "/usr/share/hwdata", "/usr/share/misc"].map(PathBuf::from));
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// (device name, subsystem name) for PCI ids (hex, as sysfs prints them:
/// "0x1002"). Like `lspci -vmm`'s Device and SDevice.
pub fn pci_names(vendor: &str, device: &str, subvendor: &str, subdevice: &str) -> (String, String) {
    let h = |s: &str| s.trim().trim_start_matches("0x").to_lowercase();
    let (v, d, sv, sd) = (h(vendor), h(device), h(subvendor), h(subdevice));
    let Some(text) = hwdata_file("pci.ids").and_then(|p| std::fs::read_to_string(p).ok()) else { return Default::default() };
    let (mut in_vendor, mut in_device) = (false, false);
    let (mut dev_name, mut sub_name) = (String::new(), String::new());
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() { continue; }
        if !line.starts_with('\t') {
            if in_vendor { break; }
            in_vendor = line.get(..4).is_some_and(|x| x == v);
            continue;
        }
        if !in_vendor { continue; }
        if let Some(rest) = line.strip_prefix("\t\t") {
            // subvendor subdevice  name
            if in_device {
                let mut it = rest.splitn(3, |c: char| c.is_whitespace());
                let (a, b) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
                if a == sv && b == sd { sub_name = rest.get(10..).unwrap_or("").trim().to_string(); }
            }
        } else if let Some(rest) = line.strip_prefix('\t') {
            if in_device { break; }
            in_device = rest.get(..4).is_some_and(|x| x == d);
            if in_device { dev_name = rest.get(4..).unwrap_or("").trim().to_string(); }
        }
    }
    (dev_name, sub_name)
}

/// (vendor name, product name) for USB ids ("046d", "085e"), as lsusb.
pub fn usb_names(vendor: &str, product: &str) -> (String, String) {
    let (v, p) = (vendor.trim().to_lowercase(), product.trim().to_lowercase());
    let Some(text) = hwdata_file("usb.ids").and_then(|f| std::fs::read(f).ok()) else { return Default::default() };
    let text = String::from_utf8_lossy(&text);
    let (mut in_vendor, mut vname, mut pname) = (false, String::new(), String::new());
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() { continue; }
        if !line.starts_with('\t') {
            if in_vendor { break; }
            // The device classes etc. come after the vendors ("C 00 ...").
            if line.starts_with("C ") { break; }
            in_vendor = line.get(..4).is_some_and(|x| x == v);
            if in_vendor { vname = line.get(4..).unwrap_or("").trim().to_string(); }
        } else if in_vendor && !line.starts_with("\t\t") && line.get(1..5).is_some_and(|x| x == p) {
            pname = line.get(5..).unwrap_or("").trim().to_string();
            break;
        }
    }
    (vname, pname)
}

/// pci.ids parsed once, for listing every device (`lspci -mm`).
#[derive(Default)]
pub struct PciDb {
    vendors: std::collections::HashMap<String, String>,
    devices: std::collections::HashMap<(String, String), String>,
    classes: std::collections::HashMap<String, String>,
    subclasses: std::collections::HashMap<(String, String), String>,
}

impl PciDb {
    pub fn load() -> PciDb {
        let mut db = PciDb::default();
        let Some(text) = hwdata_file("pci.ids").and_then(|p| std::fs::read_to_string(p).ok()) else { return db };
        let (mut vendor, mut class) = (String::new(), None::<String>);
        for line in text.lines() {
            if line.starts_with('#') || line.is_empty() { continue; }
            if let Some(rest) = line.strip_prefix("C ") {
                let (id, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                db.classes.insert(id.to_lowercase(), name.trim().into());
                class = Some(id.to_lowercase());
            } else if !line.starts_with('\t') {
                class = None;
                vendor = line.get(..4).unwrap_or("").to_lowercase();
                db.vendors.insert(vendor.clone(), line.get(4..).unwrap_or("").trim().into());
            } else if !line.starts_with("\t\t") {
                let rest = &line[1..];
                let (id, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                match &class {
                    Some(c) => { db.subclasses.insert((c.clone(), id.to_lowercase()), name.trim().into()); }
                    None => { db.devices.insert((vendor.clone(), id.to_lowercase()), name.trim().into()); }
                }
            }
        }
        db
    }
    fn h(s: &str) -> String { s.trim().trim_start_matches("0x").to_lowercase() }
    pub fn vendor(&self, v: &str) -> String { self.vendors.get(&Self::h(v)).cloned().unwrap_or_else(|| format!("Device {}", Self::h(v))) }
    pub fn device(&self, v: &str, d: &str) -> String {
        self.devices.get(&(Self::h(v), Self::h(d))).cloned().unwrap_or_else(|| format!("Device {}", Self::h(d)))
    }
    /// sysfs's "0x030000" -> "VGA compatible controller" (lspci's class name).
    pub fn class(&self, class: &str) -> String {
        let c = Self::h(class);
        let (cc, sc) = (c.get(..2).unwrap_or(""), c.get(2..4).unwrap_or(""));
        self.subclasses.get(&(cc.into(), sc.into())).or_else(|| self.classes.get(cc)).cloned()
            .unwrap_or_else(|| format!("Class {cc}{sc}"))
    }
}
