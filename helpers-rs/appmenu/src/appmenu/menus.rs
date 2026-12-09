//! The two exported menu kinds: com.canonical.dbusmenu and GMenuModel
//! (org.gtk.Menus + org.gtk.Actions), and a GTK window's actions without
//! menus (AppActions).

use super::rt::{self, Rule};
use super::X11Window;
use crate::util::{err, gtk_accel_text, item, out, separator, set, strip_mnemonic, submenu, upper_if_one};
use regex::Regex;
use serde_json::{Value as J, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::{Rc, Weak};
use std::sync::LazyLock;
use std::time::Duration;
use zbus::message::Message;
use zbus::zvariant::{OwnedValue, Signature, Structure, Value};

pub const DBUSMENU: &str = "com.canonical.dbusmenu";
pub const GTK_MENUS: &str = "org.gtk.Menus";
pub const GTK_ACTIONS: &str = "org.gtk.Actions";

// ---------------------------------------------------------------- values

/// A variant's value (variants inside variants unwrapped).
pub fn unv<'a>(v: &'a Value<'a>) -> &'a Value<'a> {
    match v {
        Value::Value(inner) => unv(inner),
        v => v,
    }
}

pub fn v_str(v: &Value) -> String {
    match unv(v) {
        Value::Str(s) => s.to_string(),
        Value::ObjectPath(p) => p.to_string(),
        Value::Signature(s) => s.to_string(),
        v => match hearth_common::bus::to_json(v) { J::String(s) => s, j => j.to_string() },
    }
}

pub fn v_bool(v: &Value) -> bool {
    crate::util::truthy(Some(&hearth_common::bus::to_json(unv(v))))
}

pub fn v_int(v: &Value) -> Option<i64> {
    match unv(v) {
        Value::Bool(b) => Some(*b as i64),
        Value::U8(n) => Some(*n as i64), Value::I16(n) => Some(*n as i64), Value::U16(n) => Some(*n as i64),
        Value::I32(n) => Some(*n as i64), Value::U32(n) => Some(*n as i64), Value::I64(n) => Some(*n),
        Value::U64(n) => Some(*n as i64), Value::F64(n) => Some(*n as i64),
        Value::Str(s) => s.parse().ok(),
        _ => None,
    }
}

/// A (uu) pair (GMenuModel's section and submenu links).
fn uu(v: &Value) -> Option<(u32, u32)> {
    match unv(v) {
        Value::Structure(s) => {
            let f = s.fields();
            Some((v_int(f.first()?)? as u32, v_int(f.get(1)?)? as u32))
        }
        _ => None,
    }
}

/// The pairs of an a{sv} as (key, value).
fn dict_pairs<'a>(v: &'a Value<'a>) -> Vec<(String, &'a Value<'a>)> {
    match unv(v) {
        Value::Dict(d) => d.iter().map(|(k, v)| (v_str(k), unv(v))).collect(),
        _ => vec![],
    }
}

pub fn json_of(v: &Value) -> J {
    hearth_common::bus::to_json(unv(v))
}

// ---------------------------------------------------------------- dbusmenu

fn keyname(k: &str) -> &str {
    match k { "Control" => "Ctrl", "Super" => "Meta", k => k }
}

/// [["Control", "S"]] -> "Ctrl+S" (Electron sends "n" for N).
fn shortcut_text(v: Option<&Value>) -> String {
    let Some(Value::Array(combos)) = v.map(unv) else { return String::new() };
    let mut out = Vec::new();
    for c in combos.iter() {
        let Value::Array(keys) = unv(c) else { return String::new() };
        out.push(keys.iter().map(|k| upper_if_one(keyname(&v_str(k)))).collect::<Vec<_>>().join("+"));
    }
    out.join(", ")
}

/// Electron puts a chord it can't express in the label: "Open Folder...
/// [Ctrl+K Ctrl+O]" -> ("Open Folder...", "Ctrl+K, Ctrl+O").
pub fn label_chord(label: &str) -> (String, String) {
    if label.ends_with(']') && label.contains(" [") {
        let (text, chord) = label[..label.len() - 1].rsplit_once(" [").unwrap();
        if chord.contains('+') {
            return (text.to_owned(), chord.replace(' ', ", "));
        }
    }
    (label.to_owned(), String::new())
}

/// A dbusmenu layout node (ia{sv}av) as an item.
pub fn convert_layout(node: &Value) -> Option<J> {
    let Value::Structure(s) = unv(node) else { return None };
    let f = s.fields();
    let nid = v_int(f.first()?)?;
    let props: HashMap<String, &Value> = dict_pairs(f.get(1)?).into_iter().collect();
    let kids: Vec<J> = match f.get(2).map(unv) {
        Some(Value::Array(a)) => a.iter().filter_map(convert_layout).collect(),
        _ => vec![],
    };
    let p = |k: &str| props.get(k).copied();
    let (label, chord) = label_chord(&strip_mnemonic(&p("label").map(v_str).unwrap_or_default()));
    let mut it = item(nid, &label);
    set(&mut it, "enabled", p("enabled").map(v_bool).unwrap_or(true));
    set(&mut it, "visible", p("visible").map(v_bool).unwrap_or(true));
    set(&mut it, "type", p("type").map(v_str).unwrap_or_else(|| "standard".into()));
    set(&mut it, "toggleType", p("toggle-type").map(v_str).unwrap_or_default());
    set(&mut it, "toggleState", p("toggle-state").and_then(v_int).unwrap_or(-1));
    set(&mut it, "icon", p("icon-name").map(v_str).unwrap_or_default());
    let sc = shortcut_text(p("shortcut"));
    set(&mut it, "shortcut", if sc.is_empty() { chord } else { sc });
    set(&mut it, "submenu", p("children-display").map(v_str).as_deref() == Some("submenu") || !kids.is_empty());
    set(&mut it, "children", kids);
    Some(it)
}

