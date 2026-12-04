//! GVariant text (what `dconf dump` prints: `'Noto Sans 10'`, `uint32 300`,
//! `@as []`, `[('xkb', 'us')]`, `<true>`...) read into typed values, and
//! those values as D-Bus values for the Settings portal. The Python helper
//! used GLib.Variant.parse; a value this can't read is left out, as there.

use zbus::zvariant::{self, Signature, StructureBuilder, Value};

/// A typed GVariant value.
#[derive(Debug, Clone, PartialEq)]
pub enum GV {
    B(bool), Y(u8), N(i16), Q(u16), I(i32), U(u32), X(i64), T(u64), D(f64),
    S(String), O(String), G(String),
    V(Box<GV>),
    /// element type, elements
    A(Ty, Vec<GV>),
    Tuple(Vec<GV>),
    /// dict entry {k, v} (inside a{..} arrays)
    Entry(Box<GV>, Box<GV>),
    M(Ty, Option<Box<GV>>),
}

/// A complete GVariant type.
#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Basic(char),
    V,
    A(Box<Ty>),
    Tuple(Vec<Ty>),
    Entry(Box<Ty>, Box<Ty>),
    M(Box<Ty>),
}

impl Ty {
    pub fn string(&self) -> String {
        match self {
            Ty::Basic(c) => c.to_string(),
            Ty::V => "v".into(),
            Ty::A(t) => format!("a{}", t.string()),
            Ty::Tuple(ts) => format!("({})", ts.iter().map(Ty::string).collect::<String>()),
            Ty::Entry(k, v) => format!("{{{}{}}}", k.string(), v.string()),
            Ty::M(t) => format!("m{}", t.string()),
        }
    }

    /// Parses one complete type from the front of `s`.
    fn parse_one(s: &[u8], i: &mut usize) -> Option<Ty> {
        let c = *s.get(*i)? as char;
        *i += 1;
        Some(match c {
            'b' | 'y' | 'n' | 'q' | 'i' | 'u' | 'x' | 't' | 'h' | 'd' | 's' | 'o' | 'g' => Ty::Basic(c),
            'v' => Ty::V,
            'a' => Ty::A(Box::new(Ty::parse_one(s, i)?)),
            'm' => Ty::M(Box::new(Ty::parse_one(s, i)?)),
            '(' => {
                let mut ts = Vec::new();
                while *s.get(*i)? != b')' { ts.push(Ty::parse_one(s, i)?); }
                *i += 1;
                Ty::Tuple(ts)
            }
            '{' => {
                let k = Ty::parse_one(s, i)?;
                if !matches!(k, Ty::Basic(_)) { return None; }
                let v = Ty::parse_one(s, i)?;
                if *s.get(*i)? != b'}' { return None; }
                *i += 1;
                Ty::Entry(Box::new(k), Box::new(v))
            }
            _ => return None,
        })
    }

    /// One complete type from its signature text ("as", "a{sv}", "ms").
    pub fn parse(sig: &str) -> Option<Ty> {
        let mut i = 0;
        let t = Ty::parse_one(sig.as_bytes(), &mut i)?;
        (i == sig.len()).then_some(t)
    }
}

impl GV {
    /// A zvariant value (dconf's database, read in process) as a GV.
    #[allow(deprecated)] // Value::Maybe (zvariant 5's GVariant support)
    pub fn from_zvariant(v: &Value) -> Option<GV> {
        Some(match v {
            Value::Bool(b) => GV::B(*b),
            Value::U8(n) => GV::Y(*n), Value::I16(n) => GV::N(*n), Value::U16(n) => GV::Q(*n),
            Value::I32(n) => GV::I(*n), Value::U32(n) => GV::U(*n),
            Value::I64(n) => GV::X(*n), Value::U64(n) => GV::T(*n), Value::F64(n) => GV::D(*n),
            Value::Str(t) => GV::S(t.to_string()),
            Value::ObjectPath(p) => GV::O(p.to_string()),
            Value::Signature(g) => GV::G(g.to_string()),
            Value::Value(inner) => GV::V(Box::new(GV::from_zvariant(inner)?)),
            Value::Array(a) => {
                let Ty::A(et) = Ty::parse(&a.signature().to_string())? else { return None };
                GV::A(*et, a.inner().iter().map(GV::from_zvariant).collect::<Option<_>>()?)
            }
            Value::Dict(d) => {
                let Ty::A(et) = Ty::parse(&d.signature().to_string())? else { return None };
                let items = d.iter().map(|(k, v)| Some(GV::Entry(Box::new(GV::from_zvariant(k)?), Box::new(GV::from_zvariant(v)?))))
                    .collect::<Option<_>>()?;
                GV::A(*et, items)
            }
            Value::Structure(st) => GV::Tuple(st.fields().iter().map(GV::from_zvariant).collect::<Option<_>>()?),
            Value::Maybe(m) => {
                let Ty::M(t) = Ty::parse(&m.signature().to_string())? else { return None };
                GV::M(*t, match m.inner() { Some(x) => Some(Box::new(GV::from_zvariant(x)?)), None => None })
            }
            #[allow(unreachable_patterns)]
            _ => return None,
        })
    }
}