/// The layout node of a GetLayout reply.
fn layout_of(m: &Message) -> Option<OwnedValue> {
    let body = m.body();
    let s: Structure = body.deserialize().ok()?;
    match s.fields().get(1)? {
        l @ Value::Structure(_) => OwnedValue::try_from(l.try_clone().ok()?).ok(),
        _ => None,
    }
}

fn layout_children(l: &Value) -> Option<Vec<Value<'static>>> {
    match l {
        Value::Structure(s) => match s.fields().get(2).map(unv) {
            Some(Value::Array(a)) => Some(a.iter().filter_map(|v| v.try_clone().ok()).map(|v| OwnedValue::try_from(v).ok().map(Value::from)).collect::<Option<Vec<_>>>().unwrap_or_default()),
            _ => Some(vec![]),
        },
        _ => None,
    }
}

/// com.canonical.dbusmenu at (service, path).
pub struct DbusMenu {
    pub key: String,
    pub service: String,
    pub path: String,
    dest: String,
    subs: Vec<u64>,
    pending: bool,
    pub alive: bool,
    wrap: bool,
    pub tops: Vec<String>,
}

/// Tray menus: the whole menu under one item, the bold app menu.
pub const WRAP: i64 = -50;

impl DbusMenu {
    pub fn new(key: &str, service: &str, path: &str, wrap: bool) -> zbus::Result<Rc<RefCell<DbusMenu>>> {
        let dest = rt::resolve(service)?;
        zbus::zvariant::ObjectPath::try_from(path).map_err(zbus::Error::from)?;
        let me = Rc::new(RefCell::new(DbusMenu {
            key: key.into(), service: service.into(), path: path.into(), dest: dest.clone(),
            subs: vec![], pending: false, alive: true, wrap, tops: vec![],
        }));
        for sig in ["LayoutUpdated", "ItemsPropertiesUpdated", "ItemActivationRequested"] {
            let w = Rc::downgrade(&me);
            let rule = Rule { sender: Some(dest.clone()), path: Some(path.into()), ..Rule::new(DBUSMENU, sig) };
            let id = rt::subscribe(rule, move |_| { if let Some(m) = w.upgrade() { DbusMenu::fetch(&m) } });
            me.borrow_mut().subs.push(id);
        }
        // GTK (appmenu-gtk-module's dbusmenu mode) and Chromium fill submenus
        // on AboutToShow: ask for the root and every top-level menu once.
        let w = Rc::downgrade(&me);
        rt::call(&dest, path, DBUSMENU, "AboutToShow", (0i32,), move |_| after_root(w));
        Ok(me)
    }

    pub fn request(&self) -> J {
        json!({"key": format!("d\n{}\n{}", self.service, self.path), "kind": "dbusmenu",
               "service": self.service, "path": self.path})
    }

    pub fn stop(&mut self) {
        self.alive = false;
        for s in self.subs.drain(..) {
            rt::unsubscribe(s);
        }
    }

    /// Fetch the whole layout and print it (debounced).
    pub fn fetch(me: &Rc<RefCell<DbusMenu>>) {
        {
            let mut b = me.borrow_mut();
            if !b.alive || b.pending {
                return;
            }
            b.pending = true;
        }
        let w = Rc::downgrade(me);
        rt::later(40, move || {
            let Some(me) = w.upgrade() else { return };
            let (dest, path) = {
                let mut b = me.borrow_mut();
                b.pending = false;
                if !b.alive {
                    return;
                }
                (b.dest.clone(), b.path.clone())
            };
            let w = Rc::downgrade(&me);
            rt::call(&dest, &path, DBUSMENU, "GetLayout", (0i32, -1i32, Vec::<String>::new()), move |r| {
                let Some(me) = w.upgrade() else { return };
                let (alive, wrap, key) = {
                    let b = me.borrow();
                    (b.alive, b.wrap, b.key.clone())
                };
                if !alive {
                    return;
                }
                match r {
                    Ok(m) => {
                        let Some(l) = layout_of(&m) else { return err("dbusmenu: bad layout") };
                        let Some(mut menu) = convert_layout(&l) else { return err("dbusmenu: bad layout") };
                        if wrap {
                            let kids = menu["children"].take();
                            let mut wrapped = submenu(WRAP, "", vec![]);
                            set(&mut wrapped, "children", kids);
                            menu = item(0, "");
                            set(&mut menu, "children", vec![wrapped]);
                        } else {
                            me.borrow_mut().tops = super::menu_titles(&menu);
                        }
                        out(&json!({"type": "menu", "key": key, "source": if wrap { "tray" } else { "dbusmenu" }, "menu": menu}));
                    }
                    Err(e) => err(e),
                }
            });
        });
    }

    fn about_to_show(me: &Rc<RefCell<DbusMenu>>, ids: Vec<i64>, then: Option<Box<dyn FnOnce()>>) {
        if ids.is_empty() {
            if let Some(f) = then {
                f();
            }
            return;
        }
        let left = Rc::new(Cell::new(ids.len()));
        let then = Rc::new(RefCell::new(then));
        let (dest, path) = { let b = me.borrow(); (b.dest.clone(), b.path.clone()) };
        for i in ids {
            let (left, then) = (left.clone(), then.clone());
            rt::call(&dest, &path, DBUSMENU, "AboutToShow", (i as i32,), move |_| {
                left.set(left.get().saturating_sub(1));
                if left.get() == 0 {
                    if let Some(f) = then.borrow_mut().take() {
                        f();
                    }
                }
            });
        }
    }

    fn event(&self, nid: i64, name: &str) {
        let nid = if nid == WRAP { 0 } else { nid };
        let ts = (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) & 0xFFFF_FFFF) as u32;
        rt::call_report(&self.dest, &self.path, DBUSMENU, "Event", (nid as i32, name.to_owned(), Value::from(0i32), ts));
    }

    pub fn open(me: &Rc<RefCell<DbusMenu>>, nid: i64) {
        me.borrow().event(nid, "opened");
        let w = Rc::downgrade(me);
        DbusMenu::about_to_show(me, vec![if nid == WRAP { 0 } else { nid }],
            Some(Box::new(move || { if let Some(m) = w.upgrade() { DbusMenu::fetch(&m) } })));
    }

    pub fn close(&self, nid: i64) {
        self.event(nid, "closed");
    }

    pub fn click(&self, nid: i64) {
        self.event(nid, "clicked");
    }
}

fn after_root(w: Weak<RefCell<DbusMenu>>) {
    let Some(me) = w.upgrade() else { return };
    let (dest, path) = { let b = me.borrow(); (b.dest.clone(), b.path.clone()) };
    rt::call(&dest, &path, DBUSMENU, "GetLayout", (0i32, 1i32, Vec::<String>::new()), move |r| {
        let Some(me) = w.upgrade() else { return };
        let ids: Option<Vec<i64>> = r.ok().and_then(|m| layout_of(&m)).and_then(|l| layout_children(&l)).map(|kids| {
            kids.iter().filter_map(|c| match unv(c) {
                Value::Structure(s) => s.fields().first().and_then(v_int),
                _ => None,
            }).collect()
        });
        match ids {
            Some(ids) => {
                let w2 = Rc::downgrade(&me);
                DbusMenu::about_to_show(&me, ids, Some(Box::new(move || { if let Some(m) = w2.upgrade() { DbusMenu::fetch(&m) } })));
            }
            None => DbusMenu::fetch(&me),
        }
    });
}

/// Whether a dbusmenu at (service, path) has any top-level items.
pub fn has_menu(service: &str, path: &str) -> bool {
    if zbus::zvariant::ObjectPath::try_from(path).is_err() {
        return false;
    }
    let Ok(m) = rt::call_sync(service, path, DBUSMENU, "GetLayout", (0i32, 1i32, Vec::<String>::new()), Duration::from_millis(1500)) else {
        return false;
    };
    layout_of(&m).and_then(|l| layout_children(&l)).is_some_and(|k| !k.is_empty())
}

// ---------------------------------------------------------------- GMenuModel

/// One action: enabled, parameter signature, state (empty: stateless).
pub struct Action {
    pub enabled: bool,
    pub sig: String,
    pub state: Vec<OwnedValue>,
}

type Described = HashMap<String, (bool, Signature, Vec<OwnedValue>)>;

fn action_of(v: (bool, Signature, Vec<OwnedValue>)) -> Action {
    Action { enabled: v.0, sig: v.1.to_string(), state: v.2 }
}

/// Something that owns action groups and redraws when they change.
pub trait GroupOwner: 'static + Sized {
    fn group(&mut self, key: &str) -> Option<&mut ActionGroup>;
    fn rebuild(me: &Rc<RefCell<Self>>);
}

/// One org.gtk.Actions object: name -> action.
pub struct ActionGroup {
    pub dest: String,
    pub path: String,
    pub actions: HashMap<String, Action>,
    pub ready: bool,
    sub: u64,
}