impl GV {
    #[cfg(test)]
    pub fn ty(&self) -> Ty {
        match self {
            GV::B(_) => Ty::Basic('b'), GV::Y(_) => Ty::Basic('y'), GV::N(_) => Ty::Basic('n'),
            GV::Q(_) => Ty::Basic('q'), GV::I(_) => Ty::Basic('i'), GV::U(_) => Ty::Basic('u'),
            GV::X(_) => Ty::Basic('x'), GV::T(_) => Ty::Basic('t'), GV::D(_) => Ty::Basic('d'),
            GV::S(_) => Ty::Basic('s'), GV::O(_) => Ty::Basic('o'), GV::G(_) => Ty::Basic('g'),
            GV::V(_) => Ty::V,
            GV::A(t, _) => Ty::A(Box::new(t.clone())),
            GV::Tuple(xs) => Ty::Tuple(xs.iter().map(GV::ty).collect()),
            GV::Entry(k, v) => Ty::Entry(Box::new(k.ty()), Box::new(v.ty())),
            GV::M(t, _) => Ty::M(Box::new(t.clone())),
        }
    }

    /// Python's truth of the unpacked value (`bool(v.unpack())`).
    pub fn truthy(&self) -> bool {
        match self {
            GV::B(b) => *b, GV::Y(n) => *n != 0, GV::N(n) => *n != 0, GV::Q(n) => *n != 0,
            GV::I(n) => *n != 0, GV::U(n) => *n != 0, GV::X(n) => *n != 0, GV::T(n) => *n != 0,
            GV::D(f) => *f != 0.0,
            GV::S(s) | GV::O(s) | GV::G(s) => !s.is_empty(),
            GV::V(_) | GV::Entry(..) => true,
            GV::A(_, xs) | GV::Tuple(xs) => !xs.is_empty(),
            GV::M(_, x) => x.as_ref().is_some_and(|x| x.truthy()),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self { GV::S(s) | GV::O(s) | GV::G(s) => Some(s), _ => None }
    }

    /// The value for a `v` slot (a{sv}, a signal's v): dbus-python sent a
    /// GVariant of type v as its content there, one variant level, not two.
    pub fn to_dbus_slot(&self) -> Option<Value<'static>> {
        match self { GV::V(inner) => inner.to_dbus(), other => other.to_dbus() }
    }

    /// The D-Bus value that sends the same type (the Python helper's
    /// gv_to_dbus): a maybe becomes its value or "" when empty.
    pub fn to_dbus(&self) -> Option<Value<'static>> {
        Some(match self {
            GV::B(b) => Value::Bool(*b), GV::Y(n) => Value::U8(*n), GV::N(n) => Value::I16(*n),
            GV::Q(n) => Value::U16(*n), GV::I(n) => Value::I32(*n), GV::U(n) => Value::U32(*n),
            GV::X(n) => Value::I64(*n), GV::T(n) => Value::U64(*n), GV::D(f) => Value::F64(*f),
            GV::S(s) => Value::from(s.clone()),
            GV::O(s) => Value::ObjectPath(zvariant::ObjectPath::try_from(s.clone()).ok()?),
            GV::G(s) => Value::Signature(Signature::try_from(s.as_str()).ok()?),
            GV::V(inner) => Value::Value(Box::new(inner.to_dbus()?)),
            GV::A(Ty::Entry(kt, vt), entries) => {
                let mut d = zvariant::Dict::new(&sig(&dbus_ty(kt))?, &sig(&dbus_ty(vt))?);
                for e in entries {
                    let GV::Entry(k, v) = e else { return None };
                    d.append(k.to_dbus()?, v.to_dbus()?).ok()?;
                }
                Value::Dict(d)
            }
            GV::A(t, xs) => {
                let mut a = zvariant::Array::new(&sig(&dbus_ty(t))?);
                for x in xs { a.append(x.to_dbus()?).ok()?; }
                Value::Array(a)
            }
            GV::Tuple(xs) => {
                if xs.is_empty() { return None; } // D-Bus has no empty struct
                let mut b = StructureBuilder::new();
                for x in xs { b = b.append_field(x.to_dbus()?); }
                Value::Structure(b.build().ok()?)
            }
            GV::Entry(..) => return None,
            GV::M(_, Some(x)) => x.to_dbus()?,
            GV::M(_, None) => Value::from(String::new()),
        })
    }
}

fn sig(s: &str) -> Option<Signature> { Signature::try_from(s).ok() }

/// The D-Bus signature a value of GVariant type `t` is sent as (maybes as
/// their value's type).
fn dbus_ty(t: &Ty) -> String {
    match t {
        Ty::M(inner) => dbus_ty(inner),
        Ty::A(inner) => format!("a{}", dbus_ty(inner)),
        Ty::Tuple(ts) => format!("({})", ts.iter().map(dbus_ty).collect::<String>()),
        Ty::Entry(k, v) => format!("{{{}{}}}", dbus_ty(k), dbus_ty(v)),
        other => other.string(),
    }
}

// --- parsing --------------------------------------------------------------------

/// What the text says before types are settled.
#[derive(Debug, Clone)]
enum Ast {
    Bool(bool),
    /// a number literal: its text, whether it looks like a float
    Num(String, bool),
    Str(String),
    Bytes(Vec<u8>),
    Array(Vec<Ast>),
    Tuple(Vec<Ast>),
    Dict(Vec<(Ast, Ast)>),
    Entry(Box<Ast>, Box<Ast>),
    Variant(Box<Ast>),
    Typed(Ty, Box<Ast>),
    Nothing,
    Just(Box<Ast>),
}

struct P<'a> { s: &'a [u8], i: usize }

const KEYWORDS: &[(&str, char)] = &[
    ("boolean", 'b'), ("byte", 'y'), ("int16", 'n'), ("uint16", 'q'), ("int32", 'i'),
    ("uint32", 'u'), ("int64", 'x'), ("uint64", 't'), ("handle", 'h'), ("double", 'd'),
    ("string", 's'), ("objectpath", 'o'), ("signature", 'g'),
];