impl ActionGroup {
    pub fn new<O: GroupOwner>(owner: &Rc<RefCell<O>>, key: &str, bus: &str, path: &str) -> zbus::Result<ActionGroup> {
        let dest = rt::resolve(bus)?;
        zbus::zvariant::ObjectPath::try_from(path).map_err(zbus::Error::from)?;
        let w = Rc::downgrade(owner);
        let k = key.to_owned();
        let rule = Rule { sender: Some(dest.clone()), path: Some(path.into()), ..Rule::new(GTK_ACTIONS, "Changed") };
        let sub = rt::subscribe(rule, move |m| {
            let Some(o) = w.upgrade() else { return };
            let body = m.body();
            let Ok((removed, enabled, state, added)) = body.deserialize::<(Vec<String>, HashMap<String, bool>, HashMap<String, OwnedValue>, Described)>() else { return };
            {
                let mut b = o.borrow_mut();
                let Some(g) = b.group(&k) else { return };
                for n in removed {
                    g.actions.remove(&n);
                }
                for (n, e) in enabled {
                    if let Some(a) = g.actions.get_mut(&n) {
                        a.enabled = e;
                    }
                }
                for (n, s) in state {
                    if let Some(a) = g.actions.get_mut(&n) {
                        a.state = vec![s];
                    }
                }
                for (n, v) in added {
                    g.actions.insert(n, action_of(v));
                }
            }
            O::rebuild(&o);
        });
        let w = Rc::downgrade(owner);
        let k = key.to_owned();
        rt::call(&dest, path, GTK_ACTIONS, "DescribeAll", (), move |r| {
            let Some(o) = w.upgrade() else { return };
            {
                let mut b = o.borrow_mut();
                let Some(g) = b.group(&k) else { return };
                if let Ok(d) = r.and_then(|m| m.body().deserialize::<Described>()) {
                    g.actions = d.into_iter().map(|(n, v)| (n, action_of(v))).collect();
                }
                g.ready = true;
            }
            O::rebuild(&o);
        });
        Ok(ActionGroup { dest, path: path.into(), actions: HashMap::new(), ready: false, sub })
    }

    pub fn stop(&self) {
        rt::unsubscribe(self.sub);
    }

    pub fn activate(&self, name: &str, target: Option<&OwnedValue>) {
        let params: Vec<OwnedValue> = target.and_then(|t| t.try_clone().ok()).into_iter().collect();
        rt::call_report(&self.dest, &self.path, GTK_ACTIONS, "Activate",
                        (name.to_owned(), params, HashMap::<String, OwnedValue>::new()));
    }

    pub fn set_state(&self, name: &str, value: bool) {
        rt::call_report(&self.dest, &self.path, GTK_ACTIONS, "SetState",
                        (name.to_owned(), Value::from(value), HashMap::<String, OwnedValue>::new()));
    }
}