impl<'a> P<'a> {
    fn ws(&mut self) { while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() { self.i += 1; } }
    fn peek(&mut self) -> Option<u8> { self.ws(); self.s.get(self.i).copied() }
    fn eat(&mut self, c: u8) -> bool { if self.peek() == Some(c) { self.i += 1; true } else { false } }
    fn word(&mut self) -> &'a str {
        self.ws();
        let st = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || self.s[self.i] == b'_') { self.i += 1; }
        std::str::from_utf8(&self.s[st..self.i]).unwrap_or("")
    }

    fn value(&mut self) -> Option<Ast> {
        let c = self.peek()?;
        match c {
            b'[' => {
                self.i += 1;
                let mut xs = Vec::new();
                if self.eat(b']') { return Some(Ast::Array(xs)); }
                loop {
                    xs.push(self.value()?);
                    if self.eat(b']') { break; }
                    if !self.eat(b',') { return None; }
                }
                Some(Ast::Array(xs))
            }
            b'(' => {
                self.i += 1;
                let mut xs = Vec::new();
                if self.eat(b')') { return Some(Ast::Tuple(xs)); }
                loop {
                    xs.push(self.value()?);
                    if self.eat(b')') { break; }
                    if !self.eat(b',') { return None; }
                    if self.eat(b')') { break; } // (x,)
                }
                Some(Ast::Tuple(xs))
            }
            b'{' => {
                self.i += 1;
                if self.eat(b'}') { return Some(Ast::Dict(Vec::new())); }
                let k = self.value()?;
                if self.eat(b',') {
                    let v = self.value()?;
                    if !self.eat(b'}') { return None; }
                    return Some(Ast::Entry(Box::new(k), Box::new(v)));
                }
                if !self.eat(b':') { return None; }
                let mut es = vec![(k, self.value()?)];
                loop {
                    if self.eat(b'}') { break; }
                    if !self.eat(b',') { return None; }
                    let k = self.value()?;
                    if !self.eat(b':') { return None; }
                    es.push((k, self.value()?));
                }
                Some(Ast::Dict(es))
            }
            b'<' => {
                self.i += 1;
                let v = self.value()?;
                if !self.eat(b'>') { return None; }
                Some(Ast::Variant(Box::new(v)))
            }
            b'\'' | b'"' => Some(Ast::Str(self.string()?)),
            b'@' => {
                self.i += 1;
                let st = self.i;
                let t = Ty::parse_one(self.s, &mut self.i)?;
                let _ = st;
                Some(Ast::Typed(t, Box::new(self.value()?)))
            }
            b'b' if matches!(self.s.get(self.i + 1), Some(b'\'' | b'"')) => {
                self.i += 1;
                let s = self.string_bytes()?;
                Some(Ast::Bytes(s))
            }
            b'-' | b'+' | b'.' | b'0'..=b'9' => self.number(),
            c if c.is_ascii_alphabetic() => {
                let save = self.i;
                let w = self.word();
                match w {
                    "true" => Some(Ast::Bool(true)),
                    "false" => Some(Ast::Bool(false)),
                    "nothing" => Some(Ast::Nothing),
                    "just" => Some(Ast::Just(Box::new(self.value()?))),
                    "inf" | "nan" => { self.i = save; self.number() }
                    _ => {
                        let (_, t) = KEYWORDS.iter().find(|(k, _)| *k == w)?;
                        Some(Ast::Typed(Ty::Basic(*t), Box::new(self.value()?)))
                    }
                }
            }
            _ => None,
        }
    }

    fn number(&mut self) -> Option<Ast> {
        self.ws();
        let st = self.i;
        while self.i < self.s.len() && (self.s[self.i].is_ascii_alphanumeric() || matches!(self.s[self.i], b'-' | b'+' | b'.')) {
            self.i += 1;
        }
        let t = std::str::from_utf8(&self.s[st..self.i]).ok()?.to_owned();
        let body = t.trim_start_matches(['-', '+']);
        let hex = body.starts_with("0x") || body.starts_with("0X");
        let float = !hex && (body.contains(['.', 'e', 'E']) || body == "inf" || body == "nan");
        Some(Ast::Num(t, float))
    }

    fn string_bytes(&mut self) -> Option<Vec<u8>> {
        Some(self.string()?.into_bytes())
    }

    fn string(&mut self) -> Option<String> {
        let q = self.s[self.i];
        self.i += 1;
        let mut out = String::new();
        let rest = std::str::from_utf8(&self.s[self.i..]).ok()?;
        let mut it = rest.char_indices();
        while let Some((j, c)) = it.next() {
            if c as u32 == q as u32 {
                self.i += j + 1;
                return Some(out);
            }
            if c != '\\' { out.push(c); continue; }
            let (_, e) = it.next()?;
            match e {
                'a' => out.push('\x07'), 'b' => out.push('\x08'), 'f' => out.push('\x0c'),
                'n' => out.push('\n'), 'r' => out.push('\r'), 't' => out.push('\t'), 'v' => out.push('\x0b'),
                'u' | 'U' => {
                    let n = if e == 'u' { 4 } else { 8 };
                    let mut h = String::new();
                    for _ in 0..n { h.push(it.next()?.1); }
                    out.push(char::from_u32(u32::from_str_radix(&h, 16).ok()?)?);
                }
                other => out.push(other),
            }
        }
        None
    }
}

/// A type pattern while inferring: number literals fit any number type.
#[derive(Debug, Clone, PartialEq)]
enum Pat { Any, Int, Float, Str, T(Ty), A(Box<Pat>), Tuple(Vec<Pat>), Entry(Box<Pat>, Box<Pat>), M(Box<Pat>) }

fn pat_of_ty(t: &Ty) -> Pat {
    match t {
        Ty::A(x) => Pat::A(Box::new(pat_of_ty(x))),
        Ty::Tuple(xs) => Pat::Tuple(xs.iter().map(pat_of_ty).collect()),
        Ty::Entry(k, v) => Pat::Entry(Box::new(pat_of_ty(k)), Box::new(pat_of_ty(v))),
        Ty::M(x) => Pat::M(Box::new(pat_of_ty(x))),
        other => Pat::T(other.clone()),
    }
}

fn is_int(c: char) -> bool { matches!(c, 'y' | 'n' | 'q' | 'i' | 'u' | 'x' | 't' | 'h') }

fn unify(a: Pat, b: Pat) -> Option<Pat> {
    use Pat::*;
    Some(match (a, b) {
        (Any, x) | (x, Any) => x,
        (Int, Int) => Int,
        (Int, Float) | (Float, Int) | (Float, Float) => Float,
        (Str, Str) => Str,
        (Int, T(Ty::Basic(c))) | (T(Ty::Basic(c)), Int) if is_int(c) || c == 'd' => T(Ty::Basic(c)),
        (Float, T(Ty::Basic('d'))) | (T(Ty::Basic('d')), Float) => T(Ty::Basic('d')),
        (Str, T(Ty::Basic(c))) | (T(Ty::Basic(c)), Str) if matches!(c, 's' | 'o' | 'g') => T(Ty::Basic(c)),
        (T(x), T(y)) if x == y => T(x),
        (T(Ty::A(x)), A(y)) | (A(y), T(Ty::A(x))) => A(Box::new(unify(pat_of_ty(&x), *y)?)),
        (A(x), A(y)) => A(Box::new(unify(*x, *y)?)),
        (M(x), M(y)) => M(Box::new(unify(*x, *y)?)),
        (T(Ty::M(x)), M(y)) | (M(y), T(Ty::M(x))) => M(Box::new(unify(pat_of_ty(&x), *y)?)),
        (Tuple(x), Tuple(y)) if x.len() == y.len() =>
            Tuple(x.into_iter().zip(y).map(|(a, b)| unify(a, b)).collect::<Option<_>>()?),
        (T(Ty::Tuple(x)), Tuple(y)) | (Tuple(y), T(Ty::Tuple(x))) if x.len() == y.len() =>
            Tuple(x.iter().map(pat_of_ty).zip(y).map(|(a, b)| unify(a, b)).collect::<Option<_>>()?),
        (Entry(k1, v1), Entry(k2, v2)) => Entry(Box::new(unify(*k1, *k2)?), Box::new(unify(*v1, *v2)?)),
        (T(Ty::Entry(k1, v1)), Entry(k2, v2)) | (Entry(k2, v2), T(Ty::Entry(k1, v1))) =>
            Entry(Box::new(unify(pat_of_ty(&k1), *k2)?), Box::new(unify(pat_of_ty(&v1), *v2)?)),
        _ => return None,
    })
}

fn infer(a: &Ast) -> Option<Pat> {
    Some(match a {
        Ast::Bool(_) => Pat::T(Ty::Basic('b')),
        Ast::Num(_, f) => if *f { Pat::Float } else { Pat::Int },
        Ast::Str(_) => Pat::Str,
        Ast::Bytes(_) => Pat::T(Ty::A(Box::new(Ty::Basic('y')))),
        Ast::Array(xs) => {
            let mut p = Pat::Any;
            for x in xs { p = unify(p, infer(x)?)?; }
            Pat::A(Box::new(p))
        }
        Ast::Tuple(xs) => Pat::Tuple(xs.iter().map(infer).collect::<Option<_>>()?),
        Ast::Dict(es) => {
            let (mut k, mut v) = (Pat::Any, Pat::Any);
            for (a, b) in es { k = unify(k, infer(a)?)?; v = unify(v, infer(b)?)?; }
            Pat::A(Box::new(Pat::Entry(Box::new(k), Box::new(v))))
        }
        Ast::Entry(k, v) => Pat::Entry(Box::new(infer(k)?), Box::new(infer(v)?)),
        Ast::Variant(_) => Pat::T(Ty::V),
        Ast::Typed(t, inner) => { unify(pat_of_ty(t), infer(inner)?)?; pat_of_ty(t) }
        Ast::Nothing => Pat::M(Box::new(Pat::Any)),
        Ast::Just(x) => Pat::M(Box::new(infer(x)?)),
    })
}