/// 'themed' GIcons ('themed', ['name', ...]) or a plain name.
fn gtk_icon(v: Option<&OwnedValue>) -> String {
    let Some(v) = v else { return String::new() };
    match unv(v) {
        Value::Str(s) => {
            let s = s.as_str();
            if s.starts_with('/') || s.contains("://") { String::new() } else { s.to_owned() }
        }
        Value::Structure(st) if st.fields().len() == 2 && v_str(&st.fields()[0]) == "themed" => match unv(&st.fields()[1]) {
            Value::Array(a) => a.iter().next().map(v_str).unwrap_or_default(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

type Attrs = HashMap<String, OwnedValue>;

/// The org.gtk.Menus object at a path: subscribed groups -> menus.
pub struct GtkModel {
    pub which: &'static str,
    path: String,
    menus: HashMap<(u32, u32), Vec<Attrs>>,
    subscribed: BTreeSet<u32>,
    waiting: i32,
    ready: bool,
    sub: u64,
}

fn links(items: &[Attrs]) -> BTreeSet<u32> {
    let mut gs = BTreeSet::new();
    for a in items {
        for k in [":section", ":submenu"] {
            if let Some((g, _)) = a.get(k).and_then(|v| uu(v)) {
                gs.insert(g);
            }
        }
    }
    gs
}

struct ItemInfo {
    action: String,
    target: Option<OwnedValue>,
    submenu_action: String,
}

/// A GMenuModel menu bar (org.gtk.Menus) and its actions (org.gtk.Actions).
pub struct GtkMenu {
    pub key: String,
    pub bus: String,
    dest: String,
    pub menubar: String,
    pub appmenu: String,
    pub app: String,
    pub win: String,
    pub alive: bool,
    pending: bool,
    models: Vec<GtkModel>,
    groups: indexmap::IndexMap<String, ActionGroup>, // path -> group
    ids: HashMap<(&'static str, u32, u32, i64), i64>,
    by_id: HashMap<i64, ItemInfo>,
    next_id: i64,
}

impl GroupOwner for GtkMenu {
    fn group(&mut self, key: &str) -> Option<&mut ActionGroup> {
        self.groups.get_mut(key)
    }
    fn rebuild(me: &Rc<RefCell<Self>>) {
        GtkMenu::rebuild(me)
    }
}

impl GtkMenu {
    pub fn new(key: &str, bus: &str, menubar: &str, appmenu: &str, app: &str, win: &str) -> zbus::Result<Rc<RefCell<GtkMenu>>> {
        let dest = rt::resolve(bus)?;
        let me = Rc::new(RefCell::new(GtkMenu {
            key: key.into(), bus: bus.into(), dest: dest.clone(), menubar: menubar.into(), appmenu: appmenu.into(),
            app: app.into(), win: win.into(), alive: true, pending: false, models: vec![],
            groups: indexmap::IndexMap::new(), ids: HashMap::new(), by_id: HashMap::new(), next_id: 1,
        }));
        for (which, path) in [("menubar", menubar), ("appmenu", appmenu)] {
            if path.is_empty() {
                continue;
            }
            zbus::zvariant::ObjectPath::try_from(path).map_err(zbus::Error::from)?;
            let w = Rc::downgrade(&me);
            let rule = Rule { sender: Some(dest.clone()), path: Some(path.into()), ..Rule::new(GTK_MENUS, "Changed") };
            let sub = rt::subscribe(rule, move |m| {
                let Some(me) = w.upgrade() else { return };
                let body = m.body();
                let Ok(changes) = body.deserialize::<Vec<(u32, u32, u32, u32, Vec<Attrs>)>>() else { return };
                let mut more = BTreeSet::new();
                {
                    let mut b = me.borrow_mut();
                    let Some(model) = b.models.iter_mut().find(|m| m.which == which) else { return };
                    for (g, mm, pos, removed, added) in changes {
                        let lst = model.menus.entry((g, mm)).or_default();
                        more.extend(links(&added));
                        let pos = (pos as usize).min(lst.len());
                        let end = (pos + removed as usize).min(lst.len());
                        lst.splice(pos..end, added);
                    }
                }
                GtkMenu::subscribe(&me, which, more.into_iter().collect());
                GtkMenu::rebuild(&me);
            });
            me.borrow_mut().models.push(GtkModel {
                which, path: path.into(), menus: HashMap::new(), subscribed: BTreeSet::new(), waiting: 0, ready: false, sub,
            });
            GtkMenu::subscribe(&me, which, vec![0]);
        }
        // app. and win. actions; other prefixes (appmenu-gtk-module's "unity")
        // live next to the menu itself.
        let mut paths: Vec<&str> = vec![app, win, menubar];
        paths.retain(|p| !p.is_empty());
        paths.dedup();
        for p in paths {
            if me.borrow().groups.contains_key(p) {
                continue;
            }
            let g = ActionGroup::new(&me, p, bus, p)?;
            me.borrow_mut().groups.insert(p.into(), g);
        }
        Ok(me)
    }

    fn subscribe(me: &Rc<RefCell<GtkMenu>>, which: &'static str, groups: Vec<u32>) {
        let (dest, path, groups) = {
            let mut b = me.borrow_mut();
            let dest = b.dest.clone();
            let Some(m) = b.models.iter_mut().find(|m| m.which == which) else { return };
            let groups: Vec<u32> = groups.into_iter().filter(|g| !m.subscribed.contains(g)).collect();
            if groups.is_empty() {
                if m.waiting == 0 {
                    m.ready = true;
                    drop(b);
                    GtkMenu::rebuild(me);
                }
                return;
            }
            m.subscribed.extend(groups.iter().copied());
            m.waiting += 1;
            (dest, m.path.clone(), groups)
        };
        let w = Rc::downgrade(me);
        rt::call(&dest, &path, GTK_MENUS, "Start", (groups,), move |r| {
            let Some(me) = w.upgrade() else { return };
            let parsed = r.and_then(|m| m.body().deserialize::<Vec<(u32, u32, Vec<Attrs>)>>());
            let mut more = BTreeSet::new();
            {
                let mut b = me.borrow_mut();
                let Some(m) = b.models.iter_mut().find(|m| m.which == which) else { return };
                m.waiting -= 1;
                match &parsed {
                    Ok(_) => {}
                    Err(e) => err(e),
                }
                if let Ok(menus) = parsed {
                    for (g, mm, items) in menus {
                        more.extend(links(&items));
                        m.menus.insert((g, mm), items);
                    }
                }
            }
            GtkMenu::subscribe(&me, which, more.into_iter().collect());
        });
    }

    pub fn request(&self) -> J {
        json!({"key": format!("g\n{}\n{}\n{}", self.bus, self.menubar, self.win), "kind": "gtk", "bus": self.bus,
               "menubar": self.menubar, "appmenu": self.appmenu, "app": self.app, "win": self.win})
    }

    pub fn same(&self, o: &GtkMenu) -> bool {
        o.bus == self.bus && o.menubar == self.menubar && o.appmenu == self.appmenu && o.app == self.app && o.win == self.win
    }

    pub fn stop(&mut self) {
        self.alive = false;
        for m in &self.models {
            rt::unsubscribe(m.sub);
            if !m.subscribed.is_empty() {
                let gs: Vec<u32> = m.subscribed.iter().copied().collect();
                rt::call(&self.dest, &m.path, GTK_MENUS, "End", (gs,), |_| {});
            }
        }
        for g in self.groups.values() {
            g.stop();
        }
    }

    /// The group holding `prefix.name`.
    fn group_for(&self, prefix: &str, name: &str) -> Option<&ActionGroup> {
        let mut order: Vec<&str> = match prefix { "app" => vec![&self.app], "win" => vec![&self.win], _ => vec![] };
        order.extend([self.menubar.as_str(), self.win.as_str(), self.app.as_str()]);
        order.into_iter().filter_map(|p| self.groups.get(p)).find(|g| g.actions.contains_key(name))
    }

    fn lookup(&self, action: &str) -> Option<(&ActionGroup, String)> {
        let (prefix, name) = action.split_once('.')?;
        Some((self.group_for(prefix, name)?, name.to_owned()))
    }

    pub fn rebuild(me: &Rc<RefCell<GtkMenu>>) {
        {
            let mut b = me.borrow_mut();
            if !b.alive || b.pending {
                return;
            }
            b.pending = true;
        }
        let w = Rc::downgrade(me);
        rt::later(30, move || { if let Some(m) = w.upgrade() { m.borrow_mut().emit() } });
    }

    fn emit(&mut self) {
        self.pending = false;
        if !self.alive || self.models.iter().any(|m| !m.ready) || self.groups.values().any(|g| !g.ready) {
            return;
        }
        let models = std::mem::take(&mut self.models);
        let mut root = item(0, "");
        if let Some(bar) = models.iter().find(|m| m.which == "menubar") {
            set(&mut root, "children", self.convert(bar, (0, 0), 0));
        }
        if let Some(am) = models.iter().find(|m| m.which == "appmenu") {
            let kids = self.convert(am, (0, 0), 0);
            if !kids.is_empty() {
                root["children"].as_array_mut().unwrap().insert(0, submenu(-2, "", kids));
            }
        }
        self.models = models;
        out(&json!({"type": "menu", "key": self.key, "source": "gtk", "menu": root}));
    }

    fn nid(&mut self, k: (&'static str, u32, u32, i64)) -> i64 {
        if let Some(&id) = self.ids.get(&k) {
            return id;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.ids.insert(k, id);
        id
    }

    /// Items of menu `gm` (group, menu), with sections flattened.
    fn convert(&mut self, model: &GtkModel, gm: (u32, u32), depth: u32) -> Vec<J> {
        if depth > 12 {
            return vec![];
        }
        let mut sections: Vec<Vec<J>> = Vec::new();
        let mut cur = Vec::new();
        let items = model.menus.get(&gm).map(Vec::as_slice).unwrap_or(&[]);
        for (idx, attrs) in items.iter().enumerate() {
            if let Some(sec) = attrs.get(":section") {
                if !cur.is_empty() {
                    sections.push(std::mem::take(&mut cur));
                }
                if let Some(sec) = uu(sec) {
                    let kids = self.convert(model, sec, depth + 1);
                    if !kids.is_empty() {
                        sections.push(kids);
                    }
                }
                continue;
            }
            if let Some(it) = self.convert_item(model, gm, idx, attrs, depth) {
                cur.push(it);
            }
        }
        if !cur.is_empty() {
            sections.push(cur);
        }
        let mut res = Vec::new();
        for (i, s) in sections.into_iter().enumerate() {
            if i > 0 {
                res.push(separator(self.nid((model.which, gm.0, gm.1, -1 - i as i64))));
            }
            res.extend(s);
        }
        res
    }

    fn convert_item(&mut self, model: &GtkModel, gm: (u32, u32), idx: usize, attrs: &Attrs, depth: u32) -> Option<J> {
        let nid = self.nid((model.which, gm.0, gm.1, idx as i64));
        let s = |k: &str| attrs.get(k).map(|v| v_str(v)).unwrap_or_default();
        let label = strip_mnemonic(&s("label"));
        let action = s("action");
        let target = attrs.get("target").and_then(|t| t.try_clone().ok());
        self.by_id.insert(nid, ItemInfo { action: action.clone(), target: target.as_ref().and_then(|t| t.try_clone().ok()),
                                          submenu_action: s("submenu-action") });
        let hidden_when = s("hidden-when");
        let mut it = item(nid, &label);
        set(&mut it, "icon", gtk_icon(attrs.get("icon").or_else(|| attrs.get("verb-icon"))));
        set(&mut it, "shortcut", gtk_accel_text(&s("accel")));
        if let Some(sub) = attrs.get(":submenu") {
            set(&mut it, "submenu", true);
            let kids = uu(sub).map(|g| self.convert(model, g, depth + 1)).unwrap_or_default();
            set(&mut it, "children", kids);
            return Some(it);
        }
        if action.is_empty() {
            set(&mut it, "enabled", false);
            return Some(it);
        }
        let Some((g, name)) = self.lookup(&action) else {
            if hidden_when == "action-missing" || hidden_when == "action-disabled" {
                return None;
            }
            set(&mut it, "enabled", false);
            return Some(it);
        };
        let a = &g.actions[&name];
        if !a.enabled && hidden_when == "action-disabled" {
            return None;
        }
        set(&mut it, "enabled", a.enabled);
        if let Some(st) = a.state.first() {
            let s = json_of(st);
            if let Some(t) = &target {
                set(&mut it, "toggleType", "radio");
                set(&mut it, "toggleState", if s == json_of(t) { 1 } else { 0 });
            } else if let J::Bool(b) = s {
                set(&mut it, "toggleType", "checkmark");
                set(&mut it, "toggleState", if b { 1 } else { 0 });
            }
        }
        Some(it)
    }

    pub fn open(&self, nid: i64) {
        if let Some(info) = self.by_id.get(&nid).filter(|i| !i.submenu_action.is_empty()) {
            self.set_state(&info.submenu_action, true);
        }
    }

    pub fn close(&self, nid: i64) {
        if let Some(info) = self.by_id.get(&nid).filter(|i| !i.submenu_action.is_empty()) {
            self.set_state(&info.submenu_action, false);
        }
    }

    fn set_state(&self, action: &str, value: bool) {
        if let Some((g, name)) = self.lookup(action) {
            g.set_state(&name, value);
        }
    }

    pub fn click(&self, nid: i64) {
        let Some(info) = self.by_id.get(&nid).filter(|i| !i.action.is_empty()) else { return };
        if let Some((g, name)) = self.lookup(&info.action) {
            g.activate(&name, info.target.as_ref());
        }
    }
}

// ---------------------------------------------------------------- app actions

/// A GTK window without menus (libadwaita apps: a ☰ instead) still
/// exports its actions (org.gtk.Actions at the app and window object paths
/// arbor reports). The ones every user expects in an app menu and that have
/// no hearth equivalent become a GNOME 3 style app menu (root child -2,
/// shown at the top of the bold app-name menu): Settings…, Keyboard
/// Shortcuts, Help. Activated over D-Bus, not by clicking the app.
/// About, New Window and Quit are hearth's own items already.
pub struct AppActions {
    key: String,
    alive: bool,
    pub ids: HashMap<i64, (String, String)>,
    sent: Option<J>,
    menus_sent: Option<J>,
    sink: Option<Weak<RefCell<X11Window>>>,
    groups: indexmap::IndexMap<String, ActionGroup>, // prefix -> group
}

const KNOWN: &[(&str, &str, &str)] = &[("app", "preferences", "Settings…"), ("app", "settings", "Settings…"),
    ("app", "prefs", "Settings…"), ("app", "shortcuts", "Keyboard Shortcuts"),
    ("win", "show-help-overlay", "Keyboard Shortcuts"),
    ("app", "show-help-overlay", "Keyboard Shortcuts"), ("app", "help", "Help")];
const AA_FIRST_ID: i64 = -3000;

impl GroupOwner for AppActions {
    fn group(&mut self, key: &str) -> Option<&mut ActionGroup> {
        self.groups.get_mut(key)
    }
    fn rebuild(me: &Rc<RefCell<Self>>) {
        AppActions::rebuild(me)
    }
}

impl AppActions {
    pub fn new(key: &str, bus: &str, app: &str, win: &str, sink: Option<Weak<RefCell<X11Window>>>) -> Rc<RefCell<AppActions>> {
        let me = Rc::new(RefCell::new(AppActions {
            key: key.into(), alive: true, ids: HashMap::new(), sent: None, menus_sent: None, sink,
            groups: indexmap::IndexMap::new(),
        }));
        for (prefix, path) in [("app", app), ("win", win)] {
            if path.is_empty() {
                continue;
            }
            match ActionGroup::new(&me, prefix, bus, path) {
                Ok(g) => { me.borrow_mut().groups.insert(prefix.into(), g); }
                Err(e) => err(e),
            }
        }
        me
    }

    pub fn rebuild(me: &Rc<RefCell<AppActions>>) {
        let (menus, sink) = {
            let mut b = me.borrow_mut();
            if !b.alive || !b.groups.values().all(|g| g.ready) {
                return;
            }
            let mut items = Vec::new();
            let mut seen = Vec::new();
            b.ids = HashMap::new();
            for &(prefix, name, label) in KNOWN {
                let Some(a) = b.groups.get(prefix).and_then(|g| g.actions.get(name)) else { continue };
                if !a.sig.is_empty() || seen.contains(&label) {
                    continue; // parameterless only
                }
                let enabled = a.enabled;
                let nid = AA_FIRST_ID - items.len() as i64;
                b.ids.insert(nid, (prefix.into(), name.into()));
                seen.push(label);
                let mut it = item(nid, label);
                set(&mut it, "enabled", enabled);
                items.push(it);
            }
            let menu = if items.is_empty() { J::Null } else { submenu(-2, "", items) };
            if b.sent.as_ref() != Some(&menu) {
                b.sent = Some(menu.clone());
                out(&json!({"type": "appactions", "key": b.key, "menu": menu}));
            }
            let Some(sink) = b.sink.clone() else { return };
            let menus = J::Array(b.action_menus());
            if b.menus_sent.as_ref() == Some(&menus) {
                return;
            }
            b.menus_sent = Some(menus.clone());
            (menus, sink)
        };
        if let Some(x) = sink.upgrade() {
            X11Window::set_extra(&x, "gtkactions", menus.as_array().cloned().unwrap_or_default());
        }
    }

    /// The window's other exported actions as menus (for a GTK window
    /// with no menus and no shortcuts window): labels from the action
    /// names, stateful booleans as checkmarks, folded into File / Edit /
    /// View / Actions.
    fn action_menus(&mut self) -> Vec<J> {
        // Names never shown as commands: internal, or the app menu's already.
        static SKIP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[-_.])(inspector|debug|show-help-overlay|shortcuts|about|preferences|settings|prefs|help|quit|new-window|activate|startup|dbus|test)([-_.]|$)").unwrap());
        static SPLIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[-_.]+").unwrap());
        const FOLD: &[(&str, &[&str])] = &[
            ("File", &["new", "open", "save", "close", "print", "export", "import", "tab", "window", "file", "document", "reload", "rename"]),
            ("Edit", &["undo", "redo", "cut", "copy", "paste", "delete", "select", "find", "search", "replace", "edit", "clear"]),
            ("View", &["zoom", "fullscreen", "show", "hide", "toggle", "view", "sidebar", "panel", "sort", "mode", "theme", "layout"])];
        let mut menus: HashMap<&str, Vec<J>> = HashMap::new();
        let mut order: Vec<&str> = Vec::new();
        let mut seen_labels: Vec<String> = Vec::new();
        for prefix in ["win", "app"] {
            let Some(g) = self.groups.get(prefix) else { continue };
            let mut names: Vec<&String> = g.actions.keys().collect();
            names.sort();
            let mut adds = Vec::new();
            for name in names {
                let a = &g.actions[name];
                if !a.sig.is_empty() || SKIP.is_match(name) {
                    continue;
                }
                if self.ids.values().any(|(p, n)| p == prefix && n == name) {
                    continue;
                }
                let label = SPLIT.split(name).filter(|w| !w.is_empty()).map(crate::util::cap_first).collect::<Vec<_>>().join(" ");
                if label.is_empty() || seen_labels.contains(&label) {
                    continue; // the window's action and the app's of one name: once
                }
                seen_labels.push(label.clone());
                let low = name.to_lowercase();
                let title = FOLD.iter().find(|(_, ks)| ks.iter().any(|k| low.contains(k))).map(|f| f.0).unwrap_or("Actions");
                let nid = AA_FIRST_ID - 50 - (self.ids.len() + adds.len()) as i64;
                adds.push((nid, name.clone()));
                let mut it = item(nid, &label);
                set(&mut it, "enabled", a.enabled);
                if let Some(Value::Bool(b)) = a.state.first().map(|s| unv(s)) {
                    set(&mut it, "toggleType", "checkmark");
                    set(&mut it, "toggleState", if *b { 1 } else { 0 });
                }
                if !menus.contains_key(title) {
                    menus.insert(title, vec![]);
                    order.push(title);
                }
                menus.get_mut(title).unwrap().push(it);
            }
            for (nid, name) in adds {
                self.ids.insert(nid, (prefix.into(), name));
            }
        }
        let known = ["File", "Edit", "View", "Actions"];
        order.sort_by_key(|t| known.iter().position(|k| k == t));
        order.iter().enumerate().filter(|(_, t)| menus[*t].len() <= 40)
            .map(|(i, t)| submenu(AA_FIRST_ID - 400 - i as i64, t, menus[t].clone())).collect()
    }

    pub fn click(&self, nid: i64) {
        let Some((prefix, name)) = self.ids.get(&nid) else { return };
        if let Some(g) = self.groups.get(prefix) {
            g.activate(name, None);
        }
    }

    pub fn stop(&mut self) {
        self.alive = false;
        for g in self.groups.values() {
            g.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{Array, Dict};

    #[test]
    fn chords() {
        assert_eq!(label_chord("Open Folder... [Ctrl+K Ctrl+O]"), ("Open Folder...".into(), "Ctrl+K, Ctrl+O".into()));
        assert_eq!(label_chord("Foo [bar]"), ("Foo [bar]".into(), "".into()));
    }

    #[test]
    fn layout() {
        let mut props = Dict::new(&Signature::Str, &Signature::Variant);
        props.append(Value::from("label"), Value::Value(Box::new(Value::from("_Save As [Ctrl+K Ctrl+S]")))).unwrap();
        props.append(Value::from("toggle-type"), Value::Value(Box::new(Value::from("checkmark")))).unwrap();
        props.append(Value::from("toggle-state"), Value::Value(Box::new(Value::from(1i32)))).unwrap();
        let mut sc_inner = Array::new(&Signature::Str);
        sc_inner.append(Value::from("Control")).unwrap();
        sc_inner.append(Value::from("n")).unwrap();
        let mut sc = Array::new(&Signature::Array(zbus::zvariant::signature::Child::Static { child: &Signature::Str }));
        sc.append(Value::Array(sc_inner)).unwrap();
        let mut p2 = Dict::new(&Signature::Str, &Signature::Variant);
        p2.append(Value::from("shortcut"), Value::Value(Box::new(Value::Array(sc)))).unwrap();
        p2.append(Value::from("label"), Value::Value(Box::new(Value::from("New")))).unwrap();
        let child = zbus::zvariant::StructureBuilder::new().add_field(3i32).append_field(Value::Dict(p2))
            .append_field(Value::Array(Array::new(&Signature::Variant))).build().unwrap();
        let mut kids = Array::new(&Signature::Variant);
        kids.append(Value::Value(Box::new(Value::Structure(child)))).unwrap();
        let node = Value::Structure(zbus::zvariant::StructureBuilder::new().add_field(7i32).append_field(Value::Dict(props))
            .append_field(Value::Array(kids)).build().unwrap());
        let it = convert_layout(&node).unwrap();
        assert_eq!(it["label"], "Save As");
        assert_eq!(it["shortcut"], "Ctrl+K, Ctrl+S");
        assert_eq!(it["toggleState"], 1);
        assert_eq!(it["submenu"], true);
        assert_eq!(it["children"][0]["shortcut"], "Ctrl+N");
        assert_eq!(it["children"][0]["id"], 3);
    }

    #[test]
    fn icons() {
        let v = OwnedValue::try_from(Value::from("document-open")).unwrap();
        assert_eq!(gtk_icon(Some(&v)), "document-open");
        let v = OwnedValue::try_from(Value::from("/x.png")).unwrap();
        assert_eq!(gtk_icon(Some(&v)), "");
    }
}