/// The concrete type a fully inferred pattern defaults to.
fn settle(p: Pat) -> Option<Ty> {
    Some(match p {
        Pat::Any => return None,
        Pat::Int => Ty::Basic('i'),
        Pat::Float => Ty::Basic('d'),
        Pat::Str => Ty::Basic('s'),
        Pat::T(t) => t,
        Pat::A(x) => Ty::A(Box::new(settle(*x)?)),
        Pat::Tuple(xs) => Ty::Tuple(xs.into_iter().map(settle).collect::<Option<_>>()?),
        Pat::Entry(k, v) => Ty::Entry(Box::new(settle(*k)?), Box::new(settle(*v)?)),
        Pat::M(x) => Ty::M(Box::new(settle(*x)?)),
    })
}

fn parse_int(t: &str) -> Option<i128> {
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let n = if let Some(h) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
        i128::from_str_radix(h, 16).ok()?
    } else if body.len() > 1 && body.starts_with('0') {
        i128::from_str_radix(&body[1..], 8).ok()?
    } else {
        body.parse::<i128>().ok()?
    };
    Some(if neg { -n } else { n })
}

fn build(a: &Ast, t: &Ty) -> Option<GV> {
    Some(match (a, t) {
        (Ast::Typed(_, inner), t) => build(inner, t)?,
        (Ast::Bool(b), Ty::Basic('b')) => GV::B(*b),
        (Ast::Num(s, false), Ty::Basic(c)) if is_int(*c) => {
            let n = parse_int(s)?;
            match c {
                'y' => GV::Y(u8::try_from(n).ok()?),
                'n' => GV::N(i16::try_from(n).ok()?),
                'q' => GV::Q(u16::try_from(n).ok()?),
                'i' | 'h' => GV::I(i32::try_from(n).ok()?),
                'u' => GV::U(u32::try_from(n).ok()?),
                'x' => GV::X(i64::try_from(n).ok()?),
                't' => GV::T(u64::try_from(n).ok()?),
                _ => return None,
            }
        }
        (Ast::Num(s, isf), Ty::Basic('d')) => {
            if *isf { GV::D(s.parse::<f64>().ok()?) } else { GV::D(parse_int(s)? as f64) }
        }
        (Ast::Str(s), Ty::Basic('s')) => GV::S(s.clone()),
        (Ast::Str(s), Ty::Basic('o')) => GV::O(s.clone()),
        (Ast::Str(s), Ty::Basic('g')) => GV::G(s.clone()),
        (Ast::Bytes(b), Ty::A(e)) if **e == Ty::Basic('y') => {
            // A bytestring b'..' carries its terminating nul.
            let mut v: Vec<GV> = b.iter().map(|x| GV::Y(*x)).collect();
            v.push(GV::Y(0));
            GV::A(Ty::Basic('y'), v)
        }
        (Ast::Array(xs), Ty::A(e)) => GV::A((**e).clone(), xs.iter().map(|x| build(x, e)).collect::<Option<_>>()?),
        (Ast::Dict(es), Ty::A(e)) => {
            let Ty::Entry(kt, vt) = &**e else { return None };
            GV::A((**e).clone(), es.iter().map(|(k, v)| Some(GV::Entry(Box::new(build(k, kt)?), Box::new(build(v, vt)?))))
                .collect::<Option<_>>()?)
        }
        (Ast::Entry(k, v), Ty::Entry(kt, vt)) => GV::Entry(Box::new(build(k, kt)?), Box::new(build(v, vt)?)),
        (Ast::Tuple(xs), Ty::Tuple(ts)) if xs.len() == ts.len() =>
            GV::Tuple(xs.iter().zip(ts).map(|(x, t)| build(x, t)).collect::<Option<_>>()?),
        (Ast::Variant(inner), Ty::V) => GV::V(Box::new(parse_ast(inner)?)),
        (Ast::Nothing, Ty::M(e)) => GV::M((**e).clone(), None),
        (Ast::Just(x), Ty::M(e)) => GV::M((**e).clone(), Some(Box::new(build(x, e)?))),
        // A maybe's value may be written without `just`.
        (x, Ty::M(e)) => GV::M((**e).clone(), Some(Box::new(build(x, e)?))),
        _ => return None,
    })
}

fn parse_ast(a: &Ast) -> Option<GV> {
    let t = settle(infer(a)?)?;
    build(a, &t)
}

/// GLib.Variant.parse(None, text): None when it isn't valid GVariant text.
pub fn parse(text: &str) -> Option<GV> {
    let mut p = P { s: text.as_bytes(), i: 0 };
    let a = p.value()?;
    p.ws();
    if p.i != p.s.len() { return None; }
    parse_ast(&a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        assert_eq!(parse("'Noto Sans 10'"), Some(GV::S("Noto Sans 10".into())));
        assert_eq!(parse("\"it's\""), Some(GV::S("it's".into())));
        assert_eq!(parse("'a\\'b\\u00e9'"), Some(GV::S("a'bé".into())));
        assert_eq!(parse("true"), Some(GV::B(true)));
        assert_eq!(parse("24"), Some(GV::I(24)));
        assert_eq!(parse("-3"), Some(GV::I(-3)));
        assert_eq!(parse("1.25"), Some(GV::D(1.25)));
        assert_eq!(parse("uint32 300"), Some(GV::U(300)));
        assert_eq!(parse("int64 -5"), Some(GV::X(-5)));
        assert_eq!(parse("byte 0x10"), Some(GV::Y(16)));
        assert_eq!(parse("objectpath '/a/b'"), Some(GV::O("/a/b".into())));
        assert_eq!(parse("int32 99999999999"), None);
        assert_eq!(parse("'unterminated"), None);
        assert_eq!(parse("1 2"), None);
    }

    #[test]
    fn containers() {
        assert_eq!(parse("@as []"), Some(GV::A(Ty::Basic('s'), vec![])));
        assert_eq!(parse("[]"), None); // GLib can't infer it either
        assert_eq!(parse("[('xkb', 'us'), ('xkb', 'de')]").unwrap().ty().string(), "a(ss)");
        assert_eq!(parse("[uint32 1, 2]"), Some(GV::A(Ty::Basic('u'), vec![GV::U(1), GV::U(2)])));
        assert_eq!(parse("[1, 2.5]").unwrap().ty().string(), "ad");
        assert_eq!(parse("{'a': <1>, 'b': <'x'>}").unwrap().ty().string(), "a{sv}");
        assert_eq!(parse("@a{ss} {}").unwrap().ty().string(), "a{ss}");
        assert_eq!(parse("<'x'>"), Some(GV::V(Box::new(GV::S("x".into())))));
        assert_eq!(parse("@ms nothing"), Some(GV::M(Ty::Basic('s'), None)));
        assert_eq!(parse("just 3").unwrap().ty().string(), "mi");
        assert_eq!(parse("(1,)").unwrap().ty().string(), "(i)");
        assert_eq!(parse("b'ab'").unwrap(), GV::A(Ty::Basic('y'), vec![GV::Y(97), GV::Y(98), GV::Y(0)]));
    }

    #[test]
    fn dbus_values() {
        let v = parse("[('xkb', 'us')]").unwrap().to_dbus().unwrap();
        assert_eq!(v.value_signature().to_string(), "a(ss)");
        let v = parse("<<'x'>>").unwrap().to_dbus().unwrap();
        assert_eq!(v.value_signature().to_string(), "v");
        assert_eq!(parse("<'x'>").unwrap().to_dbus_slot().unwrap(), Value::from("x"));
        assert_eq!(parse("@ms nothing").unwrap().to_dbus().unwrap(), Value::from(""));
        assert!(parse("()").unwrap().to_dbus().is_none());
    }
}
